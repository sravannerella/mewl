use anyhow::{anyhow, bail, ensure, Context, Result};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

mod api_check;
mod authoring;
mod batch;
mod defaults;
mod exchange;
mod import;
mod lint;
mod lint_locations;
mod apikit_lint;
mod models;
mod munit;
mod portable;
mod preflight;
mod properties;
mod project;
mod reference;
mod uninstall;
mod update;

type Map<T> = BTreeMap<String, T>;
const CORE: &str = "http://www.mulesoft.org/schema/mule/core";
const DOC: &str = "http://www.mulesoft.org/schema/mule/documentation";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XSD: &str = "http://www.w3.org/2001/XMLSchema";

#[derive(Parser)]
#[command(
    version,
    disable_version_flag = true,
    about = "Generate Mule XML from YAML",
    after_help = "Typical workflow: mewl . → mewl install → mewl validate --json → mewl generate\nUse 'mewl help <command>' for usage examples and 'mewl syntax' for the local authoring guide.\nCLI reference: https://github.com/sravannerella/mule-rusty/blob/main/docs/cli.md"
)]
struct Cli {
    /// Print the Mewl version.
    #[arg(short = 'v', short_alias = 'V', long = "version", action = clap::ArgAction::Version)]
    version: (),
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Discover Mule 4 connectors and modules in public Anypoint Exchange.
    #[command(after_help = "Examples:\n  mewl search salesforce\n  mewl search amazon s3 --limit 5 --json")]
    Search {
        /// Search by product, connector name, or Maven artifact ID. Omit to browse.
        query: Vec<String>,
        /// Maximum Exchange assets to look up on this page.
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
        /// Skip this many Exchange assets to browse another page.
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(i32).range(0..))]
        offset: i32,
        /// Print the connector results as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Resolve a connector coordinate using saved nicknames and local models.
    #[command(after_help = "Examples:\n  mewl resolve salesforce\n  mewl resolve salesforce:12.1.3")]
    Resolve {
        /// Nickname, artifact name, nickname:version, or group:artifact:version.
        reference: String,
    },
    /// List connector versions with cached models in the local Mewl database.
    #[command(after_help = "Examples:\n  mewl connectors\n  mewl connectors salesforce --json")]
    Connectors {
        /// Filter by name, namespace prefix, or Maven coordinate.
        query: Option<String>,
        /// Print the inventory as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Upgrade locally known connector models to the latest published releases.
    #[command(after_help = "Examples:\n  mewl upgrade connectors\n  mewl upgrade connectors salesforce")]
    Upgrade {
        #[command(subcommand)]
        command: UpgradeCommand,
    },
    /// Check an API contract or Mule application against project and Exchange rules.
    #[command(after_help = "Examples:\n  mewl check --file .mewl/api-checks.yaml --json\n  mewl check ./apps --json")]
    Check {
        /// Recursively check applications and policies in this folder.
        #[arg(conflicts_with_all = ["file", "spec"])]
        folder: Option<PathBuf>,
        /// YAML policy containing the API path and per-rule toggles. Defaults to .mewl/api-checks.yaml.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Override the API entry file specified in the policy.
        #[arg(long)]
        spec: Option<PathBuf>,
        /// Print the per-rule results as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Start with YAML in a new directory or export an existing Mule project.
    #[command(name = ".")]
    #[command(after_help = "Examples:\n  mewl . -n order-api -c -i --codex\n  mewl . --claude")]
    Init {
        /// Set the name of a new application and derive its file names.
        #[arg(short = 'n', long, alias = "projectName", conflicts_with = "projects")]
        name: Option<String>,
        /// Repeat for each project. Format: "NAME[=PATH] with CONNECTOR[,CONNECTOR...]"
        #[arg(short = 'p', long = "project", value_name = "PROJECT")]
        projects: Vec<String>,
        /// Add configuration files for the project's environments.
        #[arg(short = 'c', long)]
        with_config: bool,
        /// Append connector nicknames or pinned coordinates.
        #[arg(short = 'd', long, value_delimiter = ',')]
        with_deps: Vec<String>,
        /// Include an APIKit router and API specification.
        #[arg(long, value_enum, ignore_case = true)]
        with_api: Option<project::ApiKind>,
        #[command(flatten)]
        agent_setup: project::AgentSetup,
        /// Install declared dependencies after initialization.
        #[arg(short = 'i', long = "install")]
        install_dependencies: bool,
        #[arg(short = 'o', long, default_value = ".")]
        output: PathBuf,
    },
    /// Show effective project authoring and initialization defaults.
    #[command(after_help = "Example: mewl defaults --project .")]
    Defaults {
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },
    /// Remove this binary or an explicitly selected older prebuilt binary.
    #[command(after_help = "Example: mewl uninstall /path/to/old/mewl")]
    Uninstall { binary: Option<PathBuf> },
    /// Update the standalone CLI to the latest stable release.
    Update {
        /// Report whether a newer stable release is available without installing it.
        #[arg(long)]
        check: bool,
    },
    /// Install project dependencies or add connectors and install them.
    #[command(visible_alias = "i")]
    #[command(after_help = "Examples:\n  mewl install\n  mewl install http:1.10.3,vm --file order-api.mewl\n  mewl install --project legacy-app\n  mewl install --cache-only http:1.10.3")]
    Install {
        /// Application file, Maven project directory, or comma-separated connectors.
        input: Option<String>,
        /// Application to update when adding connectors.
        #[arg(long, conflicts_with_all = ["project", "cache_only"])]
        file: Option<PathBuf>,
        /// Cache dependencies directly from a Maven project POM.
        #[arg(long, conflicts_with_all = ["input", "stdin", "cache_only"])]
        project: Option<PathBuf>,
        /// Cache exact connector versions without editing a project.
        #[arg(long, requires = "input", conflicts_with = "stdin")]
        cache_only: bool,
        /// Cache connector models from standard input without writing a POM.
        #[arg(long)]
        stdin: bool,
    },
    /// Add missing property references to common.yaml.
    #[command(after_help = "Example: mewl sync-properties order-api.mewl")]
    SyncProperties { input: Option<PathBuf> },
    /// Save or update a connector nickname for an exact Maven coordinate.
    #[command(after_help = "Example: mewl remember my-http org.mule.connectors:mule-http-connector:1.10.3")]
    Remember { nickname: String, coordinate: String },
    /// List saved connector nicknames and their Maven coordinates.
    #[command(after_help = "Example: mewl nicknames --json")]
    Nicknames {
        #[arg(long)]
        json: bool,
    },
    /// Remove a saved connector nickname.
    #[command(after_help = "Example: mewl forget my-http")]
    Forget { nickname: String },
    /// List or inspect components from locally cached connector models.
    #[command(after_help = "Examples:\n  mewl model --file salesforce-sapi.mewl --module salesforce --search timestamp\n  mewl model --file salesforce-sapi.mewl --component salesforce:sfdc-config --child salesforce:basic-connection --parameters")]
    Model(reference::ModelArgs),
    /// Read the bundled Mewl syntax guide or a specific topic.
    #[command(after_help = "Examples:\n  mewl syntax\n  mewl syntax on_error")]
    Syntax { topic: Option<String> },
    /// Convert existing Mule XML to editable structural YAML.
    #[command(after_help = "Example: mewl reverse . --output snapshots/backup.mewl")]
    Reverse {
        project: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore structural YAML to a new project.
    #[command(after_help = "Example: mewl restore . snapshots/backup.mewl --output restored")]
    Restore {
        project: PathBuf,
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Inspect a local connector JAR.
    #[command(after_help = "Example: mewl inspect connector.jar --cache .mewl/cache")]
    Inspect {
        jar: PathBuf,
        #[arg(long, default_value = ".mewl/cache")]
        cache: PathBuf,
    },
    /// Validate YAML against the cached connector models.
    #[command(after_help = "Examples:\n  mewl validate order-api.mewl --json\n  mewl validate ./apps --json")]
    Validate {
        /// A Mewl application file or a folder containing applications.
        input: Option<PathBuf>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        stdin: bool,
    },
    /// Generate Mule project files in the current directory.
    #[command(after_help = "Examples:\n  mewl generate order-api.mewl\n  mewl generate ./apps --dry-run --json")]
    Generate {
        #[command(subcommand)]
        command: Option<GenerateCommand>,
        /// A Mewl application file or a folder to generate in place.
        input: Option<PathBuf>,
        /// Repeat for each initialized project. Format: NAME[=PATH]
        #[arg(long = "project", value_name = "PROJECT", conflicts_with_all = ["input", "prepared"])]
        projects: Vec<String>,
        #[arg(long)]
        prepared: Option<PathBuf>,
        #[arg(long, default_value = ".")]
        output: PathBuf,
        /// Write or preview only pom.xml.
        #[arg(long, conflicts_with_all = ["projects", "prepared", "allow_xml_drift"])]
        pom_only: bool,
        /// Compute and report changes without writing project files or installing dependencies.
        #[arg(long)]
        dry_run: bool,
        /// Print the dry-run file changes as JSON.
        #[arg(long, requires = "dry_run")]
        json: bool,
        /// Overwrite managed XML that has changed since the last generation.
        #[arg(long)]
        allow_xml_drift: bool,
    },
}

#[derive(Subcommand)]
enum UpgradeCommand {
    /// Refresh connector models known to the local cache and saved nicknames.
    Connectors {
        /// Filter by prefix, nickname, or Maven coordinate.
        query: Option<String>,
    },
}

#[derive(Subcommand)]
enum GenerateCommand {
    /// Experimental. Generate MUnit tests from existing Mule flows.
    #[command(after_help = "Example: mewl generate tests --file orders.tests.mewl --postman")]
    Tests(munit::TestArgs),
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    group: String,
    artifact: String,
    version: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Module {
    namespace: String,
    schema: String,
    #[serde(default)]
    dependency: Option<Dependency>,
    #[serde(default)]
    artifact_sha256: Option<String>,
    components: Map<Rule>,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
enum Role {
    Config,
    Source,
    Processor,
    Child,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    role: Role,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
    #[serde(default)]
    children: Vec<String>,
    #[serde(default)]
    required_children: Vec<String>,
    #[serde(default)]
    parameters: Map<Parameter>,
    #[serde(default)]
    children_by_element: Map<Rule>,
    #[serde(default)]
    allowed_config_types: Vec<String>,
    #[serde(default)]
    allows_text: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct Parameter {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    choices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default)]
    literal_only: bool,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    value_type: Option<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    modules: Map<Module>,
}
impl Registry {
    fn alias_modules(&self, dependencies: &[DeclaredDependency]) -> BTreeSet<&str> {
        self.modules.iter().filter(|(_, module)| {
            dependencies.is_empty() || module.dependency.as_ref().is_none_or(|identity| {
                dependencies.iter().any(|dependency| {
                    dependency.group == identity.group && dependency.artifact == identity.artifact
                        && dependency.version == identity.version
                })
            })
        }).map(|(prefix, _)| prefix.as_str()).collect()
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Documentation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

impl Documentation {
    fn is_empty(&self) -> bool {
        self.name.is_none() && self.id.is_none()
    }
}

#[derive(Debug, Clone)]
struct Node {
    component: String,
    file_name: Option<String>,
    description: Option<String>,
    documentation: Documentation,
    attrs: Map<String>,
    children: Vec<Node>,
    text: Option<String>,
}

impl Serialize for Node {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        let folded = authoring::fold(self);
        if let Some((name, body)) = &folded {
            map.serialize_entry(name, body)?;
        } else {
            map.serialize_entry(self.component.strip_prefix("core:").unwrap_or(&self.component), &self.attrs)?;
        }
        if let Some(name) = &self.file_name {
            map.serialize_entry("fileName", name)?;
        }
        if let Some(description) = &self.description {
            map.serialize_entry("description", description)?;
        }
        if let Some(display) = &self.documentation.name {
            map.serialize_entry("display", display)?;
        }
        if let Some(id) = &self.documentation.id {
            map.serialize_entry("documentation", &Documentation { name: None, id: Some(id.clone()) })?;
        }
        if folded.is_none() && !self.children.is_empty() {
            map.serialize_entry("children", &self.children)?;
        }
        if let Some(text) = &self.text {
            map.serialize_entry("text", text)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, Visitor};

        struct Shorthand;
        impl<'de> Visitor<'de> for Shorthand {
            type Value = Node;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a shorthand component map, for example logger: { message: Hello }")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
                let component: String = map.next_key()?.ok_or_else(|| Error::custom("Expected a component key"))?;
                if matches!(component.as_str(), "component" | "parameters" | "attrs" | "children" | "text" | "description" | "display" | "documentation" | "fileName") {
                    return Err(Error::custom("Start with the component name as the key, for example logger: { message: Hello }"));
                }
                let body = map.next_value::<Option<Map<serde_yaml::Value>>>()?.unwrap_or_default();
                let mut node = authoring::lower(component, body).map_err(Error::custom)?;
                let mut seen = BTreeSet::new();
                let mut display = None;
                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(Error::custom(format!("Duplicate component property {key}")));
                    }
                    match key.as_str() {
                        "fileName" => node.file_name = map.next_value()?,
                        "description" => node.description = map.next_value()?,
                        "display" => display = map.next_value()?,
                        "documentation" => node.documentation = map.next_value()?,
                        "children" if node.children.is_empty() => node.children = map.next_value()?,
                        "children" => return Err(Error::custom("Use shorthand fields or children on this component, not both")),
                        "text" => node.text = map.next_value()?,
                        _ => return Err(Error::unknown_field(&key, &["fileName", "description", "display", "documentation", "children", "text"])),
                    }
                }
                node.documentation.name = display.or(node.documentation.name);
                Ok(node)
            }
        }
        deserializer.deserialize_map(Shorthand)
    }
}

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum FlowKind {
    #[default]
    #[serde(alias = "private")]
    Flow,
    Subflow,
}
impl FlowKind {
    fn is_flow(&self) -> bool {
        *self == Self::Flow
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Flow {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Documentation::is_empty")]
    documentation: Documentation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    #[serde(default, skip_serializing_if = "FlowKind::is_flow")]
    kind: FlowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<Node>,
    steps: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    on_error: Vec<Handler>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on_error_ref: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Handler {
    strategy: HandlerStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Documentation::is_empty")]
    documentation: Documentation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    error_type: String,
    steps: Vec<Node>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum HandlerStrategy {
    Continue,
    Propagate,
}

impl HandlerStrategy {
    fn xml_tag(&self) -> &'static str {
        match self {
            Self::Continue => "on-error-continue",
            Self::Propagate => "on-error-propagate",
        }
    }

    fn from_xml_tag(tag: &str) -> Option<Self> {
        match tag {
            "on-error-continue" => Some(Self::Continue),
            "on-error-propagate" => Some(Self::Propagate),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FlowFile {
    #[serde(rename = "fileName")]
    name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    configs: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flows: Vec<Flow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "DependencyInput")]
struct DeclaredDependency {
    group: String,
    artifact: String,
    version: String,
    classifier: Option<String>,
    packaging: Option<String>,
    scope: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum DependencyInput {
    Coordinate(String),
    Detailed {
        group: String,
        artifact: String,
        version: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        classifier: Option<String>,
        #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
        packaging: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(try_from = "DependencyInput", untagged)]
enum DependencyReference {
    Pinned(DeclaredDependency),
    Nickname(String),
}

impl TryFrom<DependencyInput> for DependencyReference {
    type Error = String;

    fn try_from(input: DependencyInput) -> std::result::Result<Self, Self::Error> {
        if let DependencyInput::Coordinate(name) = &input {
            if name.matches(':').count() < 2 {
                if name.trim().is_empty() {
                    return Err("Expected a connector name or Maven coordinate".into());
                }
                if let Some((nickname, version)) = name.split_once(':') {
                    if nickname.trim().is_empty() || !pinned_version(version) {
                        return Err(format!("Expected nickname:version, got {name:?}"));
                    }
                }
                return Ok(Self::Nickname(name.clone()));
            }
        }
        DeclaredDependency::try_from(input).map(Self::Pinned)
    }
}

impl DependencyReference {
    fn pinned(&self) -> Option<&DeclaredDependency> {
        match self {
            Self::Pinned(dependency) => Some(dependency),
            Self::Nickname(_) => None,
        }
    }
}

fn pinned_coordinate_part(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn pinned_version(value: &str) -> bool {
    pinned_coordinate_part(value)
        && !["LATEST", "RELEASE"].iter().any(|alias| alias.eq_ignore_ascii_case(value))
}

impl Serialize for DeclaredDependency {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if self.classifier.as_deref() == Some("mule-plugin")
            && self.packaging.is_none()
            && self.scope.is_none()
            && pinned_coordinate_part(&self.group)
            && pinned_coordinate_part(&self.artifact)
            && pinned_version(&self.version)
        {
            return serializer.serialize_str(&format!("{}:{}:{}", self.group, self.artifact, self.version));
        }
        DependencyInput::Detailed {
            group: self.group.clone(),
            artifact: self.artifact.clone(),
            version: self.version.clone(),
            classifier: self.classifier.clone(),
            packaging: self.packaging.clone(),
            scope: self.scope.clone(),
        }.serialize(serializer)
    }
}

impl TryFrom<DependencyInput> for DeclaredDependency {
    type Error = String;

    fn try_from(input: DependencyInput) -> std::result::Result<Self, Self::Error> {
        match input {
            DependencyInput::Coordinate(coordinate) => {
                let pieces = coordinate.split(':').collect::<Vec<_>>();
                let [group, artifact, version] = pieces.as_slice() else {
                    return Err(format!(
                        "Expected group:artifact:version, got {coordinate:?}"
                    ));
                };
                if !pinned_coordinate_part(group)
                    || !pinned_coordinate_part(artifact)
                    || !pinned_version(version)
                {
                    return Err(format!(
                        "Expected a pinned Maven coordinate, got {coordinate:?}"
                    ));
                }
                Ok(Self {
                    group: (*group).into(),
                    artifact: (*artifact).into(),
                    version: (*version).into(),
                    classifier: Some("mule-plugin".into()),
                    packaging: None,
                    scope: None,
                })
            }
            DependencyInput::Detailed {
                group,
                artifact,
                version,
                classifier,
                packaging,
                scope,
            } => Ok(Self {
                group,
                artifact,
                version,
                classifier,
                packaging,
                scope,
            }),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default, rename = "fileName", skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    components: Vec<Node>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Configs {
    Grouped(ConfigFile),
    Legacy(Vec<Node>),
}

impl<'de> Deserialize<'de> for Configs {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{value::{MapAccessDeserializer, SeqAccessDeserializer}, MapAccess, SeqAccess, Visitor};
        use std::fmt;

        struct ConfigsVisitor;

        impl<'de> Visitor<'de> for ConfigsVisitor {
            type Value = Configs;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a configs mapping with a components list, or a list of configuration components")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Configs, A::Error> {
                ConfigFile::deserialize(MapAccessDeserializer::new(map)).map(Configs::Grouped)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Configs, A::Error> {
                Vec::<Node>::deserialize(SeqAccessDeserializer::new(seq)).map(Configs::Legacy)
            }
        }

        deserializer.deserialize_any(ConfigsVisitor)
    }
}

impl Default for Configs {
    fn default() -> Self {
        Self::Grouped(ConfigFile { name: None, components: Vec::new() })
    }
}

impl Configs {
    fn components(&self) -> &[Node] {
        match self {
            Self::Grouped(file) => &file.components,
            Self::Legacy(components) => components,
        }
    }

    fn is_empty(&self) -> bool {
        self.components().is_empty()
    }

    fn file_name<'a>(&'a self, node: &'a Node) -> &'a str {
        match self {
            Self::Grouped(file) => file.name.as_deref(),
            Self::Legacy(_) => node.file_name.as_deref(),
        }.unwrap_or("global.xml")
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct App {
    #[serde(default = "default_format_version", skip_serializing_if = "is_default_format_version")]
    format_version: u32,
    name: String,
    group: String,
    version: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    api: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<DependencyReference>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    project_files: Map<portable::File>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_files_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Configs::is_empty")]
    configs: Configs,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<FlowFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flows: Vec<Flow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    properties: Vec<String>,
}

fn token(s: &str) -> bool {
    let mut cs = s.chars();
    matches!(cs.next(),Some(c) if c.is_ascii_alphabetic() || c=='_')
        && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}
fn xml_name(s: &str) -> Result<()> {
    ensure!(token(s), "Invalid XML name: {s}");
    Ok(())
}
fn esc(s: &str) -> Result<String> {
    ensure!(
        s.chars().all(|c| matches!(c, '\t' | '\n' | '\r')
            || ('\u{20}'..='\u{d7ff}').contains(&c)
            || ('\u{e000}'..='\u{fffd}').contains(&c)
            || ('\u{10000}'..='\u{10ffff}').contains(&c)),
        "Invalid XML character"
    );
    Ok(s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\t', "&#9;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;"))
}
fn attrs(m: &Map<String>) -> Result<String> {
    let mut out = String::new();
    for (k, v) in m {
        xml_name(k)?;
        out.push_str(&format!(" {k}=\"{}\"", esc(v)?));
    }
    Ok(out)
}
fn load<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    serde_yaml::from_slice(&fs::read(path)?)
        .with_context(|| format!("Invalid YAML: {}", path.display()))
}
fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn split(s: &str) -> Result<(&str, &str)> {
    let (p, n) = s
        .split_once(':')
        .ok_or_else(|| anyhow!("Component must be prefix:element: {s}"))?;
    xml_name(p)?;
    xml_name(n)?;
    Ok((p, n))
}
fn rule<'a>(reg: &'a Registry, id: &str) -> Result<&'a Rule> {
    let (p, n) = split(id)?;
    reg.modules
        .get(p)
        .and_then(|m| m.components.get(n))
        .ok_or_else(|| anyhow!("Unknown component: {id}"))
}
fn is_default_format_version(version: &u32) -> bool {
    *version == default_format_version()
}

fn default_format_version() -> u32 {
    1
}

fn documentation_attrs(
    description: Option<&str>,
    documentation: &Documentation,
    default_name: Option<&str>,
    used: &mut BTreeSet<String>,
) -> Result<String> {
    let mut attrs = String::new();
    for (key, value) in [
        ("description", description),
        ("name", default_name.or(documentation.name.as_deref())),
        ("id", documentation.id.as_deref()),
    ] {
        if let Some(value) = value {
            used.insert("doc".into());
            attrs.push_str(&format!(" doc:{key}=\"{}\"", esc(value)?));
        }
    }
    Ok(attrs)
}

fn step_label(node: &Node) -> Option<String> {
    match node.component.as_str() {
        "core:flow-ref" | "flow-ref" => {
            let target = node.attrs.get("name")
                .filter(|name| !name.is_empty() && !name.contains("#[") && !name.contains("${"));
            Some(match target {
                Some(name) => format!("Call {}", name.replace(['-', '_'], " ")),
                None => "Flow Reference".into(),
            })
        }
        "ee:transform" => {
            let mut outputs = Vec::new();
            for output in node.children.iter().flat_map(|child| &child.children) {
                match output.component.as_str() {
                    "ee:set-payload" => outputs.push("payload"),
                    "ee:set-attributes" => outputs.push("attributes"),
                    "ee:set-variable" => {
                        if let Some(name) = output.attrs.get("variableName") {
                            outputs.push(name);
                        }
                    }
                    _ => {}
                }
            }
            Some(match outputs.len() {
                0 => "Transform Message".into(),
                1..=3 => format!("Transform {}", outputs.join(", ")),
                count => format!("Transform {}, {} and {} more", outputs[0], outputs[1], count - 2),
            })
        }
        _ => None,
    }
}

fn node_xml(n: &Node, used: &mut BTreeSet<String>, label_steps: bool, renamed_flows: &Map<String>) -> Result<String> {
    let (prefix, element) = split(&n.component)?;
    used.insert(prefix.to_owned());
    let tag = if prefix == "core" {
        element
    } else {
        &n.component
    };
    let fallback = if label_steps && n.documentation.name.is_none() {
        step_label(n)
    } else {
        None
    };
    let reference_field = match n.component.as_str() {
        "flow-ref" | "core:flow-ref" => Some("name"),
        "apikit:flow-mapping" => Some("flow-ref"),
        "api-gateway:autodiscovery" => Some("flowRef"),
        _ => None,
    };
    let mut rewritten = None;
    if let Some(key) = reference_field {
        if let Some(name) = n.attrs.get(key).and_then(|name| renamed_flows.get(name)) {
            let mut updated = n.attrs.clone();
            updated.insert(key.into(), name.clone());
            rewritten = Some(updated);
        }
    }
    let attributes = attrs(rewritten.as_ref().unwrap_or(&n.attrs))? + &documentation_attrs(
        n.description.as_deref(), &n.documentation, fallback.as_deref(), used,
    )?;
    if let Some(text) = &n.text {
        return Ok(format!("<{tag}{attributes}>{}</{tag}>\n", esc(text)?));
    }
    if n.children.is_empty() {
        return Ok(format!("<{tag}{attributes}/>\n"));
    }
    let mut nested = String::new();
    for child in &n.children {
        nested.push_str(&node_xml(child, used, label_steps, renamed_flows)?);
    }
    Ok(format!("<{tag}{attributes}>\n{nested}</{tag}>\n"))
}
fn doc(body: &str, used: &BTreeSet<String>, reg: &Registry) -> Result<String> {
    let mut ns = format!("xmlns=\"{CORE}\" xmlns:xsi=\"{XSI}\"");
    let mut loc = format!("{CORE} {CORE}/current/mule.xsd");
    for p in used {
        if p == "core" {
            continue;
        }
        if p == "doc" {
            ns.push_str(&format!(" xmlns:doc=\"{DOC}\""));
            continue;
        }
        xml_name(p)?;
        ensure!(p != "xsi" && p != "xml" && p != "xmlns", "Reserved prefix");
        let m = reg.modules.get(p).context("Missing module")?;
        ns.push_str(&format!(" xmlns:{p}=\"{}\"", esc(&m.namespace)?));
        loc.push_str(&format!(" {} {}", m.namespace, m.schema));
    }
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mule {ns} xsi:schemaLocation=\"{}\">\n{body}</mule>\n",esc(&loc)?))
}
fn safe_resource_name(name: &str) -> Result<()> {
    ensure!(!name.contains(['\\', ':']), "Unsafe resource path: {name}");
    project::safe_relative(Path::new(name))
}

fn local_resource(base: &Path, name: &str) -> Result<Vec<u8>> {
    find_local_resource(base, name)?.with_context(|| format!(
        "Resource {name} was not found in .mewl/ or the Maven project's src/main/resources/"
    ))
}

fn find_local_resource(base: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    safe_resource_name(name)?;
    let rel = Path::new(name);
    let base = std::path::absolute(base)?;
    let maven_resources = base
        .ancestors()
        .find(|directory| directory.join("pom.xml").is_file())
        .map(|directory| directory.join("src/main/resources"));
    for root in std::iter::once(base.join(portable::DEFAULT_DIRECTORY))
        .chain(maven_resources)
        .chain([base.join("resources"), base.join("src/main/resources")])
    {
        if let Some(bytes) = read_resource(&root, rel)? {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

fn read_resource(root: &Path, rel: &Path) -> Result<Option<Vec<u8>>> {
    let file = match root.join(rel).canonicalize() {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        file.starts_with(root.canonicalize()?),
        "Resource escaped root: {}", rel.display()
    );
    fs::read(&file).map(Some).with_context(|| format!("Cannot read resource {}", file.display()))
}
impl Node {
    fn is_regular_properties(&self) -> bool {
        matches!(self.component.as_str(), "core:configuration-properties" | "configuration-properties")
    }

    fn is_secure_properties(&self) -> bool {
        matches!(self.component.as_str(), "secure-properties:config" | "ee:secure-configuration-properties")
    }

    fn property_file(&self) -> Option<&str> {
        (self.is_regular_properties() || self.is_secure_properties())
            .then(|| self.attrs.get("file").map(String::as_str)).flatten()
    }

    fn file_resource(&self) -> Option<(&str, &str)> {
        let key = if self.is_regular_properties() || self.is_secure_properties() {
            "file"
        } else if self.component.starts_with("ee:") {
            "resource"
        } else if self.component == "apikit:config" {
            if self.attrs.contains_key("api") { "api" } else { "raml" }
        } else {
            return None;
        };
        let value = self.attrs.get(key)?;
        (!value.contains("${") && !value.starts_with("#[") && !value.starts_with("resource::"))
            .then_some((key, value))
    }
}

impl App {
    fn resolve_dependencies(&mut self) -> Result<()> {
        for dependency in &mut self.dependencies {
            if let DependencyReference::Nickname(name) = dependency {
                if let Some(resolved) = models::resolve_reference(name)? {
                    *dependency = DependencyReference::Pinned(resolved);
                }
            }
        }
        Ok(())
    }

    fn pinned_dependencies(&self) -> Vec<DeclaredDependency> {
        self.dependencies.iter().filter_map(DependencyReference::pinned).cloned().collect()
    }

    fn require_pinned_dependencies(&self) -> Result<()> {
        let unresolved: Vec<_> = self.dependencies.iter().filter_map(|dependency| match dependency {
            DependencyReference::Nickname(name) => Some(name.as_str()),
            _ => None,
        }).collect();
        ensure!(unresolved.is_empty(), "Couldn't find connector references: {}. Replace each name with group:artifact:version.", unresolved.join(", "));
        Ok(())
    }

    fn assets(&self, base: &Path) -> Result<Map<Vec<u8>>> {
        portable::load(base, self.project_files_dir.as_deref(), &self.project_files)
    }

    fn configuration_nodes(&self) -> impl Iterator<Item = &Node> {
        self.configs.components().iter().chain(self.files.iter().flat_map(|file| &file.configs))
    }

    fn resource_names(&self) -> BTreeSet<&str> {
        fn collect<'a>(node: &'a Node, names: &mut BTreeSet<&'a str>) {
            if let Some((_, resource)) = node.file_resource() {
                names.insert(resource);
            }
            for child in &node.children {
                collect(child, names);
            }
        }

        let mut names = self.resources.iter().chain(&self.properties).map(String::as_str).collect();
        for node in self.configuration_nodes() {
            collect(node, &mut names);
        }
        for flow in self.flow_files().flat_map(|(_, flows)| flows) {
            let handler_steps = flow.on_error.iter().flat_map(|handler| &handler.steps);
            for node in flow.source.iter().chain(&flow.steps).chain(handler_steps) {
                collect(node, &mut names);
            }
        }
        names
    }

    fn flow_files(&self) -> impl Iterator<Item = (&str, &[Flow])> {
        std::iter::once(("application.xml", self.flows.as_slice()))
            .filter(|(_, flows)| !flows.is_empty())
            .chain(
                self.files
                    .iter()
                    .map(|file| (file.name.as_str(), file.flows.as_slice())),
            )
    }
}

fn valid_xml_file(name: &str) -> bool {
    name.ends_with(".xml")
        && name.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

fn compile_validated(a: &App, r: &Registry, base: &Path) -> Result<Map<Vec<u8>>> {
    let mut files = a.assets(base)?;
    for resource in a.resource_names() {
        safe_resource_name(resource)?;
        let name = format!("src/main/resources/{resource}");
        if let std::collections::btree_map::Entry::Vacant(entry) = files.entry(name) {
            entry.insert(local_resource(base, resource)?);
        }
    }
    project::add_authored_api_files(base, a, &mut files)?;
    properties::copy_environment_files(a, base, None, &mut files)?;
    render_application(a, r, files, true)
}

fn render_application(a: &App, r: &Registry, mut files: Map<Vec<u8>>, label_steps: bool) -> Result<Map<Vec<u8>>> {
    xml_name(&a.name)?;
    let mut config_names = BTreeSet::new();
    for c in a.configuration_nodes() {
        let Some(name) = c.attrs.get("name") else { continue };
        xml_name(name)?;
        ensure!(
            config_names.insert(name.clone()),
            "Duplicate configuration {name}"
        );
    }
    let renamed_flows = if label_steps { apikit_lint::renamed_flows(a)? } else { Map::new() };
    let mut configs: Map<(String, BTreeSet<String>)> = Map::new();
    for config in a.configs.components() {
        let (body, modules) = configs.entry(a.configs.file_name(config).into()).or_default();
        body.push_str(&node_xml(config, modules, label_steps, &renamed_flows)?);
    }
    for file in &a.files {
        for config in &file.configs {
            let (body, modules) = configs.entry(file.name.clone()).or_default();
            body.push_str(&node_xml(config, modules, label_steps, &renamed_flows)?);
        }
    }
    for (name, flows) in a.flow_files() {
        let (mut body, mut used) = configs.remove(name).unwrap_or_default();
        for f in flows {
            ensure!(!f.name.trim().is_empty(), "Flow name must not be empty");
            let tag = if f.kind == FlowKind::Subflow {
                "sub-flow"
            } else {
                "flow"
            };
            let description =
                documentation_attrs(f.description.as_deref(), &f.documentation, f.display.as_deref(), &mut used)?;
            body.push_str(&format!(
                "<{tag} name=\"{}\"{description}>\n",
                esc(renamed_flows.get(&f.name).unwrap_or(&f.name))?
            ));
            if let Some(n) = &f.source {
                body.push_str(&node_xml(n, &mut used, label_steps, &renamed_flows)?);
            }
            for n in &f.steps {
                body.push_str(&node_xml(n, &mut used, label_steps, &renamed_flows)?);
            }
            if let Some(reference) = &f.on_error_ref {
                body.push_str(&format!("<error-handler ref=\"{}\"/>\n", esc(reference)?));
            } else if !f.on_error.is_empty() {
                body.push_str("<error-handler>\n");
                for h in &f.on_error {
                    let tag = h.strategy.xml_tag();
                    ensure!(!h.steps.is_empty(), "Empty error handler");
                    let description =
                        documentation_attrs(h.description.as_deref(), &h.documentation, h.display.as_deref(), &mut used)?;
                    body.push_str(&format!(
                        "<{tag} type=\"{}\"{description}>\n",
                        esc(&h.error_type)?
                    ));
                    for n in &h.steps {
                        body.push_str(&node_xml(n, &mut used, label_steps, &renamed_flows)?);
                    }
                    body.push_str(&format!("</{tag}>\n"));
                }
                body.push_str("</error-handler>\n");
            }
            body.push_str(&format!("</{tag}>\n"));
        }
        files.insert(
            format!("src/main/mule/{name}"),
            doc(&body, &used, r)?.into_bytes(),
        );
    }
    for (name, (body, modules)) in configs {
        files.insert(format!("src/main/mule/{name}"), doc(&body, &modules, r)?.into_bytes());
    }
    for (name, bytes) in &files {
        if project::mule_xml(name) {
            roxmltree::Document::parse(std::str::from_utf8(bytes)?)
                .with_context(|| format!("XML output {name}"))?;
        }
    }
    Ok(files)
}

fn starter_pom(app: &App, registry: &Registry, files: &Map<Vec<u8>>) -> Result<String> {
    let mut modules = BTreeSet::new();
    for (name, contents) in files {
        if !name.starts_with("src/main/mule/") {
            continue;
        }
        let xml = roxmltree::Document::parse(std::str::from_utf8(contents)?)?;
        modules.extend(
            xml.root_element()
                .namespaces()
                .filter_map(|ns| ns.name())
                .map(str::to_owned),
        );
    }
    let selected = modules.iter().filter_map(|prefix| {
        let dependency = registry.modules.get(prefix)?.dependency.as_ref()?;
        Some(DeclaredDependency {
            group: dependency.group.clone(),
            artifact: dependency.artifact.clone(),
            version: dependency.version.clone(),
            classifier: Some("mule-plugin".into()),
            packaging: None,
            scope: None,
        })
    });
    let dependencies = if app.dependencies.is_empty() {
        selected.collect::<Vec<_>>()
    } else {
        app.pinned_dependencies()
    };
    render_pom(app, &dependencies, project::STARTER_RUNTIME, "4.10.4")
}

fn render_pom(
    app: &App,
    declarations: &[DeclaredDependency],
    runtime: &str,
    plugin: &str,
) -> Result<String> {
    let mut dependencies = String::new();
    let mut coordinates = BTreeSet::new();
    for dependency in declarations {
        ensure!(
            coordinates.insert((
                &dependency.group,
                &dependency.artifact,
                dependency.packaging.as_deref().unwrap_or("jar"),
                &dependency.classifier
            )),
            "Duplicate Maven dependency {}:{}",
            dependency.group,
            dependency.artifact
        );
        dependencies.push_str(&format!(
            "    <dependency>\n      <groupId>{}</groupId>\n      <artifactId>{}</artifactId>\n      <version>{}</version>\n",
            esc(&dependency.group)?, esc(&dependency.artifact)?, esc(&dependency.version)?
        ));
        for (tag, value) in [
            ("type", &dependency.packaging),
            ("classifier", &dependency.classifier),
            ("scope", &dependency.scope),
        ] {
            if let Some(value) = value {
                dependencies.push_str(&format!("      <{tag}>{}</{tag}>\n", esc(value)?));
            }
        }
        dependencies.push_str("    </dependency>\n");
    }
    let api_repository = if declarations.iter().any(|dependency| {
        dependency.group == "org.mule.modules" && dependency.artifact == "mule-apikit-module"
    }) {
        format!(r#"    <repository>
      <id>mule-public</id>
      <url>{}</url>
    </repository>
"#, project::APIKIT_REPOSITORY)
    } else {
        String::new()
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0"
         xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
         xsi:schemaLocation="http://maven.apache.org/POM/4.0.0 https://maven.apache.org/xsd/maven-4.0.0.xsd">
  <modelVersion>4.0.0</modelVersion>
  <groupId>{group}</groupId>
  <artifactId>{name}</artifactId>
  <version>{version}</version>
  <packaging>mule-application</packaging>
  <name>{name}</name>

  <properties>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
    <project.reporting.outputEncoding>UTF-8</project.reporting.outputEncoding>
    <mule.maven.plugin.version>{plugin}</mule.maven.plugin.version>
    <mule.runtime.version>{runtime}</mule.runtime.version>
  </properties>

  <build>
    <plugins>
      <plugin>
        <groupId>org.apache.maven.plugins</groupId>
        <artifactId>maven-clean-plugin</artifactId>
        <version>3.1.0</version>
      </plugin>
      <plugin>
        <groupId>org.mule.tools.maven</groupId>
        <artifactId>mule-maven-plugin</artifactId>
        <version>${{mule.maven.plugin.version}}</version>
        <extensions>true</extensions>
        <configuration>
          <runtimeVersion>${{mule.runtime.version}}</runtimeVersion>
          <classifier>mule-application</classifier>
        </configuration>
      </plugin>
    </plugins>
  </build>

  <repositories>
    <repository>
      <id>anypoint-exchange</id>
      <name>Anypoint Exchange</name>
      <url>https://maven.anypoint.mulesoft.com/api/v3/maven</url>
      <layout>default</layout>
    </repository>
    <repository>
      <id>mule-releases</id>
      <name>MuleSoft Releases Repository</name>
      <url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url>
      <layout>default</layout>
    </repository>
{api_repository}  </repositories>

  <pluginRepositories>
    <pluginRepository>
      <id>mule-releases</id>
      <name>MuleSoft Releases Repository</name>
      <url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url>
      <layout>default</layout>
      <snapshots>
        <enabled>false</enabled>
      </snapshots>
    </pluginRepository>
  </pluginRepositories>

  <dependencies>
{dependencies}  </dependencies>
</project>
"#,
        group = esc(&app.group)?,
        name = esc(&app.name)?,
        version = esc(&app.version)?,
        runtime = esc(runtime)?,
        plugin = esc(plugin)?,
    ))
}

fn read_jar(path: &Path) -> Result<(String, Map<Vec<u8>>)> {
    ensure!(
        fs::metadata(path)?.len() <= 256 * 1024 * 1024,
        "JAR exceeds 256 MiB"
    );
    let bytes = fs::read(path)?;
    let hash = digest(&bytes);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut entries = Map::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i)?;
        let name = f.name().to_owned();
        let lname = name.to_ascii_lowercase();
        let relevant = lname.ends_with(".xsd")
            || (lname.ends_with(".json")
                && (lname.contains("extension")
                    || lname.contains("mule-artifact")
                    || lname.contains("classloader-model")));
        if !f.is_file() || !relevant {
            continue;
        }
        ensure!(f.size() <= 8 * 1024 * 1024, "Metadata entry exceeds limit");
        let mut b = Vec::new();
        (&mut f).take(8 * 1024 * 1024 + 1).read_to_end(&mut b)?;
        ensure!(b.len() <= 8 * 1024 * 1024, "Metadata entry exceeds limit");
        total += b.len() as u64;
        ensure!(
            total <= 32 * 1024 * 1024,
            "Metadata exceeds aggregate limit"
        );
        ensure!(
            entries.insert(name, b).is_none(),
            "Duplicate metadata entry"
        );
    }
    Ok((hash, entries))
}
fn inspect(jar: &Path, cache: &Path) -> Result<()> {
    let (hash, entries) = read_jar(jar)?;
    let mut report = Vec::new();
    let extension_model_loader = entries
        .get("META-INF/mule-artifact/mule-artifact.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .and_then(|descriptor| descriptor.get("extensionModelLoaderDescriptor").cloned());
    let raw_dir = cache.join(&hash);
    fs::create_dir_all(&raw_dir)?;
    for (name, b) in &entries {
        let entry_hash = digest(b);
        fs::write(raw_dir.join(&entry_hash), b)?;
        let mut record = serde_json::json!({"entry":name,"sha256":entry_hash,"bytes":b.len()});
        if name.ends_with(".xsd") {
            if let Ok(s) = std::str::from_utf8(b) {
                if let Ok(d) = roxmltree::Document::parse(s) {
                    let r = d.root_element();
                    record["namespace"] = serde_json::json!(r.attribute("targetNamespace"));
                    record["global_elements"] = serde_json::json!(r
                        .children()
                        .filter(|n| n.has_tag_name((XSD, "element")))
                        .filter_map(|n| n.attribute("name"))
                        .collect::<Vec<_>>());
                }
            }
        } else if let Ok(v) = serde_json::from_slice::<serde_json::Value>(b) {
            record["json_keys"] =
                serde_json::json!(v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()));
        }
        report.push(record);
    }
    let scan = serde_json::json!({"jar_sha256":hash,"entries":report,"extension_model_loader":extension_model_loader,"status":"inspection only; no certification"});
    fs::create_dir_all(cache)?;
    let out = cache.join(format!("{hash}.json"));
    fs::write(&out, serde_json::to_vec_pretty(&scan)?)?;
    println!("{}", serde_json::to_string_pretty(&scan)?);
    Ok(())
}
fn first_document(directory: &Path) -> Result<Option<PathBuf>> {
    let mut first = None;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = PathBuf::from(entry.file_name());
        let lower_name = name.to_string_lossy().to_ascii_lowercase();
        if matches!(lower_name.as_str(), defaults::LEGACY_FILE | project::LEGACY_CHECK_POLICY) || lower_name.ends_with(".tests.mewl") {
            continue;
        }
        let Some(extension) = name.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        let priority = match extension.to_ascii_lowercase().as_str() {
            "mewl" => 0,
            "yaml" | "yml" => 1,
            _ => continue,
        };
        let candidate = (priority, name);
        if entry.path().is_file() && first.as_ref().is_none_or(|current| candidate < *current) {
            first = Some(candidate);
        }
    }
    Ok(first.map(|(_, name)| name))
}

fn document_input(input: Option<PathBuf>, stdin: bool) -> Result<PathBuf> {
    if let Some(input) = input {
        return Ok(input);
    }
    if let Some(input) = first_document(Path::new("."))? {
        return Ok(input);
    }
    if stdin {
        return Ok(PathBuf::from("application.mewl"));
    }
    bail!("No .mewl, .yaml, or .yml file found in the current directory. Provide a file path or run mewl .")
}

fn prepare_input(input: Option<PathBuf>) -> Result<()> {
    if let Some(input) = input {
        return if input.is_dir() {
            project::prepare(&input)
        } else {
            install(&input, false)
        };
    }
    if let Some(input) = first_document(Path::new("."))? {
        return install(&input, false);
    }
    if Path::new("pom.xml").is_file() {
        return project::prepare(Path::new("."));
    }
    bail!("No .mewl, YAML, or pom.xml file found in the current directory. Provide a file path or run mewl .")
}

fn input_project(input: &Path) -> Option<PathBuf> {
    let path = if input.is_absolute() {
        input.to_owned()
    } else {
        std::env::current_dir().ok()?.join(input)
    };
    path.ancestors()
        .skip(1)
        .find(|parent| parent.join("pom.xml").is_file())
        .map(Path::to_owned)
}

fn input_base(input: &Path) -> &Path {
    input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn declared_pom(app: &App, assets: &Map<Vec<u8>>) -> Result<Option<Vec<u8>>> {
    app.require_pinned_dependencies()?;
    if let Some(pom) = assets.get("pom.xml") {
        project::validate_pom(pom)?;
        Ok(Some(pom.clone()))
    } else if app.dependencies.is_empty() {
        Ok(None)
    } else {
        Ok(Some(
            render_pom(app, &app.pinned_dependencies(), project::STARTER_RUNTIME, "4.10.4")?.into_bytes(),
        ))
    }
}

fn plan_generation(input: &Path, prepared: Option<&Path>, output: &Path, options: preflight::Options) -> Result<Vec<project::FileChange>> {
    let source = prepared.or_else(|| output.join("pom.xml").is_file().then_some(output));
    let project = if let Some(source) = source.filter(|_| output.is_dir()) {
        let output = output.canonicalize()?;
        (source.canonicalize()? == output).then_some(output)
    } else {
        None
    };
    let yaml: serde_yaml::Value = load(input)?;
    if yaml.get("format").is_some() {
        let manifest = serde_yaml::from_value(yaml).context("Invalid structural Mule YAML")?;
        let (files, replace) = if let Some(project) = project {
            (project::snapshot_updates(&project, manifest)?, true)
        } else if let Some(source) = source {
            ensure!(!output.exists(), "Restore output already exists: {}", output.display());
            (project::restore_files(source, manifest)?.0, false)
        } else {
            (project::snapshot_files(manifest, input_base(input), output)?, false)
        };
        return project::plan_changes(output, files, replace);
    }

    let mut app: App = serde_yaml::from_value(yaml).context("Invalid Mule application YAML")?;
    app.resolve_dependencies()?;
    app.require_pinned_dependencies()?;
    let property = preflight::prepare_properties(input, &mut app)?;
    let existing = match project.as_deref() {
        Some(root) if project::has_mule_xml(root)? => Some(root),
        _ => None,
    };
    let assets = app.assets(input_base(input))?;
    let pom = source.map(|root| fs::read(root.join("pom.xml"))).transpose()?
        .or(declared_pom(&app, &assets)?);

    let missing = models::missing_dependencies(&app)?;
    if options.dry_run && !missing.is_empty() {
        bail!("Connector dependencies are missing from the cache. Run mewl install {}.", input.display());
    }
    let mut receipt = None;
    let registry = if !options.dry_run && (!missing.is_empty() || source.is_none() && assets.contains_key("pom.xml")) {
        let pom = pom.as_ref().context("Missing Maven POM")?;
        let effective = if let Some(source) = source {
            project::merge_pom_dependencies(std::str::from_utf8(pom)?, &app.pinned_dependencies(), &project::cached_project_registry(source)?)?.into_bytes()
        } else { pom.clone() };
        let (registry, cached) = project::resolve_pom(&effective, &assets)?;
        if source.is_none() {
            receipt = Some(cached);
        }
        registry
    } else {
        preflight::registry(source, &app)?
    };
    let mut files = preflight::check(input, &mut app, &registry, existing, property.as_ref())?;
    let pom = match (pom, source) {
        (Some(pom), Some(source)) => {
            let base = project::cached_project_registry(source)?;
            project::merge_pom_dependencies(std::str::from_utf8(&pom)?, &app.pinned_dependencies(), &base)?.into_bytes()
        }
        (Some(pom), None) => pom,
        (None, _) => starter_pom(&app, &registry, &files)?.into_bytes(),
    };
    files.insert("pom.xml".into(), pom);
    if existing.is_none() {
        project::add_project_defaults(source, output, &mut files)?;
    }
    if let Some(receipt) = receipt {
        files.insert(project::RECEIPT.into(), receipt);
    }
    preflight::application_changes(input_base(input), output, files, property, project.is_some(), options)
}

fn install(input: &Path, stdin: bool) -> Result<()> {
    install_dependencies(input, stdin, None)
}

fn install_dependencies(input: &Path, stdin: bool, source: Option<project::FileChange>) -> Result<()> {
    let mut app: App = if let Some(change) = &source {
        serde_yaml::from_slice(change.after.as_deref().context("Missing updated application")?)?
    } else if stdin {
        serde_yaml::from_reader(std::io::stdin().lock()).context("Invalid Mule application YAML")?
    } else {
        load(input)?
    };
    app.resolve_dependencies()?;
    app.require_pinned_dependencies()?;
    let assets = app.assets(input_base(input))?;
    let existing_project = input_project(input);
    let root = existing_project.as_deref().unwrap_or_else(|| input_base(input)).canonicalize()?;
    let path = project::output_path(&root, "pom.xml")?;
    let original = existing_project.as_ref().map(|_| fs::read(&path)).transpose()?;
    let pinned = app.pinned_dependencies();
    let base = if original.is_some() {
        project::cached_project_registry(&root)?
    } else {
        models::builtins()
    };
    let starter = if original.is_none() { declared_pom(&app, &assets)? } else { None };
    let mut receipt = None;
    let mut updated_pom = None;
    if let Some(pom) = original.as_ref().or(starter.as_ref()) {
        let merged = project::merge_pom_dependencies(std::str::from_utf8(pom)?, &pinned, &base)?;
        let effective = project::api_resolution_pom(&merged)?.unwrap_or(merged);
        let missing = !models::missing_dependencies(&app)?.is_empty();
        let needs_pom_models = (pinned.is_empty() || assets.contains_key("pom.xml"))
            && existing_project.as_deref().is_none_or(|root| models::registry(Some(root)).is_err());
        if missing || needs_pom_models {
            receipt = Some(if original.is_none() && assets.keys().any(|path| path.starts_with(".mvn/")) {
                project::resolve_pom(effective.as_bytes(), &assets)?.1
            } else {
                project::resolve_install_pom(&root, &effective)?
            });
        }
        updated_pom = Some(effective.into_bytes());
    }
    if !models::missing_dependencies(&app)?.is_empty() {
        bail!("Some dependencies are still missing from the local cache. Run mewl validate to see which ones.");
    }
    if !stdin {
        let updated_source = source.is_some();
        let updated_pom = updated_pom.filter(|pom| original.as_ref() != Some(pom));
        let wrote_pom = updated_pom.is_some();
        let mut changes: Vec<_> = source.into_iter().collect();
        if let Some(pom) = updated_pom {
            changes.push(project::FileChange::new(path.clone(), original, pom));
        }
        if let Some(receipt) = receipt {
            changes.extend(project::plan_changes(&root, Map::from([(project::RECEIPT.into(), receipt)]), true)?);
        }
        project::apply_changes(changes)?;
        if updated_source {
            println!("Updated dependencies in {}", input.display());
        }
        if wrote_pom {
            println!("Maven dependencies: {}", path.display());
        }
    }
    println!("Installed project dependencies");
    println!("Model database: {}", models::home()?.join("models.sqlite3").display());
    Ok(())
}

fn install_command(
    input: Option<String>,
    file: Option<PathBuf>,
    project: Option<PathBuf>,
    cache_only: bool,
    stdin: bool,
) -> Result<()> {
    if let Some(root) = project {
        return project::prepare(&root);
    }
    let Some(input) = input else {
        return if let Some(file) = file {
            install(&file, stdin)
        } else if stdin {
            install(&document_input(None, true)?, true)
        } else {
            prepare_input(None)
        };
    };
    let path = Path::new(&input);
    let looks_like_file = path.extension().and_then(|suffix| suffix.to_str())
        .is_some_and(|suffix| matches!(suffix.to_ascii_lowercase().as_str(), "mewl" | "yaml" | "yml"));
    if !cache_only && file.is_none() && (path.exists() || looks_like_file || stdin) {
        return if stdin { install(path, true) } else { prepare_input(Some(path.into())) };
    }
    ensure!(!stdin, "Use a saved application to add dependencies");
    let target = if cache_only { None } else { Some(document_input(file, false)?) };
    let dependencies = project::dependency_arguments(input.split(','))?
        .into_iter().map(|reference| models::resolve_install_reference(reference, cache_only))
        .collect::<Result<Vec<_>>>()?;
    if let Some(target) = target {
        let source = project::stage_dependencies(&target, &dependencies)?;
        install_dependencies(&target, false, source)
    } else {
        for dependency in dependencies {
            let dependency = dependency.pinned().context("Expected a pinned connector")?;
            models::fetch(&format!("{}:{}", dependency.group, dependency.artifact), &dependency.version)?;
        }
        Ok(())
    }
}

fn plan_pom(input: &Path, output: &Path) -> Result<Vec<project::FileChange>> {
    let mut app: App = load(input)?;
    app.resolve_dependencies()?;
    app.require_pinned_dependencies()?;
    let assets = app.assets(input_base(input))?;
    let pom_path = output.join("pom.xml");
    let pom = if pom_path.is_file() {
        let source = fs::read_to_string(&pom_path)?;
        let registry = project::cached_project_registry(output)?;
        let merged = project::merge_pom_dependencies(&source, &app.pinned_dependencies(), &registry)?;
        project::api_resolution_pom(&merged)?.unwrap_or(merged).into_bytes()
    } else if let Some(pom) = declared_pom(&app, &assets)? {
        let merged = project::merge_pom_dependencies(std::str::from_utf8(&pom)?, &app.pinned_dependencies(), &models::builtins())?;
        project::api_resolution_pom(&merged)?.unwrap_or(merged).into_bytes()
    } else {
        let registry = models::registry_for_dependencies(None, &app.pinned_dependencies())?;
        let files = lint::checked_compile(&mut app, &registry, input_base(input))?;
        starter_pom(&app, &registry, &files)?.into_bytes()
    };
    project::plan_changes(output, Map::from([("pom.xml".into(), pom)]), true)
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Update { check } => update::run(check),
        Command::Defaults { project } => defaults::show(&project),
        Command::Upgrade { command: UpgradeCommand::Connectors { query } } => models::upgrade_connectors(query.as_deref()),
        Command::Connectors { query, json } => models::list_connectors(query.as_deref(), json),
        Command::Search { query, limit, offset, json } => exchange::search(&query.join(" "), limit, offset, json),
        Command::Resolve { reference } => {
            let input = DependencyReference::try_from(DependencyInput::Coordinate(reference.trim().into()))
                .map_err(anyhow::Error::msg)?;
            let dependency = match input {
                DependencyReference::Pinned(dependency) => dependency,
                DependencyReference::Nickname(name) => models::resolve_reference(&name)?
                    .with_context(|| format!("No unambiguous local connector for `{name}`. Use a pinned Maven coordinate or check the connector documentation."))?,
            };
            println!("{}:{}:{}", dependency.group, dependency.artifact, dependency.version);
            Ok(())
        }
        Command::Check { folder, file, spec, json } => match if let Some(folder) = folder {
            batch::check_folder(&folder, json)
        } else {
            api_check::run(file.as_deref(), spec.as_deref(), json).map(i32::from)
        } {
            Ok(0) => Ok(()),
            Ok(status) => std::process::exit(status),
            Err(error) => {
                if json {
                    println!("{}", serde_json::json!({ "version": 1, "error": format!("{error:#}") }));
                } else {
                    eprintln!("Error: {error:#}");
                }
                std::process::exit(2);
            }
        },
        Command::Init { name, projects, with_config, with_deps, with_api, agent_setup, output, install_dependencies } => {
            let dependencies = project::dependency_arguments(with_deps.iter().map(String::as_str))?;
            let inputs = if projects.is_empty() {
                fs::create_dir_all(&output)?;
                vec![project::init(&output, name.as_deref(), with_config, &dependencies, with_api, agent_setup)?]
            } else {
                batch::init(&projects, &output, with_config, &dependencies, with_api, agent_setup)?
            };
            if install_dependencies {
                for input in inputs {
                    install(&input, false).with_context(|| {
                        format!("Initialized {}, but dependency installation failed", input.display())
                    })?;
                }
            }
            Ok(())
        }

        Command::Uninstall { binary } => uninstall::run(binary),
        Command::Install { input, file, project, cache_only, stdin } => install_command(input, file, project, cache_only, stdin),
        Command::SyncProperties { input } => {
            let input = document_input(input, false)?;
            properties::sync(&input, &load(&input)?).map(|_| ())
        }
        Command::Remember { nickname, coordinate } => models::remember(&nickname, &coordinate),
        Command::Nicknames { json } => models::nicknames(json),
        Command::Forget { nickname } => models::forget(&nickname),
        Command::Model(args) => reference::model(args),
        Command::Syntax { topic } => reference::syntax(topic.as_deref()),
        Command::Validate {
            input,
            project,
            json,
            stdin,
        } => {
            if let Some(folder) = input.as_deref().filter(|path| path.is_dir()) {
                let result = if stdin || project.is_some() {
                    Err(anyhow::anyhow!("Folder validation does not support --stdin or --project"))
                } else {
                    batch::validate_folder(folder, json)
                };
                if let Err(error) = &result {
                    if json {
                        println!("{}", serde_json::json!({"version": 1, "error": format!("{error:#}")}));
                        std::process::exit(1);
                    }
                }
                return result;
            }
            let input = document_input(input, stdin)?;
            let project = project.or_else(|| input_project(&input));
            lint::run(&input, project.as_deref(), json, stdin)
        }
        Command::Reverse { project, output } => project::reverse(&project, &output),
        Command::Restore {
            project,
            input,
            output,
        } => project::restore(&project, &input, &output),
        Command::Inspect { jar, cache } => inspect(&jar, &cache),
        Command::Generate { command, input, projects, prepared, output, pom_only, dry_run, json, allow_xml_drift } => {
            if let Some(GenerateCommand::Tests(args)) = command {
                ensure!(input.is_none() && projects.is_empty() && prepared.is_none() && output == Path::new(".")
                    && !pom_only && !dry_run && !json && !allow_xml_drift,
                    "Use the test options after 'mewl generate tests'.");
                return munit::run(args);
            }
            let options = preflight::Options { dry_run, allow_xml_drift };
            let result = if let Some(folder) = input.as_deref().filter(|path| path.is_dir()) {
                if prepared.is_some() || output != Path::new(".") {
                    Err(anyhow::anyhow!("Folder generation runs in place and does not support --prepared or --output"))
                } else {
                    batch::plan_folder(folder, options, pom_only)
                }
            } else if pom_only {
                plan_pom(&document_input(input, false)?, &output)
            } else if projects.is_empty() {
                plan_generation(&document_input(input, false)?, prepared.as_deref(), &output, options)
            } else {
                batch::plan_generation(&projects, &output, options)
            };
            match result.and_then(|changes| preflight::finish(changes, options)) {
                Ok(changes) => preflight::report(&changes, json, dry_run),
                Err(error) if json => {
                    println!("{}", serde_json::json!({ "error": format!("{error:#}") }));
                    std::process::exit(1);
                }
                Err(error) => Err(error),
            }
        }
    }
}
