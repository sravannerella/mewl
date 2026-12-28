use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn live_buffer_reports_independent_registry_errors_with_paths() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let input = root.join("demo.mewl");
    std::fs::write(root.join("pom.xml"), "<project/>").unwrap();
    std::fs::create_dir_all(root.join("src/main/mule")).unwrap();
    std::fs::write(root.join("src/main/mule/other.xml"), "<mule/>").unwrap();
    let invalid = r#"name: demo
group: com.example
version: "1.0.0"
files:
  - fileName: demo.xml
    flows:
      - name: demo
        steps:
          - flow-ref: { endpoint: missing-flow }
          - transform: { payload: dw/missing.dwl }
"#;
    let mut child = Command::new(env!("CARGO_BIN_EXE_mewl"))
        .arg("validate")
        .arg(&input)
        .args(["--json", "--stdin"])
        .env("MEWL_HOME", root.join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(invalid.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["version"], 1);
    let diagnostics = report["diagnostics"].as_array().unwrap();
    for code in [
        "required-parameter",
        "unknown-parameter",
        "resource-reference",
    ] {
        assert!(
            diagnostics.iter().any(|item| {
                item["code"] == code
                    && item["path"]
                        .as_array()
                        .is_some_and(|path| path.first() == Some(&"files".into()))
                    && item["line"].as_u64().is_some_and(|line| line >= 9)
            }),
            "{report}"
        );
    }
}

#[test]
fn grouped_configs_preserve_the_nested_component_error() {
    let project = tempfile::tempdir().unwrap();
    let input = project.path().join("application.mewl");
    let source = r#"name: example
group: com.example
version: "1.0.0"
configs:
  components:
    - secure-properties:config: { name: Secrets, file: config/secure.yaml, key: "${mule.key}" }
      children:
        - secure-properties:encrypt:
            algorithm: [AES]
"#;
    std::fs::write(&input, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mewl"))
        .args(["validate", "--json"])
        .arg(&input)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostic = &report["diagnostics"][0];
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains("configs.components[0].children[0]"),
        "{diagnostic}"
    );
    assert!(message.contains("Attribute algorithm"), "{diagnostic}");
    assert!(diagnostic["line"].as_u64().unwrap() >= 8, "{diagnostic}");
}

#[test]
fn unsupported_connection_map_points_to_the_configuration_key() {
    let project = tempfile::tempdir().unwrap();
    let input = project.path().join("application.mewl");
    std::fs::write(
        &input,
        r#"name: example
group: com.example
version: "1.0.0"
configs:
  components:
    - stripe:config:
        name: payments
        connection:
          api-key-connection: { authorization: "${payments.key}" }
"#,
    ).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mewl"))
        .args(["validate", "--json"])
        .arg(&input)
        .env("MEWL_HOME", project.path().join("cache"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["code"], "config-nested-attribute");
    assert_eq!(diagnostic["line"], 8);
    assert_eq!(diagnostic["path"], serde_json::json!(["configs", "components", 0, "stripe:config", "connection"]));
    assert!(diagnostic["message"].as_str().unwrap().contains("sibling `children:` list"));
}
