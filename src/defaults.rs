use super::{project::ApiKind, properties::ENVIRONMENTS, DependencyReference, Map, Node};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::Path};

pub(super) const FILE: &str = ".mewl/defaults.yaml";
pub(super) const LEGACY_FILE: &str = "mewl.defaults.yaml";

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct InitDefaults {
    #[serde(alias = "groupId")]
    pub(super) group_id: String,
    pub(super) environments: Vec<String>,
    pub(super) default_environment: Option<String>,
    pub(super) api_format: Option<ApiKind>,
    pub(super) response_structure: ResponseStructure,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) logger: Option<LoggerDefaults>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoggerDefaults {
    pub(super) dependency: DependencyReference,
    pub(super) component: String,
    #[serde(default = "message_parameter")]
    pub(super) message_parameter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) level_parameter: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(super) parameters: Map<serde_yaml::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) configs: Vec<Node>,
}

fn message_parameter() -> String {
    "message".into()
}

impl LoggerDefaults {
    fn validate(&self) -> Result<()> {
        let dependency = self.dependency.pinned()
            .context("logger.dependency must be an exact group:artifact:version coordinate")?;
        ensure!(dependency.classifier.as_deref() == Some("mule-plugin")
            && dependency.packaging.as_deref().unwrap_or("jar") == "jar",
            "logger.dependency must be a Mule plugin JAR");
        let (prefix, _) = super::split(&self.component).context("Invalid logger.component")?;
        ensure!(!matches!(prefix, "core" | "ee" | "xsi" | "doc" | "xml" | "xmlns"),
            "logger.component must be an external connector operation");
        super::xml_name(&self.message_parameter).context("Invalid logger.message_parameter")?;
        ensure!(!self.parameters.contains_key(&self.message_parameter),
            "logger.parameters must not include the generated message parameter");
        if let Some(level) = &self.level_parameter {
            super::xml_name(level).context("Invalid logger.level_parameter")?;
            ensure!(level != &self.message_parameter && !self.parameters.contains_key(level),
                "logger.level_parameter must be distinct from the message and static parameters");
        }
        Ok(())
    }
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
            logger: None,
        }
    }
}

impl InitDefaults {
    pub(super) fn load(directory: &Path) -> Result<Self> {
        let preferred = directory.join(FILE);
        let path = if preferred.exists() { preferred } else { directory.join(LEGACY_FILE) };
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
        if let Some(logger) = &defaults.logger {
            logger.validate().with_context(|| format!("Read {}", path.display()))?;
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
