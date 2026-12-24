use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_yaml::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const GROUP: &str = "68ef9520-24e9-4cf2-b2f5-620025690913";
const CATALOG: &str = include_str!("catalog.yaml");
const PACKAGE: &str = include_str!("package.json");
const LOCK: &str = include_str!("package-lock.json");
const ENGINE: &str = include_str!("engine.cjs");
const SEVERITIES: [&str; 3] = ["violation", "warning", "info"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    spec: Option<PathBuf>,
    #[serde(default)]
    rules: BTreeMap<String, BTreeMap<String, bool>>,
}

#[derive(Deserialize)]
struct Ruleset {
    id: String,
    version: String,
    sha256: String,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
    description: String,
    severity: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Pass,
    Fail,
    Skip,
}

#[derive(Serialize)]
struct Outcome<'a> {
    ruleset: &'a str,
    ruleset_version: &'a str,
    rule: &'a str,
    severity: &'a str,
    status: Status,
    findings: usize,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

#[derive(Deserialize, Default)]
struct Evaluation {
    dialect: String,
    results: BTreeMap<String, Vec<String>>,
}

fn enabled(policy: &Policy, ruleset: &Ruleset, rule: &str) -> bool {
    policy
        .rules
        .get(&ruleset.id)
        .and_then(|rules| rules.get(rule))
        .copied()
        .unwrap_or(true)
}

fn validate_policy(policy: &Policy, catalog: &[Ruleset]) -> Result<()> {
    for (id, entries) in &policy.rules {
        let ruleset = catalog
            .iter()
            .find(|ruleset| &ruleset.id == id)
            .with_context(|| format!("Unknown ruleset `{id}`"))?;
        for key in entries.keys() {
            ensure!(
                ruleset.rules.iter().any(|rule| &rule.id == key),
                "Unknown rule `{id}/{key}`"
            );
        }
    }
    Ok(())
}

fn filtered_profile(ruleset: &Ruleset, policy: &Policy, source: &str) -> Result<String> {
    let mut profile: serde_yaml::Mapping = serde_yaml::from_str(source)?;
    let mut expected = BTreeMap::new();
    for severity in SEVERITIES {
        let entries = profile
            .entry(Value::String(severity.into()))
            .or_insert_with(|| Value::Sequence(Vec::new()));
        let sequence = entries
            .as_sequence_mut()
            .context("Invalid profile severity list")?;
        for id in sequence.iter() {
            let id = id.as_str().context("Invalid profile rule ID")?;
            ensure!(
                expected.insert(id.to_owned(), severity).is_none(),
                "Duplicate profile rule ID"
            );
        }
        sequence.retain(|id| id.as_str().is_some_and(|id| enabled(policy, ruleset, id)));
    }
    let entries = profile
        .get_mut("validations")
        .and_then(Value::as_mapping_mut)
        .context("Missing profile validations")?;
    ensure!(
        entries.len() == ruleset.rules.len() && expected.len() == ruleset.rules.len(),
        "Exchange profile {} does not match its pinned rule catalog",
        ruleset.id
    );
    for rule in &ruleset.rules {
        ensure!(
            expected.get(&rule.id) == Some(&rule.severity.as_str())
                && entries.contains_key(&rule.id),
            "Exchange rule {}/{} does not match its catalog",
            ruleset.id,
            rule.id
        );
    }
    entries.retain(|id, _| id.as_str().is_some_and(|id| enabled(policy, ruleset, id)));
    Ok(format!(
        "#%Validation Profile 1.0\n{}",
        serde_yaml::to_string(&profile)?
    ))
}

