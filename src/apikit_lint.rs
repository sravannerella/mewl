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

fn encode_resource(path: &str) -> String {
    path.replace('/', "\\").replace('{', "(").replace('}', ")")
}

pub(super) fn flow_name(action: &str, path: &str, config: &str) -> String {
    format!("{action}:{}:{config}", encode_resource(path))
}

// Limit rewrites to native APIKit routes owned by a config in the application.
pub(super) fn renamed_flows(app: &App) -> Result<super::Map<String>> {
    let configs: BTreeSet<_> = app.configuration_nodes()
        .filter(|node| node.component == "apikit:config")
        .filter_map(|node| node.attrs.get("name"))
        .collect();
    let mut renamed = super::Map::new();
    let mut names = BTreeSet::new();
    for (_, flows) in app.flow_files() {
        for flow in flows {
            let mut name = flow.name.clone();
            if configs.iter().any(|config| native_route(&name, config).is_some()) {
                let (method, tail) = name.split_once(':').context("Invalid native APIKit flow name")?;
                let (path, suffix) = tail.split_once(':').context("Missing APIKit config in flow name")?;
                name = format!("{method}:{}:{suffix}", encode_resource(path));
            }
            anyhow::ensure!(names.insert(name.clone()), "Duplicate flow name after APIKit route encoding: {name}");
            if flow.name != name {
                renamed.insert(flow.name.clone(), name);
            }
        }
    }
    Ok(renamed)
}

fn native_route(name: &str, config: &str) -> Option<(String, String)> {
    let exact = name.strip_suffix(config)?.strip_suffix(':')?;
    let (action, resource) = exact.split_once(':')?;
    let resource = resource.split(':').next()?.replace('\\', "/").replace('(', "{").replace(')', "}");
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

fn has_local_contract(input: &Path, app: &App) -> Result<bool> {
    fn is_contract(bytes: &[u8]) -> bool {
        contract(bytes).is_ok_and(|spec| spec.is_some())
    }

    let base = super::input_base(input);
    let mut roots = vec![
        base.join(".mewl/api"),
        base.join("resources/api"),
        base.join("src/main/resources/api"),
    ];
    if let Some(project) = super::input_project(input) {
        let directory = project.join("src/main/resources/api");
        if !roots.contains(&directory) {
            roots.push(directory);
        }
    }
    for root in roots {
        let mut paths = Vec::new();
        super::project::walk(&root, &root, &mut paths)?;
        for path in paths {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "raml" | "yaml" | "yml" | "json"
                    )
                })
                && fs::metadata(&path)?.len() <= 4 * 1024 * 1024
                && is_contract(&fs::read(path)?)
            {
                return Ok(true);
            }
        }
    }
    Ok(app
        .assets(base)?
        .into_iter()
        .any(|(path, bytes)| path.starts_with("src/main/resources/api/") && is_contract(&bytes)))
}

fn listener_properties(input: &Path, app: &App) -> Result<Vec<Value>> {
    let base = super::input_base(input);
    let defaults = super::defaults::InitDefaults::load(base)?;
    let mut values = Vec::new();
    for pattern in app
        .configuration_nodes()
        .filter(|node| node.is_regular_properties())
        .filter_map(|node| node.property_file())
    {
        let paths = if super::properties::is_environment_file(pattern) {
            super::properties::environment_paths(pattern, &defaults).collect::<Vec<_>>()
        } else if pattern.contains("${") || pattern.starts_with("#[") {
            continue;
        } else {
            vec![pattern.to_owned()]
        };
        for path in paths
            .into_iter()
            .filter(|path| path.ends_with(".yaml") || path.ends_with(".yml"))
        {
            if let Some(bytes) = super::find_local_resource(base, &path)? {
                if let Ok(value) = serde_yaml::from_slice(&bytes) {
                    values.push(value);
                }
            }
        }
    }
    Ok(values)
}

fn listener_path<'a>(node: &'a Node, properties: &'a [Value]) -> Option<&'a str> {
    let path = node.attrs.get("path")?;
    let Some(key) = path
        .strip_prefix("${")
        .and_then(|path| path.strip_suffix('}'))
    else {
        return Some(path);
    };
    let mut values = properties.iter().filter_map(|value| {
        value
            .get(key)
            .or_else(|| {
                key.split('.')
                    .try_fold(value, |value, part| value.get(part))
            })
            .and_then(Value::as_str)
    });
    let first = values.next();
    Some(
        first
            .filter(|first| values.all(|value| value == *first))
            .unwrap_or(path),
    )
}

fn overlaps(left: &Node, right: &Node, api_listener: bool, properties: &[Value]) -> bool {
    let (Some(left_path), Some(right_path)) = (
        listener_path(left, properties),
        listener_path(right, properties),
    ) else {
        return false;
    };
    let shared_path = left_path == right_path
        || api_listener
            && left_path
                .strip_suffix('*')
                .is_some_and(|prefix| right_path.starts_with(prefix));
    if !shared_path {
        return false;
    }
    let (Some(left_methods), Some(right_methods)) = (
        left.attrs.get("allowedMethods"),
        right.attrs.get("allowedMethods"),
    ) else {
        return true;
    };
    left_methods.split(',').any(|method| {
        right_methods
            .split(',')
            .any(|other| method.trim().eq_ignore_ascii_case(other.trim()))
    })
}

