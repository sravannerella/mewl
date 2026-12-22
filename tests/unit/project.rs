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
