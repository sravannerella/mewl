use super::{esc, read_jar, Dependency, Map, Module, Registry, Role, Rule, CORE};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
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
    Java { class: String, version: String, crafted: bool },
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
        CREATE TABLE IF NOT EXISTS typed_core_resolved_models (
            format INTEGER, group_id TEXT, artifact TEXT, version TEXT, sha TEXT,
            PRIMARY KEY (format, group_id, artifact, version, sha)
        );
        CREATE TABLE IF NOT EXISTS connector_nicknames (
            nickname TEXT PRIMARY KEY,
            coordinate TEXT NOT NULL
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
        "SELECT prefix, module, EXISTS(
             SELECT 1 FROM typed_core_resolved_models WHERE format=?1 AND group_id=?2 AND artifact=?3 AND version=?4 AND sha=?5
         ) FROM models WHERE format=?1 AND group_id=?2 AND artifact=?3 AND version=?4 AND sha=?5",
        params![MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, bool>(2)?)),
    ).optional()?;
    let Some((prefix, module, core_resolved)) = value else {
        return Ok(None);
    };
    let module: Module = serde_json::from_str(&module)?;
    if core_resolved {
        return Ok(Some((prefix, module)));
    }

    let (raw_model, xsd): (String, String) = db.query_row(
        "SELECT extension_model, xsd FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? AND sha=?",
        params![MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let identity = module.dependency.context("Missing connector coordinates in cached model")?;
    let (_, module) = schema::normalize(&serde_json::from_str(&raw_model)?, &xsd, identity, &key.sha)
        .with_context(|| format!("Refresh model for {}:{}", key.artifact, key.version))?;
    db.execute(
        "UPDATE models SET module=? WHERE format=? AND group_id=? AND artifact=? AND version=? AND sha=?",
        params![serde_json::to_string(&module)?, MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
    )?;
    mark_core_resolved(db, key)?;
    Ok(Some((prefix, module)))
}

fn mark_core_resolved(db: &Connection, key: &ModelKey) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO typed_core_resolved_models VALUES (?, ?, ?, ?, ?)",
        params![MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
    )?;
    Ok(())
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

#[derive(Deserialize)]
struct CoreCatalog {
    components: Map<Rule>,
    substitutions: Map<Vec<String>>,
}

fn core_catalog() -> &'static CoreCatalog {
    static CATALOG: OnceLock<CoreCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        // Projected from the Mule Runtime 4.7.4 core schema, which also drives the model loader.
        serde_json::from_str(include_str!("models/core-elements.json"))
            .expect("Bundled Mule core catalog must be valid")
    })
}

fn ee_catalog() -> &'static CoreCatalog {
    static CATALOG: OnceLock<CoreCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("models/ee-elements.json"))
            .expect("Bundled Mule EE catalog must be valid")
    })
}

