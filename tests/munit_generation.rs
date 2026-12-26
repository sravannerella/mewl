use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion><groupId>com.example</groupId>
  <artifactId>orders</artifactId><version>1.0.0</version><packaging>mule-application</packaging>
</project>"#;
const XML: &str = r#"<mule xmlns="http://www.mulesoft.org/schema/mule/core"
 xmlns:http="http://www.mulesoft.org/schema/mule/http"
 xmlns:salesforce="http://www.mulesoft.org/schema/mule/salesforce">
 <http:listener-config name="http"><http:listener-connection host="localhost" port="8081"/></http:listener-config>
 <flow name="entry"><http:listener config-ref="http" path="/api/*" allowedMethods="GET,POST"/><flow-ref name="query"/></flow>
 <sub-flow name="query"><salesforce:query config-ref="orders"/></sub-flow>
</mule>"#;

const DEFINITION: &str = r#"version: 1
tests:
  - name: salesforce-queries
    flow: query
    mocks:
      - functionality: salesforce
        name: found
        processor: salesforce:query
        attributes: { config-ref: orders }
        payload: [{ Id: test }]
    cases:
      - name: first
        input: { key: 1 }
        expect: { payload: [{ Id: test }] }
      - name: second
        input: { key: 2 }
        expect: { payload: null }
  - name: health
    flow: entry
    http: { method: GET, path: /api/health }
    cases:
      - name: healthy
        expect: { status: 200 }
"#;

struct Project(tempfile::TempDir);

