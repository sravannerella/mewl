use super::{input_base, project, App};
use anyhow::{ensure, Context, Result};
use serde_yaml::{Mapping, Value};
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}};

pub(super) fn replace_root_field(source: &str, key: &str, replacement: &str) -> String {
    let mut offset = 0;
    let mut start = None;
    for line in source.split_inclusive('\n') {
        if start.is_some() && line.trim_end() == "..." {
            break;
        }
        if !line.starts_with(char::is_whitespace) {
            if line.split_once(':').is_some_and(|(field, _)| field.trim_matches(['\'', '"']) == key) {
                start = Some(offset);
            } else if start.is_some() && !line.starts_with('#') && !line.starts_with('-') && !line.trim().is_empty() {
                break;
            }
        }
        offset += line.len();
    }
    if let Some(start) = start {
        let block = &source[start..offset];
        let end = block.lines().next_back().map_or(offset, |_| {
            let trimmed = block.trim_end_matches(|c| c == '\n' || c == '\r');
            let mut end = start + trimmed.len();
            while end > start {
                let line_start = source[..end].rfind('\n').map_or(0, |index| index + 1);
                if !source[line_start..end].trim_start().starts_with('#') {
                    break;
                }
                end = line_start.saturating_sub(1);
            }
            source[end..offset].find('\n').map_or(offset, |index| end + index + 1)
        });
        format!("{}{replacement}{}", &source[..start], &source[end..])
    } else if let Some((body, marker)) = source.strip_suffix("\n...\n").map(|body| (body, "...\n")) {
        format!("{body}\n{replacement}{marker}")
    } else {
        let separator = if source.ends_with('\n') { "" } else { "\n" };
        format!("{source}{separator}{replacement}")
    }
}

fn collect(value: &Value, keys: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            for remainder in text.split("${").skip(1) {
                let Some((key, _)) = remainder.split_once('}') else { continue };
                if key.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || "_-".contains(c))) {
                    keys.insert(key.into());
                }
            }
        }
        Value::Sequence(items) => items.iter().for_each(|value| collect(value, keys)),
        Value::Mapping(items) => {
            for (name, value) in items {
                if name.as_str() == Some("secure-properties:config") {
                    if let Some(parameters) = value.as_mapping() {
                        for (parameter, value) in parameters {
                            if parameter.as_str() != Some("key") {
                                collect(value, keys);
                            }
                        }
                        continue;
                    }
                }
                collect(value, keys);
            }
        }
        _ => {}
    }
}

fn add(mapping: &mut Mapping, key: &str, full: &str) -> Result<bool> {
    if mapping.contains_key(Value::String(key.into())) {
        return Ok(false);
    }
    if let Some((head, rest)) = key.split_once('.') {
        let entry = mapping.entry(Value::String(head.into())).or_insert_with(|| Value::Mapping(Mapping::new()));
        let nested = entry.as_mapping_mut().with_context(|| format!("Cannot add property {full}: {head} already has a scalar or list value"))?;
        add(nested, rest, full)
    } else {
        mapping.insert(Value::String(key.into()), Value::String(String::new()));
        Ok(true)
    }
}

pub(super) fn sync(input: &Path, app: &App) -> Result<Option<PathBuf>> {
    let mut keys = BTreeSet::new();
    collect(&serde_yaml::to_value(app)?, &mut keys);
    if keys.is_empty() {
        return Ok(None);
    }
    let resource = app.configuration_nodes().filter_map(|node| node.file_resource())
        .map(|(_, file)| file).find(|file| file.rsplit('/').next() == Some("common.yaml"))
        .unwrap_or("config/common.yaml");
    super::safe_resource_name(resource)?;
    let base = input_base(input);
    let project_root = super::input_project(input);
    let source = base.join("resources").join(resource);
    let maven = project_root.as_deref().unwrap_or(base).join("src/main/resources").join(resource);
    let path = if maven.exists() || (project_root.is_some() && !source.exists()) { maven } else { source };
    let original = match fs::read_to_string(&path) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut mapping: Mapping = match original.as_deref() {
        Some(contents) if !contents.trim().is_empty() => {
            match serde_yaml::from_str::<Value>(contents)? {
                Value::Null => Mapping::new(),
                Value::Mapping(map) => map,
                _ => anyhow::bail!("Expected a YAML mapping at {}", path.display()),
            }
        }
        _ => Mapping::new(),
    };
    let mut changed = false;
    for key in &keys {
        changed |= add(&mut mapping, key, key)?;
    }
    if changed {
        let bytes = serde_yaml::to_string(&mapping)?.into_bytes();
        if original.is_some() {
            project::replace_file(&path, &bytes)?;
        } else {
            let relative = path.strip_prefix(if path.starts_with(base) { base } else { project_root.as_deref().unwrap_or(base) })?;
            let root = if path.starts_with(base) { base } else { project_root.as_deref().unwrap_or(base) };
            project::write_into(root, super::Map::from([(relative.to_string_lossy().into_owned(), bytes)]))?;
        }
        println!("Updated {}", path.display());
    }
    ensure!(path.is_file(), "Expected a property file at {}", path.display());
    Ok(Some(PathBuf::from(resource)))
}

pub(super) fn attach(input: &Path, app: &mut App) -> Result<()> {
    let Some(resource) = sync(input, app)? else { return Ok(()) };
    let resource = resource.to_string_lossy();
    if !app.configuration_nodes().any(|node| {
        matches!(node.component.as_str(), "core:configuration-properties" | "configuration-properties") && node.attrs.get("file").is_some_and(|file| file == &resource)
    }) {
        let node = super::authoring::lower("core:configuration-properties".into(), super::Map::from([
            ("file".into(), Value::String(resource.into_owned()))
        ]))?;
        if super::input_project(input).is_some() {
            if let Some(file) = app.files.first_mut() {
                file.configs.insert(0, node);
                return Ok(());
            }
        }
        match &mut app.configs {
            super::Configs::Grouped(configs) => configs.components.insert(0, node),
            super::Configs::Legacy(configs) => configs.insert(0, node),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_property_values_and_encryption_keys_stay_out_of_common_yaml() {
        let fixture: Value = serde_yaml::from_str(r#"
configs:
  components:
    - secure-properties:config:
        file: "config/${secure.file}"
        key: "${deployment.encryptionKey}"
    - salesforce:sfdc-config: {}
      children:
        - salesforce:basic-connection:
            username: "${sf.username}"
            password: "${secure::sf.password}"
"#).unwrap();
        let mut keys = BTreeSet::new();
        collect(&fixture, &mut keys);
        assert_eq!(keys, BTreeSet::from(["secure.file".into(), "sf.username".into()]));
    }
}
