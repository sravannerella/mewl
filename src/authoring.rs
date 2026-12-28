use super::{Documentation, Handler, Map, Node};
use anyhow::{ensure, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_yaml::{from_value, to_value, Value};
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Schema {
    components: Map<Component>,
    #[serde(rename = "processorScopes")]
    processor_scopes: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Component {
    pub alias: Option<String>,
    #[serde(default)]
    pub required: Vec<String>,
    pub properties: Map<Property>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Property {
    #[serde(rename = "type")]
    pub value_type: String,
    pub description: String,
    pub format: Option<String>,
    pub component: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
}

fn schema() -> &'static Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        serde_json::from_str(include_str!("../vscode/mewl-schema.json"))
            .expect("The bundled Mewl authoring schema must be valid")
    })
}

pub(super) fn component(name: &str) -> Option<&'static Component> {
    schema().components.get(name)
}

pub(super) fn canonical(name: &str) -> &str {
    schema()
        .components
        .iter()
        .find(|(_, entry)| entry.alias.as_deref() == Some(name))
        .map_or(name, |(qualified, _)| qualified.as_str())
}

pub(super) fn definition(name: &str) -> Option<&'static Component> {
    let canonical = canonical(name);
    component(canonical).or_else(|| component(&format!("core:{canonical}")))
}

pub(super) fn processor_scope(name: &str) -> bool {
    schema().processor_scopes.iter().any(|scope| scope == name)
        || definition(name).is_some_and(|entry| {
            entry
                .properties
                .get("steps")
                .is_some_and(|field| field.format.as_deref() == Some("steps"))
        })
}

fn node(component: &str, attrs: Map<String>, children: Vec<Node>) -> Node {
    Node {
        component: component.into(),
        attrs,
        children,
        file_name: None,
        description: None,
        documentation: Documentation::default(),
        text: None,
    }
}

fn take<T: DeserializeOwned>(body: &mut Map<Value>, field: &str) -> Result<Option<T>> {
    body.remove(field)
        .map(from_value)
        .transpose()
        .map_err(Into::into)
}

