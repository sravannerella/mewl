// Maven-first workflow and an intentionally separate structural round-trip DSL.
// No network calls except the explicit Maven prepare command.
use super::{digest, esc, load, token, Map, CORE};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::{Component, Path, PathBuf}, io::Write};

pub(super) const STARTER_RUNTIME: &str = "4.13.2";

const RECEIPT: &str = "target/mewl-models.json";
const LEGACY_RECEIPT: &str = "target/rusty-models.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt { pom_sha256: String, models: Vec<super::models::ModelKey> }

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
pub(super) fn prepare(project: &Path) -> Result<()> {
    let project = project.canonicalize()?;
    let pom = project.join("pom.xml");
    let before = file_hash(&pom).context("Project pom.xml is required")?;
    let target = project.join("target");
    fs::create_dir_all(&target)?;
    let workspace = tempfile::tempdir_in(&target)?;
    super::models::resolve_dependencies(&project, workspace.path())?;
    let models = super::models::cache_dependencies(workspace.path(), None)?;
    ensure!(file_hash(&pom)? == before, "POM changed during preparation. Run mewl prepare again.");
    let mut receipt = tempfile::NamedTempFile::new_in(target)?;
    serde_json::to_writer(&mut receipt, &Receipt { pom_sha256: before, models })?;
    receipt.persist(project.join(RECEIPT))?;
    println!("Prepared connector models for {}", project.display());
    Ok(())
}

pub(super) fn prepared_models(project: &Path) -> Result<Vec<super::models::ModelKey>> {
    let contents = fs::read(project.join(RECEIPT)).or_else(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            fs::read(project.join(LEGACY_RECEIPT))
        } else {
            Err(error)
        }
    }).context("Run mewl prepare for this project first")?;
    let receipt: Receipt = serde_json::from_slice(&contents)?;
    ensure!(file_hash(&project.join("pom.xml"))? == receipt.pom_sha256, "POM changed. Run mewl prepare again.");
    Ok(receipt.models)
}

pub(super) fn verify_artifacts(project: &Path) -> Result<()> {
    prepared_models(project)?;
    Ok(())
}

pub(super) fn add_project_defaults(
    source: Option<&Path>,
    output: &Path,
    files: &mut Map<Vec<u8>>,
) -> Result<()> {
    const DESCRIPTOR: &str = "mule-artifact.json";
    if !output.join(DESCRIPTOR).exists() {
        let input = source.map(|project| project.join(DESCRIPTOR)).filter(|path| path.exists());
        let mut descriptor: serde_json::Value = match input {
            Some(path) => serde_json::from_slice(&fs::read(path)?)?,
            None => {
                let pom = roxmltree::Document::parse(std::str::from_utf8(&files["pom.xml"])?)?;
                fn child<'a, 'input>(node: roxmltree::Node<'a, 'input>, name: &str) -> Option<roxmltree::Node<'a, 'input>> {
                    node.children().find(|child| child.is_element() && child.tag_name().name() == name)
                }
                let root = pom.root_element();
                let properties = child(root, "properties");
                let mule_plugin = child(root, "build").and_then(|build| child(build, "plugins"))
                    .and_then(|plugins| plugins.children().find(|plugin| {
                        child(*plugin, "artifactId").and_then(|node| node.text()) == Some("mule-maven-plugin")
                    }));
                let runtime_setting = mule_plugin.and_then(|plugin| child(plugin, "configuration"))
                    .and_then(|configuration| child(configuration, "runtimeVersion"))
                    .and_then(|node| node.text()).map(str::trim);
                let runtime = runtime_setting.and_then(|value| {
                    if let Some(key) = value.strip_prefix("${").and_then(|value| value.strip_suffix('}')) {
                        return properties.and_then(|properties| child(properties, key)).and_then(|node| node.text());
                    }
                    Some(value)
                }).map(str::trim).filter(|version| {
                    version.starts_with(|c: char| c.is_ascii_digit())
                        && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                });
                serde_json::json!({"minMuleVersion": runtime.unwrap_or("4.9.0")})
            }
        };
        let descriptor_fields = descriptor.as_object_mut().context("Expected a Mule artifact JSON object")?;
        descriptor_fields.entry("javaSpecificationVersions").or_insert_with(|| serde_json::json!(["17"]));
        let properties = descriptor_fields.entry("secureProperties").or_insert_with(|| serde_json::json!([])).as_array_mut()
            .context("secureProperties must be a JSON array")?;
        for key in ["mule.key", "anypoint.platform.client_id", "anypoint.platform.client_secret"] {
            if !properties.iter().any(|property| property.as_str() == Some(key)) {
                properties.push(key.into());
            }
        }
        let mut bytes = serde_json::to_vec_pretty(&descriptor)?;
        bytes.push(b'\n');
        files.insert(DESCRIPTOR.into(), bytes);
    }

    add_logging_default(source, output, files)?;

    if let Some(project) = source {
        let mut paths = Vec::new();
        walk(project, &project.join(".mvn"), &mut paths)?;
        for path in paths {
            files.insert(relative(project, &path)?, fs::read(&path)?);
        }
    }
    Ok(())
}

pub(super) fn add_logging_default(
    source: Option<&Path>,
    output: &Path,
    files: &mut Map<Vec<u8>>,
) -> Result<()> {
    const LOGGING: &str = "src/main/resources/log4j2.xml";
    if !files.contains_key(LOGGING) && !output.join(LOGGING).exists() {
        let input = source.map(|project| project.join(LOGGING)).filter(|path| path.exists());
        let bytes = match input {
            Some(path) => fs::read(path)?,
            None => include_bytes!("templates/log4j2.xml").to_vec(),
        };
        files.insert(LOGGING.into(), bytes);
    }
    Ok(())
}

