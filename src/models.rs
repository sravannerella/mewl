use super::{esc, read_jar, Dependency, Map, Module, Registry, Role, Rule, CORE};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

mod schema;

const MAVEN_PLUGIN: &str = "org.apache.maven.plugins:maven-dependency-plugin:3.11.0";
const DESCRIPTOR: &str = "META-INF/mule-artifact/mule-artifact.json";
const MODEL_FORMAT: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ModelKey {
    group: String,
    artifact: String,
    version: String,
    sha: String,
}

struct Connector {
    key: ModelKey,
    entry: Loader,
}

enum Loader {
    Java { class: String, version: String },
    Embedded { model: Vec<u8>, schema: Vec<u8> },
    Unsupported(String),
}

pub(super) fn home() -> Result<PathBuf> {
    let path = match env::var_os("MEWL_HOME") {
        Some(path) => PathBuf::from(path),
        None => {
            let data =
                dirs::data_local_dir().context("Set MEWL_HOME to a writable data directory")?;
            let current = data.join("mewl");
            let legacy = data.join("rusty");
            if !current.join("models.sqlite3").exists() && is_legacy_cache(&legacy) {
                legacy
            } else {
                current
            }
        }
    };
    fs::create_dir_all(&path)?;
    Ok(path.canonicalize()?)
}

fn is_legacy_cache(directory: &Path) -> bool {
    Connection::open_with_flags(directory.join("models.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.prepare("SELECT format, group_id, artifact, version, sha, prefix, module, extension_model, xsd FROM models LIMIT 0")?;
            db.prepare("SELECT format, prefix, group_id, artifact, version, sha FROM selected_models LIMIT 0")?;
            Ok(())
        })
        .is_ok()
}

fn database(home: &Path) -> Result<Connection> {
    let db = Connection::open(home.join("models.sqlite3"))?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS models (
            format INTEGER, group_id TEXT, artifact TEXT, version TEXT, sha TEXT,
            prefix TEXT, module TEXT, extension_model TEXT, xsd TEXT,
            PRIMARY KEY (format, group_id, artifact, version, sha)
        );
        CREATE TABLE IF NOT EXISTS selected_models (
            format INTEGER, prefix TEXT, group_id TEXT, artifact TEXT, version TEXT, sha TEXT,
            PRIMARY KEY (format, prefix)
        );
        CREATE TABLE IF NOT EXISTS resolved_dependencies (
            group_id TEXT, artifact TEXT, version TEXT, classifier TEXT,
            PRIMARY KEY (group_id, artifact, version, classifier)
        );",
    )?;
    Ok(db)
}