pub(super) fn builtins() -> Registry {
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
    let mut core = core_catalog().components.clone();
    for name in ["configuration", "global-property", "notifications", "error-handler"] {
        if let Some(component) = core.get_mut(name) {
            component.role = Role::Config;
        }
    }
    core.get_mut("logger").expect("Mule core logger").parameters.insert(
        "level".into(),
        super::Parameter {
            choices: ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"].map(str::to_owned).to_vec(),
            default: Some("INFO".into()),
            ..Default::default()
        },
    );
    core.get_mut("set-payload").expect("Mule core set-payload").optional.push("mimeType".into());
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
    let api = super::authoring::component("api-gateway:autodiscovery").expect("API Autodiscovery schema");
    let mut autodiscovery = rule(Role::Config, &[], &[], &[]);
    autodiscovery.required = api.required.clone();
    for (name, field) in &api.properties {
        if !api.required.contains(name) {
            autodiscovery.optional.push(name.clone());
        }
        autodiscovery.parameters.insert(name.clone(), super::Parameter {
            choices: field.choices.clone(),
            description: Some(field.description.clone()),
            value_type: Some(field.value_type.clone()),
            ..Default::default()
        });
    }
    let mut batch_job = rule(Role::Processor, &["jobName"], &[
        "blockSize", "maxFailedRecords", "maxConcurrency", "jobInstanceId",
        "schedulingStrategy", "target", "targetValue",
    ], &["batch:history", "batch:process-records", "batch:on-complete"]);
    batch_job.required_children = vec!["batch:process-records".into()];
    batch_job.parameters.insert("schedulingStrategy".into(), super::Parameter {
        choices: ["ORDERED_SEQUENTIAL", "ROUND_ROBIN"].map(str::to_owned).to_vec(),
        default: Some("ORDERED_SEQUENTIAL".into()),
        ..Default::default()
    });
    let mut batch_records = rule(Role::Child, &[], &[], &["batch:step"]);
    batch_records.required_children = vec!["batch:step".into()];
    let mut batch_step = rule(Role::Child, &["name"], &["acceptPolicy", "acceptExpression"], &["batch:aggregator"]);
    batch_step.parameters.insert("acceptPolicy".into(), super::Parameter {
        choices: ["ALL", "ONLY_FAILURES", "NO_FAILURES"].map(str::to_owned).to_vec(),
        default: Some("NO_FAILURES".into()),
        ..Default::default()
    });
    Registry {
        modules: Map::from([
            ("core".into(), module(CORE, "mule.xsd", core)),
            (
                "batch".into(),
                module("http://www.mulesoft.org/schema/mule/batch", "mule-batch.xsd", Map::from([
                    ("job".into(), batch_job),
                    ("process-records".into(), batch_records),
                    ("step".into(), batch_step),
                    ("on-complete".into(), rule(Role::Child, &[], &["expression"], &[])),
                    ("aggregator".into(), rule(Role::Child, &[], &["size", "streaming", "preserveMimeTypes"], &[])),
                    ("history".into(), rule(Role::Child, &[], &[], &["batch:expiration"])),
                    ("expiration".into(), rule(Role::Child, &["maxAge", "ageUnit"], &[], &[])),
                ])),
            ),
            (
                "api-gateway".into(),
                module(
                    "http://www.mulesoft.org/schema/mule/api-gateway",
                    "mule-api-gateway.xsd",
                    Map::from([("autodiscovery".into(), autodiscovery)]),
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
                    ee_catalog().components.clone(),
                ),
            ),
        ]),
    }
}

pub(super) fn registry(project: Option<&Path>) -> Result<Registry> {
    registry_filtered(project, None)
}

fn registry_filtered(project: Option<&Path>, prefixes: Option<&[&str]>) -> Result<Registry> {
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
    registry_from_keys(&db, keys, prefixes)
}

pub(super) fn resolved_registry(keys: Vec<ModelKey>) -> Result<Registry> {
    registry_from_keys(&database(&home()?)?, keys, None)
}

