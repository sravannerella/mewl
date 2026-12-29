use super::{lint, models, project, properties, App, Map, Registry};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const XML_RECEIPT: &str = "target/mewl-generated-xml.json";

#[derive(Clone, Copy, Default)]
pub(super) struct Options {
    pub dry_run: bool,
    pub allow_xml_drift: bool,
}

#[derive(Serialize)]
pub(super) struct Change {
    path: PathBuf,
    action: &'static str,
}

pub(super) fn report(changes: &[Change], json: bool, dry_run: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(changes)?);
    } else if dry_run {
        for change in changes {
            println!("{} {}", change.action, change.path.display());
        }
        if changes.is_empty() {
            println!("No files would change.");
        }
    } else {
        println!("Generated {} changed files.", changes.len());
    }
    Ok(())
}

pub(super) fn finish(changes: Vec<project::FileChange>, options: Options) -> Result<Vec<Change>> {
    let summary = changes
        .iter()
        .map(|change| Change {
            action: if change.after.is_none() {
                "remove"
            } else if change.before.is_some() {
                "update"
            } else {
                "create"
            },
            path: change.path.clone(),
        })
        .collect();
    if !options.dry_run {
        project::apply_changes(changes)?;
    }
    Ok(summary)
}

pub(super) fn registry(project_root: Option<&Path>, app: &App) -> Result<Registry> {
    let dependencies = app.pinned_dependencies();
    if project_root.is_none() && dependencies.is_empty() {
        models::registry(None)
    } else {
        let base = match project_root {
            Some(root) => project::cached_project_registry(root)?,
            None => models::builtins(),
        };
        models::overlay_dependencies(base, &dependencies)
    }
}

pub(super) fn prepare_properties(
    input: &Path,
    app: &mut App,
) -> Result<Option<properties::PropertyFile>> {
    let plan = properties::plan(input, app)?;
    if let Some(file) = &plan {
        properties::attach(input, app, &file.resource)?;
    }
    Ok(plan)
}

pub(super) fn references(
    project_root: Option<&Path>,
    input: &Path,
    app: &App,
    registry: &Registry,
    property: Option<&properties::PropertyFile>,
) -> Result<Option<project::References>> {
    let Some(root) = project_root else {
        return Ok(None);
    };
    if !project::has_mule_xml(root)? {
        return Ok(None);
    }
    let mut refs = project::references(root, super::input_base(input), app, registry)?;
    if let Some(file) = property {
        refs.resources.insert(file.resource.clone());
    }
    Ok(Some(refs))
}

fn has_apikit_error_handler(app: &App) -> bool {
    app.configuration_nodes().any(|node| {
        matches!(node.component.as_str(), "error-handler" | "core:error-handler")
            && node.attrs.get("name").is_some_and(|name| name == project::APIKIT_ERROR_HANDLER)
    })
}

pub(super) fn prepare_apikit_error_handler(
    app: &mut App,
    existing: Option<&Path>,
    mut references: Option<&mut project::References>,
) -> Result<()> {
    let name = project::APIKIT_ERROR_HANDLER;
    let needs_handler = app.flow_files().flat_map(|(_, flows)| flows).any(|flow| {
        flow.on_error_ref.as_deref() == Some(name)
    });
    if needs_handler && !has_apikit_error_handler(app)
        && references.as_ref().is_none_or(|refs| !refs.configs.contains_key(name))
    {
        let handler = project::apikit_error_handler_file()?;
        if let Some(file) = app.files.iter_mut().find(|file| file.name == handler.name) {
            file.configs.extend(handler.configs);
        } else {
            ensure!(
                !existing.is_some_and(|root| root.join("src/main/mule").join(&handler.name).exists()),
                "Cannot add {name} because {} is already in use. Import that file or define the handler in the Mewl source.",
                handler.name
            );
            app.files.push(handler);
        }
    }
    if has_apikit_error_handler(app) {
        if let Some(refs) = references.as_mut() {
            refs.resources.insert(project::APIKIT_ERROR_SCRIPT.into());
        }
    }
    Ok(())
}

