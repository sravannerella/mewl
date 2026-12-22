use serde_json::Value;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
#[ignore = "Connector-backed diagnostics fixture deferred"]
fn live_buffer_reports_independent_registry_errors_with_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let example = root.join("examples/greeting.yaml");
    let invalid = std::fs::read_to_string(&example).unwrap()
        .replace("path: /hello", "endpoint: /hello")
        .replace("name: private-work\n\n", "name: missing-flow\n\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rusty"))
        .arg("validate")
        .arg(&example)
        .arg("--registry")
        .arg(root.join("examples/registry.yml"))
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
            serde_json::json!(["flows", 0, "source", "parameters"]),
        ),
        (
            "unknown-parameter",
            serde_json::json!(["flows", 0, "source", "parameters", "endpoint"]),
        ),
        (
            "flow-reference",
            serde_json::json!(["flows", 0, "steps", 0, "parameters", "name"]),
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
