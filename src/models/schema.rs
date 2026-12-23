use super::{Dependency, Map, Module, Role, Rule, CORE};
use crate::{Parameter, XSD};
use anyhow::{ensure, Context, Result};
use roxmltree::{Document, Node, NodeId};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};

type Xml<'a, 'input> = Node<'a, 'input>;

struct Schema<'a, 'input> {
    root: Xml<'a, 'input>,
    namespace: &'a str,
    prefix: &'a str,
    configurations: Map<Vec<String>>,
    connections: Map<Vec<String>>,
}

fn blank(role: Role) -> Rule {
    Rule {
        role,
        required: vec![],
        optional: vec![],
        children: vec![],
        required_children: vec![],
        parameters: Map::new(),
        children_by_element: Map::new(),
        allowed_config_types: vec![],
        allows_text: false,
    }
}

fn local(qname: &str) -> &str {
    qname.rsplit(':').next().unwrap_or(qname)
}

fn display_type(kind: &str) -> &'static str {
    let kind = local(kind).to_ascii_lowercase();
    if kind.ends_with("boolean") { "Boolean" }
    else if ["int", "integer", "long", "short", "byte", "number", "decimal", "double", "float"]
        .iter().any(|suffix| kind.ends_with(suffix)) { "Number" }
    else if ["list", "array", "collection"].iter().any(|suffix| kind.ends_with(suffix)) { "Array" }
    else if ["map", "object"].iter().any(|suffix| kind.ends_with(suffix)) { "Object" }
    else { "String" }
}

fn dsl_name(name: &str) -> String {
    let mut formatted = String::new();
    let mut lower = false;
    for character in name.chars() {
        if lower && character.is_ascii_uppercase() {
            formatted.push('-');
        }
        formatted.push(character.to_ascii_lowercase());
        lower = character.is_ascii_lowercase() || character.is_ascii_digit();
    }
    formatted
}

fn model_items<'a>(model: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    model[key].as_array().into_iter().flatten()
}

impl<'a, 'input> Schema<'a, 'input> {
    fn global(&self, kind: &str, name: &str) -> Option<Xml<'a, 'input>> {
        self.root
            .children()
            .find(|node| node.has_tag_name((XSD, kind)) && node.attribute("name") == Some(name))
    }

    fn qualified(&self, node: Xml<'a, 'input>, name: &str) -> Option<String> {
        let Some((prefix, local_name)) = name.split_once(':') else {
            return Some(format!("{}:{name}", self.prefix));
        };
        match node.lookup_namespace_uri(Some(prefix)) {
            Some(CORE) => Some(format!("core:{local_name}")),
            Some(uri) if uri == self.namespace => Some(format!("{}:{local_name}", self.prefix)),
            Some(_) => Some(name.to_owned()),
            None => None,
        }
    }

    fn local_type(&self, node: Xml<'a, 'input>, name: &str) -> bool {
        name.split_once(':').is_none_or(|(prefix, _)| {
            node.lookup_namespace_uri(Some(prefix)) == Some(self.namespace)
        })
    }

    fn rule(
        &self,
        element: Xml<'a, 'input>,
        role: Role,
        name: &str,
        visiting: &mut HashSet<NodeId>,
    ) -> Rule {
        let mut rule = blank(role);
        self.shape(element, name, &mut rule, visiting);
        if let Some(configs) = self.configurations.get(name) {
            rule.optional.retain(|key| key != "config-ref");
            if !rule.required.iter().any(|key| key == "config-ref") {
                rule.required.push("config-ref".into());
            }
            rule.allowed_config_types = configs
                .iter()
                .map(|name| format!("{}:{name}", self.prefix))
                .collect();
        }
        rule
    }

    fn role(&self, element: Xml<'a, 'input>, name: &str) -> Role {
        let mut group = element.attribute("substitutionGroup");
        for _ in 0..16 {
            match group.map(local) {
                Some("abstract-extension") if self.prefix == "apikit" && name == "config" => return Role::Config,
                Some("abstract-message-source") => return Role::Source,
                Some("abstract-operator" | "abstract-message-processor" | "abstract-router") => {
                    return Role::Processor
                }
                Some("abstract-shared-extension") if self.connections.contains_key(name) => {
                    return Role::Config
                }
                Some("abstract-shared-extension") if name.ends_with("-config") => {
                    return Role::Config
                }
                Some("abstract-shared-extension") | None => break,
                Some(parent) => {
                    group = self
                        .global("element", parent)
                        .and_then(|node| node.attribute("substitutionGroup"))
                }
            }
        }
        Role::Child
    }