pub(super) fn compile(
    input: &Path,
    app: &App,
    registry: &Registry,
    existing: Option<&Path>,
    property: Option<&properties::PropertyFile>,
) -> Result<Map<Vec<u8>>> {
    let base = super::input_base(input);
    let mut files = if existing.is_some() {
        Map::new()
    } else {
        app.assets(base)?
    };
    for resource in app.resource_names() {
        super::safe_resource_name(resource)?;
        let name = format!("src/main/resources/{resource}");
        if let Some(bytes) = property
            .filter(|file| file.resource == resource)
            .and_then(|file| file.updated.as_ref())
        {
            files.insert(name, bytes.clone());
        } else if let Some(bytes) = super::read_resource(&base.join(super::portable::DEFAULT_DIRECTORY), Path::new(resource))? {
            files.insert(name, bytes);
        } else if !files.contains_key(&name)
            && !existing.is_some_and(|root| root.join(&name).is_file())
        {
            let bytes = match super::find_local_resource(base, resource)? {
                Some(bytes) => bytes,
                None if resource == project::APIKIT_ERROR_SCRIPT && has_apikit_error_handler(app) => {
                    project::APIKIT_ERROR_SCRIPT_BYTES.to_vec()
                }
                None => anyhow::bail!("Resource {resource} was not found in .mewl/ or the Maven project's src/main/resources/"),
            };
            files.insert(name, bytes);
        }
    }
    project::add_authored_api_files(base, app, &mut files)?;
    properties::copy_environment_files(app, base, existing, &mut files)?;
    super::render_application(app, registry, files, true)
}

pub(super) fn check(
    input: &Path,
    app: &mut App,
    registry: &Registry,
    existing: Option<&Path>,
    property: Option<&properties::PropertyFile>,
) -> Result<Map<Vec<u8>>> {
    let mut refs = references(existing, input, app, registry, property)?;
    prepare_apikit_error_handler(app, existing, refs.as_mut())?;
    lint::check_at(input, app, registry, refs.as_ref())?;
    compile(input, app, registry, existing, property)
}

fn add_xml_receipt(
    output: &Path,
    xml: Map<String>,
    changes: &mut Vec<project::FileChange>,
    allow_drift: bool,
) -> Result<()> {
    let path = project::output_path(output, XML_RECEIPT)?;
    let before = match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut hashes: Map<String> = before
        .as_ref()
        .map(|bytes| serde_json::from_slice(bytes))
        .transpose()
        .context("Invalid Mewl XML generation receipt")?
        .unwrap_or_default();
    for (name, hash) in xml {
        if let Some(prior) = hashes.get(&name) {
            let path = output.join(&name);
            let unchanged = changes
                .iter()
                .find(|change| change.path == path)
                .is_none_or(|change| {
                    change
                        .before
                        .as_ref()
                        .is_some_and(|before| super::digest(before) == *prior)
                });
            ensure!(unchanged || allow_drift, "Managed XML changed outside Mewl: {name}. Reconcile the .mewl source or use --allow-xml-drift.");
        }
        hashes.insert(name, hash);
    }
    let after = serde_json::to_vec_pretty(&hashes)?;
    if before.as_ref() != Some(&after) {
        changes.push(project::FileChange::new(path, before, after));
    }
    Ok(())
}

pub(super) fn application_changes(
    source: &Path,
    output: &Path,
    files: Map<Vec<u8>>,
    property: Option<properties::PropertyFile>,
    existing: bool,
    options: Options,
) -> Result<Vec<project::FileChange>> {
    let output = std::path::absolute(output)?;
    let mut changes = Vec::new();
    let xml = files
        .iter()
        .filter(|(name, _)| project::mule_xml(name))
        .map(|(name, bytes)| (name.clone(), super::digest(bytes)))
        .collect();
    let property_path = property
        .as_ref()
        .filter(|file| file.updated.is_some())
        .map(|file| output.join("src/main/resources").join(&file.resource));
    for (name, bytes) in files {
        let authored = name.strip_prefix("src/main/resources/").is_some_and(|resource| {
            source.join(super::portable::DEFAULT_DIRECTORY).join(resource).is_file()
        });
        let replace = authored || (existing && (project::mule_xml(&name) || name == "pom.xml"))
            || property_path
                .as_ref()
                .is_some_and(|path| path == &output.join(&name));
        changes.extend(project::plan_changes(
            &output,
            Map::from([(name, bytes)]),
            replace,
        )?);
    }
    if let Some(file) = property {
        if let Some(updated) = file.updated {
            let path = std::path::absolute(&file.path)?;
            if let Some(change) = changes.iter_mut().find(|change| change.path == path) {
                ensure!(
                    change.before == file.original,
                    "Configuration changed during generation: {}",
                    path.display()
                );
            } else {
                changes.push(project::FileChange::new(path, file.original, updated));
            }
        }
    }
    add_xml_receipt(&output, xml, &mut changes, options.allow_xml_drift)?;
    Ok(changes)
}
