    use super::*;
    fn root()->PathBuf{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples")}
    #[test] fn deterministic_and_structural(){
        let p=root(); let a=build(&p.join("application.yml"),&p.join("registry.yml")).unwrap();
        assert_eq!(a,build(&p.join("application.yml"),&p.join("registry.yml")).unwrap());
        let xml=String::from_utf8(a["src/main/mule/application.xml"].clone()).unwrap();
        assert!(xml.contains("<sub-flow name=\"normalize\">"));
        assert!(xml.contains("<flow name=\"private-work\">"));
        assert!(xml.contains("resource=\"dw/normalize.dwl\""));
        assert!(xml.contains("A &amp; B"));
        assert!(a.contains_key("src/test/munit/generated-test-suite.xml"));
        assert!(a.contains_key("src/main/resources/dw/normalize.dwl"));
    }
    #[test] fn bad_reference_rejected(){
        let p=root(); let mut a:App=load(&p.join("application.yml")).unwrap();
        a.flows[0].steps[0].attrs.insert("name".into(),"missing".into());
        let r:Registry=load(&p.join("registry.yml")).unwrap();
        assert!(compile(&a,&r,&p).is_err());
    }
    #[test] fn subflow_source_rejected(){
        let p=root(); let mut a:App=load(&p.join("application.yml")).unwrap();
        a.flows[0].kind=FlowKind::Subflow;
        let r:Registry=load(&p.join("registry.yml")).unwrap();
        assert!(compile(&a,&r,&p).is_err());
    }
    #[test] fn undeclared_resource_rejected(){
        let p=root(); let mut a:App=load(&p.join("application.yml")).unwrap();a.resources.clear();
        let r:Registry=load(&p.join("registry.yml")).unwrap();
        assert!(compile(&a,&r,&p).is_err());
    }
    #[test] fn xml_escape(){assert_eq!(esc("A & B < C").unwrap(),"A &amp; B &lt; C");assert!(esc("\0").is_err());}
    #[test] fn import_flat_fixture(){
        let p=root(); let m:ImportMapping=load(&p.join("import-map.yml")).unwrap();
        let reg=import_flat(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synthetic-connector.jar"),&m).unwrap();
        let def=rule(&reg,"demo:echo").unwrap(); assert_eq!(def.required,vec!["message"]);
        assert_eq!(reg.modules["demo"].namespace,"urn:example:demo");
    }
