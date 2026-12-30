use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const APP: &str = "name: demo\ngroup: com.example\nversion: '1.0.0'\nflows:\n  - name: demo\n    steps:\n      - logger: { message: Ready }\n";

struct Project {
    root: tempfile::TempDir,
}

impl Project {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }
    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mewl"))
            .args(args)
            .current_dir(self.root.path())
            .env("MEWL_HOME", self.path("cache"))
            .env("PATH", self.path("no-executables"))
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Output {
        let result = self.run(args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result
    }
    fn model(&self, prefix: &str, artifact: &str, components: Value) {
        self.ok(&["nicknames", "--json"]);
        let db = Connection::open(self.path("cache/models.sqlite3")).unwrap();
        let model = json!({
            "namespace":format!("http://www.mulesoft.org/schema/mule/{prefix}"),
            "schema":format!("http://www.mulesoft.org/schema/mule/{prefix}/current/mule-{prefix}.xsd"),
            "dependency":{"group":"com.example","artifact":artifact,"version":"1.0.0"},
            "components":components
        });
        db.execute("INSERT INTO models VALUES (1, 'com.example', ?1, '1.0.0', 'test-sha', ?2, ?3, '{}', '')",
            params![artifact, prefix, model.to_string()]).unwrap();
        db.execute("INSERT INTO typed_core_resolved_models VALUES (1, 'com.example', ?1, '1.0.0', 'test-sha')", [artifact]).unwrap();
        db.execute(
            "INSERT INTO selected_models VALUES (1, ?1, 'com.example', ?2, '1.0.0', 'test-sha')",
            [prefix, artifact],
        )
        .unwrap();
    }
}

fn diagnostics(output: Output) -> Value {
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["diagnostics"].clone()
}

#[test]
fn new_applications_pin_http_1_12_3_and_existing_pins_survive_init() {
    let project = Project::new();
    project.ok(&[".", "--name", "starter", "--output", "plain"]);
    project.ok(&[".", "--name", "starter-api", "--output", "api", "--with-api", "OAS"]);
    for path in ["plain/starter.mewl", "api/starter-api.mewl"] {
        let source = fs::read_to_string(project.path(path)).unwrap();
        assert!(source.contains("org.mule.connectors:mule-http-connector:1.12.3"));
    }
    let plain = "plain/starter.mewl";
    let source = fs::read_to_string(project.path(plain)).unwrap().replace(
        "org.mule.connectors:mule-http-connector:1.12.3",
        "org.mule.connectors:mule-http-connector:1.10.3",
    );
    project.write(plain, &source);
    project.ok(&[".", "--output", "plain"]);
    assert_eq!(fs::read_to_string(project.path(plain)).unwrap(), source);
}

#[test]
fn cache_only_and_later_project_install_reuse_a_model_without_maven() {
    let project = Project::new();
    project.model("cached", "mule-cached-connector", json!({"ping":{"role":"processor"}}));
    let coordinate = "com.example:mule-cached-connector:1.0.0";
    let result = project.ok(&["install", "--cache-only", "--", coordinate]);
    assert!(String::from_utf8_lossy(&result.stdout).contains("Reused cached model"));
    project.write("demo.mewl", format!("{APP}dependencies: [{coordinate}]\n"));
    project.ok(&["install", "demo.mewl"]);
    let pom = fs::read_to_string(project.path("pom.xml")).unwrap();
    assert!(pom.contains("<artifactId>mule-cached-connector</artifactId>"));
}