fn cached(db: &Connection, key: &ModelKey) -> Result<Option<(String, Module)>> {
    let value = db.query_row(
        "SELECT prefix, module FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? AND sha=?",
        params![MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    ).optional()?;
    value
        .map(|(prefix, module)| Ok((prefix, serde_json::from_str(&module)?)))
        .transpose()
}

fn select(db: &Connection, key: &ModelKey, prefix: &str, replace: bool) -> Result<()> {
    let sql = if replace {
        "INSERT INTO selected_models VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(format, prefix) DO UPDATE SET group_id=excluded.group_id,
         artifact=excluded.artifact, version=excluded.version, sha=excluded.sha"
    } else {
        "INSERT OR IGNORE INTO selected_models VALUES (?, ?, ?, ?, ?, ?)"
    };
    db.execute(
        sql,
        params![
            MODEL_FORMAT,
            prefix,
            key.group,
            key.artifact,
            key.version,
            key.sha
        ],
    )?;
    Ok(())
}

fn builtins() -> Registry {
    let rule = |role, required: &[&str], optional: &[&str], children: &[&str]| Rule {
        role,
        required: required.iter().map(|s| s.to_string()).collect(),
        optional: optional.iter().map(|s| s.to_string()).collect(),
        children: children.iter().map(|s| s.to_string()).collect(),
        required_children: vec![],
        parameters: Map::new(),
        children_by_element: Map::new(),
        allowed_config_types: vec![],
        allows_text: false,
    };
    let mut logger = rule(Role::Processor, &[], &["message", "level", "category"], &[]);
    logger.parameters.insert(
        "level".into(),
        super::Parameter {
            choices: ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"]
                .map(str::to_owned)
                .to_vec(),
            default: Some("INFO".into()),
            ..Default::default()
        },
    );
    let module = |namespace: &str, filename, components| Module {
        namespace: namespace.into(),
        schema: format!("{namespace}/current/{filename}"),
        dependency: None,
        artifact_sha256: None,
        components,
    };
    // Mule runtime's mule-tls.xsd defines these shared elements referenced by connector schemas.
    let store_type = super::Parameter {
        default: Some("jks".into()),
        description: Some("Java store type, for example jks, jceks, or pkcs12.".into()),
        ..Default::default()
    };
    let mut trust_store = rule(
        Role::Child,
        &[],
        &["path", "password", "type", "algorithm", "insecure"],
        &[],
    );
    trust_store.parameters.insert("type".into(), store_type.clone());
    let mut key_store = rule(
        Role::Child,
        &[],
        &["path", "type", "alias", "keyPassword", "password", "algorithm"],
        &[],
    );
    key_store.parameters.insert("type".into(), store_type);
    trust_store.parameters.insert(
        "insecure".into(),
        super::Parameter {
            choices: vec!["true".into(), "false".into()],
            default: Some("false".into()),
            ..Default::default()
        },
    );
    Registry {
        modules: Map::from([
            (
                "core".into(),
                module(
                    CORE,
                    "mule.xsd",
                    Map::from([
                        ("logger".into(), logger),
                        (
                            "configuration-properties".into(),
                            rule(Role::Config, &["file"], &["encoding"], &[]),
                        ),
                        (
                            "flow-ref".into(),
                            rule(Role::Processor, &["name"], &["target", "targetValue"], &[]),
                        ),
                        (
                            "set-payload".into(),
                            rule(Role::Processor, &["value"], &["mimeType", "encoding"], &[]),
                        ),
                    ]),
                ),
            ),
            (
                "tls".into(),
                module(
                    "http://www.mulesoft.org/schema/mule/tls",
                    "mule-tls.xsd",
                    Map::from([
                        (
                            "context".into(),
                            rule(
                                Role::Config,
                                &[],
                                &["name", "enabledProtocols", "enabledCipherSuites"],
                                &["tls:trust-store", "tls:key-store", "tls:revocation-check"],
                            ),
                        ),
                        ("trust-store".into(), trust_store),
                        ("key-store".into(), key_store),
                        (
                            "revocation-check".into(),
                            rule(
                                Role::Child,
                                &[],
                                &[],
                                &[
                                    "tls:standard-revocation-check",
                                    "tls:crl-file",
                                    "tls:custom-ocsp-responder",
                                ],
                            ),
                        ),
                        (
                            "standard-revocation-check".into(),
                            rule(
                                Role::Child,
                                &[],
                                &["onlyEndEntities", "preferCrls", "noFallback", "softFail"],
                                &[],
                            ),
                        ),
                        ("crl-file".into(), rule(Role::Child, &[], &["path"], &[])),
                        (
                            "custom-ocsp-responder".into(),
                            rule(Role::Child, &[], &["url", "certAlias"], &[]),
                        ),
                    ]),
                ),
            ),
            (
                "ee".into(),
                module(
                    "http://www.mulesoft.org/schema/mule/ee/core",
                    "mule-ee.xsd",
                    Map::from([
                        (
                            "transform".into(),
                            rule(Role::Processor, &[], &[], &["ee:message"]),
                        ),
                        (
                            "message".into(),
                            rule(Role::Child, &[], &[], &["ee:set-payload"]),
                        ),
                        (
                            "set-payload".into(),
                            Rule {
                                allows_text: true,
                                ..rule(Role::Child, &[], &["resource"], &[])
                            },
                        ),
                    ]),
                ),
            ),
        ]),
    }
}

pub(super) fn registry(project: Option<&Path>) -> Result<Registry> {
    let mut registry = builtins();
    let db = database(&home()?)?;
    let keys = match project {
        Some(project) => super::project::prepared_models(project)?,
        None => {
            let mut query = db.prepare(
                "SELECT group_id, artifact, version, sha FROM selected_models WHERE format=? ORDER BY prefix",
            )?;
            let rows = query.query_map([MODEL_FORMAT], |row| {
                Ok(ModelKey {
                    group: row.get(0)?,
                    artifact: row.get(1)?,
                    version: row.get(2)?,
                    sha: row.get(3)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        }
    };
    for key in keys {
        let (prefix, module) = cached(&db, &key)?.with_context(|| {
            format!(
                "Missing model for {}:{}:{}. Run mewl install again.",
                key.group, key.artifact, key.version
            )
        })?;
        ensure!(
            !registry.modules.contains_key(&prefix),
            "Multiple models use the connector prefix {prefix}"
        );
        registry.modules.insert(prefix, module);
    }
    Ok(registry)
}

pub(super) fn registry_for_dependencies(
    project: Option<&Path>,
    dependencies: &[super::DeclaredDependency],
) -> Result<Registry> {
    let mut registry = match registry(project) {
        Err(_) if project.is_some() && !dependencies.is_empty() => registry(None)?,
        result => result?,
    };
    if dependencies.is_empty() {
        return Ok(registry);
    }
    let db = database(&home()?)?;
    for dependency in dependencies.iter()
        .filter(|dependency| dependency.classifier.as_deref() == Some("mule-plugin"))
    {
        let same_artifact = |model: &Dependency| {
            model.group == dependency.group && model.artifact == dependency.artifact
        };
        if registry.modules.values().any(|module| {
            module
                .dependency
                .as_ref()
                .is_some_and(|model| same_artifact(model) && model.version == dependency.version)
        }) {
            continue;
        }
        registry
            .modules
            .retain(|_, module| !module.dependency.as_ref().is_some_and(same_artifact));
        let model = db.query_row(
            "SELECT prefix, module FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? ORDER BY sha LIMIT 1",
            params![MODEL_FORMAT, dependency.group, dependency.artifact, dependency.version],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        ).optional()?;
        if let Some((prefix, module)) = model {
            registry
                .modules
                .insert(prefix, serde_json::from_str(&module)?);
        }
    }
    Ok(registry)
}

pub(super) fn missing_dependencies(app: &super::App) -> Result<Vec<usize>> {
    if app.dependencies.is_empty() {
        return Ok(Vec::new());
    }
    let db = database(&home()?)?;
    let mut missing = Vec::new();
    for (index, dependency) in app.dependencies.iter().enumerate() {
        if dependency.packaging.as_deref().is_some_and(|packaging| packaging != "jar") {
            continue;
        }
        let found = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM resolved_dependencies WHERE group_id=?1 AND artifact=?2 AND version=?3 AND classifier=?4)
                OR (?4='mule-plugin' AND EXISTS(SELECT 1 FROM models WHERE group_id=?1 AND artifact=?2 AND version=?3))",
            params![dependency.group, dependency.artifact, dependency.version, dependency.classifier.as_deref().unwrap_or("")],
            |row| row.get::<_, bool>(0),
        )?;
        if !found {
            missing.push(index);
        }
    }
    Ok(missing)
}

fn record_jar(db: &Connection, directory: &Path, jar: &Path) -> Result<()> {
    let relative = super::project::relative(directory, jar)?;
    let parts = relative.split('/').collect::<Vec<_>>();
    let [group @ .., artifact, version, filename] = parts.as_slice() else {
        return Ok(());
    };
    let Some(stem) = filename.strip_suffix(".jar") else {
        return Ok(());
    };
    let base = format!("{artifact}-{version}");
    let classifier = if stem == base {
        ""
    } else if let Some(classifier) = stem.strip_prefix(&format!("{base}-")) {
        classifier
    } else {
        return Ok(());
    };
    db.execute(
        "INSERT OR IGNORE INTO resolved_dependencies VALUES (?, ?, ?, ?)",
        params![group.join("."), artifact, version, classifier],
    )?;
    Ok(())
}

fn maven(directory: &Path, arguments: &[&str]) -> Result<()> {
    let status = Command::new(if cfg!(windows) { "mvn.cmd" } else { "mvn" })
        .current_dir(directory)
        .args(["-B", "-ntp"])
        .args(arguments)
        .status()
        .context("Maven is required to resolve connector JARs")?;
    ensure!(status.success(), "Maven dependency resolution failed");
    Ok(())
}

pub(super) fn resolve_dependencies(project: &Path, directory: &Path) -> Result<()> {
    let output = format!("-DoutputDirectory={}", directory.display());
    let goal = format!("{MAVEN_PLUGIN}:copy-dependencies");
    let args = [
        goal.as_str(),
        output.as_str(),
        "-Dmdep.useRepositoryLayout=true",
        "-DincludeTypes=jar",
    ];
    maven(project, &args)
}

fn dependency_jars(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files.extend(dependency_jars(&entry.path())?);
        } else if kind.is_file() && entry.path().extension().is_some_and(|ext| ext == "jar") {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn connector(root: &Path, path: &Path) -> Result<Option<Connector>> {
    let relative = path
        .strip_prefix(root)?
        .to_str()
        .context("Maven path must be UTF-8")?
        .replace('\\', "/");
    let parts = relative.split('/').collect::<Vec<_>>();
    if parts.len() < 4 || !relative.ends_with("-mule-plugin.jar") {
        return Ok(None);
    }
    let (group, artifact, version) = (
        &parts[..parts.len() - 3],
        parts[parts.len() - 3],
        parts[parts.len() - 2],
    );
    let (sha, entries) = read_jar(path)?;
    let key = ModelKey {
        group: group.join("."),
        artifact: artifact.into(),
        version: version.into(),
        sha,
    };
    let descriptor: Value = entries
        .get(DESCRIPTOR)
        .map(|bytes| serde_json::from_slice(bytes))
        .transpose()?
        .unwrap_or_default();
    let loader = &descriptor["extensionModelLoaderDescriptor"];
    let model = entries
        .values()
        .filter_map(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .find(|value| value["xmlDsl"]["prefix"].is_string());
    let embedded = model.and_then(|model| {
        let name = model["xmlDsl"]["xsdFileName"].as_str()?;
        let schema = entries
            .iter()
            .find(|(path, _)| path.rsplit('/').next() == Some(name))?
            .1;
        Some(Loader::Embedded {
            model: serde_json::to_vec(&model).ok()?,
            schema: schema.clone(),
        })
    });
    let entry = if let Some(entry) = embedded {
        entry
    } else if loader["id"] == "java" {
        let class = loader["attributes"]["type"]
            .as_str()
            .context("Java extension type missing")?;
        ensure!(
            class.split('.').all(super::token),
            "Invalid Java extension type {class}"
        );
        let version = loader["attributes"]["version"]
            .as_str()
            .unwrap_or(&key.version);
        ensure!(
            !version.contains(['\r', '\n', '\t']),
            "Invalid extension version"
        );
        Loader::Java {
            class: class.into(),
            version: version.into(),
        }
    } else {
        Loader::Unsupported(loader["id"].as_str().unwrap_or("missing").into())
    };
    Ok(Some(Connector { key, entry }))
}

fn java_models(home: &Path, jars: &[PathBuf], batch: &Path, descriptors: &str) -> Result<()> {
    let helper = tempfile::tempdir_in(home)?;
    fs::write(
        helper.path().join("pom.xml"),
        include_bytes!("loader/pom.xml"),
    )?;
    fs::write(
        batch.join("LoadModel.java"),
        include_bytes!("loader/LoadModel.java"),
    )?;
    fs::write(batch.join("connectors.tsv"), descriptors)?;
    let classpath_file = helper.path().join("classpath");
    let goal = format!("{MAVEN_PLUGIN}:build-classpath");
    let output = format!("-Dmdep.outputFile={}", classpath_file.display());
    maven(helper.path(), &[&goal, &output]).context("Cannot resolve the Mule model loader")?;
    let cp = fs::read_to_string(classpath_file)?;
    let classpath = env::join_paths(env::split_paths(cp.trim()).chain(jars.iter().cloned()))?;
    let java = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .map(|home| {
            home.join("bin")
                .join(if cfg!(windows) { "java.exe" } else { "java" })
        })
        .unwrap_or_else(|| "java".into());
    let status = Command::new(java)
        .arg("--class-path")
        .arg(classpath)
        .arg(batch.join("LoadModel.java"))
        .arg(batch)
        .status()
        .context("A JDK is required to load Java-based Mule connector models")?;
    ensure!(status.success(), "Mule's Java model loader failed");
    Ok(())
}

pub(super) fn cache_dependencies(
    directory: &Path,
    preferred: Option<(&str, &str)>,
) -> Result<Vec<ModelKey>> {
    let home = home()?;
    let mut db = database(&home)?;
    let jars = dependency_jars(directory)?;
    let mut connectors = Vec::new();
    for jar in &jars {
        if let Some(connector) = connector(directory, jar)? {
            connectors.push(connector);
        }
    }
    let requested = |key: &ModelKey| {
        preferred.is_some_and(|(group, artifact)| group == key.group && artifact == key.artifact)
    };
    let mut descriptors = String::new();
    let mut java_indexes = Vec::with_capacity(connectors.len());
    let mut java_count = 0;
    let mut need_java = false;
    for connector in &connectors {
        if let Loader::Java { class, version } = &connector.entry {
            java_indexes.push(Some(java_count));
            java_count += 1;
            descriptors.push_str(&format!("{class}\t{version}\n"));
            need_java |= cached(&db, &connector.key)?.is_none();
        } else {
            java_indexes.push(None);
        }
    }
    let batch = tempfile::tempdir_in(&home)?;
    if need_java {
        java_models(&home, &jars, batch.path(), &descriptors)?;
    }
    let mut keys = Vec::new();
    let mut found = false;
    let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for jar in &jars {
        record_jar(&transaction, directory, jar)?;
    }
    for (index, connector) in connectors.into_iter().enumerate() {
        let key = &connector.key;
        let prefix = if let Some((prefix, _)) = cached(&transaction, key)? {
            prefix
        } else {
            let (json, xsd) = match connector.entry {
                Loader::Embedded { model, schema } => (model, schema),
                Loader::Java { .. } => {
                    let number =
                        java_indexes[index].context("Java model missing from loader batch")?;
                    if let Ok(error) =
                        fs::read_to_string(batch.path().join(format!("{number}.error")))
                    {
                        if requested(key) {
                            bail!("Unable to model {}:{}: {error}", key.artifact, key.version);
                        }
                        eprintln!("Skipping {}:{}: {error}", key.artifact, key.version);
                        continue;
                    }
                    (
                        fs::read(batch.path().join(format!("{number}.json")))?,
                        fs::read(batch.path().join(format!("{number}.xsd")))?,
                    )
                }
                Loader::Unsupported(id) => {
                    if requested(key) {
                        bail!(
                            "Unsupported Mule extension loader {id:?} for {}",
                            key.artifact
                        );
                    }
                    eprintln!(
                        "Skipping {}: unsupported Mule extension loader {id:?}",
                        key.artifact
                    );
                    continue;
                }
            };
            let json = std::str::from_utf8(&json)?;
            let xsd = std::str::from_utf8(&xsd)?;
            let identity = Dependency {
                group: key.group.clone(),
                artifact: key.artifact.clone(),
                version: key.version.clone(),
            };
            let (prefix, module) =
                schema::normalize(&serde_json::from_str(json)?, xsd, identity, &key.sha)
                    .with_context(|| format!("Normalize {}:{}", key.artifact, key.version))?;
            transaction.execute(
                "INSERT INTO models VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    MODEL_FORMAT,
                    key.group,
                    key.artifact,
                    key.version,
                    key.sha,
                    prefix,
                    serde_json::to_string(&module)?,
                    json,
                    xsd
                ],
            )?;
            prefix
        };
        select(&transaction, key, &prefix, requested(key))?;
        if requested(key) {
            found = true;
            println!(
                "Cached {}:{}:{} as {prefix}",
                key.group, key.artifact, key.version
            );
        }
        keys.push(connector.key);
    }
    ensure!(
        preferred.is_none() || found,
        "Maven did not resolve a usable JAR for this connector"
    );
    transaction.commit()?;
    Ok(keys)
}

pub(super) fn fetch(name: &str, version: &str) -> Result<()> {
    let (group, artifact) = match name.split_once(':') {
        Some((group, artifact)) => (group, artifact.to_owned()),
        None => ("org.mule.connectors", format!("mule-{name}-connector")),
    };
    ensure!(
        !["LATEST", "RELEASE"]
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(version)),
        "Provide a specific connector version, such as 1.10.3"
    );
    ensure!(
        [group, &artifact, version].iter().all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphanumeric())
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        }),
        "Use a connector name or group:artifact and a Maven version"
    );
    let home = home()?;
    let project = tempfile::tempdir_in(&home)?;
    let dependencies = project.path().join("dependencies");
    fs::create_dir(&dependencies)?;
    let pom = format!(
        r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>dev.mewl</groupId><artifactId>fetch</artifactId><version>1</version>
  <repositories><repository><id>mule-releases</id><url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url></repository><repository><id>anypoint-exchange</id><url>https://maven.anypoint.mulesoft.com/api/v3/maven</url></repository></repositories>
  <dependencies><dependency><groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version><classifier>mule-plugin</classifier></dependency></dependencies>
</project>"#,
        esc(group)?,
        esc(&artifact)?,
        esc(version)?
    );
    fs::write(project.path().join("pom.xml"), pom)?;
    resolve_dependencies(project.path(), &dependencies)?;
    cache_dependencies(&dependencies, Some((group, &artifact)))?;
    println!("Model database: {}", home.join("models.sqlite3").display());
    println!("Review cached models with mewl model");
    Ok(())
}
