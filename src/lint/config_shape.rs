// Recover precise configuration locations when shorthand lowering fails.
use super::{Diagnostic, Segment};
use crate::{authoring, models, rule, DependencyReference, Registry};
use serde_yaml::Value;
use std::path::Path;

pub(super) fn diagnostics(value: &Value, project: Option<&Path>) -> Vec<Diagnostic> {
    let dependencies = value
        .get("dependencies")
        .cloned()
        .and_then(|value| serde_yaml::from_value::<Vec<DependencyReference>>(value).ok())
        .unwrap_or_default();
    let pinned: Vec<_> = dependencies
        .into_iter()
        .filter_map(|reference| match reference {
            DependencyReference::Pinned(pin) => Some(pin),
            DependencyReference::Nickname(name) => models::resolve_reference(&name).ok().flatten(),
        })
        .collect();
    let registry = models::lookup_registry(project, Some(&pinned), None).ok();

    let mut errors = Vec::new();
    if let Some(configs) = value.get("configs") {
        if let Some(components) = configs.get("components") {
            errors.extend(check_configs(components, registry.as_ref()).map(|error| {
                error
                    .at(Segment::Key("components"))
                    .at(Segment::Key("configs"))
            }));
        } else {
            errors.extend(
                check_configs(configs, registry.as_ref())
                    .map(|error| error.at(Segment::Key("configs"))),
            );
        }
    }
    if let Some(files) = value.get("files").and_then(Value::as_sequence) {
        for (index, file) in files.iter().enumerate() {
            if let Some(configs) = file.get("configs") {
                errors.extend(check_configs(configs, registry.as_ref()).map(|error| {
                    error
                        .at(Segment::Key("configs"))
                        .at(Segment::Index(index))
                        .at(Segment::Key("files"))
                }));
            }
        }
    }
    errors
}

fn check_configs<'a>(
    configs: &'a Value,
    registry: Option<&'a Registry>,
) -> impl Iterator<Item = Diagnostic> + 'a {
    configs.as_sequence().into_iter().flatten().enumerate().flat_map(move |(index, entry)| {
        let component = entry.as_mapping().and_then(|map| map.iter().next())
            .and_then(|(name, body)| Some((name.as_str()?, body.as_mapping()?)));
        component.into_iter().flat_map(move |(name, body)| {
            let shorthand = authoring::component(authoring::canonical(name));
            let model = registry.and_then(|registry| rule(registry, name).ok());
            body.iter().filter_map(move |(field, value)| {
                let field = field.as_str()?;
                if !matches!(value, Value::Mapping(_) | Value::Sequence(_))
                    || shorthand.is_some_and(|spec| spec.properties.contains_key(field))
                {
                    return None;
                }
                let expected = model.map(|rule| rule.children.as_slice()).unwrap_or_default();
                let mut message = format!(
                    "`{field}` cannot be a nested value under `{name}`. Component attributes take scalar values. Put nested components in a sibling `children:` list, using their qualified names."
                );
                if !expected.is_empty() {
                    message.push_str(&format!(" Supported children: {}.", expected.join(", ")));
                }
                let suggested = expected.iter().find(|child| {
                    let local = child.split(':').last().unwrap_or(child);
                    field == local || value.as_mapping().is_some_and(|map| {
                        map.contains_key(*child) || map.contains_key(local)
                    })
                }).or_else(|| {
                    let mut connections = expected.iter().filter(|child| child.ends_with("-connection"));
                    let connection = connections.next();
                    (field == "connection" && connections.next().is_none()).then_some(connection).flatten()
                });
                if let Some(child) = suggested {
                    message.push_str(&format!(" Example: `- {name}: {{ name: example }}` then `children: [{{ {child}: {{}} }}]` beside `{name}`. Inspect its required parameters and nested children with `mewl model --component {name} --child {child}`."));
                }
                let mut diagnostic = Diagnostic::new("config-nested-attribute", message)
                    .at(Segment::Field(field.into())).at(Segment::Field(name.into())).at(Segment::Index(index));
                diagnostic.highlight_key = Some(true);
                Some(diagnostic)
            })
        })
    })
}