fn registry_from_keys(db: &Connection, keys: Vec<ModelKey>, prefixes: Option<&[&str]>) -> Result<Registry> {
    let mut registry = builtins();
    for key in keys {
        if let Some(prefixes) = prefixes {
            let prefix: Option<String> = db.query_row(
                "SELECT prefix FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? AND sha=?",
                params![MODEL_FORMAT, key.group, key.artifact, key.version, key.sha],
                |row| row.get(0),
            ).optional()?;
            if !prefix.as_deref().is_some_and(|prefix| prefixes.contains(&prefix)) {
                continue;
            }
        }
        let (prefix, module) = cached(db, &key)?.with_context(|| {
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
    let registry = match registry(project) {
        Err(_) if project.is_some() => builtins(),
        result => result?,
    };
    overlay_dependencies(registry, dependencies)
}

pub(super) fn lookup_registry(project: Option<&Path>, dependencies: Option<&[super::DeclaredDependency]>, prefixes: Option<&[&str]>) -> Result<Registry> {
    if let Some(dependencies) = dependencies {
        let base = project.and_then(|path| registry_filtered(Some(path), prefixes).ok()).unwrap_or_else(builtins);
        overlay_filtered(base, dependencies, prefixes)
    } else {
        registry_filtered(project, prefixes)
    }
}

pub(super) fn overlay_dependencies(
    registry: Registry,
    dependencies: &[super::DeclaredDependency],
) -> Result<Registry> {
    overlay_filtered(registry, dependencies, None)
}

fn overlay_filtered(
    mut registry: Registry,
    dependencies: &[super::DeclaredDependency],
    prefixes: Option<&[&str]>,
) -> Result<Registry> {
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
        let metadata: Option<(String, String)> = db.query_row(
            "SELECT sha, prefix FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? ORDER BY sha LIMIT 1",
            params![MODEL_FORMAT, dependency.group, dependency.artifact, dependency.version],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?;
        if let Some((sha, prefix)) = metadata.filter(|(_, prefix)| prefixes.is_none_or(|list| list.contains(&prefix.as_str()))) {
            let key = ModelKey {
                group: dependency.group.clone(),
                artifact: dependency.artifact.clone(),
                version: dependency.version.clone(),
                sha,
            };
            if let Some((_, module)) = cached(&db, &key)? {
                ensure!(!registry.modules.contains_key(&prefix), "Multiple models use the connector prefix {prefix}");
                registry.modules.insert(prefix, module);
            }
        }
    }
    Ok(registry)
}

fn nickname_slug(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

pub(super) fn remember(nickname: &str, coordinate: &str) -> Result<()> {
    let slug = nickname_slug(nickname);
    ensure!(!slug.is_empty() && !nickname.contains(':'), "Provide a connector nickname");
    super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(coordinate.into()))
        .map_err(anyhow::Error::msg)?;
    database(&home()?)?.execute(
        "INSERT INTO connector_nicknames (nickname, coordinate) VALUES (?, ?)
         ON CONFLICT(nickname) DO UPDATE SET coordinate=excluded.coordinate",
        params![slug, coordinate],
    )?;
    println!("Remembered {slug} as {coordinate}");
    Ok(())
}

pub(super) fn nicknames(json: bool) -> Result<()> {
    let db = database(&home()?)?;
    let mut query = db.prepare("SELECT nickname, coordinate FROM connector_nicknames ORDER BY nickname")?;
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let nicknames = rows.collect::<rusqlite::Result<Map<String>>>()?;
    if json {
        println!("{}", serde_json::to_string(&nicknames)?);
    } else if nicknames.is_empty() {
        println!("No connector nicknames saved.");
    } else {
        for (nickname, coordinate) in nicknames {
            println!("{nickname}	{coordinate}");
        }
    }
    Ok(())
}

pub(super) fn list_connectors(query: Option<&str>, json: bool) -> Result<()> {
    #[derive(Serialize)]
    struct Entry {
        prefix: String,
        coordinate: String,
        selected: bool,
    }

    let db = database(&home()?)?;
    let term = query.unwrap_or_default().trim().to_ascii_lowercase();
    let mut statement = db.prepare(
        "SELECT m.prefix, m.group_id || ':' || m.artifact || ':' || m.version,
                max(s.sha IS NOT NULL)
         FROM models m
         LEFT JOIN selected_models s ON s.format = m.format AND s.prefix = m.prefix
             AND s.group_id = m.group_id AND s.artifact = m.artifact
             AND s.version = m.version AND s.sha = m.sha
         WHERE m.format = ?1 AND (instr(lower(m.prefix), ?2) > 0
             OR instr(lower(m.group_id || ':' || m.artifact || ':' || m.version), ?2) > 0)
         GROUP BY m.prefix, m.group_id, m.artifact, m.version
         ORDER BY m.prefix, m.group_id, m.artifact, m.version",
    )?;
    let entries = statement
        .query_map(params![MODEL_FORMAT, term], |row| {
            Ok(Entry {
                prefix: row.get(0)?,
                coordinate: row.get(1)?,
                selected: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if json {
        println!("{}", serde_json::to_string(&entries)?);
    } else if entries.is_empty() {
        println!("No matching connector models in the local cache.");
    } else {
        for entry in entries {
            let status = if entry.selected { "selected" } else { "cached" };
            println!("{}\t{}\t{status}", entry.prefix, entry.coordinate);
        }
    }
    Ok(())
}

pub(super) fn upgrade_connectors(query: Option<&str>) -> Result<()> {
    let db = database(&home()?)?;
    let mut known: std::collections::BTreeMap<(String, String), Vec<String>> = std::collections::BTreeMap::new();
    let query = query.unwrap_or_default().trim().to_ascii_lowercase();
    let matches = |labels: &[&str]| labels.iter().any(|label| label.to_ascii_lowercase().contains(&query));
    let mut models = db.prepare("SELECT DISTINCT prefix, group_id, artifact FROM models WHERE format=?")?;
    for row in models.query_map([MODEL_FORMAT], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
    })? {
        let (prefix, group, artifact) = row?;
        if matches(&[&prefix, &format!("{group}:{artifact}")]) {
            known.entry((group, artifact)).or_default();
        }
    }
    let mut nicknames = db.prepare("SELECT nickname, coordinate FROM connector_nicknames")?;
    for row in nicknames.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
        let (name, coordinate) = row?;
        if matches(&[&name, &coordinate]) {
            let pin = super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(coordinate))
                .map_err(anyhow::Error::msg)?;
            known.entry((pin.group, pin.artifact)).or_default().push(name);
        }
    }
    if known.is_empty() {
        println!("No matching connectors in the model cache or saved nicknames.");
        return Ok(());
    }
    let mut failures = 0;
    for ((group, artifact), names) in known {
        let coordinate = format!("{group}:{artifact}");
        let result = (|| -> Result<String> {
            let version = super::exchange::latest_connector(&group, &artifact)?;
            let selected = db.query_row(
                "SELECT version FROM selected_models WHERE format=? AND group_id=? AND artifact=?",
                params![MODEL_FORMAT, group, artifact], |row| row.get::<_, String>(0),
            ).optional()?;
            if selected.as_deref().and_then(super::exchange::release_number) > super::exchange::release_number(&version) {
                return Ok(format!("kept newer cached version {}", selected.unwrap_or_default()));
            }
            let cached = db.query_row(
                "SELECT prefix, sha FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? ORDER BY rowid DESC LIMIT 1",
                params![MODEL_FORMAT, group, artifact, version],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            ).optional()?;
            if let Some((prefix, sha)) = cached {
                let key = ModelKey { group: group.clone(), artifact: artifact.clone(), version: version.clone(), sha };
                select(&db, &key, &prefix, true)?;
            } else {
                fetch(&coordinate, &version).with_context(|| format!("Could not refresh model for version {version}"))?;
            }
            let pin_note = if names.is_empty() { String::new() } else { format!("; nickname pins retained for {}", names.join(", ")) };
            Ok(format!("selected {version}{pin_note}"))
        })();
        match result {
            Ok(status) => println!("{coordinate}  {status}"),
            Err(error) => {
                failures += 1;
                eprintln!("{coordinate}  {error:#}");
            }
        }
    }
    ensure!(failures == 0, "{failures} connector upgrades failed");
    Ok(())
}

pub(super) fn forget(nickname: &str) -> Result<()> {
    let slug = nickname_slug(nickname);
    ensure!(!slug.is_empty() && !nickname.contains(':'), "Provide a connector nickname");
    let removed = database(&home()?)?.execute(
        "DELETE FROM connector_nicknames WHERE nickname=?",
        [&slug],
    )?;
    ensure!(removed != 0, "No saved connector nickname `{slug}`");
    println!("Forgot connector nickname {slug}");
    Ok(())
}

fn cached_connector(name: &str, override_version: Option<&str>) -> Result<Option<super::DeclaredDependency>> {
    let db = database(&home()?)?;
    let slug = nickname_slug(name);
    let saved: Option<String> = db.query_row(
        "SELECT coordinate FROM connector_nicknames WHERE nickname=?",
        [&slug],
        |row| row.get(0),
    ).optional()?;
    if let Some(coordinate) = saved {
        let mut dependency = super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(coordinate))
            .map_err(anyhow::Error::msg)?;
        if let Some(version) = override_version {
            dependency.version = version.into();
        }
        return Ok(Some(dependency));
    }
    if slug.is_empty() {
        return Ok(None);
    }
    let comparable = |value: &str| nickname_slug(value).replace('-', "");
    let mut query = db.prepare(
        "SELECT DISTINCT m.group_id, m.artifact, m.version, m.prefix, EXISTS(
           SELECT 1 FROM selected_models s WHERE s.format=m.format AND s.group_id=m.group_id
              AND s.artifact=m.artifact AND s.version=m.version AND s.sha=m.sha
         ) FROM models m WHERE m.format=?",
    )?;
    let matches = query.query_map([MODEL_FORMAT], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,
            row.get::<_, String>(2)?, row.get::<_, String>(3)?, row.get::<_, bool>(4)?))
    })?;
    let wanted = comparable(&slug);
    let mut artifact_matches: Map<bool> = Map::new();
    let mut identity = None;
    for entry in matches {
        let (group, artifact, version, prefix, selected) = entry?;
        let label = artifact.strip_prefix("mule-").unwrap_or(&artifact);
        let label = label.strip_suffix("-connector").or_else(|| label.strip_suffix("-module")).unwrap_or(label);
        if [artifact.as_str(), label, prefix.as_str()].into_iter().all(|part| comparable(part) != wanted)
            && !(wanted == "database" && label == "db") {
            continue;
        }
        if identity.as_ref().is_some_and(|(cached_group, cached_artifact)| {
            cached_group != &group || cached_artifact != &artifact
        }) {
            return Ok(None);
        }
        identity = Some((group.clone(), artifact.clone()));
        let coordinate = format!("{group}:{artifact}:{version}");
        artifact_matches.entry(coordinate).and_modify(|value| *value |= selected).or_insert(selected);
    }
    if let (Some(version), Some((group, artifact))) = (override_version, identity) {
        return super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(format!("{group}:{artifact}:{version}")))
            .map(Some).map_err(anyhow::Error::msg);
    }
    let mut candidates = artifact_matches.iter().filter(|(_, selected)| **selected);
    let first = candidates.next().map(|(coordinate, _)| coordinate);
    let coordinate = if artifact_matches.len() == 1 {
        artifact_matches.keys().next()
    } else if candidates.next().is_none() {
        first
    } else {
        None
    };
    coordinate.map(|coordinate| {
        super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(coordinate.clone()))
            .map_err(anyhow::Error::msg)
    }).transpose()
}

