use super::{
    compile_validated, models,
    project::References,
    rule, split, App, FlowKind, Map, Node, Registry, Role, Rule,
};
use anyhow::{bail, Result};
use serde::Serialize;

mod config_shape;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    path::Path,
};

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Segment {
    Key(&'static str),
    Field(String),
    Index(usize),
}

// Mule's schema lists core errors, but connectors and applications can add
// namespaced errors at runtime. Handlers also accept a comma-separated list.
fn handler_error_types(value: &str, core: &[String]) -> bool {
    let identifier = |part: &str| {
        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    value.split(',').map(str::trim).all(|kind| {
        core.iter().any(|entry| entry == kind)
            || kind.split_once(':').is_some_and(|(namespace, name)| identifier(namespace) && identifier(name))
    })
}

#[derive(Serialize)]
pub(super) struct Diagnostic {
    code: &'static str,
    message: String,
    pub(super) path: Vec<Segment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dependency_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) highlight_key: Option<bool>,
}

impl Diagnostic {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: Vec::new(),
            line: None,
            column: None,
            replacement: None,
            dependency_reference: None,
            highlight_key: None,
        }
    }

    pub(super) fn text(&self, input: &Path) -> String {
        use std::fmt::Write;
        if let (Some(line), Some(column)) = (self.line, self.column) {
            return format!("{}:{line}:{column}: {}", input.display(), self.message);
        }
        let mut location = String::new();
        for segment in &self.path {
            match segment {
                Segment::Index(index) => {
                    let _ = write!(location, "[{index}]");
                }
                Segment::Key(key) => {
                    if !location.is_empty() { location.push('.'); }
                    location.push_str(key);
                }
                Segment::Field(key) => {
                    if !location.is_empty() { location.push('.'); }
                    location.push_str(key);
                }
            }
        }
        if location.is_empty() {
            return self.message.clone();
        }
        format!("{} ({location}): {}", input.display(), self.message)
    }

    pub(super) fn at(mut self, segment: Segment) -> Self {
        self.path.insert(0, segment);
        self
    }
}

// Serde usually reports the beginning of a shorthand component when lowering fails.
fn handler_diagnostics(value: &serde_yaml::Value, scope: &str) -> Vec<Diagnostic> {
    use Segment::{Field, Index};
    match value {
        serde_yaml::Value::Sequence(items) => items.iter().enumerate().flat_map(|(index, item)| {
            handler_diagnostics(item, scope).into_iter().map(move |diagnostic| diagnostic.at(Index(index)))
        }).collect(),
        serde_yaml::Value::Mapping(fields) => fields.iter().filter_map(|(key, value)| {
            Some((key.as_str()?, value))
        }).flat_map(|(key, value)| {
            let diagnostics = if matches!(scope, "flows" | "try" | "core:try" | "on_error" | "steps" | "otherwise" | "routes")
                && super::authoring::legacy_handler_key(key)
            {
                let mut diagnostic = Diagnostic::new("invalid-error-handler-key", super::authoring::handler_key_message(key));
                diagnostic.highlight_key = Some(true);
                vec![diagnostic]
            } else if scope == "on_error" && key == "strategy"
                && !matches!(value.as_str(), Some("continue" | "propagate"))
            {
                vec![Diagnostic::new("invalid-error-strategy",
                    "The error handler strategy must be `continue` or `propagate`. Run `mewl syntax on_error` for an example.")]
            } else {
                handler_diagnostics(value, key)
            };
            diagnostics.into_iter().map(move |diagnostic| diagnostic.at(Field(key.into())))
        }).collect(),
        _ => Vec::new(),
    }
}

struct Model<'a> {
    registry: &'a Registry,
    configs: Map<&'a str>,
    flows: BTreeSet<&'a str>,
    resources: Option<&'a BTreeSet<String>>,
}