#[test]
fn folder_validation_reports_each_application_and_skips_auxiliary_files() {
    let project = Project::new();
    project.write("apps/good/main.mewl", APP);
    project.write("apps/nested/bad/main.mewl", "name: [");
    for path in [
        "apps/good/main.tests.mewl",
        "apps/target/copied.mewl",
        "apps/.git/copied.mewl",
        "apps/node_modules/copied.mewl",
    ] {
        project.write(path, "name: [");
    }
    project.write("apps/good/error.mewl", "fileName: common/error.xml\nflows: []\n");
    project.write("apps/good/backup.mewl", "format: mewl-roundtrip-v1\n");
    let output = project.run(&["validate", "apps", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let apps = report["applications"].as_array().unwrap();
    assert_eq!(apps.len(), 2);
    assert_eq!(apps[0]["diagnostics"], json!([]));
    assert_eq!(apps[1]["diagnostics"][0]["code"], "invalid-yaml");
}

#[test]
fn folder_generation_previews_and_writes_each_project_in_place() {
    let project = Project::new();
    project.write("apps/one/one.mewl", APP);
    project.write("apps/nested/two/two.mewl", "name: [");

    let failed = project.run(&["generate", "apps"]);
    assert!(!failed.status.success());
    assert!(!project.path("apps/one/pom.xml").exists());

    project.write("apps/nested/two/two.mewl", APP);
    let preview = project.ok(&["generate", "apps", "--dry-run", "--json"]);
    let changes: Vec<Value> = serde_json::from_slice(&preview.stdout).unwrap();
    for app in ["apps/one", "apps/nested/two"] {
        let pom = Path::new(app).join("pom.xml");
        assert!(changes.iter().any(|change| Path::new(change["path"].as_str().unwrap()).ends_with(&pom)));
        assert!(!project.path(app).join("pom.xml").exists());
    }
    project.ok(&["generate", "apps"]);
    assert!(project.path("apps/one/pom.xml").is_file());
    assert!(project.path("apps/nested/two/pom.xml").is_file());
}

#[test]
fn folder_check_continues_after_an_invalid_project_policy() {
    let project = Project::new();
    project.write("apps/first/main.mewl", APP);
    project.write("apps/second/main.mewl", APP);
    project.write("apps/first/.mewl/api-checks.yaml", "exchange: [");
    project.write("apps/second/.mewl/api-checks.yaml", "exchange: false\napplication_rules:\n  - id: demo-logger\n    message: Include a logger\n    require_components: [logger]\n");
    let output = project.run(&["check", "apps", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let projects = report["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    assert_eq!(projects[0]["status"], "error");
    assert_eq!(projects[1]["status"], "pass");
    let results = projects[1]["report"]["results"].as_array().unwrap();
    assert!(results.iter().any(|rule| rule["rule"] == "demo-logger" && rule["status"] == "pass"));
}

#[test]
fn policy_free_core_lookup_survives_unrelated_nicknames_and_full_output_is_explicit() {
    let project = Project::new();
    project.model(
        "cached",
        "mule-cached-connector",
        json!({"ping":{"role":"processor"}}),
    );
    project.write("demo.mewl", "dependencies: [not-remembered]\n");
    let model = project.ok(&["model", "--file", "demo.mewl", "--component", "core:logger"]);
    let component: Value = serde_json::from_slice(&model.stdout).unwrap();
    assert_eq!(component["role"], "processor");
    assert!(component.get("children_by_element").is_none());
    let compact = project.ok(&["model", "--file", "demo.mewl"]);
    let text = String::from_utf8(compact.stdout).unwrap();
    assert!(text.contains("core") && !text.contains("cached"));
    let full = project.ok(&["model", "--full"]);
    let registry: Value = serde_json::from_slice(&full.stdout).unwrap();
    assert!(registry["modules"]["cached"].is_object());
    let scoped = project.ok(&["model", "--file", "demo.mewl", "--full"]);
    let registry: Value = serde_json::from_slice(&scoped.stdout).unwrap();
    assert!(registry["modules"].get("cached").is_none());
}

#[test]
fn preview_is_read_only_and_matches_generated_source_and_output_resources() {
    let project = Project::new();
    project.write("demo.mewl", APP.replace("Ready", "'${feature.enabled}'"));
    let preview = project.ok(&[
        "generate",
        "demo.mewl",
        "--output",
        "out",
        "--dry-run",
        "--json",
    ]);
    let files: Value = serde_json::from_slice(&preview.stdout).unwrap();
    let paths: Vec<_> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert!(paths
        .iter()
        .any(|path| path.ends_with("out/src/main/mule/application.xml")));
    assert!(paths
        .iter()
        .any(|path| path.ends_with("out/src/main/resources/config/common.yaml")));
    assert!(!project.path("out").exists());
    assert!(!project.path("resources").exists());
    project.ok(&["generate", "demo.mewl", "--output", "out"]);
    assert!(paths.iter().all(|path| Path::new(path).is_file()));
    assert_eq!(
        fs::read(project.path(".mewl/config/common.yaml")).unwrap(),
        fs::read(project.path("out/src/main/resources/config/common.yaml")).unwrap()
    );
}

#[test]
fn failed_generation_does_not_write_properties_and_errors_carry_source_locations() {
    let project = Project::new();
    project.write(
        "demo.mewl",
        format!(
            "{}      - flow-ref: {{ name: missing }}\n",
            APP.replace("Ready", "'${feature.enabled}'")
        ),
    );
    let output = project.run(&["generate", "demo.mewl"]);
    assert!(!output.status.success());
    assert!(!project.path("resources").exists());
    assert!(!project.path("pom.xml").exists());
    let errors = diagnostics(project.run(&["validate", "demo.mewl", "--json"]));
    assert_eq!(errors[0]["code"], "flow-reference");
    assert_eq!(errors[0]["line"], 8);
    assert!(errors[0]["column"].as_u64().unwrap() > 14);
}

#[test]
fn in_place_environment_errors_agree_and_drift_is_guarded() {
    let project = Project::new();
    project.write("demo.mewl", APP);
    project.ok(&["generate"]);
    let path = project.path("src/main/mule/application.xml");
    let original = fs::read_to_string(&path).unwrap();
    project.write("demo.mewl", format!("{APP}configs:\n  components:\n    - configuration-properties: {{ file: 'config/${{mule.env}}.yaml' }}\n"));
    let errors = diagnostics(project.run(&["validate", "--json"]));
    assert!(errors[0]["message"]
        .as_str()
        .unwrap()
        .contains("No dev, qa, or prod resource"));
    assert!(!project
        .run(&["generate", "--dry-run", "--json"])
        .status
        .success());
    assert!(!project.run(&["generate"]).status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    project.write("demo.mewl", APP.replace("Ready", "Generated"));
    fs::write(&path, original.replace("Ready", "Manual")).unwrap();
    project.write("src/main/mule/unmanaged.xml", "<mule/>");
    let failure = project.run(&["generate"]);
    assert!(String::from_utf8_lossy(&failure.stderr).contains("Managed XML changed outside Mewl"));
    assert!(fs::read_to_string(&path).unwrap().contains("Manual"));
    project.ok(&["generate", "--allow-xml-drift"]);
    assert!(fs::read_to_string(&path).unwrap().contains("Generated"));
    assert_eq!(
        fs::read_to_string(project.path("src/main/mule/unmanaged.xml")).unwrap(),
        "<mule/>"
    );
}

#[test]
fn number_literals_are_checked_and_warm_generation_needs_no_maven() {
    let project = Project::new();
    project.model("example", "mule-example-connector", json!({
        "send":{"role":"processor","required":["count"],"parameters":{"count":{"type":"Number"}}}
    }));
    let source = APP
        .replace(
            "flows:",
            "dependencies: [com.example:mule-example-connector:1.0.0]\nflows:",
        )
        .replace(
            "logger: { message: Ready }",
            "example:send: { count: incorrect }",
        );
    project.write("demo.mewl", &source);
    let errors = diagnostics(project.run(&["validate", "--json"]));
    assert_eq!(errors[0]["code"], "parameter-type");
    for value in ["1", "'#[vars.count]'", "'${queue.count}'"] {
        project.write("demo.mewl", source.replace("incorrect", value));
        project.ok(&["validate", "--json"]);
    }
    project.ok(&["install"]);
    project.ok(&["generate"]);
    assert!(project.path("src/main/mule/application.xml").is_file());
}

#[test]
fn batch_preview_checks_all_projects_without_writing_project_outputs() {
    let project = Project::new();
    for name in ["first", "second"] {
        project.write(
            &format!("{name}/{name}.mewl"),
            APP.replace("name: demo", &format!("name: {name}")),
        );
    }
    let output = project.ok(&[
        "generate",
        "--project",
        "first",
        "--project",
        "second",
        "--dry-run",
        "--json",
    ]);
    let list: Value = serde_json::from_slice(&output.stdout).unwrap();
    for name in ["first", "second"] {
        assert!(list.as_array().unwrap().iter().any(|item| item["path"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{name}/pom.xml"))));
        assert!(!project.path(&format!("{name}/pom.xml")).exists());
    }
}

fn api_project() -> Project {
    let project = Project::new();
    project.model("http", "mule-http-connector", json!({
        "listener":{"role":"source","required":["path"],"optional":["config-ref"]},
        "listener-config":{"role":"config","required":["name"],"children":["http:listener-connection"]},
        "listener-connection":{"role":"child","required":["port"],"parameters":{"port":{"type":"Number"}}}
    }));
    project.model("apikit", "mule-apikit-module", json!({
        "config":{"role":"config","required":["name","api"],"children":["apikit:flow-mappings"]},
        "router":{"role":"processor","required":["config-ref"]},
        "flow-mappings":{"role":"child","children":["apikit:flow-mapping"]},
        "flow-mapping":{"role":"child","required":["action","resource","flow-ref"],"optional":["content-type"]}
    }));
    project
}

const ROUTES: &str = r#"name: demo
group: com.example
version: "1.0.0"
dependencies:
  - com.example:mule-http-connector:1.0.0
  - com.example:mule-apikit-module:1.0.0
configs:
  components:
    - http:listener-config: { name: listen, connection: { port: 8081 } }
    - apikit:config: { name: api, api: api/contract.yaml }
files:
  - fileName: demo.xml
    flows:
      - name: entry
        source:
          http:listener: { config-ref: listen, path: '/api/v1/*' }
        steps:
          - apikit:router: { config-ref: api }
      - name: 'get:\health:api'
        steps:
          - logger: { message: Ready }
"#;

#[test]
fn apikit_checks_raml_oas_native_and_explicit_mappings() {
    let project = api_project();
    let contract =
        "openapi: 3.0.3\nservers: [{ url: '/api/v1' }]\npaths: { /health: { get: {} } }\n";
    project.write("demo.mewl", ROUTES);
    project.write("resources/api/contract.yaml", contract);
    project.ok(&["validate", "--json"]);

    let parameterized = contract.replace("/health", "'/orders/{id}'");
    project.write("resources/api/contract.yaml", &parameterized);
    let native = ROUTES.replace(r"get:\health:api", r"get:\orders\(id):api");
    project.write("demo.mewl", &native);
    project.ok(&["validate", "--json"]);
    let old_name = native.replace("(id)", "{id}");
    project.write("demo.mewl", &old_name);
    project.ok(&["generate", "--output", "parameterized"]);
    let generated = fs::read_to_string(project.path("parameterized/src/main/mule/demo.xml")).unwrap();
    assert!(generated.contains(r#"name="get:\orders\(id):api""#));
    project.write("resources/api/contract.yaml", contract);
    project.write(
        "demo.mewl",
        ROUTES
            .replace("\\health", "\\wrong")
            .replace("/api/v1/", "/api/v2/"),
    );
    let errors = diagnostics(project.run(&["validate", "--json"]));
    let codes: Vec<_> = errors
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value["code"].as_str().unwrap())
        .collect();
    assert!(
        codes.contains(&"apikit-unknown-route")
            && codes.contains(&"apikit-missing-route")
            && codes.contains(&"apikit-base-path")
    );
    let failure = project.run(&["generate", "--dry-run", "--json"]);
    assert!(!failure.status.success());
    assert!(!project.path("src").exists());

    let mapping = r#"    - apikit:config: { name: api, api: api/contract.yaml }
      children:
        - apikit:flow-mappings: {}
          children:
            - apikit:flow-mapping: { resource: /health, action: get, flow-ref: health-handler }"#;
    let explicit = ROUTES
        .replace(
            "    - apikit:config: { name: api, api: api/contract.yaml }",
            mapping,
        )
        .replace("'get:\\health:api'", "health-handler");
    project.write("demo.mewl", &explicit);
    project.ok(&["validate", "--json"]);
    project.write(
        "demo.mewl",
        explicit.replace("flow-ref: health-handler", "flow-ref: missing"),
    );
    let errors = diagnostics(project.run(&["validate", "--json"]));
    assert_eq!(errors[0]["code"], "apikit-flow-mapping");

    let nested = ROUTES
        .replace("api/contract.yaml", "api/contract.raml")
        .replace("\\health", "\\system\\health");
    project.write("demo.mewl", nested);
    project.write("resources/api/contract.raml", "#%RAML 1.0\ntitle: Health\nbaseUri: http://localhost/api/v1\n/system:\n  /health:\n    get: {}\n");
    project.ok(&["validate", "--json"]);
}

#[test]
fn invalid_folded_http_port_points_at_its_scalar() {
    let project = api_project();
    project.write("demo.mewl", ROUTES.replace("8081", "not-a-port"));
    let errors = diagnostics(project.run(&["validate", "--json"]));
    assert_eq!(errors[0]["code"], "parameter-type");
    assert_eq!(errors[0]["line"], 9);
    let column = errors[0]["column"].as_u64().unwrap() as usize;
    let yaml = ROUTES.replace("8081", "not-a-port");
    assert!(yaml.lines().nth(8).unwrap()[column - 1..].starts_with("not-a-port"));
}

#[test]
fn apikit_reads_a_pinned_maven_api_archive_from_the_local_repository() {
    use std::io::{Cursor, Write};
    let project = api_project();
    project.write("pom.xml", "<project/>");
    project.write(
        ".mvn/maven.config",
        format!("-Dmaven.repo.local={}\n", project.path("repo").display()),
    );
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file("api.raml", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive
        .write_all(
            b"#%RAML 1.0\ntitle: Health\nbaseUri: http://localhost/api/v1\n/health:\n  get: {}\n",
        )
        .unwrap();
    project.write(
        "repo/com/example/spec/1.0.0/spec-1.0.0-raml.zip",
        archive.finish().unwrap().into_inner(),
    );
    let source = ROUTES.replace(
        "api/contract.yaml",
        "resource::com.example:spec:1.0.0:raml:zip:api.raml",
    );
    project.write("demo.mewl", &source);
    project.ok(&["validate", "--json"]);
    project.write("demo.mewl", source.replace("\\health", "\\wrong"));
    let errors = diagnostics(project.run(&["validate", "--json"]));
    assert_eq!(errors[0]["code"], "apikit-unknown-route");
}

#[test]
fn snapshot_preview_does_not_write_xml() {
    use sha2::{Digest, Sha256};
    let project = Project::new();
    project.write("demo.mewl", APP);
    project.ok(&["generate"]);
    let pom = fs::read(project.path("pom.xml")).unwrap();
    project.write(
        "target/mewl-models.json",
        json!({
            "pom_sha256":format!("{:x}", Sha256::digest(pom)), "models":[]
        })
        .to_string(),
    );
    project.ok(&["reverse", ".", "--output", "snapshot.mewl"]);
    let before = fs::read_to_string(project.path("src/main/mule/application.xml")).unwrap();
    let snapshot = fs::read_to_string(project.path("snapshot.mewl"))
        .unwrap()
        .replace("Ready", "Changed");
    project.write("snapshot.mewl", snapshot);
    let preview = project.ok(&["generate", "snapshot.mewl", "--dry-run", "--json"]);
    let changes: Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(changes[0]["action"], "update");
    assert_eq!(
        fs::read_to_string(project.path("src/main/mule/application.xml")).unwrap(),
        before
    );
}

#[test]
fn existing_project_uses_packaged_api_contract_before_starter_copy() {
    let project = api_project();
    project.write("pom.xml", "<project/>");
    project.write("src/main/mule/unmanaged.xml", "<mule/>");
    project.write("demo.mewl", ROUTES);
    project.write(
        "resources/api/contract.yaml",
        "openapi: 3.0.3\npaths: { /wrong: { get: {} } }\n",
    );
    project.write(
        "src/main/resources/api/contract.yaml",
        "openapi: 3.0.3\npaths: { /health: { get: {} } }\n",
    );
    project.ok(&["validate", "--json"]);
}

#[test]
fn a_batch_with_a_failed_preflight_leaves_other_projects_untouched() {
    let project = Project::new();
    project.write("first/first.mewl", APP);
    project.write(
        "second/second.mewl",
        APP.replace("logger: { message: Ready }", "flow-ref: { name: missing }"),
    );
    assert!(!project
        .run(&["generate", "--project", "first", "--project", "second"])
        .status
        .success());
    assert!(!project.path("first/pom.xml").exists());
}