    fn shape(
        &self,
        node: Xml<'a, 'input>,
        name: &str,
        rule: &mut Rule,
        visiting: &mut HashSet<NodeId>,
    ) {
        if visiting.len() >= 40 || !visiting.insert(node.id()) {
            return;
        }
        let kind = node.tag_name().name();
        if let Some(reference) = node.attribute(if kind == "extension" { "base" } else { "type" }) {
            if self.local_type(node, reference) {
                if let Some(base) = self.global("complexType", local(reference)) {
                    self.shape(base, name, rule, visiting);
                } else if self.global("simpleType", local(reference)).is_some() {
                    rule.allows_text = true;
                }
            } else if reference.starts_with("xs:") {
                rule.allows_text = true;
            }
        }
        for entry in node
            .children()
            .filter(|child| child.is_element() && child.tag_name().namespace() == Some(XSD))
        {
            match entry.tag_name().name() {
                "attribute" => self.attribute(entry, rule),
                "complexType" | "complexContent" | "extension" => {
                    self.shape(entry, name, rule, visiting)
                }
                "simpleType" => rule.allows_text = true,
                "simpleContent" => {
                    rule.allows_text = true;
                    self.shape(entry, name, rule, visiting);
                }
                "sequence" | "choice" | "all" => self.particle(entry, name, rule, visiting, true),
                _ => {}
            }
        }
        visiting.remove(&node.id());
    }