fn cache() -> Result<PathBuf> {
    let home = super::models::home()?;
    fs::create_dir_all(&home)?;
    let key = super::digest([LOCK, ENGINE, CATALOG].concat().as_bytes());
    let cache = home.join(format!("api-check-{}", &key[..16]));
    if cache.join("ready").is_file() {
        return Ok(cache);
    }

    let stage = tempfile::tempdir_in(&home)?;
    let root = stage.path();
    fs::write(root.join("package.json"), PACKAGE)?;
    fs::write(root.join("package-lock.json"), LOCK)?;
    fs::write(root.join("engine.cjs"), ENGINE)?;
    let output = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
        .args([
            "ci",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--cache",
            ".npm",
        ])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .context("Node.js and npm are required to set up the API rules engine")?;
    if !output.status.success() {
        bail!(
            "Could not install the pinned API rules engine: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let npm_cache = root.join(".npm");
    if npm_cache.exists() {
        fs::remove_dir_all(npm_cache)?;
    }
    fs::write(root.join("ready"), [])?;
    if let Err(error) = fs::rename(root, &cache) {
        if !cache.join("ready").is_file() {
            return Err(error).context("Could not publish the API rules cache");
        }
    }
    Ok(cache)
}

fn profile(cache: &Path, ruleset: &Ruleset) -> Result<String> {
    let filename = format!("{}-{}-ruleset.zip", ruleset.id, ruleset.version);
    let saved = cache.join(&filename);
    let bytes = if saved.is_file() {
        fs::read(&saved)?
    } else {
        let url = format!(
            "https://maven.anypoint.mulesoft.com/api/v3/maven/{GROUP}/{}/{}/{filename}",
            ruleset.id, ruleset.version
        );
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--max-time",
                "60",
                &url,
            ])
            .stdin(Stdio::null())
            .output()
            .context("curl is required to obtain the pinned Exchange rulesets")?;
        ensure!(
            output.status.success(),
            "Could not download {} {} from Exchange: {}",
            ruleset.id,
            ruleset.version,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        output.stdout
    };
    ensure!(
        super::digest(&bytes) == ruleset.sha256,
        "Archive checksum mismatch for {} {} at {}",
        ruleset.id,
        ruleset.version,
        saved.display()
    );
    if !saved.is_file() {
        use std::io::Write;
        let mut temp = tempfile::NamedTempFile::new_in(cache)?;
        temp.write_all(&bytes)?;
        if let Err(error) = temp.persist_noclobber(&saved) {
            if error.error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(error.into());
            }
        }
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    let mut source = String::new();
    archive
        .by_name("ruleset.yaml")?
        .take(1_048_576)
        .read_to_string(&mut source)?;
    Ok(source)
}

fn evaluate(spec: &Path, root: &Path, policy: &Policy, catalog: &[Ruleset]) -> Result<Evaluation> {
    let active = catalog
        .iter()
        .filter(|set| set.rules.iter().any(|rule| enabled(policy, set, &rule.id)))
        .collect::<Vec<_>>();
    if active.is_empty() {
        return Ok(Evaluation::default());
    }
    let stage = tempfile::tempdir()?;
    let cache = cache()?;
    let mut command = Command::new("node");
    command
        .arg(cache.join("engine.cjs"))
        .arg(spec)
        .arg(root)
        .stdin(Stdio::null());
    for ruleset in active {
        let path = stage.path().join(format!("{}.yaml", ruleset.id));
        fs::write(
            &path,
            filtered_profile(ruleset, policy, &profile(&cache, ruleset)?)?,
        )?;
        command.arg(path);
    }
    let output = command
        .output()
        .context("Node.js is required to run the pinned AML rules engine")?;
    ensure!(
        output.status.success(),
        "API evaluation failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    serde_json::from_slice(&output.stdout).context("Invalid report from the AML rules engine")
}

fn report<'a>(
    policy: &Policy,
    catalog: &'a [Ruleset],
    evaluation: &Evaluation,
) -> Result<Vec<Outcome<'a>>> {
    let mut outcomes = Vec::new();
    for ruleset in catalog {
        let active: BTreeSet<_> = ruleset
            .rules
            .iter()
            .filter(|rule| enabled(policy, ruleset, &rule.id))
            .map(|rule| rule.id.as_str())
            .collect();
        let incompatible =
            ruleset.id == "openapi-best-practices" && evaluation.dialect.starts_with("RAML");
        let results = evaluation.results.get(&ruleset.id);
        if !active.is_empty() && !incompatible {
            let findings = results.with_context(|| format!("Missing report for {}", ruleset.id))?;
            ensure!(
                findings.iter().all(|id| active.contains(id.as_str())),
                "Unexpected rule in {} report",
                ruleset.id
            );
        }
        for rule in &ruleset.rules {
            let findings = results
                .into_iter()
                .flatten()
                .filter(|id| *id == &rule.id)
                .count();
            let (status, reason) = if !enabled(policy, ruleset, &rule.id) {
                (Status::Skip, Some("disabled"))
            } else if incompatible {
                (Status::Skip, Some("requires OpenAPI"))
            } else if findings == 0 {
                (Status::Pass, None)
            } else {
                (Status::Fail, None)
            };
            outcomes.push(Outcome {
                ruleset: &ruleset.id,
                ruleset_version: &ruleset.version,
                rule: &rule.id,
                severity: &rule.severity,
                status,
                findings,
                message: &rule.description,
                reason,
            });
        }
    }
    Ok(outcomes)
}

pub(super) fn run(file: &Path, override_spec: Option<&Path>, json: bool) -> Result<bool> {
    let catalog: Vec<Ruleset> = serde_yaml::from_str(CATALOG)?;
    let file = file
        .canonicalize()
        .with_context(|| format!("Cannot open policy {}", file.display()))?;
    let policy: Policy = super::load(&file)?;
    validate_policy(&policy, &catalog)?;
    let base = super::input_base(&file);
    let spec = if let Some(spec) = override_spec {
        spec.to_owned()
    } else {
        base.join(
            policy
                .spec
                .as_deref()
                .context("Set spec in the check policy or pass --spec")?,
        )
    }
    .canonicalize()
    .context("Cannot open the selected API specification")?;
    ensure!(spec.is_file(), "Select a RAML or OpenAPI file");
    let root = if spec.starts_with(base) {
        base
    } else {
        super::input_base(&spec)
    };
    let evaluated = evaluate(&spec, root, &policy, &catalog)?;
    let results = report(&policy, &catalog, &evaluated)?;
    let failures = results
        .iter()
        .filter(|outcome| outcome.status == Status::Fail)
        .count();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "version": 1,
                "spec": spec,
                "results": results,
            }))?
        );
    } else {
        for outcome in &results {
            let status = match outcome.status {
                Status::Pass => "PASS",
                Status::Fail => "FAIL",
                Status::Skip => "SKIP",
            };
            println!(
                "{status:4} {}/{} [{}] {}",
                outcome.ruleset,
                outcome.rule,
                outcome.severity,
                outcome.reason.unwrap_or(outcome.message)
            );
        }
        let skipped = results
            .iter()
            .filter(|outcome| outcome.status == Status::Skip)
            .count();
        println!(
            "{} passed, {failures} failed, {skipped} skipped",
            results.len() - failures - skipped
        );
    }
    Ok(failures != 0)
}

#[cfg(test)]
#[path = "../../tests/unit/api_check.rs"]
mod tests;
