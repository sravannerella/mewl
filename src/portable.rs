use super::{project, Map};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub(super) const DEFAULT_DIRECTORY: &str = ".mewl";

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum File {
    Text(String),
    Binary { base64: String },
}

fn validate_path(name: &str) -> Result<()> {
    project::safe_relative(name.as_ref())?;
    ensure!(
        !name.contains(['\\', ':'])
            && !project::mule_xml(name)
            && (name.starts_with("src/")
                || name.starts_with(".mvn/")
                || matches!(name, "pom.xml" | "mule-artifact.json" | "mvnw" | "mvnw.cmd")),
        "Unsupported project asset: {name}"
    );
    Ok(())
}

pub(super) fn load(
    base: &Path,
    folder: Option<&str>,
    embedded: &Map<File>,
) -> Result<Map<Vec<u8>>> {
    let mut output = Map::new();
    for (name, file) in embedded {
        validate_path(name)?;
        let bytes = match file {
            File::Text(text) => text.as_bytes().to_vec(),
            File::Binary { base64 } => STANDARD
                .decode(base64)
                .with_context(|| format!("Invalid base64 for {name}"))?,
        };
        output.insert(name.clone(), bytes);
    }
    let defaulted = folder.is_none();
    if defaulted && !embedded.is_empty() {
        return Ok(output);
    }
    let folder = folder.unwrap_or(DEFAULT_DIRECTORY);
    project::safe_relative(Path::new(folder))?;
    ensure!(
        !folder.contains(['\\', ':']),
        "Expected a relative project files directory"
    );
    let root = base.join(folder);
    if defaulted && !root.exists() {
        return Ok(output);
    }
    if !root.is_dir() && folder == "starter.files" && !root.exists() {
        output
            .entry("src/main/resources/dw/healthcheck.dwl".into())
            .or_insert_with(|| {
                include_bytes!("../sample/resources/dw/health-check.dwl")
                    .to_vec()
            });
        return Ok(output);
    }
    ensure!(
        root.is_dir(),
        "Project files directory {} is missing",
        root.display()
    );
    let origin = base.canonicalize()?;
    ensure!(
        root.canonicalize()?.starts_with(origin),
        "Project files directory escapes the YAML directory"
    );
    let mut paths = Vec::new();
    if folder == DEFAULT_DIRECTORY {
        ensure!(!fs::symlink_metadata(&root)?.is_symlink(), "Symlink refused: {}", root.display());
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            if !matches!(entry.file_name().to_str(), Some("src" | ".mvn" | "pom.xml" | "mule-artifact.json" | "mvnw" | "mvnw.cmd")) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                project::walk(&root, &entry.path(), &mut paths)?;
            } else {
                ensure!(kind.is_file(), "Unsupported file type: {}", entry.path().display());
                paths.push(entry.path());
            }
        }
    } else {
        project::walk(&root, &root, &mut paths)?;
    }
    for path in paths {
        let name = project::relative(&root, &path)?;
        validate_path(&name)?;
        ensure!(
            !output.contains_key(&name),
            "Duplicate project asset: {name}"
        );
        output.insert(name, fs::read(path)?);
    }
    Ok(output)
}