fn attributes(body: Map<Value>) -> Result<Map<String>> {
    body.into_iter().map(|(name, value)| {
        let text = match value {
            Value::String(value) => value,
            Value::Bool(value) => value.to_string(),
            Value::Number(value) => value.to_string(),
            _ => anyhow::bail!("Attribute {name} expects a string, number, or boolean. Define nested components under a sibling `children:` list."),
        };
        Ok((name, text))
    }).collect()
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Script {
    String(String),
    Inline(InlineScript),
    Resource(ResourceScript),
    Number(serde_yaml::Number),
    Boolean(bool),
    Null(()),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InlineScript {
    text: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResourceScript {
    resource: String,
}

fn dataweave_path(value: &str) -> bool {
    !value.contains(['\r', '\n']) &&
        value.rsplit_once('.').is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("dwl"))
}

fn literal_script(source: impl std::fmt::Display) -> String {
    format!("%dw 2.0\noutput application/java\n---\n{source}")
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Branch {
    expression: String,
    steps: Vec<Node>,
}

fn script_node(name: &str, script: Script, variable: Option<String>) -> Result<Node> {
    let mut value = node(name, Map::new(), Vec::new());
    if let Some(variable) = variable {
        value.attrs.insert("variableName".into(), variable);
    }
    match script {
        Script::String(resource) if dataweave_path(&resource) => {
            value.attrs.insert("resource".into(), resource);
        }
        Script::Resource(script) => {
            value.attrs.insert("resource".into(), script.resource);
        }
        Script::String(text) if text.trim_start().starts_with("%dw") => value.text = Some(text),
        Script::String(text) => {
            let trimmed = text.trim();
            let source = match trimmed.strip_prefix("#[").and_then(|expression| expression.strip_suffix(']')) {
                Some(expression) => literal_script(expression),
                None => literal_script(serde_json::to_string(&text)?.replace("$(", "\\$(")),
            };
            value.text = Some(source);
        }
        Script::Inline(script) => value.text = Some(script.text),
        Script::Number(number) => value.text = Some(literal_script(number)),
        Script::Boolean(boolean) => value.text = Some(literal_script(boolean)),
        Script::Null(()) => value.text = Some(literal_script("null")),
    }
    Ok(value)
}

pub(super) fn legacy_handler_key(name: &str) -> bool {
    matches!(name.strip_prefix("core:").unwrap_or(name), "on-error-continue" | "on-error-propagate")
}

pub(super) fn handler_key_message(name: &str) -> String {
    let strategy = if name.ends_with("continue") { "continue" } else { "propagate" };
    format!("`{name}` is not a valid Mewl error handler key here. Use `on_error` with a list item containing `strategy: {strategy}`, `error_type: ANY`, and `steps`. Run `mewl syntax on_error` for an example.")
}

pub(super) fn lower(component: String, mut body: Map<Value>) -> Result<Node> {
    let mut children = Vec::new();
    let canonical = canonical(&component).to_owned();
    if canonical == "ee:transform" {
        let mut message = Vec::new();
        if let Some(payload) = take(&mut body, "payload")? {
            message.push(script_node("ee:set-payload", payload, None)?);
        }
        if let Some(attributes) = take(&mut body, "attributes")? {
            message.push(script_node("ee:set-attributes", attributes, None)?);
        }
        if !message.is_empty() {
            children.push(node("ee:message", Map::new(), message));
        }
        if let Some(variables) = take::<serde_yaml::Mapping>(&mut body, "variables")? {
            let outputs = variables
                .into_iter()
                .map(|(name, script)| {
                    script_node("ee:set-variable", from_value(script)?, Some(from_value(name)?))
                })
                .collect::<Result<_>>()?;
            children.push(node("ee:variables", Map::new(), outputs));
        }
    } else if matches!(canonical.as_str(), "choice" | "core:choice") {
        if let Some(branches) = take::<Vec<Branch>>(&mut body, "when")? {
            for branch in branches {
                ensure!(
                    !branch.steps.is_empty(),
                    "A choice branch needs at least one step"
                );
                children.push(node(
                    "core:when",
                    Map::from([("expression".into(), branch.expression)]),
                    branch.steps,
                ));
            }
        }
        if let Some(steps) = take::<Vec<Node>>(&mut body, "otherwise")? {
            ensure!(
                !steps.is_empty(),
                "An otherwise branch needs at least one step"
            );
            children.push(node("core:otherwise", Map::new(), steps));
        }
    }
    if matches!(canonical.as_str(), "scheduler" | "core:scheduler") {
        let fixed = take(&mut body, "fixed-frequency")?;
        let cron = take(&mut body, "cron")?;
        ensure!(fixed.is_none() || cron.is_none(), "A scheduler accepts one scheduling strategy");
        if let Some((strategy, attrs)) = fixed.map(|attrs| ("core:fixed-frequency", attrs))
            .or_else(|| cron.map(|attrs| ("core:cron", attrs)))
        {
            children.push(node("core:scheduling-strategy", Map::new(), vec![node(strategy, attributes(attrs)?, Vec::new())]));
        }
    }
    let scope = canonical.strip_prefix("core:").unwrap_or(&canonical);
    let handlers = if matches!(scope, "try" | "error-handler") {
        if let Some(key) = body.keys().find(|key| legacy_handler_key(key)) {
            anyhow::bail!("{}", handler_key_message(key));
        }
        take::<Vec<Handler>>(&mut body, "on_error")
            .map_err(|error| anyhow::anyhow!("Invalid {scope} on_error: {error}. Run `mewl syntax on_error`."))?
    } else {
        None
    };
    if let Some(spec) = definition(&canonical) {
        for (field, property) in &spec.properties {
            if let Some(child) = &property.component {
                if let Some(attrs) = take(&mut body, field)? {
                    children.push(node(child, attributes(attrs)?, Vec::new()));
                }
            } else if property.format.as_deref() == Some("routes") {
                if let Some(routes) = take::<Vec<Vec<Node>>>(&mut body, field)? {
                    let router = canonical.strip_prefix("core:").unwrap_or(&canonical);
                    ensure!(
                        router != "scatter-gather" || routes.len() >= 2,
                        "scatter-gather needs at least two routes"
                    );
                    for steps in routes {
                        ensure!(!steps.is_empty(), "A route needs at least one step");
                        children.push(node("core:route", Map::new(), steps));
                    }
                }
            } else if field == "steps" && property.format.as_deref() == Some("steps") {
                if let Some(steps) = take::<Vec<Node>>(&mut body, field)? {
                    ensure!(
                        !steps.is_empty(),
                        "A processor scope needs at least one step"
                    );
                    children.extend(steps);
                }
            }
        }
    }
    if let Some(handlers) = handlers.filter(|handlers| !handlers.is_empty()) {
        let handlers = handlers.into_iter().map(|handler| {
            let mut handler_node = node(&format!("core:{}", handler.strategy.xml_tag()),
                Map::from([("type".into(), handler.error_type)]), handler.steps);
            handler_node.description = handler.description;
            handler_node.documentation = handler.documentation;
            handler_node.documentation.name = handler.display.or(handler_node.documentation.name);
            handler_node
        }).collect();
        if scope == "error-handler" {
            children.extend(handlers);
        } else {
            children.push(node("core:error-handler", Map::new(), handlers));
        }
    }
    let attrs = attributes(body).map_err(|error| anyhow::anyhow!("`{canonical}`: {error}"))?;
    Ok(node(&canonical, attrs, children))
}

fn simple(node: &Node) -> bool {
    node.file_name.is_none()
        && node.description.is_none()
        && node.documentation.is_empty()
        && node.text.is_none()
}

fn script(node: &Node, variable: bool) -> Option<Script> {
    if !node.children.is_empty()
        || node.file_name.is_some()
        || node.description.is_some()
        || !node.documentation.is_empty()
        || node
            .attrs
            .keys()
            .any(|key| key != "resource" && !(variable && key == "variableName"))
    {
        return None;
    }
    match (node.attrs.get("resource"), node.text.as_ref()) {
        (Some(file), None) if dataweave_path(file) => Some(Script::String(file.clone())),
        (Some(file), None) => Some(Script::Resource(ResourceScript { resource: file.clone() })),
        (None, Some(text)) => Some(Script::Inline(InlineScript { text: text.clone() })),
        _ => None,
    }
}

/// Fold back into authoring syntax only when it can retain every XML detail.
pub(super) fn fold(value: &Node) -> Option<(&str, Map<Value>)> {
    let canonical = canonical(&value.component);
    let mut body: Map<Value> = from_value(to_value(&value.attrs).ok()?).ok()?;
    let mut name = canonical.strip_prefix("core:").unwrap_or(canonical);
    if canonical == "ee:transform" {
        name = "transform";
        let mut variables = serde_yaml::Mapping::new();
        let mut wrappers = 0;
        for child in &value.children {
            if !simple(child) || !child.attrs.is_empty() {
                return None;
            }
            match child.component.as_str() {
                "ee:message" if wrappers == 0 => {
                    wrappers = 1;
                    let mut after_payload = false;
                    for output in &child.children {
                        let key = match output.component.as_str() {
                            "ee:set-payload" if !after_payload => {
                                after_payload = true;
                                "payload"
                            }
                            "ee:set-attributes" => {
                                after_payload = true;
                                "attributes"
                            }
                            _ => return None,
                        };
                        if body
                            .insert(key.into(), to_value(script(output, false)?).ok()?)
                            .is_some()
                        {
                            return None;
                        }
                    }
                    if child.children.is_empty() {
                        return None;
                    }
                }
                "ee:variables" if wrappers < 2 => {
                    wrappers = 2;
                    for output in &child.children {
                        let var = output.attrs.get("variableName")?;
                        if output.component != "ee:set-variable"
                            || variables
                                .insert(to_value(var).ok()?, to_value(script(output, true)?).ok()?)
                                .is_some()
                        {
                            return None;
                        }
                    }
                    body.insert("variables".into(), to_value(&variables).ok()?);
                }
                _ => return None,
            }
        }
        return Some((name, body));
    }

    let spec = definition(canonical)?;
    if name == "choice" && !value.children.is_empty() {
        let mut branches = Vec::new();
        for child in &value.children {
            if !simple(child) || child.children.is_empty() {
                return None;
            }
            match child.component.as_str() {
                "core:when" if !body.contains_key("otherwise") && child.attrs.len() == 1 => {
                    branches.push(Branch {
                        expression: child.attrs.get("expression")?.clone(),
                        steps: child.children.clone(),
                    });
                }
                "core:otherwise" if child.attrs.is_empty() && !body.contains_key("otherwise") => {
                    body.insert("otherwise".into(), to_value(&child.children).ok()?);
                }
                _ => return None,
            }
        }
        body.insert("when".into(), to_value(&branches).ok()?);
        return Some((name, body));
    }
    if name == "scheduler" {
        if let [wrapper] = value.children.as_slice() {
            if wrapper.component == "core:scheduling-strategy" && simple(wrapper) && wrapper.attrs.is_empty() {
                if let [strategy] = wrapper.children.as_slice() {
                    let key = strategy.component.strip_prefix("core:")?;
                    if matches!(key, "fixed-frequency" | "cron") && simple(strategy) && strategy.children.is_empty() {
                        body.insert(key.into(), to_value(&strategy.attrs).ok()?);
                        return Some((name, body));
                    }
                }
            }
        }
    }
    let handler_children = if name == "error-handler" && !value.children.is_empty() {
        Some((value.children.as_slice(), &[][..]))
    } else if name == "try" {
        value.children.split_last().and_then(|(handler, steps)| {
            (handler.component == "core:error-handler" && simple(handler) && handler.attrs.is_empty())
                .then_some((handler.children.as_slice(), steps))
        })
    } else {
        None
    };
    if let Some((children, steps)) = handler_children {
        let handlers = children.iter().map(|entry| {
            let strategy = super::HandlerStrategy::from_xml_tag(entry.component.strip_prefix("core:")?)?;
            if entry.attrs.len() != 1 || entry.file_name.is_some() || entry.text.is_some() {
                return None;
            }
            Some(Handler {
                strategy, error_type: entry.attrs.get("type")?.clone(),
                description: entry.description.clone(),
                documentation: Documentation { name: None, id: entry.documentation.id.clone() },
                display: entry.documentation.name.clone(),
                steps: entry.children.clone(),
            })
        }).collect::<Option<Vec<_>>>()?;
        if !steps.is_empty() {
            body.insert("steps".into(), to_value(steps).ok()?);
        }
        body.insert("on_error".into(), to_value(handlers).ok()?);
        return Some((name, body));
    }
    if let [child] = value.children.as_slice() {
        for (field, property) in &spec.properties {
            if property.component.as_deref() == Some(&child.component)
                && simple(child)
                && child.children.is_empty()
            {
                body.insert(field.clone(), to_value(&child.attrs).ok()?);
                return Some((name, body));
            }
        }
    }
    if spec.properties.contains_key("routes")
        && !value.children.is_empty()
        && (name != "scatter-gather" || value.children.len() >= 2)
        && value.children.iter().all(|child| {
            child.component == "core:route"
                && simple(child)
                && child.attrs.is_empty()
                && !child.children.is_empty()
        })
    {
        let routes: Vec<_> = value.children.iter().map(|child| &child.children).collect();
        body.insert("routes".into(), to_value(routes).ok()?);
        return Some((name, body));
    }
    if spec.properties.contains_key("steps")
        && !value.children.is_empty()
        && !value.children.iter().any(|child| {
            matches!(
                child.component.as_str(),
                "core:annotations" | "core:error-handler"
            )
        })
    {
        body.insert("steps".into(), to_value(&value.children).ok()?);
        return Some((name, body));
    }
    None
}
