use super::{esc, load, project, Map, CORE};
use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

mod maven;
mod render;

const HTTP: &str = "http://www.mulesoft.org/schema/mule/http";
const MANIFEST: &str = ".mewl/generated-tests.json";

#[derive(Args)]
pub(super) struct TestArgs {
    /// Project directory containing pom.xml and src/main/mule.
    #[arg(long, default_value = ".")]
    project: PathBuf,
    /// Test definition relative to the project directory.
    #[arg(long, default_value = "application.tests.mewl")]
    file: PathBuf,
    /// Export HTTP cases to a Postman collection as well.
    #[arg(long)]
    postman: bool,
    /// Show the files that would be written.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    munit_version: Option<String>,
    tests: Vec<Test>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Test {
    name: String,
    flow: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    http: Option<Http>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mocks: Vec<Mock>,
    cases: Vec<Case>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Http {
    method: String,
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    input: Value,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    headers: Map<String>,
    expect: Expect,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    #[serde(
        default,
        deserialize_with = "present_json",
        skip_serializing_if = "Option::is_none"
    )]
    payload: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mock {
    functionality: String,
    name: String,
    processor: String,
    #[serde(default)]
    attributes: Map<String>,
    #[serde(
        default,
        deserialize_with = "present_json",
        skip_serializing_if = "Option::is_none"
    )]
    payload: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn present_json<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(input).map(Some)
}

fn is_slot(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

fn discover<'a>(documents: &'a [Document<'a>]) -> Result<Map<Node<'a, 'a>>> {
    let mut flows = Map::new();
    for document in documents {
        let root = document.root_element();
        ensure!(
            root.has_tag_name((CORE, "mule")),
            "Expected a Mule XML configuration"
        );
        for node in root.children().filter(|node| {
            node.has_tag_name((CORE, "flow")) || node.has_tag_name((CORE, "sub-flow"))
        }) {
            let name = node
                .attribute("name")
                .context("Found a flow without a name")?;
            ensure!(
                flows.insert(name.into(), node).is_none(),
                "Multiple flows use the name {name}"
            );
        }
    }
    ensure!(
        !flows.is_empty(),
        "No Mule flows found under src/main/mule. Generate or import the application first."
    );
    Ok(flows)
}

fn listener<'a, 'input>(flow: Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    flow.children()
        .find(|node| node.has_tag_name((HTTP, "listener")))
}

fn listener_config<'a>(documents: &'a [Document<'a>], node: Node<'_, '_>) -> Option<Node<'a, 'a>> {
    let config = node.attribute("config-ref")?;
    documents
        .iter()
        .flat_map(|document| document.root_element().children())
        .find(|node| {
            node.has_tag_name((HTTP, "listener-config")) && node.attribute("name") == Some(config)
        })
}

fn matches_listener_path(template: &str, path: &str) -> bool {
    let mut segments = path.split('/');
    for part in template.split('/') {
        if part == "*" {
            return true;
        }
        let Some(segment) = segments.next() else {
            return false;
        };
        if part.starts_with('{') && part.ends_with('}') {
            if segment.is_empty() {
                return false;
            }
        } else if let Some(prefix) = part.strip_suffix('*') {
            return segment.starts_with(prefix);
        } else if part != segment {
            return false;
        }
    }
    segments.next().is_none()
}

fn starter(flows: &Map<Node<'_, '_>>) -> Definition {
    let tests = flows
        .keys()
        .enumerate()
        .map(|(index, flow)| {
            let name = flow
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|part| !part.is_empty())
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>()
                .join("-");
            Test {
                name: format!(
                    "{}-{}",
                    if name.is_empty() {
                        "flow"
                    } else {
                        &name[..name.len().min(80)]
                    },
                    index + 1
                ),
                flow: flow.clone(),
                http: None,
                mocks: Vec::new(),
                cases: Vec::new(),
            }
        })
        .collect();
    Definition {
        version: 1,
        munit_version: None,
        tests,
    }
}

fn processor_matches(node: Node<'_, '_>, processor: &str) -> bool {
    let Some((prefix, name)) = processor.split_once(':') else {
        return false;
    };
    let namespace = if matches!(prefix, "core" | "mule") {
        Some(CORE)
    } else {
        node.lookup_namespace_uri(Some(prefix))
    };
    node.tag_name().name() == name
        && namespace.is_some()
        && node.tag_name().namespace() == namespace
}

fn mock_matches(mock: &Mock, root: Node<'_, '_>, flows: &Map<Node<'_, '_>>) -> bool {
    let mut pending = vec![root];
    let mut seen = BTreeSet::new();
    while let Some(flow) = pending.pop() {
        if !seen.insert(flow.attribute("name")) {
            continue;
        }
        for node in flow.descendants().filter(Node::is_element) {
            if processor_matches(node, &mock.processor)
                && mock.attributes.iter().all(|(key, value)| {
                    let name = if let Some(local) = key.strip_prefix("doc:") {
                        ("http://www.mulesoft.org/schema/mule/documentation", local)
                    } else {
                        ("", key.as_str())
                    };
                    let value_at_node = if name.0.is_empty() {
                        node.attribute(name.1)
                    } else {
                        node.attribute(name)
                    };
                    value_at_node == Some(value)
                })
            {
                return true;
            }
            if node.has_tag_name((CORE, "flow-ref")) {
                if let Some(next) = node.attribute("name").and_then(|name| flows.get(name)) {
                    pending.push(*next);
                }
            }
        }
    }
    false
}