impl Model<'_> {
    fn node(
        &self,
        node: &Node,
        role: Role,
        depth: usize,
        inline: Option<&Rule>,
    ) -> Vec<Diagnostic> {
        use Segment::{Field, Index, Key};

        if depth >= 80 {
            return vec![Diagnostic::new(
                "nesting-limit",
                "Component nesting limit exceeded",
            )];
        }
        let definition = match inline
            .map(Ok)
            .unwrap_or_else(|| rule(self.registry, &node.component))
        {
            Ok(definition) => definition,
            Err(error) => {
                return vec![Diagnostic::new(
                    "unknown-component",
                    format!("{error}. Run mewl install to load its model."),
                )
                .at(Key("component"))]
            }
        };
        let mut diagnostics = Vec::new();
        if role == Role::Config && node.component == "core:error-handler" {
            if node.attrs.get("name").is_none_or(|name| name.trim().is_empty()) {
                diagnostics.push(Diagnostic::new("missing-handler-name", "Give the shared error handler a name.")
                    .at(Key("name")).at(Key("parameters")));
            }
        }
        if node.file_name.is_some() && role != Role::Config {
            diagnostics.push(
                Diagnostic::new(
                    "configuration-file",
                    "Use fileName on top-level configurations.",
                )
                .at(Key("fileName")),
            );
        }
        if role != Role::Child && definition.role != role {
            diagnostics.push(
                Diagnostic::new(
                    "component-role",
                    format!(
                        "{} cannot be used here. Expected a {role:?} component.",
                        node.component
                    ),
                )
                .at(Key("component")),
            );
        }
        for key in &definition.required {
            if node.attrs.get(key).is_none_or(String::is_empty) {
                diagnostics.push(
                    Diagnostic::new(
                        "required-parameter",
                        format!("{} requires parameter `{key}`.", node.component),
                    )
                    .at(Key("parameters")),
                );
            }
        }
        for (key, value) in &node.attrs {
            if !definition.required.contains(key) && !definition.optional.contains(key) {
                let allowed = definition
                    .required
                    .iter()
                    .chain(&definition.optional)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                diagnostics.push(
                    Diagnostic::new(
                        "unknown-parameter",
                        format!(
                            "{} does not accept `{key}`. Allowed parameters: {allowed}",
                            node.component
                        ),
                    )
                    .at(Field(key.clone()))
                    .at(Key("parameters")),
                );
            }
            if let Some(parameter) = definition.parameters.get(key) {
                let placeholder = value.split_once("${").is_some_and(|(_, rest)| rest.split_once('}').is_some_and(|(key, _)| !key.is_empty()));
                let expression = value.starts_with("#[") && value.ends_with(']');
                if expression && parameter.literal_only {
                    diagnostics.push(
                        Diagnostic::new(
                            "literal-parameter",
                            format!("`{key}` requires a literal value."),
                        )
                        .at(Field(key.clone()))
                        .at(Key("parameters")),
                    );
                } else if !placeholder && !expression && key == "port"
                    && matches!(node.component.as_str(), "http:listener-connection" | "http:request-connection")
                    && value.parse::<u16>().is_err()
                {
                    diagnostics.push(Diagnostic::new("parameter-type", "HTTP port expects an integer from 0 to 65535.")
                        .at(Field(key.clone())).at(Key("parameters")));
                } else if !placeholder && !expression && !literal_matches(parameter.value_type.as_deref(), value) {
                    diagnostics.push(Diagnostic::new("parameter-type", format!(
                        "`{key}` expects {}. Received `{value}`.", parameter.value_type.as_deref().unwrap_or("a literal")
                    )).at(Field(key.clone())).at(Key("parameters")));
                } else if !placeholder
                    && !expression
                    && !parameter.choices.is_empty()
                    && !parameter.choices.contains(value)
                    && !(key == "type"
                        && matches!(node.component.as_str(), "core:on-error-continue" | "core:on-error-propagate")
                        && handler_error_types(value, &parameter.choices))
                {
                    diagnostics.push(
                        Diagnostic::new(
                            "invalid-value",
                            format!("`{key}` accepts {}.", parameter.choices.join(", ")),
                        )
                        .at(Field(key.clone()))
                        .at(Key("parameters")),
                    );
                }
            }
        }
        let mut reference = |key: &'static str, code, check: &dyn Fn(&str) -> Option<String>| {
            if let Some(message) = node.attrs.get(key).and_then(|value| check(value)) {
                diagnostics.push(
                    Diagnostic::new(code, message)
                        .at(Key(key))
                        .at(Key("parameters")),
                );
            }
        };
        reference(
            "config-ref",
            "config-reference",
            &|value| match self.configs.get(value) {
                None => Some(format!("Unknown configuration `{value}`.")),
                Some(kind)
                    if !definition.allowed_config_types.is_empty()
                        && !definition
                            .allowed_config_types
                            .iter()
                            .any(|allowed| allowed == kind) =>
                {
                    Some(format!(
                        "Configuration `{value}` is `{kind}`. Expected {}.",
                        definition.allowed_config_types.join(", ")
                    ))
                }
                Some(kind)
                    if split(kind).ok().map(|(prefix, _)| prefix)
                        != split(&node.component).ok().map(|(prefix, _)| prefix) =>
                {
                    Some(format!("Configuration `{value}` belongs to `{kind}`."))
                }
                _ => None,
            },
        );
        if node.component == "core:flow-ref" {
            reference("name", "flow-reference", &|value| {
                (!self.flows.contains(value)).then(|| format!("Unknown flow `{value}`."))
            });
        }
        if node.component == "api-gateway:autodiscovery" {
            reference("flowRef", "flow-reference", &|value| {
                (!value.contains("${") && !self.flows.contains(value)).then(|| format!("Unknown flow `{value}`."))
            });
        }
        if let Some((field, value)) = node.file_resource() {
            if self.resources.is_some_and(|files| !files.contains(value)) {
                diagnostics.push(
                    Diagnostic::new("resource-reference", format!("Missing resource `{value}`."))
                        .at(Field(field.to_owned()))
                        .at(Key("parameters")),
                );
            }
        }
        if node.text.is_some() && (!definition.allows_text || !node.children.is_empty()) {
            diagnostics.push(
                Diagnostic::new(
                    "unexpected-text",
                    format!("{} does not accept text here.", node.component),
                )
                .at(Key("text")),
            );
        }
        for required in &definition.required_children {
            if !node
                .children
                .iter()
                .any(|child| &child.component == required)
            {
                diagnostics.push(
                    Diagnostic::new(
                        "required-child",
                        format!("{} requires child `{required}`.", node.component),
                    )
                    .at(Key("children")),
                );
            }
        }
        for (index, child) in node.children.iter().enumerate() {
            let declared = definition.children.contains(&child.component);
            let processor = super::authoring::processor_scope(&node.component)
                && rule(self.registry, &child.component).is_ok_and(|child| child.role == Role::Processor);
            if !declared && !processor {
                diagnostics.push(
                    Diagnostic::new(
                        "unexpected-child",
                        format!("{} cannot contain {}.", node.component, child.component),
                    )
                    .at(Key("component"))
                    .at(Index(index))
                    .at(Key("children")),
                );
                continue;
            }
            diagnostics.extend(
                self.node(
                    child,
                    if declared { Role::Child } else { Role::Processor },
                    depth + 1,
                    definition.children_by_element.get(&child.component),
                )
                .into_iter()
                .map(|diagnostic| diagnostic.at(Index(index)).at(Key("children"))),
            );
        }
        diagnostics
    }

    fn nodes(&self, nodes: &[Node], role: Role, key: &'static str) -> Vec<Diagnostic> {
        nodes
            .iter()
            .enumerate()
            .flat_map(|(index, node)| {
                self.node(node, role.clone(), 0, None)
                    .into_iter()
                    .map(move |diagnostic| {
                        diagnostic.at(Segment::Index(index)).at(Segment::Key(key))
                    })
            })
            .collect()
    }
}

