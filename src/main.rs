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

mod lint;
mod models;
mod project;
mod uninstall;

type Map<T> = BTreeMap<String, T>;
const CORE: &str = "http://www.mulesoft.org/schema/mule/core";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XSD: &str = "http://www.w3.org/2001/XMLSchema";

#[derive(Parser)]
#[command(version, about = "Generate Mule XML from YAML")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Remove this binary or an explicitly selected older prebuilt binary.
    Uninstall { binary: Option<PathBuf> },
    /// Create a starter Maven POM for a new project.
    Plan {
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Resolve the project POM and cache its connector models.
    Prepare {
        #[arg(default_value = ".")]
        project: PathBuf,
    },
    /// Download and cache a connector. Omit the version to fetch the latest release.
    Fetch {
        connector: String,
        version: Option<String>,
    },
    /// Print the JSON model used by the editor.
    Model {
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Convert existing Mule XML to editable structural YAML.
    Reverse {
        project: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore structural YAML to a new project.
    Restore {
        project: PathBuf,
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Inspect a local connector JAR.
    Inspect {
        jar: PathBuf,
        #[arg(long, default_value = ".mewl/cache")]
        cache: PathBuf,
    },
    /// Validate YAML against the cached connector models.
    Validate {
        input: PathBuf,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        stdin: bool,
    },
    /// Write flow XML, global.xml, and resources into an existing project.
    Emit {
        input: PathBuf,
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },
    /// Generate a new project using a prepared Maven POM.
    Generate {
        input: PathBuf,
        #[arg(long)]
        prepared: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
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
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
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
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    modules: Map<Module>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    component: String,
    #[serde(default, rename = "parameters", alias = "attrs")]
    attrs: Map<String>,
    #[serde(default)]
    children: Vec<Node>,
    #[serde(default)]
    text: Option<String>,
}
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum FlowKind {
    Flow,
    Private,
    Subflow,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flow {
    name: String,
    kind: FlowKind,
    #[serde(default)]
    source: Option<Node>,
    steps: Vec<Node>,
    #[serde(default)]
    on_error: Vec<Handler>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Handler {
    strategy: String,
    error_type: String,
    steps: Vec<Node>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    #[serde(default = "default_format_version")]
    format_version: u32,
    name: String,
    group: String,
    version: String,
    #[serde(default)]
    configs: Vec<Node>,
    flows: Vec<Flow>,
    #[serde(default)]
    resources: Vec<String>,
    #[serde(default)]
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
fn default_format_version() -> u32 {
    1
}

fn node_xml(n: &Node, used: &mut BTreeSet<String>) -> Result<String> {
    let (prefix, element) = split(&n.component)?;
    used.insert(prefix.to_owned());
    let tag = if prefix == "core" {
        element
    } else {
        &n.component
    };
    let attributes = attrs(&n.attrs)?;
    if let Some(text) = &n.text {
        return Ok(format!("<{tag}{attributes}>{}</{tag}>\n", esc(text)?));
    }
    if n.children.is_empty() {
        return Ok(format!("<{tag}{attributes}/>\n"));
    }
    let mut nested = String::new();
    for child in &n.children {
        nested.push_str(&node_xml(child, used)?);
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
        xml_name(p)?;
        ensure!(p != "xsi" && p != "xml" && p != "xmlns", "Reserved prefix");
        let m = reg.modules.get(p).context("Missing module")?;
        ns.push_str(&format!(" xmlns:{p}=\"{}\"", esc(&m.namespace)?));
        loc.push_str(&format!(" {} {}", m.namespace, m.schema));
    }
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mule {ns} xsi:schemaLocation=\"{}\">\n{body}</mule>\n",esc(&loc)?))
}
fn local_resource(base: &Path, name: &str) -> Result<Vec<u8>> {
    let rel = Path::new(name);
    ensure!(
        !name.is_empty()
            && rel
                .components()
                .all(|x| matches!(x, std::path::Component::Normal(_))),
        "Unsafe resource path: {name}"
    );
    let maven_resources = base
        .ancestors()
        .find(|directory| directory.join("pom.xml").is_file())
        .map(|directory| directory.join("src/main/resources"));
    for root in std::iter::once(base.join("resources")).chain(maven_resources) {
        let file = match root.join(rel).canonicalize() {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            file.starts_with(root.canonicalize()?),
            "Resource escaped root: {name}"
        );
        return fs::read(file).with_context(|| format!("Cannot read resource {name}"));
    }
    bail!("Resource {name} was not found in resources/ or the Maven project's src/main/resources/")
}
fn compile_validated(a: &App, r: &Registry, base: &Path) -> Result<Map<Vec<u8>>> {
    xml_name(&a.name)?;
    ensure!(!a.flows.is_empty(), "No flows");
    let mut fs_names = BTreeSet::new();
    for f in &a.flows {
        xml_name(&f.name)?;
        ensure!(fs_names.insert(f.name.clone()), "Duplicate flow {}", f.name);
    }
    let mut config_names = BTreeSet::new();
    for c in &a.configs {
        let name = c.attrs.get("name").context("Config needs name")?;
        xml_name(name)?;
        ensure!(
            config_names.insert(name.clone()),
            "Duplicate configuration {name}"
        );
    }
    let mut rs = BTreeSet::new();
    let mut files = Map::new();
    for resource in a.resources.iter().chain(&a.properties) {
        if rs.insert(resource) {
            files.insert(
                format!("src/main/resources/{resource}"),
                local_resource(base, resource)?,
            );
        }
    }
    let mut global_modules = BTreeSet::new();
    let mut global = String::new();
    for property in &a.properties {
        ensure!(
            property.ends_with(".yaml")
                || property.ends_with(".yml")
                || property.ends_with(".properties"),
            "Unsupported properties file: {property}"
        );
        global.push_str(&format!(
            "<configuration-properties file=\"{}\"/>\n",
            esc(property)?
        ));
    }
    for c in &a.configs {
        global.push_str(&node_xml(c, &mut global_modules)?);
    }
    if !global.is_empty() {
        files.insert(
            "src/main/mule/global.xml".into(),
            doc(&global, &global_modules, r)?.into_bytes(),
        );
    }
    let mut used = BTreeSet::new();
    let mut body = String::new();
    for f in &a.flows {
        ensure!(!f.steps.is_empty(), "Empty flow {}", f.name);
        ensure!(
            f.kind != FlowKind::Flow || f.source.is_some(),
            "Flow {} requires source; use private for source-less flow",
            f.name
        );
        ensure!(
            f.kind == FlowKind::Flow || f.source.is_none(),
            "Source prohibited in {}",
            f.name
        );
        ensure!(
            f.kind != FlowKind::Subflow || f.on_error.is_empty(),
            "Subflow cannot have an error handler"
        );
        let tag = if f.kind == FlowKind::Subflow {
            "sub-flow"
        } else {
            "flow"
        };
        body.push_str(&format!("<{tag} name=\"{}\">\n", esc(&f.name)?));
        if let Some(n) = &f.source {
            body.push_str(&node_xml(n, &mut used)?);
        }
        for n in &f.steps {
            body.push_str(&node_xml(n, &mut used)?);
        }
        if !f.on_error.is_empty() {
            body.push_str("<error-handler>\n");
            for h in &f.on_error {
                let tag = match h.strategy.as_str() {
                    "continue" => "on-error-continue",
                    "propagate" => "on-error-propagate",
                    _ => bail!("Unknown error strategy"),
                };
                ensure!(!h.steps.is_empty(), "Empty error handler");
                body.push_str(&format!("<{tag} type=\"{}\">\n", esc(&h.error_type)?));
                for n in &h.steps {
                    body.push_str(&node_xml(n, &mut used)?);
                }
                body.push_str(&format!("</{tag}>\n"));
            }
            body.push_str("</error-handler>\n");
        }
        body.push_str(&format!("</{tag}>\n"));
    }
    files.insert(
        "src/main/mule/application.xml".into(),
        doc(&body, &used, r)?.into_bytes(),
    );
    for (name, bytes) in &files {
        if name.ends_with(".xml") {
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
    let mut dependencies = String::new();
    let mut coordinates = BTreeSet::new();
    for prefix in modules {
        if let Some(dep) = registry
            .modules
            .get(&prefix)
            .and_then(|module| module.dependency.as_ref())
        {
            if coordinates.insert((&dep.group, &dep.artifact)) {
                dependencies.push_str(&format!("    <dependency><groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version><classifier>mule-plugin</classifier></dependency>\n",
                    esc(&dep.group)?, esc(&dep.artifact)?, esc(&dep.version)?));
            }
        }
    }
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version>
  <packaging>mule-application</packaging>
  <repositories><repository><id>mule-releases</id><url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url></repository><repository><id>anypoint-exchange</id><url>https://maven.anypoint.mulesoft.com/api/v3/maven</url></repository></repositories>
  <pluginRepositories><pluginRepository><id>mule-releases</id><url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url></pluginRepository></pluginRepositories>
  <build><plugins><plugin><groupId>org.mule.tools.maven</groupId><artifactId>mule-maven-plugin</artifactId><version>4.4.0</version><extensions>true</extensions></plugin></plugins></build>
  <dependencies>
{dependencies}  </dependencies>
</project>
"#,
        esc(&app.group)?,
        esc(&app.name)?,
        esc(&app.version)?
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

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Uninstall { binary } => uninstall::run(binary),
        Command::Plan { input, output } => {
            let registry = models::registry(None)?;
            let app = load(&input)?;
            let files = lint::checked_compile(&app, &registry, input_base(&input))?;
            let pom = starter_pom(&app, &registry, &files)?;
            project::write_new(&output, Map::from([("pom.xml".into(), pom.into_bytes())]))
        }
        Command::Prepare { project } => project::prepare(&project),
        Command::Fetch { connector, version } => models::fetch(&connector, version.as_deref()),
        Command::Model { project } => {
            println!(
                "{}",
                serde_json::to_string(&models::registry(project.as_deref())?)?
            );
            Ok(())
        }
        Command::Validate {
            input,
            project,
            json,
            stdin,
        } => {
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
        Command::Emit { input, project } => {
            let app = load(&input)?;
            let registry = models::registry(Some(&project))?;
            let files = lint::checked_compile(&app, &registry, input_base(&input))?;
            project::verify_artifacts(&project)?;
            project::write_into(&project, files)
        }
        Command::Generate {
            input,
            prepared,
            output,
        } => {
            let app = load(&input)?;
            let registry = models::registry(Some(&prepared))?;
            let mut files = lint::checked_compile(&app, &registry, input_base(&input))?;
            project::verify_artifacts(&prepared)?;
            project::add_project_files(&prepared, &mut files)?;
            project::write_new(&output, files)
        }
    }
}
