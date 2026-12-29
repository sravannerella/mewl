// Translate only XML that the YAML compiler can represent without changing its meaning.
use super::{
    lint, App, Configs, Documentation, Flow, FlowFile, FlowKind, Handler, Map, Node, Registry, CORE, DOC,
    XSI,
};
use anyhow::{bail, ensure, Context, Result};
use roxmltree::{Document, Node as Xml};

fn parse(bytes: &[u8]) -> Result<Document<'_>> {
    Ok(Document::parse(std::str::from_utf8(bytes)?)?)
}

pub(super) fn pom_version<'a>(root: Xml<'a, 'a>, raw: &'a str) -> Option<&'a str> {
    if !raw.contains("${") {
        return Some(raw);
    }
    let key = raw.strip_prefix("${")?.strip_suffix('}')?;
    root.children().find(|node| node.has_tag_name("properties"))?
        .children().find(|node| node.has_tag_name(key))?.text().map(str::trim)
        .filter(|value| super::pinned_version(value))
}

pub(super) fn pom_dependencies(root: Xml<'_, '_>, registry: &Registry) -> Vec<super::DependencyReference> {
    root.children()
        .find(|node| node.has_tag_name("dependencies"))
        .into_iter()
        .flat_map(|node| node.children())
        .filter(|node| node.has_tag_name("dependency"))
        .filter_map(|node| {
            let value = |name| node.children().find(|child| child.has_tag_name(name))
                .and_then(|child| child.text()).map(str::trim).filter(|text| !text.is_empty());
            let group = value("groupId")?;
            let artifact = value("artifactId")?;
            let classifier = value("classifier");
            let literal_version = value("version").and_then(|version| pom_version(root, version));
            let version = literal_version.or_else(|| {
                if classifier != Some("mule-plugin") {
                    return None;
                }
                registry.modules.values().filter_map(|module| module.dependency.as_ref())
                    .find(|dependency| dependency.group == group && dependency.artifact == artifact)
                    .map(|dependency| dependency.version.as_str())
            })?;
            Some(super::DependencyReference::Pinned(super::DeclaredDependency {
                group: group.into(),
                artifact: artifact.into(),
                version: version.into(),
                classifier: classifier.map(str::to_owned),
                packaging: value("type").map(str::to_owned),
                scope: value("scope").map(str::to_owned),
            }))
        })
        .collect()
}

pub(super) fn application(
    files: &Map<Vec<u8>>,
    registry: &Registry,
) -> Result<App> {
    let pom = parse(&files["pom.xml"])?;
    let root = pom.root_element();
    let parent = root.children().find(|node| node.has_tag_name("parent"));
    let coordinate = |key: &str| {
        root.children()
            .find(|node| node.has_tag_name(key))
            .or_else(|| parent?.children().find(|node| node.has_tag_name(key)))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty() && !text.contains("${"))
            .map(str::to_owned)
            .with_context(|| format!("Cannot represent POM {key} as a literal YAML value"))
    };
    let mut app = App {
        api: false,
        format_version: 1,
        name: coordinate("artifactId")?,
        group: coordinate("groupId")?,
        version: coordinate("version")?,
        dependencies: pom_dependencies(root, registry),
        project_files: Map::new(),
        project_files_dir: None,
        configs: Configs::default(),
        files: Vec::new(),
        flows: Vec::new(),
        resources: Vec::new(),
        properties: Vec::new(),
    };

    for (name, bytes) in files {
        if let Some(relative) = name
            .strip_prefix("src/main/mule/")
            .filter(|name| name.ends_with(".xml"))
        {
            let xml = parse(bytes).with_context(|| format!("Read {name}"))?;
            let root = xml.root_element();
            ensure!(
                root.has_tag_name((CORE, "mule")),
                "Unsupported XML root in {name}"
            );
            let is_flow = |node: Xml<'_, '_>| {
                node.has_tag_name((CORE, "flow")) || node.has_tag_name((CORE, "sub-flow"))
            };
            let mut configs = Vec::new();
            let mut flows = Vec::new();
            for node in root.children().filter(Xml::is_element) {
                if is_flow(node) {
                    flows.push(flow(node, registry)?);
                } else {
                    ensure!(flows.is_empty(), "Configuration after a flow in {relative}");
                    configs.push(component(node, registry)?);
                }
            }
            if !configs.is_empty() || !flows.is_empty() {
                app.files.push(FlowFile { name: relative.into(), configs, flows });
            } else {
                ensure!(root.children().all(|node| node.is_comment() || node.is_text()),
                    "Unsupported XML content in {relative}");
            }
        }
    }
    let api = app.configuration_nodes().any(|node| node.component == "apikit:config");
    app.api = api;
    lint::check(&mut app, registry, None)?;
    let generated = super::render_application(&app, registry, Map::new(), false)?;
    for (name, original) in files
        .iter()
        .filter(|(name, _)| name.starts_with("src/main/mule/"))
    {
        let original = parse(original)?;
        let Some(rendered) = generated.get(name) else {
            let root = original.root_element();
            ensure!(root.attributes().all(|attr| attr.namespace() == Some(XSI) && attr.name() == "schemaLocation")
                && root.children().all(|node| node.is_comment() || node.is_text() && node.text().is_none_or(|text| text.trim().is_empty())),
                "YAML cannot reconstruct {name}");
            continue;
        };
        let rendered = parse(rendered)?;
        ensure!(
            same_xml(original.root(), rendered.root()),
            "YAML cannot represent all XML in {name}"
        );
    }
    Ok(app)
}