fn literal_matches(kind: Option<&str>, value: &str) -> bool {
    match kind {
        Some("Number" | "Decimal" | "Double" | "Float") => value.parse::<f64>().is_ok_and(f64::is_finite),
        Some("Integer" | "Long" | "Short" | "Byte") => value.parse::<i64>().is_ok(),
        Some("Boolean") => matches!(value, "true" | "false" | "1" | "0"),
        _ => true,
    }
}

fn validate(app: &App, registry: &Registry, existing: Option<&References>) -> Vec<Diagnostic> {
    use Segment::{Index, Key};

    if app.format_version != 1 {
        return vec![
            Diagnostic::new("format-version", "Supported format_version is 1.")
                .at(Key("format_version")),
        ];
    }
    let empty = References::default();
    let references = existing.unwrap_or(&empty);
    let model = Model {
        registry,
        configs: references
            .configs
            .iter()
            .map(|(name, kind)| (name.clone(), kind.as_str()))
            .chain(app.configuration_nodes().filter_map(|node| {
                Some((node.attrs.get("name")?.clone(), node.component.as_str()))
            }))
            .collect(),
        flows: app
            .flow_files()
            .flat_map(|(_, flows)| flows)
            .map(|flow| flow.name.as_str())
            .chain(references.flows.iter().map(String::as_str))
            .collect(),
        resources: existing.map(|references| &references.resources),
    };
    let grouped = matches!(app.configs, super::Configs::Grouped(_));
    let config_entry = |error: Diagnostic, index| {
        let error = error.at(Index(index));
        if grouped {
            error.at(Key("components")).at(Key("configs"))
        } else {
            error.at(Key("configs"))
        }
    };
    let config_file = |error: Diagnostic, index| {
        let error = error.at(Key("fileName"));
        if grouped { error.at(Key("configs")) } else { config_entry(error, index) }
    };
    let mut diagnostics = Vec::new();
    if !app.flow_files().any(|(_, flows)| !flows.is_empty()) && app.configuration_nodes().next().is_none() {
        let message = if existing.is_some() {
            "Add at least one flow or global configuration."
        } else {
            "Add at least one flow."
        };
        diagnostics.push(Diagnostic::new("no-flows", message).at(Key("files")));
    }
    for (index, config) in app.configs.components().iter().enumerate() {
        diagnostics.extend(model.node(config, Role::Config, 0, None).into_iter()
            .map(|error| config_entry(error, index)));
        if grouped && config.file_name.is_some() {
            diagnostics.push(config_entry(Diagnostic::new(
                "configuration-file", "Set fileName once under configs."
            ).at(Key("fileName")), index));
        }
        if let Some(name) = config.attrs.get("name") {
            if references.configs.contains_key(name) {
                diagnostics.push(
                    config_entry(Diagnostic::new(
                        "duplicate-config",
                        format!("Configuration `{name}` is also defined in an untouched XML file."),
                    ).at(Key("name")).at(Key("parameters")), index),
                );
            }
        }
    }
    if !app.flows.is_empty() && !app.files.is_empty() {
        diagnostics.push(
            Diagnostic::new(
                "flow-layout",
                "Put all flows in files or in the top-level flows list.",
            )
            .at(Key("files")),
        );
    }

    let mut config_files = Map::new();
    for (index, config) in app.configs.components().iter().enumerate() {
        let name = app.configs.file_name(config);
        let previous = config_files.insert(name.to_ascii_lowercase(), name);
        if !super::valid_xml_file(name) || previous.is_some_and(|previous| previous != name) {
            diagnostics.push(
                config_file(Diagnostic::new(
                    "configuration-file",
                    "Use a relative .xml path with consistent capitalization.",
                ), index),
            );
        }
    }
    let mut filenames = BTreeSet::new();
    if !app.flows.is_empty() {
        filenames.insert("application.xml".into());
    }
    let mut names: BTreeSet<_> = references.flows.iter().collect();
    for (file_index, file) in app.files.iter().enumerate() {
        if !super::valid_xml_file(&file.name)
            || config_files.contains_key(&file.name.to_ascii_lowercase())
        {
            diagnostics.push(Diagnostic::new("flow-file-name",
                "Use a relative .xml path under src/main/mule. Flow and configuration files must have different paths.")
                .at(Key("fileName")).at(Index(file_index)).at(Key("files")));
        }
        if !filenames.insert(file.name.to_ascii_lowercase()) {
            diagnostics.push(
                Diagnostic::new(
                    "duplicate-flow-file",
                    format!("Duplicate flow file `{}`.", file.name),
                )
                .at(Key("fileName"))
                .at(Index(file_index))
                .at(Key("files")),
            );
        }
        if file.flows.is_empty() && file.configs.is_empty() {
            diagnostics.push(
                Diagnostic::new("empty-flow-file", "Add at least one flow or configuration to this file.")
                    .at(Key("flows"))
                    .at(Index(file_index))
                    .at(Key("files")),
            );
        }
    }
    for (index, config) in app.configs.components().iter().enumerate() {
        let name = app.configs.file_name(config);
        let conflict = filenames.contains(&name.to_ascii_lowercase())
            || Path::new(name)
                .ancestors()
                .skip(1)
                .filter_map(Path::to_str)
                .map(str::to_ascii_lowercase)
                .any(|path| filenames.contains(&path) || config_files.contains_key(&path));
        if conflict {
            diagnostics.push(
                config_file(Diagnostic::new(
                    "configuration-file-conflict",
                    "The configuration path conflicts with another Mule XML file.",
                ), index),
            );
        }
    }
    for (file_index, file) in app.files.iter().enumerate() {
        let conflict = Path::new(&file.name)
            .ancestors()
            .skip(1)
            .filter_map(Path::to_str)
            .map(str::to_ascii_lowercase)
            .any(|path| {
                path == "global.xml"
                    || filenames.contains(&path)
                    || config_files.contains_key(&path)
            });
        if conflict {
            diagnostics.push(
                Diagnostic::new(
                    "flow-file-conflict",
                    "A parent directory is already a Mule XML file.",
                )
                .at(Key("fileName"))
                .at(Index(file_index))
                .at(Key("files")),
            );
        }
    }
    for (file_index, file) in app.files.iter().enumerate() {
        for (index, config) in file.configs.iter().enumerate() {
            let location = |error: Diagnostic| error.at(Index(index)).at(Key("configs")).at(Index(file_index)).at(Key("files"));
            diagnostics.extend(model.node(config, Role::Config, 0, None).into_iter().map(location));
            if config.file_name.is_some() {
                diagnostics.push(location(Diagnostic::new("configuration-file", "Set fileName on the enclosing file.").at(Key("fileName"))));
            }
            if let Some(name) = config.attrs.get("name") {
                if references.configs.contains_key(name) {
                    diagnostics.push(location(Diagnostic::new(
                        "duplicate-config", format!("Configuration `{name}` is also defined in an untouched XML file."),
                    ).at(Key("name")).at(Key("parameters"))));
                }
            }
        }
    }
    let groups = std::iter::once((None, app.flows.as_slice())).chain(
        app.files
            .iter()
            .enumerate()
            .map(|(index, file)| (Some(index), file.flows.as_slice())),
    );
    for (file_index, flows) in groups {
        for (index, flow) in flows.iter().enumerate() {
            let mut errors = Vec::new();
            if !names.insert(&flow.name) {
                errors.push(
                    Diagnostic::new("duplicate-flow", format!("Duplicate flow `{}`.", flow.name))
                        .at(Key("name")),
                );
            }
            if flow.steps.is_empty() {
                errors
                    .push(Diagnostic::new("empty-flow", "Add at least one step.").at(Key("steps")));
            }
            if let Some(source) = &flow.source {
                if flow.kind == FlowKind::Subflow {
                    errors.push(
                        Diagnostic::new("unexpected-source", "A subflow cannot have a source.")
                            .at(Key("source")),
                    );
                } else {
                    errors.extend(
                        model
                            .node(source, Role::Source, 0, None)
                            .into_iter()
                            .map(|d| d.at(Key("source"))),
                    );
                }
            }
            if flow.kind == FlowKind::Subflow && !flow.on_error.is_empty() {
                errors.push(
                    Diagnostic::new(
                        "unexpected-handler",
                        "A subflow cannot have an error handler.",
                    )
                    .at(Key("on_error")),
                );
            }
            if let Some(reference) = &flow.on_error_ref {
                let message = if flow.kind == FlowKind::Subflow {
                    Some("A subflow cannot reference an error handler.".into())
                } else if !flow.on_error.is_empty() {
                    Some("Use either inline on_error or on_error_ref for this flow.".into())
                } else if model.configs.get(reference.as_str()) != Some(&"core:error-handler") {
                    Some(format!("Unknown global error handler {reference:?}."))
                } else {
                    None
                };
                if let Some(message) = message {
                    errors.push(Diagnostic::new("error-handler-reference", message).at(Key("on_error_ref")));
                }
            }
            errors.extend(model.nodes(&flow.steps, Role::Processor, "steps"));
            for (handler_index, handler) in flow.on_error.iter().enumerate() {
                errors.extend(
                    model
                        .nodes(&handler.steps, Role::Processor, "steps")
                        .into_iter()
                        .map(|d| d.at(Index(handler_index)).at(Key("on_error"))),
                );
            }
            diagnostics.extend(errors.into_iter().map(|error| {
                let error = error.at(Index(index)).at(Key("flows"));
                match file_index {
                    Some(file) => error.at(Index(file)).at(Key("files")),
                    None => error,
                }
            }));
        }
    }
    diagnostics
}

