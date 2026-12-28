use super::{Outcome, Status};
use crate::{App, Node};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_yaml::Value;
use std::collections::BTreeSet;

const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ApiRule {
    #[serde(flatten)]
    rule: Rule,
    path: Option<String>,
    method: Option<String>,
    #[serde(default)]
    require_fields: Vec<String>,
    #[serde(default)]
    forbid_fields: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ApplicationRule {
    #[serde(flatten)]
    rule: Rule,
    flow: Option<String>,
    has_source: Option<bool>,
    #[serde(default)]
    require_components: Vec<String>,
    #[serde(default)]
    forbid_components: Vec<String>,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
    message: String,
    #[serde(default = "super::enabled_by_default")]
    enabled: bool,
}

struct Operation<'a> {
    path: String,
    method: &'a str,
    definition: &'a Value,
}

fn operations(document: &Value) -> Result<Vec<Operation<'_>>> {
    let mut operations = Vec::new();
    if document.get("openapi").is_some() || document.get("swagger").is_some() {
        let paths = document
            .get("paths")
            .and_then(Value::as_mapping)
            .context("Custom API rules require an OpenAPI paths mapping")?;
        for (key, definition) in paths {
            if let Some(path) = key.as_str().filter(|path| path.starts_with('/')) {
                collect_operations(path, definition, &mut operations);
            }
        }
    } else {
        collect_raml_resources("", document, &mut operations);
    }
    Ok(operations)
}

fn collect_raml_resources<'a>(parent: &str, node: &'a Value, operations: &mut Vec<Operation<'a>>) {
    if let Some(mapping) = node.as_mapping() {
        for (key, definition) in mapping {
            if let Some(segment) = key.as_str().filter(|segment| segment.starts_with('/')) {
                let path = format!("{parent}{segment}");
                collect_operations(&path, definition, operations);
                collect_raml_resources(&path, definition, operations);
            }
        }
    }
}

fn collect_operations<'a>(path: &str, node: &'a Value, operations: &mut Vec<Operation<'a>>) {
    for method in METHODS {
        if let Some(definition) = node.get(method) {
            operations.push(Operation {
                path: path.to_owned(),
                method,
                definition,
            });
        }
    }
}

fn has_field(mut value: &Value, field: &str) -> bool {
    for segment in field.split('.') {
        let Some(child) = value.get(segment).or_else(|| {
            segment
                .parse::<i64>()
                .ok()
                .and_then(|key| value.as_mapping()?.get(Value::from(key)))
        }) else {
            return false;
        };
        value = child;
    }
    !value.is_null()
}

fn identifiers(nodes: &[Node], found: &mut BTreeSet<String>) {
    for node in nodes {
        found.insert(canonical(&node.component));
        identifiers(&node.children, found);
    }
}

fn canonical(component: &str) -> String {
    let component = crate::authoring::canonical(component);
    component
        .strip_prefix("core:")
        .unwrap_or(component)
        .to_owned()
}

impl Rule {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.id.is_empty()
                && self
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "Invalid custom rule ID {:?}",
            self.id
        );
        ensure!(
            !self.message.trim().is_empty(),
            "Custom rule {} needs a message",
            self.id
        );
        Ok(())
    }

    fn outcome(
        &self,
        ruleset: &'static str,
        matches: usize,
        locations: Vec<String>,
        unresolved: bool,
    ) -> Outcome<'_> {
        let (status, reason) = if !self.enabled {
            (Status::Skip, Some("disabled"))
        } else if !locations.is_empty() {
            (Status::Fail, None)
        } else if unresolved {
            (
                Status::Skip,
                Some("operation uses an unresolved local reference"),
            )
        } else if matches == 0 {
            (Status::Skip, Some("no matching targets"))
        } else {
            (Status::Pass, None)
        };
        Outcome {
            ruleset,
            ruleset_version: "1",
            rule: &self.id,
            severity: "violation",
            status,
            findings: locations.len(),
            message: &self.message,
            reason,
            locations,
        }
    }
}

