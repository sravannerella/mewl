// Maven-first workflow and an intentionally separate structural round-trip DSL.
// No network calls except the explicit Maven prepare command.
use super::{digest, esc, load, token, Map, CORE};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::{Component, Path, PathBuf}, process::Command};

const DEPENDENCIES: &str = "target/mulec-dependencies";
const RECEIPT: &str = "target/mulec-prepared.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt { pom_sha256:String, files:Map<String> }

fn safe_relative(path:&Path)->Result<()> {
    ensure!(!path.as_os_str().is_empty() && path.components().all(|c|matches!(c,Component::Normal(_))),"Unsafe path: {}",path.display());
    Ok(())
}
fn relative(root:&Path,p:&Path)->Result<String> {
    let rel=p.strip_prefix(root)?; safe_relative(rel)?;
    Ok(rel.to_str().context("Non UTF-8 path")?.replace(std::path::MAIN_SEPARATOR,"/"))
}
fn walk(root:&Path,dir:&Path,out:&mut Vec<PathBuf>)->Result<()> {
    if !dir.exists(){return Ok(())}
    ensure!(!fs::symlink_metadata(dir)?.file_type().is_symlink(),"Symlink refused: {}",dir.display());
    for item in fs::read_dir(dir)? {
        let p=item?.path(); relative(root,&p)?;
        let ty=fs::symlink_metadata(&p)?.file_type();
        ensure!(!ty.is_symlink(),"Symlink refused: {}",p.display());
        if ty.is_dir(){walk(root,&p,out)?}else if ty.is_file(){out.push(p)}else{bail!("Unsupported file type")}
    }
    Ok(())
}
fn file_hash(p:&Path)->Result<String>{
    let mut f=fs::File::open(p)?; let mut h=Sha256::new(); let mut buf=[0u8;65536];
    loop { let n=f.read(&mut buf)?; if n==0{break} h.update(&buf[..n]); }
    Ok(format!("{:x}",h.finalize()))
}
fn dependency_hashes(project:&Path)->Result<Map<String>>{
    let root=project.join(DEPENDENCIES); ensure!(root.is_dir(),"Dependency directory absent; run prepare");
    let mut paths=Vec::new();walk(&root,&root,&mut paths)?;
    let mut hashes=Map::new();
    for p in paths{hashes.insert(relative(&root,&p)?,file_hash(&p)?);}
    Ok(hashes)
}
pub(super) fn prepare(project:&Path)->Result<()>{
    let project=project.canonicalize()?;
    let pom=project.join("pom.xml");ensure!(pom.is_file(),"Missing pom.xml");
    let path=project.join(DEPENDENCIES);
    let receipt=project.join(RECEIPT);
    ensure!(!path.exists()&&!receipt.exists(),"Remove or archive the previous target/mulec-* preparation artifacts before preparing again");
    fs::create_dir_all(project.join("target"))?;
    // Maven uses configured settings, local cache, repository mirrors and credentials.
    let plugin="org.apache.maven.plugins:maven-dependency-plugin:3.11.0";
    for args in [vec![format!("{plugin}:go-offline")],
                 vec![format!("{plugin}:copy-dependencies"),format!("-DoutputDirectory={}",path.display()),"-Dmdep.useRepositoryLayout=true".to_owned()]]{
        let status=Command::new("mvn").current_dir(&project).arg("-B").args(args).status().context("Maven unavailable")?;
        ensure!(status.success(),"Maven dependency resolution failed");
    }
    fs::create_dir_all(&path)?;
    let files=dependency_hashes(&project)?;
    let mut count=0;
    for name in files.keys().filter(|n|n.ends_with("-mule-plugin.jar")){
        super::inspect(&path.join(name),&project.join("target/mulec-metadata"))?;count+=1;
    }
    let record=Receipt{pom_sha256:file_hash(&pom)?,files};
    fs::write(receipt,serde_json::to_vec_pretty(&record)?)?;
    println!("Prepared {count} connector JARs; dependency receipt written."); Ok(())
}
pub(super) fn verify_prepared(project:&Path,pom:&[u8])->Result<()>{
    let receipt:Receipt=serde_json::from_slice(&fs::read(project.join(RECEIPT)).context("Run mulec prepare first")?)?;
    ensure!(digest(pom)==receipt.pom_sha256,"POM changed; prepare dependencies again");
    ensure!(file_hash(&project.join("pom.xml"))?==receipt.pom_sha256,"Prepared project POM changed");
    ensure!(dependency_hashes(project)?==receipt.files,"Prepared dependencies changed or missing");
    Ok(())
}
pub(super) fn verify_registry_artifacts(project:&Path, pom:&[u8], registry:&super::Registry)->Result<()>{
    let receipt:Receipt=serde_json::from_slice(&fs::read(project.join(RECEIPT))?)?;
    let doc=roxmltree::Document::parse(std::str::from_utf8(pom)?)?;
    let ns="http://maven.apache.org/POM/4.0.0";
    let dependencies=doc.root_element().children().find(|n|n.has_tag_name((ns,"dependencies")));
    for module in registry.modules.values(){
        if let (Some(dep),Some(expected))=(&module.dependency,&module.artifact_sha256){
            let selected=dependencies.is_some_and(|d|d.children().filter(|n|n.has_tag_name((ns,"dependency"))).any(|n|{
                let value=|local|n.children().find(|c|c.has_tag_name((ns,local))).and_then(|c|c.text());
                value("groupId")==Some(dep.group.as_str())&&value("artifactId")==Some(dep.artifact.as_str())&&value("version")==Some(dep.version.as_str())
            }));
            if selected{
                let path=format!("{}/{}/{}/{}-{}-mule-plugin.jar",dep.group.replace('.',"/"),dep.artifact,dep.version,dep.artifact,dep.version);
                ensure!(receipt.files.get(&path)==Some(expected),"Imported metadata does not match prepared JAR: {path}");
            }
        }
    }
    Ok(())
}
pub(super) fn verify_emit(project: &Path, xml: &[u8], registry: &super::Registry) -> Result<()> {
    let pom = fs::read(project.join("pom.xml")).context("Project POM unavailable")?;
    verify_prepared(project, &pom)?;
    let receipt: Receipt = serde_json::from_slice(&fs::read(project.join(RECEIPT))?)?;
    let document = roxmltree::Document::parse(std::str::from_utf8(xml)?)?;
    for namespace in document.root_element().namespaces() {
        let Some(module) = namespace.name().and_then(|prefix| registry.modules.get(prefix)) else {
            continue;
        };
        let Some(dep) = &module.dependency else { continue };
        let path = format!("{}/{}/{}/{}-{}-mule-plugin.jar",
            dep.group.replace('.', "/"), dep.artifact, dep.version, dep.artifact, dep.version);
        let actual = receipt.files.get(&path).with_context(|| {
            format!("Connector {}:{}:{} is absent from the prepared Maven dependencies",
                dep.group, dep.artifact, dep.version)
        })?;
        if let Some(expected) = &module.artifact_sha256 {
            ensure!(actual == expected, "Imported metadata does not match prepared JAR: {path}");
        }
    }
    Ok(())
}
pub(super) fn write_new(output:&Path, files:Map<Vec<u8>>)->Result<()>{
    ensure!(!output.exists(),"Output must be a new directory");
    for name in files.keys(){safe_relative(Path::new(name))?;}
    // All inputs have already been validated. Never overwrite existing project files.
    fs::create_dir(output)?;
    for (name,bytes) in files{let p=output.join(name);fs::create_dir_all(p.parent().context("No parent")?)?;fs::write(p,bytes)?;}
    Ok(())
}

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Xml {
    Element { name:String, #[serde(default,skip_serializing_if="Map::is_empty")] namespaces:Map<String>,
              #[serde(default,skip_serializing_if="Map::is_empty")] attributes:Map<String>,
              #[serde(default,skip_serializing_if="Vec::is_empty")] children:Vec<Xml> },
    Text{value:String},
    Comment{value:String},
    Pi{target:String,#[serde(default)] value:Option<String>},
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot { sha256:String, nodes:Vec<Xml> }
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest { format:String, source_files:Map<String>, xml_files:Map<Snapshot> }

fn qname(name:&str)->Result<()>{
    let mut it=name.split(':');
    ensure!(it.next().is_some_and(token) && it.next().map_or(true,token) && it.next().is_none(),"Unsupported XML qualified name: {name}");
    Ok(())
}
fn namespace_scope(n:roxmltree::Node<'_,'_>)->Map<String>{
    let mut map=Map::new();
    for ns in n.namespaces(){let prefix=ns.name().unwrap_or(""); if prefix!="xml"{map.insert(prefix.into(),ns.uri().into());}}
    if !map.contains_key("") {map.insert("".into(),"".into());}
    map
}
fn capture(n:roxmltree::Node<'_,'_>,input:&str,depth:usize)->Result<Xml>{
    ensure!(depth<80,"XML nesting limit");
    if n.is_element() {
        let after=input.get(n.range().start+1..).context("Bad element range")?;
        let name=after.split(|c:char|c.is_whitespace()||c=='/'||c=='>').next().context("No element name")?.to_owned();
        qname(&name)?;
        // Only store namespace changes; inherited declarations stay on their parent.
        let mut namespaces=namespace_scope(n);
        if let Some(parent)=n.parent_element(){
            let inherited=namespace_scope(parent);
            namespaces.retain(|prefix,uri|inherited.get(prefix).map(String::as_str)!=Some(uri.as_str()));
        }
        let mut attributes=Map::new();
        for a in n.attributes(){
            let name=input.get(a.range_qname()).context("Attribute QName range invalid")?;
            qname(name)?;ensure!(attributes.insert(name.to_owned(),a.value().to_owned()).is_none(),"Duplicate attribute");
        }
        let mut children=Vec::new();
        for c in n.children(){children.push(capture(c,input,depth+1)?);}
        Ok(Xml::Element{name,namespaces,attributes,children})
    }else if n.is_text(){Ok(Xml::Text{value:n.text().unwrap_or("").into()})}
    else if n.is_comment(){Ok(Xml::Comment{value:n.text().unwrap_or("").into()})}
    else if let Some(p)=n.pi(){Ok(Xml::Pi{target:p.target.into(),value:p.value.map(str::to_owned)})}
    else{bail!("Unsupported XML node")}
}
fn parse_xml(bytes:&[u8])->Result<Vec<Xml>>{
    let s=std::str::from_utf8(bytes).context("Only UTF-8 XML supported")?;
    let doc=roxmltree::Document::parse(s)?;
    ensure!(doc.root_element().has_tag_name((CORE,"mule")),"Expected a Mule XML document");
    doc.root().children().map(|c|capture(c,s,0)).collect()
}
fn render(n:&Xml,out:&mut String,depth:usize)->Result<()>{
    ensure!(depth<80,"XML nesting limit");
    match n{
        Xml::Element{name,namespaces,attributes,children}=>{
            qname(name)?;out.push('<');out.push_str(name);
            for (prefix,uri) in namespaces {
                if prefix.is_empty(){out.push_str(" xmlns")}else{ensure!(token(prefix)&&prefix!="xml"&&prefix!="xmlns","Invalid namespace prefix");out.push_str(" xmlns:");out.push_str(prefix);}
                out.push_str("=\"");out.push_str(&esc(uri)?);out.push('"');
            }
            for (key,val) in attributes{
                qname(key)?;ensure!(key!="xmlns"&&!key.starts_with("xmlns:"),"Declare namespaces separately");
                out.push(' ');out.push_str(key);out.push_str("=\"");out.push_str(&esc(val)?);out.push('"');
            }
            if children.is_empty(){out.push_str("/>")}else{out.push('>');for c in children{render(c,out,depth+1)?;}out.push_str("</");out.push_str(name);out.push('>');}
        },
        Xml::Text{value}=>out.push_str(&esc(value)?),
        Xml::Comment{value}=>{ensure!(!value.contains("--")&&!value.ends_with('-'),"Malformed XML comment");out.push_str("<!--");out.push_str(value);out.push_str("-->");},
        Xml::Pi{target,value}=>{qname(target)?;ensure!(!target.eq_ignore_ascii_case("xml"),"Invalid PI");out.push_str("<?");out.push_str(target);if let Some(s)=value{ensure!(!s.contains("?>"),"Invalid PI body");out.push(' ');out.push_str(s);}out.push_str("?>");}
    }
    Ok(())
}
fn to_xml(nodes:&[Xml])->Result<Vec<u8>>{
    let mut out=String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    for n in nodes{render(n,&mut out,0)?;}
    let bytes=out.into_bytes();
    // Reparse and compare semantic structure (including namespaces and ordered content).
    ensure!(parse_xml(&bytes)?==nodes,"XML round-trip would change structure; refusing output");
    Ok(bytes)
}
fn project_files(project:&Path)->Result<Map<Vec<u8>>>{
    ensure!(project.join("pom.xml").is_file(),"Missing pom.xml");
    let mut files=Map::new();let mut paths=Vec::new();
    // Preserve project-owned Maven configuration and source files. Exclude build caches and VCS metadata.
    for dir in ["src",".mvn"]{walk(project,&project.join(dir),&mut paths)?;}
    for name in ["pom.xml","mule-artifact.json","mvnw","mvnw.cmd"]{
        let p=project.join(name);if p.exists(){ensure!(fs::symlink_metadata(&p)?.file_type().is_file(),"Nonregular project file");paths.push(p);}
    }
    for p in paths{files.insert(relative(project,&p)?,fs::read(p)?);}
    Ok(files)
}
fn mule_xml(name:&str)->bool{
    (name.starts_with("src/main/mule/")||name.starts_with("src/test/munit/"))&&name.ends_with(".xml")
}
pub(super) fn reverse(project:&Path,output:&Path)->Result<()>{
    let files=project_files(project)?;
    let source_files=files.iter().map(|(k,v)|(k.clone(),digest(v))).collect();
    let mut xml_files=Map::new();
    for (name,bytes) in files.iter().filter(|(n,_)|mule_xml(n)){
        let nodes=parse_xml(bytes).with_context(||format!("Reverse failed: {name}"))?;
        xml_files.insert(name.clone(),Snapshot{sha256:digest(bytes),nodes});
    }
    ensure!(!xml_files.is_empty(),"No Mule XML found");
    ensure!(!output.exists(),"YAML already exists");
    let manifest=Manifest{format:"mulec-roundtrip-v1".into(),source_files,xml_files};
    fs::write(output,serde_yaml::to_string(&manifest)?)?;
    println!("Exported {} XML documents.",manifest.xml_files.len());Ok(())
}
pub(super) fn restore(project:&Path,input:&Path,output:&Path)->Result<()>{
    let m:Manifest=load(input)?;
    ensure!(m.format=="mulec-roundtrip-v1","Unknown structural YAML format");
    let mut files=project_files(project)?;
    verify_prepared(project,&files["pom.xml"])?;
    let hashes:Map<String>=files.iter().map(|(k,v)|(k.clone(),digest(v))).collect();
    ensure!(hashes==m.source_files,"Source project changed since reverse; export again");
    ensure!(files.keys().filter(|n|mule_xml(n)).eq(m.xml_files.keys()),"XML file set differs; adding/deleting documents is not supported");
    let mut changed=0;
    for (name,snapshot) in m.xml_files{
        let b=files.get(&name).ok_or_else(||anyhow!("Original XML missing"))?;
        ensure!(digest(b)==snapshot.sha256,"Original XML hash differs");
        // Unchanged XML is copied byte-for-byte, retaining CDATA and formatting.
        if parse_xml(b)?!=snapshot.nodes { let updated=to_xml(&snapshot.nodes).with_context(||format!("Restore failed: {name}"))?;files.insert(name,updated);changed+=1; }
    }
    write_new(output,files)?;
    println!("Restored {changed} modified XML documents; run mvn clean verify on output.");Ok(())
}
#[cfg(test)]
#[path = "../tests/unit/project.rs"]
mod tests;
