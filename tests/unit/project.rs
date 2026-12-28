use super::*;

const FIXTURE:&[u8]=include_bytes!("../fixtures/roundtrip.xml");

fn edit_logger(nodes:&mut [Xml])->bool{
    for n in nodes{
        if let Xml::Element{name,attributes,children,..}=n{
            if name=="m:logger"{attributes.insert("message".into(),"Changed & safe".into());return true;}
            if edit_logger(children){return true;}
        }
    }
    false
}
#[test]
fn structural_roundtrip(){
    let nodes=parse_xml(FIXTURE).unwrap();
    let emitted=to_xml(&nodes).unwrap();
    assert_eq!(parse_xml(&emitted).unwrap(),nodes);
}
#[test]
fn edited_generated_xml(){
    let mut nodes=parse_xml(FIXTURE).unwrap();
    assert!(edit_logger(&mut nodes));
    let xml=String::from_utf8(to_xml(&nodes).unwrap()).unwrap();
    assert!(xml.contains("Changed &amp; safe"));
    assert!(xml.contains("doc:name=\"Logger\""));
    assert!(xml.contains("Keep comments"));
}
#[test]
fn namespace_shadowing(){
    let raw=br#"<mule xmlns="http://www.mulesoft.org/schema/mule/core" xmlns:x="urn:a"><x:example xmlns:x="urn:b"><x:child xmlns=""/></x:example></mule>"#;
    let nodes=parse_xml(raw).unwrap();assert_eq!(parse_xml(&to_xml(&nodes).unwrap()).unwrap(),nodes);
}
#[test]
fn rejects_doctype_and_path_escape(){
    assert!(parse_xml(br#"<!DOCTYPE mule [<!ENTITY x "x">]><mule xmlns="http://www.mulesoft.org/schema/mule/core">&x;</mule>"#).is_err());
    assert!(safe_relative(Path::new("../pom.xml")).is_err());
}

#[test]
fn init_writes_one_short_guide_and_preserves_existing_instructions() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    init(root, Some("orders"), false, &[], None, AgentSetup::default()).unwrap();
    let path = root.join("AGENTS.md");
    let guide = fs::read_to_string(&path).unwrap();
    assert!(guide.contains("orders.mewl"));
    assert!(guide.contains("Mewl skill"));
    assert!(guide.contains("mewl generate --dry-run --json"));
    assert!(guide.split_whitespace().count() < 150);
    assert!(!root.join("AGENT.md").exists());
    fs::write(&path, "Project-specific instructions").unwrap();
    fs::write(root.join("AGENT.md"), "Legacy project instructions").unwrap();
    init(root, Some("orders"), false, &[], None, AgentSetup::default()).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "Project-specific instructions");
    assert_eq!(fs::read_to_string(root.join("AGENT.md")).unwrap(), "Legacy project instructions");
}

#[test]
fn init_adds_dependencies_and_environment_files_to_an_existing_project() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = "name: orders\ngroup: com.example\nversion: '1.0.0'\nfiles:\n  - fileName: global.xml\n    configs:\n      - global-property: { name: app.name, value: orders }\nflows:\n  # Maintain this comment\n  - name: orders\n    steps:\n      - logger: { message: Ready }\n";
    let config = root.join("src/main/resources/config");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("qa.yaml"), "http:\n  host: qa.example.com\n").unwrap();
    fs::write(root.join("orders.mewl"), source).unwrap();
    fs::write(root.join("pom.xml"), "<project/>").unwrap();
    let dependencies = dependency_arguments(["com.mulesoft.modules:mule-secure-configuration-property-module:1.3.1"]).unwrap();

    init(root, None, true, &dependencies, None, AgentSetup::default()).unwrap();
    let first = fs::read_to_string(root.join("orders.mewl")).unwrap();
    init(root, None, true, &dependencies, None, AgentSetup::default()).unwrap();
    assert_eq!(fs::read_to_string(root.join("orders.mewl")).unwrap(), first);
    assert!(first.contains("# Maintain this comment"));
    let app: App = serde_yaml::from_str(&first).unwrap();
    assert_eq!(app.pinned_dependencies().len(), 1);
    assert!(app.configs.is_empty());
    assert_eq!(app.files[0].configs.len(), 5);
    for name in ["common.yaml", "dev.yaml", "qa.yaml", "prod.yaml", "secure-dev.yaml", "secure-qa.yaml", "secure-prod.yaml"] {
        assert!(root.join(".mewl/config").join(name).is_file(), "{name}");
    }
    assert_eq!(fs::read_to_string(config.join("qa.yaml")).unwrap(), "http:\n  host: qa.example.com\n");
    assert_eq!(fs::read_to_string(root.join("pom.xml")).unwrap(), "<project/>");
    assert!(!root.join("src/main/mule").exists());
}