fn same_listener_config(left: &Node, right: &Node, app: &App) -> bool {
    let left_config = left.attrs.get("config-ref");
    let right_config = right.attrs.get("config-ref");
    if left_config == right_config {
        return true;
    }
    let connection = |name: &str| {
        let config = app.configuration_nodes().find(|node| {
            node.component == "http:listener-config"
                && node.attrs.get("name").is_some_and(|value| value == name)
        })?;
        let connection = config
            .children
            .iter()
            .find(|node| node.component == "http:listener-connection")?;
        Some((
            connection
                .attrs
                .get("host")
                .map_or("0.0.0.0", String::as_str),
            connection.attrs.get("port")?.as_str(),
            connection
                .attrs
                .get("protocol")
                .map_or("HTTP", String::as_str),
            config.attrs.get("basePath").map_or("", String::as_str),
        ))
    };
    let left_binding = left_config.and_then(|name| connection(name));
    left_binding.is_some() && left_binding == right_config.and_then(|name| connection(name))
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
    let configs = app
        .configuration_nodes()
        .filter(|node| node.component == "apikit:config")
        .collect::<Vec<_>>();
    let external_config =
        existing.is_some_and(|refs| refs.configs.values().any(|kind| kind == "apikit:config"));
    let declares_api = app.api
        || !configs.is_empty()
        || !external_config && !listeners.is_empty() && has_local_contract(input, app)?;
    let has_router = listeners.iter().any(|entry| !entry.3.is_empty());
    if declares_api
        && !has_router
        && (app.api || !listeners.is_empty() || existing.is_none_or(|refs| refs.flows.is_empty()))
    {
        let missing = Diagnostic::new(
            "apikit-router-required",
            "An HTTP API needs an HTTP listener flow that reaches an apikit:router. Route contract operations through that entry flow.",
        );
        diagnostics.push(if let Some((file, index, _, _)) = listeners.first() {
            location(missing, *file, *index, "steps")
        } else {
            missing.at(Key(if app.api { "api" } else { "files" }))
        });
    }
    if declares_api && configs.is_empty() && !external_config {
        diagnostics.push(
            Diagnostic::new(
                "apikit-config-required",
                "An HTTP API needs a named apikit:config pointing to its RAML or OpenAPI contract.",
            )
            .at(Key("configs")),
        );
    }
    let properties = if listeners.iter().any(|entry| {
        entry
            .2
            .attrs
            .get("path")
            .is_some_and(|path| path.starts_with("${"))
    }) {
        listener_properties(input, app)?
    } else {
        Vec::new()
    };
    for (index, (file, flow, source, routes)) in listeners.iter().enumerate() {
        for (other_file, other_flow, other, other_routes) in &listeners[..index] {
            let (file, flow, source, other) = if routes.is_empty() && !other_routes.is_empty() {
                (*file, *flow, *other, *source)
            } else if !routes.is_empty() && other_routes.is_empty() {
                (*other_file, *other_flow, *source, *other)
            } else {
                (*file, *flow, *source, *other)
            };
            if !routes.is_disjoint(other_routes) {
                diagnostics.push(location(Diagnostic::new(
                    "apikit-duplicate-listener",
                    "More than one HTTP listener dispatches to the same APIKit configuration. Keep one listener for this API and use APIKit dispatch flows for its operations.",
                ), file, flow, "source"));
            } else if same_listener_config(source, other, app)
                && overlaps(
                    source,
                    other,
                    routes.is_empty() != other_routes.is_empty(),
                    &properties,
                )
            {
                diagnostics.push(location(Diagnostic::new(
                    "http-listener-overlap",
                    "This HTTP listener overlaps another listener on the same binding. Route API operations through the APIKit entry flow or give intentionally separate endpoints distinct paths or methods.",
                ), file, flow, "source"));
            }
        }
    }
    for config in configs {
        let Some(name) = config.attrs.get("name") else {
            continue;
        };
        let listeners: Vec<_> = listeners
            .iter()
            .filter(|entry| entry.3.contains(name.as_str()))
            .collect();
        if listeners.is_empty() {
            if has_router && existing.is_none_or(|refs| refs.flows.is_empty()) {
                diagnostics.push(Diagnostic::new(
                    "apikit-config-unrouted",
                    format!("APIKit configuration {name:?} has no reachable router from an HTTP listener."),
                ).at(Key("configs")));
            }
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
            let expected = flow_name(action, path, name);
            diagnostics.push(location(Diagnostic::new("apikit-missing-route", format!(
                "`{spec}` declares {} {path}. Add a flow named `{expected}` or an explicit APIKit mapping.", action.to_uppercase()
            )), first.0, first.1, "steps"));
        }
        for (file, index, source, _) in listeners {
            if let (Some(base), Some(path)) = (
                &contract.base,
                listener_path(source, &properties)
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