pub(super) fn resolve_reference(reference: &str) -> Result<Option<super::DeclaredDependency>> {
    let Some((name, version)) = reference.split_once(':') else {
        return cached_connector(reference, None);
    };
    if let Some(dependency) = cached_connector(name, Some(version))? {
        return Ok(Some(dependency));
    }
    let Some((group, artifact)) = known_connector(name) else { return Ok(None) };
    super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(format!("{group}:{artifact}:{version}")))
        .map(Some).map_err(anyhow::Error::msg)
}

fn known_connector(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match nickname_slug(name).as_str() {
        "salesforce" => ("com.mulesoft.connectors", "mule-salesforce-connector"),
        "salesforce-composite" => ("com.mulesoft.connectors", "mule-salesforce-composite-connector"),
        "db" | "database" => ("org.mule.connectors", "mule-db-connector"),
        "vm" => ("org.mule.connectors", "mule-vm-connector"),
        "object-store" => ("org.mule.connectors", "mule-objectstore-connector"),
        "http" => ("org.mule.connectors", "mule-http-connector"),
        "apikit" => ("org.mule.modules", "mule-apikit-module"),
        "secure-properties" => ("com.mulesoft.modules", "mule-secure-configuration-property-module"),
        _ => return None,
    })
}

pub(super) fn resolve_install_reference(reference: super::DependencyReference, cache_only: bool) -> Result<super::DependencyReference> {
    use super::DependencyReference::{Nickname, Pinned};
    let Nickname(name) = reference else { return Ok(reference) };
    if cache_only {
        ensure!(name.contains(':'), "Specify a version for --cache-only, for example http:1.10.3");
    }
    if let Some(pin) = resolve_reference(&name)? {
        return Ok(Pinned(pin));
    }
    if !name.contains(':') {
        if let Some((group, artifact)) = known_connector(&name) {
            let version = super::exchange::latest_connector(group, artifact)?;
            let pin = super::DeclaredDependency::try_from(super::DependencyInput::Coordinate(format!("{group}:{artifact}:{version}")))
                .map_err(anyhow::Error::msg)?;
            return Ok(Pinned(pin));
        }
    }
    bail!("Couldn't resolve connector {name:?}. Use mewl search or provide group:artifact:version.")
}

