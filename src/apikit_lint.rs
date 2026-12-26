use super::{
    lint::{
        Diagnostic,
        Segment::{Index, Key},
    },
    project::References,
    App, Flow, Node,
};
use anyhow::{Context, Result};
use serde_yaml::Value;
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const METHODS: &[&str] = &[
    "get", "post", "put", "patch", "delete", "head", "options", "trace",
];

#[derive(Default)]
struct Contract {
    operations: BTreeSet<(String, String)>,
    base: Option<String>,
    partial: bool,
}

fn collect_routes(value: &Value, parent: &str, raml: bool, contract: &mut Contract) {
    let Some(paths) = value.as_mapping() else {
        contract.partial = true;
        return;
    };
    for (key, item) in paths {
        let Some(key) = key.as_str().filter(|key| key.starts_with('/')) else {
            continue;
        };
        let path = format!("{parent}{key}");
        let Some(methods) = item.as_mapping() else {
            contract.partial = true;
            continue;
        };
        if methods.contains_key("$ref") || methods.contains_key("type") {
            contract.partial = true;
        }
        for (method, _) in methods {
            if let Some(method) = method.as_str().filter(|method| METHODS.contains(method)) {
                contract
                    .operations
                    .insert((method.to_owned(), path.clone()));
            }
        }
        if raml {
            collect_routes(item, &path, true, contract);
        }
    }
}

fn url_base(url: &str) -> Option<String> {
    if url.contains(['{', '?', '#']) {
        return None;
    }
    let path = if let Some((_, rest)) = url.split_once("://") {
        rest.split_once('/').map(|(_, path)| path)?
    } else {
        url.strip_prefix('/')?
    };
    let path = path.trim_end_matches('/');
    (!path.is_empty()).then(|| format!("/{path}"))
}

fn contract(bytes: &[u8]) -> Result<Option<Contract>> {
    let text = std::str::from_utf8(bytes)?;
    let raw: Value = serde_yaml::from_str(text)?;
    let raml = text.trim_start_matches('\u{feff}').starts_with("#%RAML");
    let mut contract = Contract::default();
    let paths = if raml {
        if !text
            .trim_start_matches('\u{feff}')
            .starts_with("#%RAML 1.0")
        {
            return Ok(None);
        }
        contract.base = raw
            .get("baseUri")
            .and_then(Value::as_str)
            .and_then(url_base);
        &raw
    } else if raw.get("openapi").is_some() || raw.get("swagger").is_some() {
        contract.base = raw
            .get("basePath")
            .and_then(Value::as_str)
            .and_then(url_base)
            .or_else(|| {
                let servers = raw.get("servers")?.as_sequence()?;
                (servers.len() == 1)
                    .then(|| servers[0].get("url")?.as_str())
                    .flatten()
                    .and_then(url_base)
            });
        let Some(paths) = raw.get("paths") else {
            return Ok(None);
        };
        paths
    } else {
        return Ok(None);
    };
    collect_routes(paths, "", raml, &mut contract);
    Ok(Some(contract))
}

fn descendants(nodes: &[Node]) -> impl Iterator<Item = &Node> {
    let mut pending = nodes.iter().rev().collect::<Vec<_>>();
    std::iter::from_fn(move || {
        let node = pending.pop()?;
        pending.extend(node.children.iter().rev());
        Some(node)
    })
}

fn native_route(name: &str, config: &str) -> Option<(String, String)> {
    let exact = name.strip_suffix(config)?.strip_suffix(':')?;
    let (action, resource) = exact.split_once(':')?;
    let resource = resource.split(':').next()?.replace('\\', "/");
    (METHODS.contains(&action) && resource.starts_with('/')).then(|| (action.into(), resource))
}

