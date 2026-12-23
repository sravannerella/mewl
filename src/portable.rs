use super::{project, Map};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum File {
    Text(String),
    Binary { base64: String },
}

pub(super) fn capture(files: &Map<Vec<u8>>) -> Map<File> {
    files
        .iter()
        .filter(|(name, _)| !project::mule_xml(name))
        .map(|(name, bytes)| {
            let file = match std::str::from_utf8(bytes) {
                // YAML normalizes carriage returns inside literal scalars.
                Ok(text) if !text.contains('\r') => File::Text(text.to_owned()),
                _ => File::Binary {
                    base64: STANDARD.encode(bytes),
                },
            };
            (name.clone(), file)
        })
        .collect()
}

pub(super) fn unpack(files: &Map<File>) -> Result<Map<Vec<u8>>> {
    files
        .iter()
        .map(|(name, file)| {
            project::safe_relative(name.as_ref())?;
            ensure!(
                !name.contains('\\')
                    && !name.contains(':')
                    && !project::mule_xml(name)
                    && (name.starts_with("src/")
                        || name.starts_with(".mvn/")
                        || matches!(
                            name.as_str(),
                            "pom.xml" | "mule-artifact.json" | "mvnw" | "mvnw.cmd"
                        )),
                "Unsupported embedded project file: {name}"
            );
            let bytes = match file {
                File::Text(text) => text.as_bytes().to_vec(),
                File::Binary { base64 } => STANDARD
                    .decode(base64)
                    .with_context(|| format!("Invalid base64 for {name}"))?,
            };
            Ok((name.clone(), bytes))
        })
        .collect()
}