impl Project {
    fn new() -> Self {
        let project = Self(tempfile::tempdir().unwrap());
        project.write("pom.xml", POM);
        project.write("src/main/mule/orders.xml", XML);
        project
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn write(&self, name: &str, content: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mewl"))
            .args(args)
            .current_dir(self.0.path())
            .env("MEWL_HOME", self.path("cache"))
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) {
        let result = self.run(args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn starter_discovers_existing_flows_without_creating_munit_suites() {
    let project = Project::new();
    project.ok(&["generate", "tests", "--dry-run"]);
    assert!(!project.path("application.tests.mewl").exists());
    project.ok(&["generate", "tests"]);
    let definition: serde_yaml::Value =
        serde_yaml::from_str(&project.read("application.tests.mewl")).unwrap();
    assert_eq!(definition["tests"].as_sequence().unwrap().len(), 2);
    assert_eq!(definition["tests"][0]["flow"], "entry");
    assert_eq!(
        definition["tests"][1]["cases"].as_sequence().unwrap().len(),
        0
    );
    assert!(!project.path("src/test").exists());
    assert!(!project.path("pom.mewl-tests.xml").exists());
    project.ok(&["generate", "tests"]);
    assert!(!project.path("src/test").exists());
    project.write("z-orders.mewl", "name: orders\ngroup: com.example\nversion: '1.0.0'\nflows:\n  - name: sample\n    steps:\n      - logger: {}\n");
    // Normal app discovery passes over the test document, even when it sorts first.
    project.ok(&["validate", "--json"]);
    assert_eq!(project.read("pom.xml"), POM);
    assert_eq!(project.read("src/main/mule/orders.xml"), XML);
}

#[test]
fn generates_native_parameterizations_mocks_http_listener_tests_and_postman() {
    let project = Project::new();
    project.write("orders.tests.mewl", DEFINITION);
    project.ok(&[
        "generate",
        "tests",
        "--file",
        "orders.tests.mewl",
        "--postman",
        "--dry-run",
    ]);
    assert!(!project.path("src/test").exists());
    project.ok(&[
        "generate",
        "tests",
        "--file",
        "orders.tests.mewl",
        "--postman",
    ]);
    let unit = project.read("src/test/munit/mewl-salesforce-queries.xml");
    let doc = roxmltree::Document::parse(&unit).unwrap();
    assert!(!unit.contains("/schema/mule/http"));
    assert!(doc.descendants().any(|node| node.has_tag_name((
        "http://www.mulesoft.org/schema/mule/munit",
        "parameterizations"
    ))));
    assert!(unit.contains("processor=\"salesforce:query\""));
    assert!(unit.contains("classpath://mocks/salesforce/salesforce-queries/found.json"));
    let params: serde_yaml::Value = serde_yaml::from_str(
        &project.read("src/test/resources/config/mewl/mewl-salesforce-queries.yaml"),
    )
    .unwrap();
    assert_eq!(params.as_mapping().unwrap().len(), 2);
    let fixture: Value = serde_json::from_str(
        &project.read("src/test/resources/fixtures/mewl/salesforce-queries/second.json"),
    )
    .unwrap();
    assert_eq!(fixture["expectPayload"], true);
    assert!(fixture["expectedPayload"].is_null());
    assert!(project
        .path("src/test/resources/mocks/salesforce/salesforce-queries/found.json")
        .is_file());
    let http = project.read("src/test/munit/mewl-health.xml");
    assert!(http.contains("<munit:enable-flow-source value=\"entry\"/>"));
    assert!(http.contains("host=\"127.0.0.1\" port=\"8081\""));
    assert!(http.contains("attributes.statusCode"));
    let postman: Value =
        serde_json::from_str(&project.read("postman/mewl-tests.postman_collection.json")).unwrap();
    assert_eq!(postman["item"].as_array().unwrap().len(), 1);
    assert_eq!(
        postman["item"][0]["item"][0]["request"]["url"]["raw"],
        "http://127.0.0.1:8081/api/health"
    );
    assert!(
        postman["item"][0]["item"][0]["event"][0]["script"]["exec"][0]
            .as_str()
            .unwrap()
            .contains("status(200)")
    );
    let test_pom = project.read("pom.mewl-tests.xml");
    for item in [
        "munit-runner",
        "munit-tools",
        "munit-maven-plugin",
        "<goal>test</goal>",
    ] {
        assert!(test_pom.contains(item));
    }
    project.ok(&[
        "generate",
        "tests",
        "--file",
        "orders.tests.mewl",
        "--postman",
    ]);
    assert_eq!(project.read("pom.xml"), POM);
    assert_eq!(project.read("src/main/mule/orders.xml"), XML);
}

#[test]
fn rejects_unknown_targets_and_protects_edited_test_xml() {
    let project = Project::new();
    let command = ["generate", "tests", "--file", "orders.tests.mewl"];
    for invalid in [
        DEFINITION.replace("flow: query", "flow: missing"),
        DEFINITION.replace("method: GET", "method: PATCH"),
        DEFINITION.replace(
            "processor: salesforce:query",
            "processor: salesforce:upsert",
        ),
    ] {
        project.write("orders.tests.mewl", &invalid);
        assert!(!project.run(&command).status.success());
        assert!(!project.path("src/test").exists());
    }
    project.write("orders.tests.mewl", DEFINITION);
    project.ok(&command);
    project.write(
        "src/test/munit/mewl-salesforce-queries.xml",
        "<!-- edited -->",
    );
    assert!(!project.run(&command).status.success());
    assert_eq!(
        project.read("src/test/munit/mewl-salesforce-queries.xml"),
        "<!-- edited -->"
    );
}

#[test]
fn removing_a_case_cleans_up_its_unedited_generated_fixture() {
    let project = Project::new();
    let command = ["generate", "tests", "--file", "orders.tests.mewl"];
    project.write("orders.tests.mewl", DEFINITION);
    project.ok(&command);
    project.write("src/test/munit/manual.xml", "<!-- manually authored -->");
    let old = "src/test/resources/fixtures/mewl/salesforce-queries/second.json";
    project.write(
        "orders.tests.mewl",
        &DEFINITION.replace(
            "      - name: second\n        input: { key: 2 }\n        expect: { payload: null }\n",
            "",
        ),
    );
    project.ok(&command);
    assert!(!project.path(old).exists());
    project.write("orders.tests.mewl", "version: 1\ntests: []\n");
    project.ok(&command);
    assert!(!project.path("src/test/munit/mewl-health.xml").exists());
    assert!(!project
        .path("src/test/munit/mewl-salesforce-queries.xml")
        .exists());
    assert_eq!(
        project.read("src/test/munit/manual.xml"),
        "<!-- manually authored -->"
    );
}

#[test]
fn http_cases_match_listener_base_paths_and_route_parameters() {
    let project = Project::new();
    project.write(
        "src/main/mule/orders.xml",
        &XML.replace("name=\"http\"", "name=\"http\" basePath=\"/api\"")
            .replace("path=\"/api/*\"", "path=\"/orders/{id}\""),
    );
    let command = ["generate", "tests", "--file", "orders.tests.mewl"];
    project.write(
        "orders.tests.mewl",
        &DEFINITION.replace("/api/health", "/orders/42"),
    );
    assert!(!project.run(&command).status.success());
    project.write(
        "orders.tests.mewl",
        &DEFINITION.replace("/api/health", "/api/orders/42"),
    );
    project.ok(&command);
}

#[test]
fn generated_test_pom_reuses_existing_munit_version() {
    let project = Project::new();
    let pom = POM.replace(
        "</project>",
        "<properties><munit.version>3.6.0</munit.version></properties>\
         <dependencies><dependency><groupId>com.mulesoft.munit</groupId>\
         <artifactId>munit-runner</artifactId><version>${munit.version}</version>\
         <scope>test</scope><classifier>mule-plugin</classifier>\
         </dependency></dependencies></project>",
    );
    project.write("pom.xml", &pom);
    project.write("orders.tests.mewl", DEFINITION);
    project.ok(&["generate", "tests", "--file", "orders.tests.mewl"]);
    let tests = project.read("pom.mewl-tests.xml");
    assert_eq!(
        tests
            .matches("<artifactId>munit-runner</artifactId>")
            .count(),
        1
    );
    assert_eq!(
        tests.matches("<version>${munit.version}</version>").count(),
        3
    );
    assert_eq!(project.read("pom.xml"), pom);
}