fn requires_connector_model(group: &str, artifact: &str) -> bool {
    matches!(
        (group, artifact),
        ("org.mule.modules", "mule-apikit-module")
            | ("com.mulesoft.modules", "mule-secure-configuration-property-module")
    )
}

pub(super) fn missing_dependencies(app: &super::App) -> Result<Vec<usize>> {
    if app.dependencies.is_empty() {
        return Ok(Vec::new());
    }
    let db = database(&home()?)?;
    let mut missing = Vec::new();
    for (index, reference) in app.dependencies.iter().enumerate() {
        let Some(dependency) = reference.pinned() else { continue };
        if dependency.packaging.as_deref().is_some_and(|packaging| packaging != "jar") {
            continue;
        }
        let found = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM resolved_dependencies WHERE group_id=?1 AND artifact=?2 AND version=?3 AND classifier=?4)
                OR (?4='mule-plugin' AND EXISTS(SELECT 1 FROM models WHERE group_id=?1 AND artifact=?2 AND version=?3))",
            params![dependency.group, dependency.artifact, dependency.version, dependency.classifier.as_deref().unwrap_or("")],
            |row| row.get::<_, bool>(0),
        )?;
        let connector_model_missing = dependency.classifier.as_deref() == Some("mule-plugin")
            && requires_connector_model(&dependency.group, &dependency.artifact)
            && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM models WHERE format=?1 AND group_id=?2 AND artifact=?3 AND version=?4)",
                params![MODEL_FORMAT, dependency.group, dependency.artifact, dependency.version],
                |row| row.get::<_, bool>(0),
            )?;
        if !found || connector_model_missing {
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
        .current_dir(dunce::simplified(directory))
        .args(["-B", "-ntp"])
        .args(arguments)
        .status()
        .context("Maven is required to resolve connector JARs")?;
    ensure!(status.success(), "Maven dependency resolution failed");
    Ok(())
}