fn maven_repository(input: &Path) -> Option<PathBuf> {
    let config = super::input_project(input)
        .and_then(|root| fs::read_to_string(root.join(".mvn/maven.config")).ok())
        .unwrap_or_default();
    let options = std::env::var("MAVEN_OPTS").unwrap_or_default();
    config
        .lines()
        .map(str::trim)
        .chain(options.split_whitespace())
        .find_map(|option| option.strip_prefix("-Dmaven.repo.local="))
        .map(|path| PathBuf::from(path.trim_matches(['\'', '"'])))
        .or_else(|| dirs::home_dir().map(|home| home.join(".m2/repository")))
}

fn api_resource(input: &Path, app: &App, reference: &str) -> Result<Option<Vec<u8>>> {
    if let Some(coordinate) = reference.strip_prefix("resource::") {
        let fields: Vec<_> = coordinate.splitn(6, ':').collect();
        let [group, artifact, version, classifier, packaging, entry] = fields.as_slice() else {
            return Ok(None);
        };
        if *packaging != "zip"
            || ![artifact, version, classifier]
                .iter()
                .all(|part| super::pinned_coordinate_part(part))
            || !group.split('.').all(super::pinned_coordinate_part)
            || [*artifact, *version]
                .iter()
                .any(|part| matches!(*part, "." | ".."))
        {
            return Ok(None);
        }
        super::safe_resource_name(entry)?;
        let Some(repo) = maven_repository(input) else {
            return Ok(None);
        };
        let archive = repo
            .join(group.replace('.', "/"))
            .join(artifact)
            .join(version)
            .join(format!("{artifact}-{version}-{classifier}.zip"));
        let file = match fs::File::open(&archive) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut archive = zip::ZipArchive::new(file)?;
        let entry = archive
            .by_name(entry)
            .with_context(|| format!("Find API entry in Maven dependency {coordinate}"))?;
        anyhow::ensure!(
            entry.size() <= 4 * 1024 * 1024,
            "APIKit contract is larger than 4 MiB"
        );
        let mut bytes = Vec::new();
        entry.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        anyhow::ensure!(
            bytes.len() <= 4 * 1024 * 1024,
            "APIKit contract is larger than 4 MiB"
        );
        Ok(Some(bytes))
    } else {
        let base = super::input_base(input);
        if let Some(bytes) = app
            .assets(base)?
            .remove(&format!("src/main/resources/{reference}"))
        {
            Ok(Some(bytes))
        } else {
            super::find_local_resource(base, reference)
        }
    }
}

fn location(
    diagnostic: Diagnostic,
    file: Option<usize>,
    flow: usize,
    field: &'static str,
) -> Diagnostic {
    let diagnostic = diagnostic.at(Key(field)).at(Index(flow)).at(Key("flows"));
    if let Some(file) = file {
        diagnostic.at(Index(file)).at(Key("files"))
    } else {
        diagnostic
    }
}

fn routers<'a>(flow: &'a Flow, app: &'a App) -> BTreeSet<&'a str> {
    // Keep the caller and its referenced routing flows in the same listener context.
    let mut pending = vec![flow];
    let mut visited = BTreeSet::new();
    let mut configs = BTreeSet::new();
    while let Some(flow) = pending.pop() {
        if !visited.insert(flow.name.as_str()) {
            continue;
        }
        for node in descendants(&flow.steps) {
            match node.component.as_str() {
                "apikit:router" => configs.extend(node.attrs.get("config-ref").map(String::as_str)),
                "core:flow-ref" => pending.extend(node.attrs.get("name").and_then(|name| {
                    app.flow_files()
                        .flat_map(|(_, flows)| flows)
                        .find(|flow| &flow.name == name)
                })),
                _ => {}
            }
        }
    }
    configs
}

