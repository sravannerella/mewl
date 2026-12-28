use super::{project::ApiKind, properties::ENVIRONMENTS};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::Path};

pub(super) const FILE: &str = "mewl.defaults.yaml";

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct InitDefaults {
    #[serde(alias = "groupId")]
    pub(super) group_id: String,
    pub(super) environments: Vec<String>,
    pub(super) default_environment: Option<String>,
    pub(super) api_format: Option<ApiKind>,
    pub(super) response_structure: ResponseStructure,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ResponseStructure {
    #[default]
    Envelope,
    Payload,
    Custom,
}

impl Default for InitDefaults {
    fn default() -> Self {
        Self {
            group_id: "com.example".into(),
            environments: ENVIRONMENTS.map(str::to_owned).into(),
            default_environment: None,
            api_format: None,
            response_structure: ResponseStructure::Envelope,
        }
    }
}

impl InitDefaults {
    pub(super) fn load(directory: &Path) -> Result<Self> {
        let path = directory.join(FILE);
        let defaults = match fs::read(&path) {
            Ok(bytes) => serde_yaml::from_slice::<Self>(&bytes)
                .with_context(|| format!("Read {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error).with_context(|| format!("Read {}", path.display())),
        };

        ensure!(
            defaults.group_id.split('.').all(|segment| {
                !segment.is_empty()
                    && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            }),
            "{FILE}: group_id must use nonempty Maven group ID segments separated by dots"
        );
        let mut names = BTreeSet::new();
        ensure!(
            !defaults.environments.is_empty(),
            "{FILE}: specify at least one environment"
        );
        for name in &defaults.environments {
            ensure!(
                !name.is_empty()
                    && name != "common"
                    && !name.starts_with("secure-")
                    && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                    && names.insert(name),
                "{FILE}: invalid, reserved, or duplicate environment {name:?}. Use lowercase letters, digits, or hyphens. The common name and secure- prefix are reserved."
            );
        }
        if let Some(name) = &defaults.default_environment {
            ensure!(
                names.contains(name),
                "{FILE}: default_environment {name:?} must be in environments"
            );
        }
        Ok(defaults)
    }

    pub(super) fn environment(&self) -> &str {
        self.default_environment
            .as_deref()
            .unwrap_or(&self.environments[0])
    }
}

pub(super) fn show(project: &Path) -> Result<()> {
    let mut defaults = InitDefaults::load(project)?;
    defaults.default_environment = Some(defaults.environment().into());
    print!("{}", serde_yaml::to_string(&defaults)?);
    Ok(())
}
