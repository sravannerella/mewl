use super::{defaults::InitDefaults, input_base, project, App};
use anyhow::{Context, Result};
use serde_yaml::{Mapping, Value};
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}};

pub(super) const ENVIRONMENTS: [&str; 3] = ["dev", "qa", "prod"];
pub(super) const ENV_SELECTOR: &str = "${mule.env}";
pub(super) const ENV_FILE: &str = "config/${mule.env}.yaml";
pub(super) const SECURE_ENV_FILE: &str = "config/secure-${mule.env}.yaml";
pub(super) const SECURE_GROUP: &str = "com.mulesoft.modules";
pub(super) const SECURE_ARTIFACT: &str = "mule-secure-configuration-property-module";

pub(super) fn environment_paths<'a>(pattern: &'a str, defaults: &'a InitDefaults) -> impl Iterator<Item = String> + 'a {
    defaults.environments.iter().map(move |environment| pattern.replace(ENV_SELECTOR, environment))
}

pub(super) fn is_environment_file(path: &str) -> bool {
    path.contains(ENV_SELECTOR) && !path.replace(ENV_SELECTOR, "").contains("${") && !path.starts_with("#[")
}

pub(super) fn copy_environment_files(
    app: &App, base: &Path, project_root: Option<&Path>, files: &mut super::Map<Vec<u8>>,
) -> Result<()> {
    let defaults = InitDefaults::load(base)?;
    for pattern in app.configuration_nodes().filter_map(|node| node.property_file()).filter(|path| is_environment_file(path)) {
        let mut found = false;
        for resource in environment_paths(pattern, &defaults) {
            super::safe_resource_name(&resource)?;
            let output = format!("src/main/resources/{resource}");
            if let Some(bytes) = super::read_resource(&base.join(super::portable::DEFAULT_DIRECTORY), Path::new(&resource))? {
                files.insert(output, bytes);
                found = true;
            } else if files.contains_key(&output) || project_root.is_some_and(|root| root.join(&output).is_file()) {
                found = true;
            } else if let Some(bytes) = super::find_local_resource(base, &resource)? {
                files.insert(output, bytes);
                found = true;
            }
        }
        if !found {
            let names = if defaults.environments == ENVIRONMENTS {
                "dev, qa, or prod".into()
            } else {
                defaults.environments.join(", ")
            };
            anyhow::bail!("No {names} resource matches property file `{pattern}`.");
        }
    }
    Ok(())
}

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
                if key != "mule.env" && key.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || "_-".contains(c))) {
                    keys.insert(key.into());
                }
            }
        }
        Value::Sequence(items) => items.iter().for_each(|value| collect(value, keys)),
        Value::Mapping(items) => {
            for (name, value) in items {
                if matches!(name.as_str(), Some("secure-properties:config" | "ee:secure-configuration-properties")) {
                    if let Some(parameters) = value.as_mapping() {
                        for (parameter, value) in parameters {
                            if !matches!(parameter.as_str(), Some("key" | "password")) {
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

fn contains_property(mapping: &Mapping, key: &str) -> bool {
    mapping.contains_key(key) || key.split_once('.').is_some_and(|(head, tail)| {
        mapping.get(head).and_then(Value::as_mapping).is_some_and(|nested| contains_property(nested, tail))
    })
}

fn keep_environment_properties(app: &App, base: &Path, keys: &mut BTreeSet<String>) -> Result<()> {
    let defaults = InitDefaults::load(base)?;
    for pattern in app.configuration_nodes().filter(|node| node.is_regular_properties())
        .filter_map(|node| node.property_file()).filter(|path| is_environment_file(path))
    {
        for file in environment_paths(pattern, &defaults).filter(|file| file.ends_with(".yaml") || file.ends_with(".yml")) {
            if let Some(bytes) = super::find_local_resource(base, &file)? {
                let value: Value = serde_yaml::from_slice(&bytes).with_context(|| format!("Read environment properties from {file}"))?;
                if let Some(mapping) = value.as_mapping() {
                    keys.retain(|key| !contains_property(mapping, key));
                }
            }
        }
    }
    Ok(())
}

pub(super) struct PropertyFile {
    pub resource: String,
    pub path: PathBuf,
    pub original: Option<Vec<u8>>,
    pub updated: Option<Vec<u8>>,
}

pub(super) fn plan(input: &Path, app: &App) -> Result<Option<PropertyFile>> {
    let mut keys = BTreeSet::new();
    collect(&serde_yaml::to_value(app)?, &mut keys);
    let base = input_base(input);
    if !keys.is_empty() {
        keep_environment_properties(app, base, &mut keys)?;
    }
    if keys.is_empty() {
        return Ok(None);
    }
    let resource = app.configuration_nodes().filter(|node| node.is_regular_properties()).filter_map(|node| node.file_resource())
        .map(|(_, file)| file).find(|file| file.rsplit('/').next() == Some("common.yaml"))
        .unwrap_or("config/common.yaml");
    super::safe_resource_name(resource)?;
    let project_root = super::input_project(input);
    let source = base.join(super::portable::DEFAULT_DIRECTORY).join(resource);
    let legacy = base.join("resources").join(resource);
    let maven = project_root.as_deref().unwrap_or(base).join("src/main/resources").join(resource);
    let path = if source.exists() {
        source
    } else if maven.exists() {
        maven
    } else if legacy.exists() {
        legacy
    } else {
        source
    };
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
    let root = if path.starts_with(base) { base } else { project_root.as_deref().unwrap_or(base) };
    project::output_path(root, path.strip_prefix(root)?.to_str().context("Invalid config path")?)?;
    let updated = changed.then(|| serde_yaml::to_string(&mapping).map(String::into_bytes)).transpose()?;
    Ok(Some(PropertyFile { resource: resource.into(), path, original: original.map(String::into_bytes), updated }))
}

pub(super) fn sync(input: &Path, app: &App) -> Result<Option<PathBuf>> {
    let Some(file) = plan(input, app)? else { return Ok(None) };
    if let Some(bytes) = file.updated {
        project::apply_changes(vec![project::FileChange::new(file.path.clone(), file.original, bytes)])?;
        println!("Updated {}", file.path.display());
    }
    Ok(Some(PathBuf::from(file.resource)))
}

pub(super) fn attach(input: &Path, app: &mut App, resource: &str) -> Result<()> {
    if !app.configuration_nodes().any(|node| {
        node.is_regular_properties() && node.attrs.get("file").is_some_and(|file| file == resource)
    }) {
        let node = super::authoring::lower("core:configuration-properties".into(), super::Map::from([
            ("file".into(), Value::String(resource.into()))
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
    fn sync_keeps_environment_properties_separate_and_copies_secure_resources() {
        let directory = tempfile::tempdir().unwrap();
        let base = directory.path();
        let input = base.join("orders.mewl");
        let config = base.join("resources/config");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("dev.yaml"), "http:\n  host: localhost\n").unwrap();
        let secure = b"sf:\n  password: '![encrypted-fixture]'\n";
        fs::write(config.join("secure-dev.yaml"), secure).unwrap();
        let app = serde_yaml::from_str(r#"
name: orders
group: com.example
version: '1.0.0'
configs:
  components:
    - configuration-properties: { file: 'config/${mule.env}.yaml' }
    - secure-properties:config: { name: Secrets, file: 'config/secure-${mule.env}.yaml', key: '${mule.key}' }
flows:
  - name: orders
    steps:
      - logger: { message: '${http.host} ${http.path} ${secure::sf.password}' }
"#).unwrap();
        assert_eq!(sync(&input, &app).unwrap(), Some(PathBuf::from("config/common.yaml")));
        assert_eq!(fs::read_to_string(base.join(".mewl/config/common.yaml")).unwrap(), "http:\n  path: ''\n");
        let mut files = super::super::Map::new();
        copy_environment_files(&app, base, None, &mut files).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files["src/main/resources/config/secure-dev.yaml"], secure);
    }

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