struct ComponentNames<'a> {
    registry: &'a Registry,
    alias_modules: BTreeSet<&'a str>,
}

impl ComponentNames<'_> {
    fn resolve_node(&self, node: &mut Node, role: Role, parent: Option<&Rule>) -> Vec<Diagnostic> {
        use Segment::{Index, Key};
        if role == Role::Processor && super::authoring::legacy_handler_key(&node.component) {
            return vec![Diagnostic::new(
                "invalid-error-handler-key", super::authoring::handler_key_message(&node.component),
            ).at(Key("component"))];
        }
        if !node.component.contains(':') {
            let name = &node.component;
            let identifiers: Vec<String> = match parent {
                Some(parent) => parent.children.iter().filter(|id| {
                    id.split_once(':').is_some_and(|(_, local)| local == name)
                }).cloned().collect(),
                None => self.alias_modules.iter().filter_map(|prefix| {
                    let definition = self.registry.modules[*prefix].components.get(name)?;
                    (definition.role == role).then(|| format!("{prefix}:{name}"))
                }).collect(),
            };
            let core = format!("core:{name}");
            if identifiers.contains(&core) {
                node.component = core;
            } else if identifiers.is_empty() {
                return vec![Diagnostic::new(
                    "unknown-component",
                    format!("No {role:?} component named `{name}` here. Check the spelling or run mewl install."),
                ).at(Key("component"))];
            } else {
                let mut diagnostic = Diagnostic::new(
                    "connector-namespace-required",
                    format!("Connector component `{name}` needs a namespace. Use {}.", identifiers.join(" or ")),
                ).at(Key("component"));
                if let [qualified] = identifiers.as_slice() {
                    diagnostic.replacement = Some(qualified.clone());
                }
                return vec![diagnostic];
            }
        }

        let definition = parent.and_then(|parent| parent.children_by_element.get(&node.component))
            .or_else(|| rule(self.registry, &node.component).ok());
        let Some(definition) = definition else {
            return Vec::new(); // Validation reports unknown qualified components.
        };
        node.children.iter_mut().enumerate().flat_map(|(index, child)| {
            let qualified = if child.component.contains(':') { child.component.clone() } else { format!("core:{}", child.component) };
            let as_processor = super::authoring::processor_scope(&node.component)
                && !definition.children.contains(&qualified);
            let (role, parent) = if as_processor { (Role::Processor, None) } else { (Role::Child, Some(definition)) };
            self.resolve_node(child, role, parent).into_iter()
                .map(move |error| error.at(Index(index)).at(Key("children")))
        }).collect()
    }

    fn resolve_flow(&self, flow: &mut super::Flow) -> Vec<Diagnostic> {
        use Segment::{Index, Key};
        let mut errors = Vec::new();
        if let Some(source) = &mut flow.source {
            errors.extend(self.resolve_node(source, Role::Source, None).into_iter()
                .map(|error| error.at(Key("source"))));
        }
        let resolve_steps = |steps: &mut [Node]| -> Vec<Diagnostic> {
            steps.iter_mut().enumerate().flat_map(|(index, node)| {
                self.resolve_node(node, Role::Processor, None).into_iter()
                    .map(move |error| error.at(Index(index)).at(Key("steps")))
            }).collect()
        };
        errors.extend(resolve_steps(&mut flow.steps));
        for (index, handler) in flow.on_error.iter_mut().enumerate() {
            errors.extend(resolve_steps(&mut handler.steps).into_iter()
                .map(|error| error.at(Index(index)).at(Key("on_error"))));
        }
        errors
    }
}