    fn attribute(&self, node: Xml<'a, 'input>, rule: &mut Rule) {
        let Some(name) = node.attribute("name") else {
            return;
        };
        let required = node.attribute("use") == Some("required");
        rule.required.retain(|key| key != name);
        rule.optional.retain(|key| key != name);
        if node.attribute("use") == Some("prohibited") {
            rule.parameters.remove(name);
            return;
        }
        let items = if required {
            &mut rule.required
        } else {
            &mut rule.optional
        };
        items.push(name.to_owned());
        let kind = node.attribute("type").unwrap_or_default();
        let restriction = if self.local_type(node, kind) {
            self.global("simpleType", local(kind))
        } else {
            None
        };
        let mut choices = restriction
            .into_iter()
            .chain(
                node.children()
                    .filter(|part| part.has_tag_name((XSD, "simpleType"))),
            )
            .flat_map(|part| part.descendants())
            .filter(|part| part.has_tag_name((XSD, "enumeration")))
            .filter_map(|part| part.attribute("value"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if choices.is_empty() && local(kind).to_ascii_lowercase().ends_with("boolean") {
            choices = vec!["true".into(), "false".into()];
        }
        if let Some(fixed) = node.attribute("fixed") {
            choices = vec![fixed.to_owned()];
        }
        let description = node
            .descendants()
            .find(|part| part.has_tag_name((XSD, "documentation")))
            .and_then(|part| part.text())
            .map(|text| text.trim().to_owned());
        rule.parameters.insert(
            name.to_owned(),
            Parameter {
                choices,
                default: node
                    .attribute("default")
                    .or_else(|| node.attribute("fixed"))
                    .map(str::to_owned),
                description,
                literal_only: !local(kind).to_ascii_lowercase().starts_with("expression"),
                value_type: Some(display_type(kind).to_owned()),
            },
        );
    }

    fn particle(
        &self,
        particle: Xml<'a, 'input>,
        parent: &str,
        rule: &mut Rule,
        visiting: &mut HashSet<NodeId>,
        inherited_required: bool,
    ) {
        let alternatives = particle.has_tag_name((XSD, "choice"))
            && particle
                .children()
                .filter(Node::is_element)
                .filter(|node| !node.has_tag_name((XSD, "annotation")))
                .take(2)
                .count()
                == 2;
        let required =
            inherited_required && particle.attribute("minOccurs") != Some("0") && !alternatives;
        for entry in particle
            .children()
            .filter(|child| child.is_element() && child.tag_name().namespace() == Some(XSD))
        {
            match entry.tag_name().name() {
                "sequence" | "choice" | "all" => {
                    self.particle(entry, parent, rule, visiting, required)
                }
                "element" if entry.attribute("maxOccurs") != Some("0") => {
                    let mandatory = required && entry.attribute("minOccurs") != Some("0");
                    let children = self.children(entry, parent);
                    let only = children.len() == 1 && mandatory;
                    for (name, definition) in children {
                        if !rule.children.contains(&name) {
                            rule.children.push(name.clone());
                        }
                        if only && !rule.required_children.contains(&name) {
                            rule.required_children.push(name.clone());
                        }
                        if let Some(definition) = definition {
                            if !visiting.contains(&definition.id()) {
                                let child =
                                    self.rule(definition, Role::Child, local(&name), visiting);
                                rule.children_by_element.insert(name, child);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn children(
        &self,
        entry: Xml<'a, 'input>,
        parent: &str,
    ) -> Vec<(String, Option<Xml<'a, 'input>>)> {
        if let Some(name) = entry.attribute("name") {
            return vec![(format!("{}:{name}", self.prefix), Some(entry))];
        }
        let Some(reference) = entry.attribute("ref") else {
            return vec![];
        };
        let Some(qualified) = self.qualified(entry, reference) else {
            return vec![];
        };
        if qualified == "core:abstractConnectionProvider" {
            return self
                .connections
                .get(parent)
                .into_iter()
                .flatten()
                .filter_map(|name| {
                    Some((
                        format!("{}:{name}", self.prefix),
                        Some(self.global("element", name)?),
                    ))
                })
                .collect();
        }
        if !qualified.starts_with(&format!("{}:", self.prefix)) {
            if let Some(children) = super::core_catalog().substitutions.get(&qualified) {
                return children.iter().map(|name| (name.clone(), None)).collect();
            }
            return if local(reference).starts_with("abstract-") {
                vec![]
            } else {
                vec![(qualified, None)]
            };
        }
        let name = local(reference);
        if let Some(definition) = self.global("element", name) {
            if definition.attribute("abstract") != Some("true") {
                return vec![(qualified, Some(definition))];
            }
        }
        self.root
            .children()
            .filter(|node| {
                node.has_tag_name((XSD, "element")) && node.attribute("abstract") != Some("true")
            })
            .filter_map(|element| {
                let mut current = element;
                for _ in 0..16 {
                    let ancestor = local(current.attribute("substitutionGroup")?);
                    if ancestor == name {
                        return Some((
                            format!("{}:{}", self.prefix, element.attribute("name")?),
                            Some(element),
                        ));
                    }
                    current = self.global("element", ancestor)?;
                }
                None
            })
            .collect()
    }
}

pub(super) fn normalize(
    model: &Value,
    xsd: &str,
    dependency: Dependency,
    sha: &str,
) -> Result<(String, Module)> {
    let document = Document::parse(xsd)?;
    let root = document.root_element();
    let dsl = &model["xmlDsl"];
    let prefix = dsl["prefix"]
        .as_str()
        .context("Connector namespace prefix missing")?;
    let namespace = dsl["namespace"]
        .as_str()
        .context("Connector namespace missing")?;
    let schema = dsl["schemaLocation"]
        .as_str()
        .context("Connector schema location missing")?;
    ensure!(
        super::super::token(prefix)
            && root.has_tag_name((XSD, "schema"))
            && root.attribute("targetNamespace") == Some(namespace),
        "Mule model and XSD namespace mismatch"
    );
    let mut configurations: Map<Vec<String>> = Map::new();
    let mut connections: Map<Vec<String>> = Map::new();
    for config in model_items(model, "configurations") {
        let Some(name) = config["name"].as_str().map(dsl_name) else {
            continue;
        };
        let providers = model_items(config, "connectionProviders")
            .chain(model_items(model, "connectionProviders"))
            .filter_map(|provider| provider["name"].as_str())
            .map(|provider| format!("{}-connection", dsl_name(provider)))
            .collect::<BTreeSet<_>>();
        connections.insert(name.clone(), providers.into_iter().collect());
        for operation in
            model_items(config, "messageSources").chain(model_items(config, "operations"))
        {
            if let Some(operation) = operation["name"].as_str() {
                configurations
                    .entry(dsl_name(operation))
                    .or_default()
                    .push(name.clone());
            }
        }
    }
    let reader = Schema {
        root,
        namespace,
        prefix,
        configurations,
        connections,
    };
    let components = root
        .children()
        .filter(|node| {
            node.has_tag_name((XSD, "element")) && node.attribute("abstract") != Some("true")
        })
        .filter_map(|element| {
            let name = element.attribute("name")?;
            Some((
                name.to_owned(),
                reader.rule(
                    element,
                    reader.role(element, name),
                    name,
                    &mut HashSet::new(),
                ),
            ))
        })
        .collect();
    Ok((
        prefix.into(),
        Module {
            namespace: namespace.into(),
            schema: schema.into(),
            components,
            dependency: Some(dependency),
            artifact_sha256: Some(sha.into()),
        },
    ))
}