#[test]
fn api_starters_keep_health_path_logs_and_contract_in_sync() {
    for (kind, extension) in [(ApiKind::Raml, "raml"), (ApiKind::Oas, "yaml")] {
        for config in [false, true] {
            let (mut app, mut files) = starter("orders").unwrap();
            if config {
                add_starter_config(&mut app, &mut files, &InitDefaults::default()).unwrap();
            }
            add_starter_api(&mut app, &mut files, kind, None).unwrap();
            let main = &app.files[0].flows[0];
            let source = main.source.as_ref().unwrap();
            assert_eq!(source.component, "http:listener");
            if config {
                assert_eq!(source.attrs["path"], "${http.path}");
                let common: serde_yaml::Value =
                    serde_yaml::from_slice(&files[".mewl/config/common.yaml"]).unwrap();
                assert_eq!(common["http"]["path"].as_str(), Some("/api/v1/*"));
            } else {
                assert_eq!(source.attrs["path"], "/api/v1/*");
            }
            assert!(main.steps[0].attrs["message"].contains("START"));
            assert_eq!(main.steps[1].component, "apikit:router");
            assert!(main.steps[2].attrs["message"].contains("END"));
            assert!(main.on_error.is_empty());
            assert_eq!(main.on_error_ref.as_deref(), Some("APIKIT_ERROR_HANDLER"));
            let handler = &app.files[2];
            assert_eq!(handler.name, "common/error.xml");
            let branches = &handler.configs[0].children;
            assert_eq!(branches.len(), 7);
            assert_eq!(branches[0].attrs["type"], "APIKIT:BAD_REQUEST");
            assert_eq!(branches[5].attrs["type"], "APIKIT:NOT_IMPLEMENTED");
            assert_eq!(branches[6].attrs["type"], "ANY");
            assert_eq!(branches[6].children[0].component, "ee:transform");
            assert!(branches[6].children[1].attrs["message"].contains("END"));
            assert!(files.contains_key(".mewl/dw/apikit-error.dwl"));
            assert_eq!(app.files[0].flows[1].name, r"get:\health:orders-api");
            assert_eq!(app.files[1].name, "implementation/get-health-impl.xml");
            assert_eq!(
                app.files[0].flows[1].steps[0].attrs["name"],
                app.files[1].flows[0].name
            );

            let spec: serde_yaml::Value =
                serde_yaml::from_slice(&files[&format!(".mewl/api/orders.{extension}")])
                    .unwrap();
            let (base, responses, health) = if extension == "raml" {
                let trait_name = spec["/health"]["get"]["is"][0].as_str().unwrap();
                (
                    &spec["baseUri"],
                    &spec["traits"][trait_name]["responses"],
                    &spec["types"]["Health"],
                )
            } else {
                (
                    &spec["servers"][0]["url"],
                    &spec["paths"]["/health"]["get"]["responses"],
                    &spec["components"]["schemas"]["Health"],
                )
            };
            assert!(base.as_str().unwrap().ends_with("/api/v1"));
            for code in [200, 503] {
                let key = if extension == "raml" {
                    serde_yaml::Value::from(code)
                } else {
                    code.to_string().into()
                };
                assert!(responses.as_mapping().unwrap().contains_key(key));
                if extension != "raml" {
                    let reference = responses[code.to_string()]["$ref"].as_str().unwrap();
                    let name = reference.strip_prefix("#/components/responses/").unwrap();
                    assert_eq!(
                        spec["components"]["responses"][name]["content"]["application/json"]["schema"]["$ref"],
                        "#/components/schemas/Health"
                    );
                }
            }
            for key in ["status", "message", "correlationId", "timestamp"] {
                assert!(
                    health["properties"].get(key).is_some(),
                    "{extension} is missing {key}"
                );
            }
            assert_eq!(
                health["properties"]["status"]["enum"][0].as_str(),
                Some("up")
            );
            assert_eq!(
                health["properties"]["status"]["enum"][1].as_str(),
                Some("down")
            );
        }
    }
}