fn resolve_names(app: &mut App, registry: &Registry) -> Vec<Diagnostic> {
    use Segment::{Index, Key};
    let dependencies = app.pinned_dependencies();
    let names = ComponentNames { registry, alias_modules: registry.alias_modules(&dependencies) };
    let (configs, grouped) = match &mut app.configs {
        super::Configs::Grouped(file) => (&mut file.components, true),
        super::Configs::Legacy(nodes) => (nodes, false),
    };
    let mut errors = Vec::new();
    for (index, config) in configs.iter_mut().enumerate() {
        errors.extend(names.resolve_node(config, Role::Config, None).into_iter().map(|error| {
            let error = error.at(Index(index));
            let error = if grouped { error.at(Key("components")) } else { error };
            error.at(Key("configs"))
        }));
    }
    for (index, flow) in app.flows.iter_mut().enumerate() {
        errors.extend(names.resolve_flow(flow).into_iter()
            .map(|error| error.at(Index(index)).at(Key("flows"))));
    }
    for (file_index, file) in app.files.iter_mut().enumerate() {
        for (index, config) in file.configs.iter_mut().enumerate() {
            errors.extend(names.resolve_node(config, Role::Config, None).into_iter().map(|error| {
                error.at(Index(index)).at(Key("configs")).at(Index(file_index)).at(Key("files"))
            }));
        }
        for (index, flow) in file.flows.iter_mut().enumerate() {
            errors.extend(names.resolve_flow(flow).into_iter().map(|error| {
                error.at(Index(index)).at(Key("flows")).at(Index(file_index)).at(Key("files"))
            }));
        }
    }
    errors
}

