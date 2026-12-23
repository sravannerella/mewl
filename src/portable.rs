use super::{project, Map};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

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
    let Some(folder) = folder else {
        return Ok(output);
    };
    project::safe_relative(Path::new(folder))?;
    ensure!(
        !folder.contains(['\\', ':']),
        "Expected a relative project files directory"
    );
    let root = base.join(folder);
    if !root.is_dir() && folder == "starter.files" && !root.exists() {
        output
            .entry("src/main/resources/dw/healthcheck.dwl".into())
            .or_insert_with(|| {
                include_bytes!("../sample/starter.files/src/main/resources/dw/healthcheck.dwl")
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
    project::walk(&root, &root, &mut paths)?;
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