pub(super) fn resolve_dependencies(project: &Path, directory: &Path) -> Result<()> {
    resolve_dependencies_with_pom(project, directory, None)
}

fn dependency_output(directory: &Path) -> String {
    format!("-DoutputDirectory={}", dunce::simplified(directory).display())
}

pub(super) fn resolve_dependencies_with_pom(project: &Path, directory: &Path, candidate: Option<&str>) -> Result<()> {
    let output = dependency_output(directory);
    let goal = format!("{MAVEN_PLUGIN}:copy-dependencies");
    let mut args = vec![
        goal.as_str(),
        output.as_str(),
        "-Dmdep.useRepositoryLayout=true",
        "-DincludeTypes=jar",
    ];
    let source = match candidate {
        Some(pom) => std::borrow::Cow::Borrowed(pom),
        None => std::borrow::Cow::Owned(fs::read_to_string(project.join("pom.xml"))?),
    };
    let augmented = super::project::api_resolution_pom(&source)?;
    let temporary = augmented.as_deref().or(candidate).map(|pom| -> Result<_> {
        let temporary = tempfile::Builder::new().prefix(".mewl-resolve-").suffix(".xml").tempfile_in(project)?;
        fs::write(temporary.path(), pom)?;
        Ok(temporary)
    }).transpose()?;
    if let Some(temporary) = &temporary {
        let name = temporary.path().file_name().and_then(|name| name.to_str()).context("Temporary POM path must be UTF-8")?;
        args.extend(["-f", name]);
    }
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
    } else if loader["id"] == "crafted"
        && key.group == "org.mule.modules" && key.artifact == "mule-apikit-module"
    {
        let namespace = "http://www.mulesoft.org/schema/mule/mule-apikit";
        let schema = entries.get("META-INF/mule-apikit.xsd").context("APIKit connector XSD missing")?;
        Loader::Embedded {
            model: serde_json::to_vec(&serde_json::json!({
                "xmlDsl": { "prefix": "apikit", "namespace": namespace,
                    "schemaLocation": format!("{namespace}/current/mule-apikit.xsd") },
                "configurations": [{ "name": "config", "operations": [{ "name": "router" }, { "name": "console" }] }]
            }))?,
            schema: schema.clone(),
        }
    } else if loader["id"] == "java"
        || (loader["id"] == "crafted" && requires_connector_model(&key.group, &key.artifact))
    {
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
            crafted: loader["id"] == "crafted",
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
    // Maven resolves the output relative to the helper POM. An absolute path
    // from Rust's canonicalized cache directory can have a Windows verbatim prefix.
    let classpath_name = "classpath";
    let goal = format!("{MAVEN_PLUGIN}:build-classpath");
    let output = format!("-Dmdep.outputFile={classpath_name}");
    maven(helper.path(), &[&goal, &output]).context("Cannot resolve the Mule model loader")?;
    let cp = fs::read_to_string(helper.path().join(classpath_name))?;
    let classpath = env::join_paths(
        env::split_paths(cp.trim()).chain(jars.iter().cloned())
            .map(|path| dunce::simplified(&path).to_path_buf()),
    )?;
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
        .arg(dunce::simplified(&batch.join("LoadModel.java")))
        .arg(dunce::simplified(batch))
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
        if let Loader::Java { class, version, crafted } = &connector.entry {
            java_indexes.push(Some(java_count));
            java_count += 1;
            descriptors.push_str(&format!("{class}\t{version}\t{}\n", if *crafted { "crafted" } else { "java" }));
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
            mark_core_resolved(&transaction, key)?;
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
    let db = database(&home)?;
    let sha = db.query_row(
        "SELECT sha FROM models WHERE format=? AND group_id=? AND artifact=? AND version=? ORDER BY rowid DESC LIMIT 1",
        params![MODEL_FORMAT, group, artifact, version],
        |row| row.get::<_, String>(0),
    ).optional()?;
    if let Some(sha) = sha {
        let key = ModelKey { group: group.into(), artifact: artifact.clone(), version: version.into(), sha };
        if let Some((prefix, _)) = cached(&db, &key)? {
            select(&db, &key, &prefix, true)?;
            println!("Reused cached model for {group}:{artifact}:{version}");
            println!("Model database: {}", home.join("models.sqlite3").display());
            return Ok(());
        }
    }
    drop(db);
    let project = tempfile::tempdir_in(&home)?;
    let dependencies = project.path().join("dependencies");
    fs::create_dir(&dependencies)?;
    let pom = format!(
        r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>dev.mewl</groupId><artifactId>fetch</artifactId><version>1</version>
  <repositories><repository><id>mule-releases</id><url>https://repository.mulesoft.org/nexus/content/repositories/releases/</url></repository><repository><id>mule-public</id><url>https://repository.mulesoft.org/nexus/content/repositories/public/</url></repository><repository><id>anypoint-exchange</id><url>https://maven.anypoint.mulesoft.com/api/v3/maven</url></repository></repositories>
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[cfg(windows)]
    #[test]
    fn dependency_output_uses_a_maven_compatible_windows_path() {
        let directory = Path::new(r"\\?\C:\Users\Sample User\target\dependencies");
        assert_eq!(
            dependency_output(directory),
            r"-DoutputDirectory=C:\Users\Sample User\target\dependencies"
        );
    }

    #[test]
    fn generates_dynamic_evaluate_and_cache_from_the_ee_catalog() {
        let registry = builtins();
        let ee = &registry.modules["ee"].components;
        let evaluate = &ee["dynamic-evaluate"];
        assert_eq!(evaluate.role, Role::Processor);
        assert_eq!(evaluate.required, ["expression"]);
        assert!(evaluate.children_by_element["ee:parameters"].allows_text);
        assert_eq!(ee["cache"].role, Role::Processor);

        let mut app: super::super::App = serde_yaml::from_str(r##"
name: demo
group: com.example
version: 1.0.0
flows:
  - name: demo
    steps:
      - ee:dynamic-evaluate:
          expression: '#[vars.script]'
        children:
          - ee:parameters: {}
            text: '#[{message: payload}]'
      - ee:cache:
          steps:
            - logger: { message: cached }
"##).unwrap();
        super::super::lint::check(&mut app, &registry, None).unwrap();
        let files = super::super::render_application(&app, &registry, Map::new(), false).unwrap();
        let xml = std::str::from_utf8(&files["src/main/mule/application.xml"]).unwrap();
        assert!(xml.contains("<ee:dynamic-evaluate expression=\"#[vars.script]\">"));
        assert!(xml.contains("<ee:parameters>#[{message: payload}]</ee:parameters>"));
        assert!(xml.contains("<ee:cache>\n"));
        assert!(xml.contains("<logger message=\"cached\""));
    }

    #[test]
    fn secure_configuration_properties_selects_the_crafted_java_loader() {
        let temp = tempfile::tempdir().unwrap();
        let group = "com.mulesoft.modules";
        let artifact = "mule-secure-configuration-property-module";
        let version = "1.3.1";
        let root = temp.path();
        let path = root.join("com/mulesoft/modules").join(artifact).join(version)
            .join(format!("{artifact}-{version}-mule-plugin.jar"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut jar = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        jar.start_file(DESCRIPTOR, zip::write::SimpleFileOptions::default()).unwrap();
        jar.write_all(br#"{"extensionModelLoaderDescriptor":{"id":"crafted","attributes":{"type":"example.SecureDelegate"}}}"#)
            .unwrap();
        jar.finish().unwrap();

        let selected = connector(root, &path).unwrap().unwrap();
        assert_eq!(selected.key.group, group);
        assert!(requires_connector_model(group, artifact));
        assert!(matches!(selected.entry, Loader::Java { crafted: true, ref class, ref version }
            if class == "example.SecureDelegate" && version == "1.3.1"));
    }
}