fn model_diagnostics(app: &mut App, registry: &Registry, existing: Option<&References>) -> Vec<Diagnostic> {
    let errors = resolve_names(app, registry);
    if errors.is_empty() { validate(app, registry, existing) } else { errors }
}

pub(super) fn check(app: &mut App, registry: &Registry, existing: Option<&References>) -> Result<()> {
    let errors = model_diagnostics(app, registry, existing);
    ensure_diagnostics(None, errors)
}

fn ensure_diagnostics(input: Option<&Path>, mut errors: Vec<Diagnostic>) -> Result<()> {
    if let Some(input) = input {
        super::lint_locations::annotate(&fs::read(input)?, &mut errors);
    }
    if !errors.is_empty() {
        bail!("{}", errors.iter().map(|d| match input {
            Some(input) => d.text(input),
            None => d.message.clone(),
        }).collect::<Vec<_>>().join("\n"));
    }
    Ok(())
}

pub(super) fn check_at(input: &Path, app: &mut App, registry: &Registry, existing: Option<&References>) -> Result<()> {
    let mut errors = model_diagnostics(app, registry, existing);
    if errors.is_empty() {
        errors.extend(super::apikit_lint::check(input, app, existing)?);
    }
    ensure_diagnostics(Some(input), errors)
}

pub(super) fn checked_compile(app: &mut App, registry: &Registry, base: &Path) -> Result<Map<Vec<u8>>> {
    check(app, registry, None)?;
    compile_validated(app, registry, base)
}