pub(super) fn validate(api: &[ApiRule], application: &[ApplicationRule]) -> Result<()> {
    let mut ids = BTreeSet::new();
    for rule in api
        .iter()
        .map(|entry| &entry.rule)
        .chain(application.iter().map(|entry| &entry.rule))
    {
        rule.validate()?;
        ensure!(ids.insert(&rule.id), "Duplicate custom rule {}", rule.id);
    }
    for entry in api {
        if let Some(method) = &entry.method {
            ensure!(
                METHODS.contains(&method.to_ascii_lowercase().as_str()),
                "Invalid method for {}",
                entry.rule.id
            );
        }
        ensure!(
            entry.path.as_ref().is_none_or(|path| path.starts_with('/')),
            "API path must begin with / for {}",
            entry.rule.id
        );
        ensure!(
            !entry.require_fields.is_empty() || !entry.forbid_fields.is_empty(),
            "{} has no field checks",
            entry.rule.id
        );
        ensure!(
            entry
                .require_fields
                .iter()
                .chain(&entry.forbid_fields)
                .all(|field| field.split('.').all(|key| !key.is_empty())),
            "{} has an empty field path segment",
            entry.rule.id
        );
    }
    for entry in application {
        ensure!(
            !entry.require_components.is_empty() || !entry.forbid_components.is_empty(),
            "{} has no component checks",
            entry.rule.id
        );
        ensure!(
            entry
                .require_components
                .iter()
                .chain(&entry.forbid_components)
                .all(|name| !name.trim().is_empty()),
            "{} has an empty component name",
            entry.rule.id
        );
    }
    Ok(())
}

pub(super) fn needs_api(rules: &[ApiRule]) -> bool {
    rules.iter().any(|entry| entry.rule.enabled)
}

pub(super) fn needs_application(rules: &[ApplicationRule]) -> bool {
    rules.iter().any(|entry| entry.rule.enabled)
}

pub(super) fn check_api<'a>(
    rules: &'a [ApiRule],
    source: Option<&str>,
) -> Result<Vec<Outcome<'a>>> {
    if !needs_api(rules) {
        return Ok(rules
            .iter()
            .map(|entry| entry.rule.outcome("project-api", 0, Vec::new(), false))
            .collect());
    }
    let source = source.context("Custom API rules need an API contract")?;
    let spec: Value = serde_yaml::from_str(source)?;
    ensure!(
        spec.get("openapi").is_some()
            || spec.get("swagger").is_some()
            || source.trim_start().starts_with("#%RAML"),
        "Custom API rules require a RAML or OpenAPI contract"
    );
    let operations = operations(&spec)?;
    Ok(rules
        .iter()
        .map(|entry| {
            let mut matches = 0;
            let mut locations = Vec::new();
            let mut unresolved = false;
            if entry.rule.enabled {
                for op in &operations {
                    if entry.path.as_ref().is_some_and(|path| path != &op.path)
                        || entry
                            .method
                            .as_ref()
                            .is_some_and(|method| !method.eq_ignore_ascii_case(op.method))
                    {
                        continue;
                    }
                    matches += 1;
                    if op.definition.get("$ref").is_some()
                        || matches!(op.definition, Value::Tagged(_))
                    {
                        unresolved = true;
                        continue;
                    }
                    if entry
                        .require_fields
                        .iter()
                        .any(|field| !has_field(op.definition, field))
                        || entry
                            .forbid_fields
                            .iter()
                            .any(|field| has_field(op.definition, field))
                    {
                        locations.push(format!("{} {}", op.method.to_ascii_uppercase(), op.path));
                    }
                }
            }
            entry
                .rule
                .outcome("project-api", matches, locations, unresolved)
        })
        .collect())
}

pub(super) fn check_application<'a>(
    rules: &'a [ApplicationRule],
    app: Option<&App>,
) -> Vec<Outcome<'a>> {
    rules
        .iter()
        .map(|entry| {
            let mut matches = 0;
            let mut locations = Vec::new();
            if entry.rule.enabled {
                for (file, flows) in app.into_iter().flat_map(App::flow_files) {
                    for flow in flows {
                        if entry.flow.as_ref().is_some_and(|name| name != &flow.name)
                            || entry
                                .has_source
                                .is_some_and(|expected| expected != flow.source.is_some())
                        {
                            continue;
                        }
                        matches += 1;
                        let mut found = BTreeSet::new();
                        if let Some(source) = &flow.source {
                            identifiers(std::slice::from_ref(source), &mut found);
                        }
                        identifiers(&flow.steps, &mut found);
                        for handler in &flow.on_error {
                            identifiers(&handler.steps, &mut found);
                        }
                        if entry
                            .require_components
                            .iter()
                            .any(|name| !found.contains(&canonical(name)))
                            || entry
                                .forbid_components
                                .iter()
                                .any(|name| found.contains(&canonical(name)))
                        {
                            locations.push(format!("{file} / {}", flow.name));
                        }
                    }
                }
            }
            entry
                .rule
                .outcome("project-application", matches, locations, false)
        })
        .collect()
}