pub(super) fn check(
    input: &Path,
    app: &App,
    existing: Option<&References>,
) -> Result<Vec<Diagnostic>> {
    let flows = app
        .flows
        .iter()
        .enumerate()
        .map(|(index, flow)| (None, index, flow))
        .chain(app.files.iter().enumerate().flat_map(|(file, entry)| {
            entry
                .flows
                .iter()
                .enumerate()
                .map(move |(index, flow)| (Some(file), index, flow))
        }))
        .collect::<Vec<_>>();
    let listeners = flows
        .iter()
        .filter_map(|&(file, index, flow)| {
            let source = flow
                .source
                .as_ref()
                .filter(|source| source.component == "http:listener")?;
            Some((file, index, source, routers(flow, app)))
        })
        .collect::<Vec<_>>();
    let mut diagnostics = Vec::new();
    for config in app
        .configuration_nodes()
        .filter(|node| node.component == "apikit:config")
    {
        let Some(name) = config.attrs.get("name") else {
            continue;
        };
        let listeners: Vec<_> = listeners
            .iter()
            .filter(|entry| entry.3.contains(name.as_str()))
            .collect();
        if listeners.is_empty() {
            continue;
        }
        let Some(spec) = config.attrs.get("api").or_else(|| config.attrs.get("raml")) else {
            continue;
        };
        if spec.contains("${") || spec.starts_with("#[") {
            continue;
        }
        let Some(bytes) = api_resource(input, app, spec)? else {
            continue;
        };
        let Some(contract) =
            contract(&bytes).with_context(|| format!("Read APIKit contract {spec}"))?
        else {
            continue;
        };
        let mut implemented = BTreeSet::new();
        let first = listeners[0];
        for &(file, index, flow) in &flows {
            if let Some(route) = native_route(&flow.name, name) {
                if !contract.partial && !contract.operations.contains(&route) {
                    diagnostics.push(location(
                        Diagnostic::new(
                            "apikit-unknown-route",
                            format!(
                                "Flow `{}` implements {} {}, which is absent from `{spec}`.",
                                flow.name,
                                route.0.to_uppercase(),
                                route.1
                            ),
                        ),
                        file,
                        index,
                        "name",
                    ));
                }
                implemented.insert(route);
            }
        }
        if let Some(existing) = existing {
            implemented.extend(
                existing
                    .flows
                    .iter()
                    .filter_map(|flow| native_route(flow, name)),
            );
        }
        for mapping in
            descendants(&config.children).filter(|node| node.component == "apikit:flow-mapping")
        {
            let (Some(action), Some(resource), Some(target)) = (
                mapping.attrs.get("action"),
                mapping.attrs.get("resource"),
                mapping.attrs.get("flow-ref"),
            ) else {
                continue;
            };
            let route = (action.to_lowercase(), resource.clone());
            let found = flows.iter().any(|entry| &entry.2.name == target)
                || existing.is_some_and(|existing| existing.flows.contains(target));
            if !found || !contract.partial && !contract.operations.contains(&route) {
                diagnostics.push(location(Diagnostic::new("apikit-flow-mapping", format!(
                    "APIKit mapping for {} {} must target an existing flow and an operation in `{spec}`. Target: `{target}`.", action.to_uppercase(), resource
                )), first.0, first.1, "steps"));
            } else {
                implemented.insert(route);
            }
        }
        for (action, path) in contract.operations.difference(&implemented) {
            let expected = format!("{action}:{}:{name}", path.replace('/', "\\"));
            diagnostics.push(location(Diagnostic::new("apikit-missing-route", format!(
                "`{spec}` declares {} {path}. Add a flow named `{expected}` or an explicit APIKit mapping.", action.to_uppercase()
            )), first.0, first.1, "steps"));
        }
        for (file, index, source, _) in listeners {
            if let (Some(base), Some(path)) = (
                &contract.base,
                source
                    .attrs
                    .get("path")
                    .filter(|path| !path.contains(['$', '#', '{']))
                    .and_then(|path| path.strip_suffix("/*")),
            ) {
                if !path.is_empty() && path != base {
                    diagnostics.push(location(
                        Diagnostic::new(
                            "apikit-base-path",
                            format!(
                                "Listener base path `{path}` differs from `{base}` in `{spec}`."
                            ),
                        )
                        .at(Key("path"))
                        .at(Key("parameters")),
                        *file,
                        *index,
                        "source",
                    ));
                }
            }
        }
    }
    Ok(diagnostics)
}