pub(super) fn validate_input(input: &Path, project: Option<&Path>, stdin: bool) -> (Vec<Diagnostic>, usize) {
    let result = (|| -> Result<(Vec<Diagnostic>, usize)> {
        let bytes = if stdin {
            let mut bytes = Vec::new();
            io::stdin().lock().read_to_end(&mut bytes)?;
            bytes
        } else {
            fs::read(input)?
        };
        let mut app: App = match serde_yaml::from_slice(&bytes) {
            Ok(app) => app,
            Err(error) => {
                if let Ok(value) = serde_yaml::from_slice::<serde_yaml::Value>(&bytes) {
                    if value.get("fileName").is_some() && value.get("name").is_none() {
                        let mut diagnostics = vec![Diagnostic::new(
                            "file-entry-fragment",
                            "This is a Mewl file entry. Add it as an item under `files:` in an application, then validate that application.",
                        ).at(Segment::Key("fileName"))];
                        super::lint_locations::annotate(&bytes, &mut diagnostics);
                        return Ok((diagnostics, 0));
                    }
                    let mut diagnostics = handler_diagnostics(&value, "");
                    diagnostics.extend(config_shape::diagnostics(&value, project));
                    if !diagnostics.is_empty() {
                        super::lint_locations::annotate(&bytes, &mut diagnostics);
                        return Ok((diagnostics, 0));
                    }
                }
                let mut diagnostic = Diagnostic::new("invalid-yaml", error.to_string());
                if let Some(location) = error.location() {
                    diagnostic.line = Some(location.line());
                    diagnostic.column = Some(location.column());
                }
                return Ok((vec![diagnostic], 0));
            }
        };
        app.resolve_dependencies()?;
        let mut diagnostics = Vec::new();
        for (index, dependency) in app.dependencies.iter().enumerate() {
            if let super::DependencyReference::Nickname(name) = dependency {
                let mut diagnostic = Diagnostic::new(
                    "connector-reference-unresolved",
                    format!("Couldn't find the connector reference `{name}`. Supply a pinned group:artifact:version."),
                ).at(Segment::Index(index)).at(Segment::Key("dependencies"));
                diagnostic.dependency_reference = Some(name.clone());
                diagnostics.push(diagnostic);
            }
        }
        for index in models::missing_dependencies(&app)? {
            let Some(dependency) = app.dependencies[index].pinned() else { continue };
            diagnostics.push(Diagnostic::new("dependency-unresolved", format!(
                "Couldn't find dependency {}:{}:{} in the local cache. Run Mewl: Install Dependencies.",
                dependency.group, dependency.artifact, dependency.version,
            )).at(Segment::Index(index)).at(Segment::Key("dependencies")));
        }
        let registry = match super::preflight::registry(project, &app) {
            Ok(registry) => registry,
            Err(error) => {
                diagnostics.push(Diagnostic::new("model", format!("{error:#}")));
                return Ok((diagnostics, 0));
            }
        };
        let property = super::preflight::prepare_properties(input, &mut app)?;
        let mut references = super::preflight::references(project, input, &app, &registry, property.as_ref())?;
        super::preflight::prepare_apikit_error_handler(&mut app, project.filter(|_| references.is_some()), references.as_mut())?;
        let mut names = resolve_names(&mut app, &registry);
        if names.iter().any(|diagnostic| diagnostic.code == "invalid-error-handler-key") {
            if let Ok(value) = serde_yaml::from_slice(&bytes) {
                let original_paths = handler_diagnostics(&value, "");
                if !original_paths.is_empty() {
                    names.retain(|diagnostic| diagnostic.code != "invalid-error-handler-key");
                    names.extend(original_paths);
                }
            }
        }
        if names.is_empty() {
            diagnostics.extend(validate(&app, &registry, references.as_ref()));
        } else {
            diagnostics.extend(names);
        }
        if diagnostics.is_empty() {
            diagnostics.extend(super::apikit_lint::check(input, &app, references.as_ref())?);
        }
        if !diagnostics.is_empty() {
            super::lint_locations::annotate(&bytes, &mut diagnostics);
            return Ok((diagnostics, 0));
        }
        let compiled = super::preflight::compile(input, &app, &registry, project.filter(|_| references.is_some()), property.as_ref());
        match compiled {
            Ok(files) => Ok((Vec::new(), files.len())),
            Err(error) => Ok((
                vec![Diagnostic::new("invalid-application", format!("{error:#}"))],
                0,
            )),
        }
    })();
    result.unwrap_or_else(|error| (vec![Diagnostic::new("input", format!("{error:#}"))], 0))
}

pub(super) fn run(input: &Path, project: Option<&Path>, json: bool, stdin: bool) -> Result<()> {
    let (diagnostics, count) = validate_input(input, project, stdin);
    if json {
        println!(
            "{}",
            serde_json::to_string(
                &serde_json::json!({ "version": 1, "diagnostics": diagnostics })
            )?
        );
        if !diagnostics.is_empty() {
            std::process::exit(1);
        }
    } else if !diagnostics.is_empty() {
        bail!(
            "{}",
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.text(input))
                .collect::<Vec<_>>()
                .join("\n")
        );
    } else {
        println!("Validated {count} generated artifacts (structural only)");
    }
    Ok(())
}