fn component(xml: Xml<'_, '_>, registry: &Registry) -> Result<Node> {
    let name = xml.tag_name();
    let prefix = registry
        .modules
        .iter()
        .find(|(_, module)| Some(module.namespace.as_str()) == name.namespace())
        .map(|(prefix, _)| prefix)
        .context("No connector model for the XML namespace")?;
    let children = xml
        .children()
        .filter(Xml::is_element)
        .map(|child| component(child, registry))
        .collect::<Result<Vec<_>>>()?;
    let text = xml
        .children()
        .filter(Xml::is_text)
        .filter_map(|child| child.text())
        .collect::<String>();
    let attrs = xml
        .attributes()
        .filter(|attr| attr.namespace().is_none())
        .map(|attr| (attr.name().into(), attr.value().into()))
        .collect();
    Ok(Node {
        component: format!("{prefix}:{}", name.name()),
        file_name: None,
        description: description(xml),
        documentation: documentation(xml),
        attrs,
        text: (if children.is_empty() {
            !text.is_empty()
        } else {
            !text.trim().is_empty()
        })
        .then_some(text),
        children,
    })
}

fn description(xml: Xml<'_, '_>) -> Option<String> {
    xml.attribute((DOC, "description")).map(str::to_owned)
}

fn documentation(xml: Xml<'_, '_>) -> Documentation {
    Documentation {
        name: xml.attribute((DOC, "name")).map(str::to_owned),
        id: xml.attribute((DOC, "id")).map(str::to_owned),
    }
}

fn flow(xml: Xml<'_, '_>, registry: &Registry) -> Result<Flow> {
    let tag = xml.tag_name();
    let kind = match (tag.namespace(), tag.name()) {
        (Some(CORE), "flow") => FlowKind::Flow,
        (Some(CORE), "sub-flow") => FlowKind::Subflow,
        _ => bail!("Unsupported top-level Mule component {}", tag.name()),
    };
    let name = xml
        .attribute("name")
        .context("Flow name missing")?
        .to_owned();
    let mut source = None;
    let mut steps = Vec::new();
    let mut on_error = Vec::new();
    let mut on_error_ref = None;
    for child in xml.children().filter(Xml::is_element) {
        if child.has_tag_name((CORE, "error-handler")) {
            on_error_ref = child.attribute("ref").map(str::to_owned);
            for handler in child.children().filter(Xml::is_element) {
                let tag = handler.tag_name().name();
                let strategy = super::HandlerStrategy::from_xml_tag(tag)
                    .with_context(|| format!("Unsupported error handler {tag}"))?;
                on_error.push(Handler {
                    strategy,
                    description: description(handler),
                    documentation: Documentation { name: None, ..documentation(handler) },
                    display: handler.attribute((DOC, "name")).map(str::to_owned),
                    error_type: handler
                        .attribute("type")
                        .context("Error handler type missing")?
                        .into(),
                    steps: handler
                        .children()
                        .filter(Xml::is_element)
                        .map(|node| component(node, registry))
                        .collect::<Result<Vec<_>>>()?,
                });
            }
        } else {
            let node = component(child, registry)?;
            if super::rule(registry, &node.component)?.role == super::Role::Source {
                ensure!(source.is_none(), "More than one source in {name}");
                source = Some(node);
            } else {
                steps.push(node);
            }
        }
    }
    Ok(Flow {
        name,
        description: description(xml),
        documentation: Documentation { name: None, ..documentation(xml) },
        display: xml.attribute((DOC, "name")).map(str::to_owned),
        kind,
        source,
        steps,
        on_error,
        on_error_ref,
    })
}

fn same_xml(left: Xml<'_, '_>, right: Xml<'_, '_>) -> bool {
    if left.is_text() && right.is_text() {
        return left.text() == right.text();
    }
    if left.node_type() != right.node_type() || left.is_comment() || left.is_pi() {
        return false;
    }
    if left.is_element() && !equivalent_element(left, right) {
        return false;
    }
    let ignore_indentation = left.children().any(|node| node.is_element())
        || right.children().any(|node| node.is_element());
    let significant = |node: &Xml<'_, '_>| {
        !node.is_comment() && (!ignore_indentation
            || !node.is_text()
            || node.text().is_some_and(|text| !text.trim().is_empty()))
    };
    let mut left = left.children().filter(significant);
    let mut right = right.children().filter(significant);
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) if same_xml(a, b) => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

fn equivalent_element(left: Xml<'_, '_>, right: Xml<'_, '_>) -> bool {
    if left.tag_name() != right.tag_name() {
        return false;
    }
    let schema_location = |attribute: &roxmltree::Attribute<'_, '_>| {
        attribute.namespace() == Some(XSI) && attribute.name() == "schemaLocation"
    };
    for attribute in left.attributes().filter(|attr| !schema_location(attr)) {
        let key = (attribute.namespace(), attribute.name());
        if right
            .attributes()
            .find(|attr| (attr.namespace(), attr.name()) == key)
            .map(|attr| attr.value())
            != Some(attribute.value())
        {
            return false;
        }
    }
    let left_count = left
        .attributes()
        .filter(|attr| !schema_location(attr))
        .count();
    let right_count = right
        .attributes()
        .filter(|attr| !schema_location(attr))
        .count();
    let expected = left.attribute((XSI, "schemaLocation")).unwrap_or("");
    let actual = right.attribute((XSI, "schemaLocation")).unwrap_or("");
    let expected = expected.split_whitespace().collect::<Vec<_>>();
    let actual = actual.split_whitespace().collect::<Vec<_>>();
    // Generated default schema locations are allowed, but custom source URLs must survive.
    left_count == right_count
        && expected.len() % 2 == 0
        && expected
            .chunks_exact(2)
            .all(|pair| actual.chunks_exact(2).any(|other| pair == other))
}