pub(super) fn write_generated(output: &Path, files: Map<Vec<u8>>) -> Result<()> {
    fs::create_dir_all(output).with_context(|| format!("Cannot create {}", output.display()))?;
    write_into(output, files)
}

pub(super) fn write_into(output: &Path, files: Map<Vec<u8>>) -> Result<()> {
    let mut pending = Vec::new();
    for (name, bytes) in files {
        safe_relative(Path::new(&name))?;
        let path = output.join(name);
        for parent in path.ancestors().skip(1).take_while(|parent| *parent != output) {
            match fs::symlink_metadata(parent) {
                Ok(metadata) if !metadata.is_dir() =>
                    bail!("Cannot generate into {}", parent.display()),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && fs::read(&path)? == bytes => continue,
            Ok(_) => bail!("Cannot generate over existing path: {}", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        pending.push((path, bytes));
    }
    let mut created = Vec::new();
    let result = (|| -> Result<()> {
        for (path, bytes) in pending {
            fs::create_dir_all(path.parent().context("Output has no parent directory")?)?;
            let mut file = fs::OpenOptions::new().create_new(true).write(true).open(&path)?;
            created.push(path);
            file.write_all(&bytes)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    result
}

pub(super) fn write_new(output: &Path, files: Map<Vec<u8>>) -> Result<()> {
    fs::create_dir(output).with_context(|| format!("Cannot create {}", output.display()))?;
    write_into(output, files)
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
fn snapshot(files: &Map<Vec<u8>>) -> Result<(Vec<u8>, usize)> {
    let source_files = files.iter().map(|(name, bytes)| (name.clone(), digest(bytes))).collect();
    let mut xml_files = Map::new();
    for (name, bytes) in files.iter().filter(|(name, _)| mule_xml(name)) {
        let nodes = parse_xml(bytes).with_context(|| format!("Reverse failed: {name}"))?;
        xml_files.insert(name.clone(), Snapshot { sha256: digest(bytes), nodes });
    }
    let count = xml_files.len();
    ensure!(count != 0, "No Mule XML found");
    let manifest = Manifest { format: "mewl-roundtrip-v1".into(), source_files, xml_files };
    Ok((serde_yaml::to_string(&manifest)?.into_bytes(), count))
}

pub(super) fn reverse(project: &Path, output: &Path) -> Result<()> {
    let (yaml, count) = snapshot(&project_files(project)?)?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(output)
        .with_context(|| format!("Cannot create {}", output.display()))?;
    file.write_all(&yaml)?;
    println!("Exported {count} XML documents.");
    Ok(())
}

pub(super) fn init(project: &Path) -> Result<()> {
    let project = project.canonicalize()?;
    let mut mule_paths = Vec::new();
    walk(&project, &project.join("src/main/mule"), &mut mule_paths)?;
    let existing_xml = mule_paths.iter().any(|path| path.extension().is_some_and(|ext| ext == "xml"));
    let mut pending = Map::new();
    add_logging_default(None, &project, &mut pending)?;
    if existing_xml && project.join("pom.xml").is_file() {
        prepare(&project)?;
        let mut files = project_files(&project)?;
        let registry = super::models::registry(Some(&project))?;
        let (path, yaml) = match super::import::application(&project, &files, &registry) {
            Ok(app) => ("application.yaml", serde_yaml::to_string(&app)?.into_bytes()),
            Err(error) => {
                eprintln!("Using the structural YAML format to preserve the project: {error:#}");
                files.extend(pending.clone());
                ("application.snapshot.yaml", snapshot(&files)?.0)
            }
        };
        let target = project.join(path);
        let name = if path == "application.yaml" && target.exists() && fs::read(&target)? != yaml {
            "application.imported.yaml"
        } else {
            path
        };
        pending.insert(name.into(), yaml);
        write_into(&project, pending)?;
        println!("Exported Mule YAML to {name}");
        return Ok(());
    }

    if !existing_xml && !project.join("application.yaml").exists() {
        let yaml = include_bytes!("templates/application.yaml");
        let app = serde_yaml::from_slice(yaml)?;
        let resources = Map::from([(
            "src/main/resources/dw/healthcheck.dwl".into(),
            include_bytes!("../examples/src/main/resources/dw/healthcheck.dwl").to_vec(),
        )]);
        for (name, bytes) in super::render_application(&app, &super::models::builtins(), resources)? {
            if !project.join(&name).exists() {
                pending.insert(name, bytes);
            }
        }
        pending.insert("application.yaml".into(), yaml.to_vec());
    }
    write_into(&project, pending)?;
    if existing_xml {
        println!("Log4j configuration is ready. Add a pom.xml to export the existing Mule XML.");
    } else {
        println!("Starter Mule YAML, XML, and resources are ready");
    }
    Ok(())
}

pub(super) fn restore(project:&Path,input:&Path,output:&Path)->Result<()>{
    let m:Manifest=load(input)?;
    ensure!(matches!(m.format.as_str(), "mewl-roundtrip-v1" | "rusty-roundtrip-v1" | "mulec-roundtrip-v1"),"Unknown structural YAML format");
    let mut files=project_files(project)?;
    verify_artifacts(project)?;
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
