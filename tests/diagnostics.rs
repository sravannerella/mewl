use serde_json::Value;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
#[ignore = "Diagnostics fixture deferred"]
fn live_buffer_reports_independent_registry_errors_with_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let example = root.join("sample/sample.mewl");
    let invalid = std::fs::read_to_string(&example)
        .unwrap()
        .replacen("name: health-implementation", "endpoint: missing-flow", 1)
        .replace("resource: dw/healthcheck.dwl", "resource: dw/missing.dwl");
    let mut child = Command::new(env!("CARGO_BIN_EXE_mewl"))
        .arg("validate")
        .arg(&example)
        .args(["--json", "--stdin"])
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
    let expected = [
        (
            "required-parameter",
            serde_json::json!(["files", 0, "flows", 0, "steps", 0, "parameters"]),
        ),
        (
            "unknown-parameter",
            serde_json::json!(["files", 0, "flows", 0, "steps", 0, "parameters", "endpoint"]),
        ),
        (
            "resource-reference",
            serde_json::json!([
                "files",
                1,
                "flows",
                0,
                "steps",
                0,
                "children",
                0,
                "children",
                0,
                "parameters",
                "resource"
            ]),
        ),
    ];
    for (code, path) in expected {
        assert!(
            diagnostics
                .iter()
                .any(|item| item["code"] == code && item["path"] == path),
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
    assert!(message.contains("configs.components[0].children[0]"), "{diagnostic}");
    assert!(message.contains("Attribute algorithm"), "{diagnostic}");
    assert!(diagnostic["line"].as_u64().unwrap() >= 8, "{diagnostic}");
}