fn verify(
    test: &Test,
    flows: &Map<Node<'_, '_>>,
    documents: &[Document<'_>],
) -> Result<Option<u16>> {
    let flow = *flows
        .get(&test.flow)
        .with_context(|| format!("Test {} references unknown flow {}", test.name, test.flow))?;
    let port = if let Some(http) = &test.http {
        let listener =
            listener(flow).context("HTTP tests must target a flow with an HTTP listener")?;
        let config = listener_config(documents, listener)
            .context("The HTTP listener must reference a local HTTP listener configuration")?;
        let connection = config
            .children()
            .find(|node| node.has_tag_name((HTTP, "listener-connection")))
            .context("The HTTP listener must have a local listener connection")?;
        ensure!(
            connection
                .attribute("protocol")
                .unwrap_or("HTTP")
                .eq_ignore_ascii_case("HTTP"),
            "Same-app end-to-end tests require an HTTP listener connection"
        );
        ensure!(
            matches!(
                http.method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
            ),
            "Expected an uppercase HTTP method"
        );
        ensure!(
            http.path.starts_with('/')
                && !http.path.starts_with("//")
                && !http.path.contains(['?', '#', '{', '}', '\\'])
                && !http.path.chars().any(char::is_whitespace),
            "HTTP test path must be a local path without query parameters"
        );
        let base_path = config.attribute("basePath").unwrap_or("");
        if let Some(path) = listener
            .attribute("path")
            .filter(|path| !path.contains(['$', '#']) && !base_path.contains(['$', '#']))
        {
            let template = format!(
                "{}/{}",
                base_path.trim_end_matches('/'),
                path.trim_start_matches('/')
            );
            ensure!(
                matches_listener_path(&template, &http.path),
                "HTTP test path {} does not match listener path {template}",
                http.path
            );
        }
        if let Some(methods) = listener
            .attribute("allowedMethods")
            .filter(|methods| !methods.contains(['$', '{', '#']))
        {
            ensure!(
                methods
                    .split(',')
                    .any(|method| method.trim().eq_ignore_ascii_case(&http.method)),
                "Listener does not allow {}",
                http.method
            );
        }
        let configured = connection
            .attribute("port")
            .and_then(|port| port.parse().ok());
        if let (Some(explicit), Some(configured)) = (http.port, configured) {
            ensure!(
                explicit == configured,
                "HTTP test port {explicit} differs from the listener port {configured}"
            );
        }
        let port = http
            .port
            .or(configured)
            .context("Set http.port in the test definition when the listener port is a property")?;
        ensure!(port != 0, "HTTP tests need a fixed, nonzero listener port");
        Some(port)
    } else {
        None
    };
    let mut cases = BTreeSet::new();
    for case in &test.cases {
        ensure!(
            is_slot(&case.name) && cases.insert(&case.name),
            "Invalid or duplicate case {}",
            case.name
        );
        ensure!(
            case.expect.payload.is_some() || case.expect.status.is_some(),
            "Case {} needs expect.payload or expect.status",
            case.name
        );
        if port.is_none() {
            ensure!(
                case.expect.status.is_none() && case.headers.is_empty(),
                "HTTP status and headers require an HTTP test"
            );
        }
        if let Some(status) = case.expect.status {
            ensure!(
                (200..=599).contains(&status),
                "Expected HTTP status must be between 200 and 599"
            );
        }
        for (key, value) in &case.headers {
            ensure!(
                !key.is_empty()
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
                    && !value.chars().any(char::is_control),
                "Invalid HTTP header: {key}"
            );
        }
    }
    let mut mocks = BTreeSet::new();
    for mock in &test.mocks {
        ensure!(
            is_slot(&mock.functionality)
                && is_slot(&mock.name)
                && mocks.insert((&mock.functionality, &mock.name)),
            "Invalid or duplicate mock {}",
            mock.name
        );
        ensure!(
            mock.payload.is_some() != mock.error.is_some(),
            "Mock {} needs exactly one of payload or error",
            mock.name
        );
        if let Some(error) = &mock.error {
            ensure!(
                super::split(error).is_ok(),
                "Use namespace:TYPE for mock errors"
            );
        }
        ensure!(
            mock_matches(mock, flow, flows),
            "Mock {} does not match a processor reachable from {}",
            mock.name,
            test.flow
        );
    }
    Ok(port)
}

fn generated_changes(root: &Path, files: Map<Vec<u8>>) -> Result<Vec<project::FileChange>> {
    let path = project::output_path(root, MANIFEST)?;
    let original = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => Some(fs::read(&path)?),
        Ok(_) => bail!("Expected a regular generated-test manifest"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut hashes: Map<String> = original
        .as_deref()
        .map(serde_json::from_slice)
        .transpose()?
        .unwrap_or_default();
    let mut changes = Vec::new();
    let stale = hashes
        .keys()
        .filter(|name| {
            !files.contains_key(*name)
                && (name.starts_with("src/test/munit/mewl-")
                    || name.starts_with("src/test/resources/config/mewl/")
                    || name.starts_with("src/test/resources/fixtures/mewl/")
                    || name.starts_with("src/test/resources/mocks/"))
        })
        .cloned()
        .collect::<Vec<_>>();
    for name in stale {
        let path = project::output_path(root, &name)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                let before = fs::read(&path)?;
                ensure!(hashes.get(&name) == Some(&super::digest(&before)), "Stale generated test file has local changes: {name}. Move the file aside before regenerating.");
                changes.push(project::FileChange::remove(path, before));
            }
            Ok(_) => bail!("Stale generated test output is not a regular file: {name}"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        hashes.remove(&name);
    }
    for (name, bytes) in files {
        let hash = super::digest(&bytes);
        for change in project::plan_changes(root, Map::from([(name.clone(), bytes)]), true)? {
            if let Some(before) = &change.before {
                ensure!(hashes.get(&name) == Some(&super::digest(before)), "Generated test file has local changes: {name}. Move the file aside before regenerating.");
            }
            changes.push(change);
        }
        hashes.insert(name, hash);
    }
    let after = serde_json::to_vec_pretty(&hashes)?;
    if original.as_ref() != Some(&after) {
        changes.push(project::FileChange::new(path, original, after));
    }
    Ok(changes)
}

pub(super) fn run(args: TestArgs) -> Result<()> {
    let root = args.project.canonicalize()?;
    let pom = fs::read_to_string(project::output_path(&root, "pom.xml")?)
        .context("Expected an existing Mule Maven project")?;
    project::validate_pom(pom.as_bytes())?;
    let mut paths = Vec::new();
    project::walk(&root, &root.join("src/main/mule"), &mut paths)?;
    paths.sort();
    let xml = paths
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "xml"))
        .map(fs::read_to_string)
        .collect::<std::io::Result<Vec<_>>>()?;
    let documents = xml
        .iter()
        .map(|xml| Document::parse(xml))
        .collect::<Result<Vec<_>, _>>()?;
    let flows = discover(&documents)?;
    let name = args
        .file
        .to_str()
        .context("Expected a UTF-8 test definition path")?;
    ensure!(
        name.ends_with(".tests.mewl"),
        "Use a separate .tests.mewl file for tests"
    );
    let input = project::output_path(&root, name)?;
    let has_definition = match fs::symlink_metadata(&input) {
        Ok(metadata) if metadata.is_file() => true,
        Ok(_) => bail!("Expected a regular test definition: {}", input.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    if !has_definition {
        let contents = serde_yaml::to_string(&starter(&flows))?;
        if !args.dry_run {
            project::write_into(&root, Map::from([(name.into(), contents.into_bytes())]))?;
        }
        println!(
            "{} {}. Add cases with expectations, then run mewl generate tests again.",
            if args.dry_run {
                "Would create"
            } else {
                "Created"
            },
            input.display()
        );
        return Ok(());
    }
    let definition: Definition = load(&input)?;
    ensure!(
        definition.version == 1,
        "Unsupported test definition version"
    );
    let munit_version = definition.munit_version.as_deref();
    ensure!(
        munit_version.is_none_or(super::pinned_version),
        "Use a pinned MUnit version"
    );
    let mut files = Map::new();
    let mut postman = Vec::new();
    let mut names = BTreeSet::new();
    for test in &definition.tests {
        ensure!(
            is_slot(&test.name) && names.insert(&test.name),
            "Invalid or duplicate suite {}",
            test.name
        );
        if test.cases.is_empty() {
            continue;
        }
        let port = verify(test, &flows, &documents)
            .with_context(|| format!("Test suite {}", test.name))?;
        render::suite(test, port, &mut files)?;
        if args.postman {
            if let Some(port) = port {
                postman.push(render::postman_group(test, port));
            }
        }
    }
    if files.is_empty() {
        println!(
            "No runnable cases. Add expectations to {}.",
            input.display()
        );
        if !project::output_path(&root, MANIFEST)?.exists() {
            return Ok(());
        }
    } else {
        files.insert(
            "pom.mewl-tests.xml".into(),
            maven::test_pom(&pom, munit_version)?.into_bytes(),
        );
        if args.postman {
            ensure!(
                !postman.is_empty(),
                "Postman export needs at least one HTTP test case"
            );
            files.insert(
                "postman/mewl-tests.postman_collection.json".into(),
                serde_json::to_vec_pretty(&render::collection(postman))?,
            );
        }
    }
    let runnable = !files.is_empty();
    let changes = generated_changes(&root, files)?;
    let options = super::preflight::Options {
        dry_run: args.dry_run,
        ..Default::default()
    };
    let report = super::preflight::finish(changes, options)?;
    super::preflight::report(&report, false, args.dry_run)?;
    if runnable && !args.dry_run {
        println!("Run MUnit with mvn -f pom.mewl-tests.xml test");
    }
    Ok(())
}