#[test]
fn multi_probe_sample_uses_bounded_read_only_routes_with_fallback() {
    let app: App =
        serde_yaml::from_str(include_str!("../../sample/multi-probe/health-probes.mewl")).unwrap();
    let source = app.files[0].flows[0].source.as_ref().unwrap();
    assert_eq!(source.attrs["path"], "/api/v1/*");
    assert!(source.children[0].attrs["statusCode"].contains("vars.httpStatus"));
    let implementation = &app.files[1];
    assert_eq!(implementation.name, "implementation/get-health-impl.xml");
    let scope = &implementation.flows[0].steps[0];
    let scatter = &scope.children[0];
    assert_eq!(scatter.component, "scatter-gather");
    let timeout: u32 = scatter.attrs["timeout"].parse().unwrap();
    assert_eq!(scatter.children.len(), 2);
    let common = &app.files[2];
    assert_eq!(common.name, "common/http-common.xml");
    for (route, probe) in scatter.children.iter().zip(&common.flows) {
        assert_eq!(route.component, "core:route");
        let attempt = &route.children[0];
        assert_eq!(attempt.component, "try");
        assert_eq!(attempt.children[0].attrs["name"], probe.name);
        let handler = &attempt.children[2].children[0];
        assert_eq!(handler.component, "core:on-error-continue");
        assert_eq!(handler.children[0].attrs["value"], "#[{up: false}]");

        let operation = &probe.steps[0];
        assert_eq!(operation.component, "http:request");
        assert_eq!(operation.attrs["method"], "GET");
        let response_timeout: u32 = operation.attrs["responseTimeout"].parse().unwrap();
        assert!(response_timeout > 0 && response_timeout < timeout);
    }
    assert!(scope.children[2].attrs["value"].contains("503"));
    let fallback = &scope.children[3].children[0].children[0];
    assert_eq!(fallback.component, "ee:transform");
    let status = &fallback
        .children
        .iter()
        .find(|child| child.component == "ee:variables")
        .unwrap()
        .children[0];
    assert!(status.text.as_deref().unwrap().trim_end().ends_with("503"));
    for script in [
        include_str!("../../sample/resources/dw/health-check.dwl"),
        include_str!("../../sample/apikit/resources/dw/health-check.dwl"),
        include_str!("../../sample/multi-probe/resources/dw/probe-health.dwl"),
        include_str!("../../sample/multi-probe/resources/dw/health-down.dwl"),
    ] {
        assert!(script.contains("timestamp: now()"));
    }
}

#[test]
fn a_conflicting_write_rolls_back_earlier_planned_files() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.xml");
    let second = directory.path().join("pom.xml");
    fs::write(&first, "old xml").unwrap();
    fs::write(&second, "concurrent edit").unwrap();
    let result = apply_changes(vec![
        FileChange::new(first.clone(), Some(b"old xml".to_vec()), b"new xml".to_vec()),
        FileChange::new(second.clone(), Some(b"old pom".to_vec()), b"new pom".to_vec()),
    ]);
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(first).unwrap(), "old xml");
    assert_eq!(fs::read_to_string(second).unwrap(), "concurrent edit");
}

#[test]
fn pom_merge_keeps_an_unchanged_property_pin_and_applies_an_exact_override() {
    let pom = "<project><properties><http.version>1.10.2</http.version></properties><dependencies><dependency><groupId>org.mule.connectors</groupId><artifactId>mule-http-connector</artifactId><version>${http.version}</version><classifier>mule-plugin</classifier></dependency></dependencies></project>";
    let registry = super::super::models::builtins();
    for version in ["1.10.2", "1.10.3"] {
        let app: App = serde_yaml::from_str(&format!("name: demo\ngroup: com.example\nversion: '1.0.0'\ndependencies: [org.mule.connectors:mule-http-connector:{version}]")).unwrap();
        let merged = merge_pom_dependencies(pom, &app.pinned_dependencies(), &registry).unwrap();
        if version == "1.10.2" {
            assert_eq!(merged, pom);
        } else {
            assert!(merged.contains("<version>1.10.3</version>"));
        }
    }
}
