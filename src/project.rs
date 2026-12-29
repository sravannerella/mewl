// Maven-first workflow and an intentionally separate structural round-trip DSL.
// No network calls except the explicit Maven prepare command.
use super::{digest, esc, load, token, App, Map, Registry, Role, CORE};
use super::defaults::InitDefaults;
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, io::Read, path::{Component, Path, PathBuf}, io::Write};

pub(super) const STARTER_RUNTIME: &str = "4.13.2";

pub(super) const RECEIPT: &str = "target/mewl-models.json";
pub(super) const CHECK_POLICY: &str = ".mewl/api-checks.yaml";
pub(super) const LEGACY_CHECK_POLICY: &str = "api-checks.yaml";
const LEGACY_RECEIPT: &str = "target/rusty-models.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt { pom_sha256: String, models: Vec<super::models::ModelKey> }

pub(super) fn safe_relative(path:&Path)->Result<()> {
    ensure!(!path.as_os_str().is_empty() && path.components().all(|c|matches!(c,Component::Normal(_))),"Unsafe path: {}",path.display());
    Ok(())
}
pub(super) fn relative(root:&Path,p:&Path)->Result<String> {
    let rel=p.strip_prefix(root)?; safe_relative(rel)?;
    Ok(rel.to_str().context("Non UTF-8 path")?.replace(std::path::MAIN_SEPARATOR,"/"))
}
pub(super) fn walk(root:&Path,dir:&Path,out:&mut Vec<PathBuf>)->Result<()> {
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
    ensure!(file_hash(&pom)? == before, "POM changed during preparation. Run mewl install --project . again.");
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
    }).context("Run mewl install --project . for this project first")?;
    let receipt: Receipt = serde_json::from_slice(&contents)?;
    ensure!(file_hash(&project.join("pom.xml"))? == receipt.pom_sha256, "POM changed. Run mewl install --project . again.");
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
    if !files.contains_key(DESCRIPTOR) && !output.join(DESCRIPTOR).exists() {
        let input = source.map(|project| project.join(DESCRIPTOR)).filter(|path| path.exists());
        let mut descriptor: serde_json::Value = match input {
            Some(path) => serde_json::from_slice(&fs::read(path)?)?,
            None => serde_json::json!({}),
        };
        let descriptor_fields = descriptor.as_object_mut().context("Expected a Mule artifact JSON object")?;
        descriptor_fields.entry("minMuleVersion").or_insert_with(|| serde_json::json!("4.10.0"));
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

fn add_logging_default(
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

pub(super) fn output_path(output: &Path, name: &str) -> Result<PathBuf> {
    safe_relative(Path::new(name))?;
    let path = output.join(name);
    for parent in path.ancestors().skip(1).take_while(|parent| *parent != output) {
        match fs::symlink_metadata(parent) {
            Ok(metadata) if !metadata.is_dir() => bail!("Cannot generate into {}", parent.display()),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(path)
}

#[derive(Default)]
pub(super) struct References {
    pub(super) flows: BTreeSet<String>,
    pub(super) configs: Map<String>,
    pub(super) resources: BTreeSet<String>,
}

fn regular_files(directory: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            regular_files(&entry.path(), paths)?;
        } else if kind.is_file() {
            paths.push(entry.path());
        }
    }
    Ok(())
}

pub(super) fn references(project: &Path, base: &Path, app: &App, registry: &Registry) -> Result<References> {
    let mut references = References::default();
    let mut covered: BTreeSet<_> = app.flow_files().map(|(path, _)| path.to_ascii_lowercase()).collect();
    covered.extend(app.configs.components().iter().map(|config| app.configs.file_name(config).to_ascii_lowercase()));
    let mule = project.join("src/main/mule");
    let mut paths = Vec::new();
    regular_files(&mule, &mut paths)?;
    for path in paths {
        if path.extension().is_none_or(|ext| ext != "xml") || covered.contains(&relative(&mule, &path)?.to_ascii_lowercase()) {
            continue;
        }
        let Ok(xml) = fs::read_to_string(&path) else { continue };
        let Ok(document) = roxmltree::Document::parse(&xml) else { continue };
        let root = document.root_element();
        if !root.has_tag_name((CORE, "mule")) {
            continue;
        }
        for node in root.children().filter(roxmltree::Node::is_element) {
            let Some(name) = node.attribute("name") else { continue };
            let tag = node.tag_name();
            if tag.namespace() == Some(CORE) && matches!(tag.name(), "flow" | "sub-flow") {
                references.flows.insert(name.to_owned());
                continue;
            }
            if let Some((prefix, _)) = registry.modules.iter().find(|(_, module)| {
                Some(module.namespace.as_str()) == tag.namespace()
                    && module.components.get(tag.name()).is_some_and(|rule| rule.role == Role::Config)
            }) {
                references.configs.insert(name.to_owned(), format!("{prefix}:{}", tag.name()));
            }
        }
    }

    let resources = project.join("src/main/resources");
    let mut paths = Vec::new();
    regular_files(&resources, &mut paths)?;
    for path in paths {
        references.resources.insert(relative(&resources, &path)?);
    }
    for name in app.resource_names() {
        if super::local_resource(base, name).is_ok() {
            references.resources.insert(name.into());
        }
    }
    Ok(references)
}

struct XmlUpdate {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
    replacement: Option<tempfile::NamedTempFile>,
    backup: Option<tempfile::NamedTempFile>,
}

pub(super) struct FileChange {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

impl FileChange {
    pub(super) fn new(path: PathBuf, before: Option<Vec<u8>>, after: Vec<u8>) -> Self {
        Self { path, before, after: Some(after) }
    }

    pub(super) fn remove(path: PathBuf, before: Vec<u8>) -> Self {
        Self { path, before: Some(before), after: None }
    }
}

fn existing_xml_file(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => bail!("Cannot update nonregular path {}", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn staged_file(parent: &Path, bytes: &[u8], permissions: Option<fs::Permissions>) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    if let Some(permissions) = permissions {
        file.as_file().set_permissions(permissions)?;
    }
    Ok(file)
}

pub(super) fn plan_changes(project: &Path, files: Map<Vec<u8>>, replace: bool) -> Result<Vec<FileChange>> {
    let mut changes = Vec::new();
    for (name, bytes) in files {
        let path = output_path(project, &name)?;
        let metadata = existing_xml_file(&path)?;
        let original = metadata.as_ref().map(|_| fs::read(&path)).transpose()?;
        if original.as_ref() == Some(&bytes) {
            continue;
        }
        ensure!(replace || original.is_none(), "Cannot generate over existing path: {}", path.display());
        changes.push(FileChange::new(path, original, bytes));
    }
    Ok(changes)
}

pub(super) fn apply_changes(changes: Vec<FileChange>) -> Result<usize> {
    let mut updates = Vec::new();
    for FileChange { path, before: original, after: bytes } in changes {
        let metadata = existing_xml_file(&path)?;
        let parent = path.parent().context("XML output has no parent directory")?;
        fs::create_dir_all(parent)?;
        let permissions = metadata.map(|metadata| metadata.permissions());
        let replacement = bytes.as_ref().map(|bytes| staged_file(parent, bytes, permissions.clone())).transpose()?;
        let backup = original.as_ref().map(|bytes| staged_file(parent, bytes, permissions)).transpose()?;
        updates.push(XmlUpdate {
            before: original.as_deref().map(digest),
            after: bytes.as_deref().map(digest),
            path,
            replacement,
            backup,
        });
    }

    let mut applied: Vec<(PathBuf, Option<String>, Option<tempfile::NamedTempFile>)> = Vec::new();
    for update in updates {
        let result = (|| -> Result<()> {
            let current = existing_xml_file(&update.path)?.map(|_| file_hash(&update.path)).transpose()?;
            ensure!(current == update.before, "File changed during generation: {}", update.path.display());
            match update.replacement {
                Some(file) if update.before.is_some() => { file.persist(&update.path)?; }
                Some(file) => { file.persist_noclobber(&update.path)?; }
                None => fs::remove_file(&update.path)?,
            }
            Ok(())
        })();
        if let Err(error) = result {
            for (path, after, backup) in applied.into_iter().rev() {
                let rollback = (|| -> Result<()> {
                    let current = existing_xml_file(&path)?.map(|_| file_hash(&path)).transpose()?;
                    ensure!(current == after,
                        "File changed after generation: {}", path.display());
                    if let Some(backup) = backup {
                        backup.persist(&path)?;
                    } else {
                        fs::remove_file(&path)?;
                    }
                    Ok(())
                })();
                if let Err(rollback_error) = rollback {
                    eprintln!("Could not roll back {}: {rollback_error:#}", path.display());
                }
            }
            return Err(error);
        }
        applied.push((update.path, update.after, update.backup));
    }
    Ok(applied.len())
}

pub(super) fn write_into(output: &Path, files: Map<Vec<u8>>) -> Result<()> {
    let mut pending = Vec::new();
    for (name, bytes) in files {
        let path = output_path(output, &name)?;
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
pub(super) struct Manifest {
    format: String,
    source_files: Map<String>,
    xml_files: Map<Snapshot>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    project_files: Map<super::portable::File>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_files_dir: Option<String>,
}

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
pub(super) fn mule_xml(name:&str)->bool{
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
    let manifest = Manifest {
        format: "mewl-roundtrip-v1".into(), source_files, xml_files,
        project_files: Map::new(), project_files_dir: Some(super::portable::DEFAULT_DIRECTORY.into()),
    };
    Ok((serde_yaml::to_string(&manifest)?.into_bytes(), count))
}

fn export_files(directory: &Path, name: &str, yaml: Vec<u8>, files: Map<Vec<u8>>) -> Result<()> {
    let assets = super::portable::DEFAULT_DIRECTORY;
    let mut output = Map::from([(name.to_owned(), yaml)]);
    output.extend(files.into_iter().filter(|(name, _)| !mule_xml(name)).map(|(name, bytes)| (format!("{assets}/{name}"), bytes)));
    write_into(directory, output)
}

pub(super) fn reverse(project: &Path, output: &Path) -> Result<()> {
    ensure!(!output.exists(), "Output already exists: {}", output.display());
    let name = output.file_name().and_then(|name| name.to_str()).context("Expected an output filename")?;
    let assets = super::portable::DEFAULT_DIRECTORY;
    let files = project_files(project)?;
    let (yaml, count) = snapshot(&files)?;
    export_files(super::input_base(output), name, yaml, files)?;
    println!("Exported {count} XML documents and project assets in {assets}.");
    Ok(())
}

pub(super) fn has_mule_xml(project: &Path) -> Result<bool> {
    let mut paths = Vec::new();
    regular_files(&project.join("src/main/mule"), &mut paths)?;
    Ok(paths.iter().any(|path| path.extension().is_some_and(|ext| ext == "xml")))
}

pub(super) fn starter_slug(project_name: &str) -> Result<String> {
    let slug = project_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-");
    super::xml_name(&slug).context("Choose a project name starting with a letter")?;
    Ok(slug)
}

pub(super) fn import_registry(project: &Path) -> Result<Registry> {
    if let Ok(registry) = super::models::registry(Some(project)) {
        return Ok(registry);
    }
    let pom = project.join("pom.xml");
    let before = file_hash(&pom)?;
    let workspace = tempfile::tempdir_in(super::models::home()?)?;
    super::models::resolve_dependencies(project, workspace.path())?;
    let keys = super::models::cache_dependencies(workspace.path(), None)?;
    ensure!(file_hash(&pom)? == before, "POM changed while loading connector models");
    super::models::resolved_registry(keys)
}

pub(super) fn cached_project_registry(project: &Path) -> Result<Registry> {
    if let Ok(registry) = super::models::registry(Some(project)) {
        return Ok(registry);
    }
    let pom = fs::read_to_string(project.join("pom.xml"))?;
    let document = roxmltree::Document::parse(&pom)?;
    let registry = super::models::builtins();
    let dependencies = super::import::pom_dependencies(document.root_element(), &registry)
        .iter().filter_map(super::DependencyReference::pinned).cloned().collect::<Vec<_>>();
    super::models::overlay_dependencies(registry, &dependencies)
}

fn stage_config_file(project: Option<&Path>, files: &mut Map<Vec<u8>>, name: &str, contents: &[u8]) -> Result<()> {
    let source = format!(".mewl/{name}");
    let legacy = format!("resources/{name}");
    let maven = format!("src/main/resources/{name}");
    if let Some(project) = project {
        for path in [&source, &maven, &legacy] {
            match fs::symlink_metadata(output_path(project, path)?) {
                Ok(metadata) if metadata.is_file() => return Ok(()),
                Ok(_) => bail!("Expected a regular configuration file at {}", project.join(path).display()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    files.entry(source).or_insert_with(|| contents.to_vec());
    Ok(())
}

fn add_environment_config(app: &mut App, project: Option<&Path>, files: &mut Map<Vec<u8>>, common: &[u8], defaults: &InitDefaults) -> Result<()> {
    use super::properties::{ENV_FILE, ENV_SELECTOR, SECURE_ARTIFACT, SECURE_ENV_FILE, SECURE_GROUP};

    let regular = app.configuration_nodes().filter(|node| node.is_regular_properties())
        .filter_map(|node| node.property_file()).collect::<Vec<_>>();
    let add_common = regular.is_empty();
    let common_managed = add_common || regular.contains(&"config/common.yaml");
    let add_env = !regular.iter().any(|file| file.contains("${") || file.starts_with("#["));
    let env_managed = add_env || regular.contains(&ENV_FILE);
    let secure_configs = app.configuration_nodes().filter(|node| node.is_secure_properties()).collect::<Vec<_>>();
    let add_secure = secure_configs.is_empty() && app.dependencies.iter().try_fold(false, |found, reference| -> Result<bool> {
        let secure = |dep: &super::DeclaredDependency| dep.group == SECURE_GROUP && dep.artifact == SECURE_ARTIFACT
            && dep.classifier.as_deref() == Some("mule-plugin");
        Ok(found || match reference {
            super::DependencyReference::Pinned(dep) => secure(dep),
            super::DependencyReference::Nickname(name) => super::models::resolve_reference(name)?.as_ref().is_some_and(secure),
        })
    })?;
    let secure_managed = add_secure || secure_configs.iter().any(|node| node.property_file() == Some(SECURE_ENV_FILE));
    let add_selector = (add_env || add_secure) && !app.configuration_nodes().any(|node| {
        matches!(node.component.as_str(), "global-property" | "core:global-property")
            && node.attrs.get("name").is_some_and(|name| name == "mule.env")
    });

    if common_managed {
        stage_config_file(project, files, "config/common.yaml", common)?;
    }
    for environment in &defaults.environments {
        if env_managed {
            stage_config_file(project, files, &ENV_FILE.replace(ENV_SELECTOR, environment), b"{}\n")?;
        }
        if secure_managed {
            stage_config_file(project, files, &SECURE_ENV_FILE.replace(ENV_SELECTOR, environment), b"{}\n")?;
        }
    }
    let mut additions = Vec::new();
    if add_selector {
        let environment = serde_json::to_string(defaults.environment())?;
        additions.push(serde_yaml::from_str(&format!(
            "global-property: {{ name: mule.env, value: {environment} }}"
        ))?);
    }
    for (needed, yaml) in [
        (add_env, "configuration-properties: { file: 'config/${mule.env}.yaml' }"),
        (add_common, "configuration-properties: { file: config/common.yaml }"),
        (add_secure, "secure-properties:config: { name: EnvironmentSecrets, file: 'config/secure-${mule.env}.yaml', key: '${mule.key}' }"),
    ] {
        if needed {
            additions.push(serde_yaml::from_str(yaml)?);
        }
    }
    if additions.is_empty() {
        return Ok(());
    }
    let config_file = match &app.configs {
        super::Configs::Grouped(configs) => configs.name.as_deref().unwrap_or("global.xml"),
        super::Configs::Legacy(_) => "global.xml",
    };
    if let Some(file) = app.files.iter_mut().find(|file| file.name.eq_ignore_ascii_case(config_file)) {
        file.configs.extend(additions);
    } else if let Some(project) = project.filter(|root| root.join("src/main/mule").join(config_file).exists()) {
        if app.configs.components().iter().any(|node| app.configs.file_name(node).eq_ignore_ascii_case(config_file)) {
            config_components_mut(&mut app.configs).extend(additions);
        } else {
            // Keep an XML file that is outside the document's managed paths intact.
            let name = std::iter::once("mewl-config.xml".to_owned())
                .chain((2..).map(|index| format!("mewl-config-{index}.xml")))
                .find(|name| !project.join("src/main/mule").join(name).exists()
                    && !app.files.iter().any(|file| file.name.eq_ignore_ascii_case(name))
                    && !app.configs.components().iter().any(|node| app.configs.file_name(node).eq_ignore_ascii_case(name)))
                .context("No available configuration XML path")?;
            app.files.push(super::FlowFile { name, configs: additions, flows: Vec::new() });
        }
    } else {
        config_components_mut(&mut app.configs).extend(additions);
    }
    Ok(())
}

fn config_components_mut(configs: &mut super::Configs) -> &mut Vec<super::Node> {
    match configs {
        super::Configs::Grouped(configs) => &mut configs.components,
        super::Configs::Legacy(configs) => configs,
    }
}

pub(super) fn add_starter_config(app: &mut App, files: &mut Map<Vec<u8>>, defaults: &InitDefaults) -> Result<()> {
    let super::Configs::Grouped(configs) = &mut app.configs else {
        bail!("Expected grouped starter configuration");
    };
    let mut http = false;
    for config in &mut configs.components {
        for child in &mut config.children {
            if child.component == "http:listener-connection" {
                child.attrs.insert("host".into(), "${http.host}".into());
                child.attrs.insert("port".into(), "${http.port}".into());
                http = true;
            }
        }
    }
    if http {
        for source in app.files.iter_mut().flat_map(|file| &mut file.flows).filter_map(|flow| flow.source.as_mut()) {
            if source.component == "http:listener" {
                source.attrs.insert("path".into(), "${http.path}".into());
            }
        }
    }
    let common = if http {
        "http:\n  host: localhost\n  port: \"8081\"\n  path: /api/v1/health\n"
    } else {
        "{}\n"
    };
    add_environment_config(app, None, files, common.as_bytes(), defaults)
}

#[derive(Clone, Copy, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(super) enum ApiKind {
    #[serde(alias = "RAML")]
    Raml,
    #[serde(alias = "OAS")]
    Oas,
}

pub(super) fn dependency_arguments<'a>(
    values: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<super::DependencyReference>> {
    values.into_iter().map(|value| {
        super::DependencyReference::try_from(super::DependencyInput::Coordinate(value.trim().into()))
            .map_err(anyhow::Error::msg)
    }).collect()
}

pub(super) fn merge_dependencies(app: &mut App, dependencies: &[super::DependencyReference]) -> Result<()> {
    for dependency in dependencies {
        use super::DependencyReference::{Nickname, Pinned};
        let identity = |reference: &super::DependencyReference| -> Result<_> {
            match reference {
                Pinned(value) => Ok(Some((value.group.clone(), value.artifact.clone(), value.classifier.clone(), value.packaging.clone()))),
                Nickname(name) => Ok(super::models::resolve_reference(name)?
                    .map(|value| (value.group, value.artifact, value.classifier, value.packaging))),
            }
        };
        let new_identity = identity(dependency)?;
        let mut existing = None;
        for (index, reference) in app.dependencies.iter().enumerate() {
            if matches!((reference, dependency), (Nickname(old), Nickname(new)) if old == new)
                || (new_identity.is_some() && identity(reference)? == new_identity)
            {
                existing = Some(index);
                break;
            }
        }
        if let Some(index) = existing {
            app.dependencies[index] = dependency.clone();
        } else {
            app.dependencies.push(dependency.clone());
        }
    }
    Ok(())
}

fn edit_application(input: &Path, dependencies: &[super::DependencyReference], with_config: bool, files: &mut Map<Vec<u8>>) -> Result<Option<String>> {
    let source = fs::read_to_string(input)?;
    edit_application_source(input, &source, dependencies, with_config, files)
}

fn edit_application_source(input: &Path, source: &str, dependencies: &[super::DependencyReference], with_config: bool, files: &mut Map<Vec<u8>>) -> Result<Option<String>> {
    let mut app: App = serde_yaml::from_str(source).with_context(|| format!("Read {}", input.display()))?;
    let before = serde_yaml::to_value(&app)?;
    merge_dependencies(&mut app, dependencies)?;
    if with_config {
        let base = super::input_base(input);
        let defaults = InitDefaults::load(base)?;
        add_environment_config(&mut app, Some(base), files, b"{}\n", &defaults)?;
    }
    let after = serde_yaml::to_value(&app)?;
    if before == after {
        return Ok(None);
    }
    let mut output = source.to_owned();
    let fields = ["dependencies", "configs", "files"];
    for field in fields.into_iter().filter(|field| before.get(field) != after.get(field)) {
        let replacement = serde_yaml::to_string(&Map::from([(field.to_owned(), &after[field])]))?;
        output = super::properties::replace_root_field(&output, field, &replacement);
    }
    if !serde_yaml::from_str::<App>(&output).is_ok_and(|app| serde_yaml::to_value(app).is_ok_and(|value| value == after)) {
        let mut document: serde_yaml::Value = serde_yaml::from_str(source)?;
        for field in fields.into_iter().filter(|field| before.get(field) != after.get(field)) {
            document[field] = after[field].clone();
        }
        output = serde_yaml::to_string(&document)?;
    }
    Ok(Some(output))
}

pub(super) fn stage_dependencies(input: &Path, dependencies: &[super::DependencyReference]) -> Result<Option<FileChange>> {
    let original = fs::read_to_string(input)?;
    let updated = edit_application_source(input, &original, dependencies, false, &mut Map::new())?;
    Ok(updated.map(|text| FileChange::new(input.to_owned(), Some(original.into_bytes()), text.into_bytes())))
}

pub(super) fn replace_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(metadata.is_file(), "Expected a regular file at {}", path.display());
    let temporary = staged_file(super::input_base(path), bytes, Some(metadata.permissions()))?;
    temporary.persist(path)?;
    Ok(())
}

pub(super) const APIKIT_ERROR_HANDLER: &str = "APIKIT_ERROR_HANDLER";
pub(super) const APIKIT_ERROR_SCRIPT: &str = "dw/apikit-error.dwl";
pub(super) const APIKIT_ERROR_SCRIPT_BYTES: &[u8] = include_bytes!("templates/api/apikit-error.dwl");

pub(super) fn apikit_error_handler_file() -> Result<super::FlowFile> {
    Ok(serde_yaml::from_str(include_str!("templates/api/error-handler.mewl"))?)
}

pub(super) fn add_starter_api(app: &mut App, files: &mut Map<Vec<u8>>, api: ApiKind, title: Option<&str>) -> Result<()> {
    let api_dependency = "org.mule.modules:mule-apikit-module:1.13.8";
    let mut resolved: App = serde_yaml::from_value(serde_yaml::to_value(&*app)?)?;
    resolved.resolve_dependencies()?;
    if !resolved.pinned_dependencies().iter().any(|entry| entry.group == "org.mule.modules" && entry.artifact == "mule-apikit-module") {
        merge_dependencies(app, &dependency_arguments([api_dependency])?)?;
    }
    let name = &app.name;
    let (extension, template) = match api {
        ApiKind::Raml => ("raml", include_str!("templates/api/health.raml")),
        ApiKind::Oas => ("yaml", include_str!("templates/api/health.yaml")),
    };
    let title = serde_json::to_string(title.map(str::trim).unwrap_or(name))?;
    let spec = template.replace("__PROJECT_NAME__", &title);
    let spec_path = format!("api/{name}.{extension}");
    let config = format!("{name}-api");
    let target = super::apikit_lint::flow_name("get", "/health", &config);
    let super::Configs::Grouped(configs) = &mut app.configs else {
        bail!("Expected grouped starter configuration");
    };
    configs.components.push(serde_yaml::from_str(&format!(
        "apikit:config: {{ name: {config}, api: {spec_path}, outboundHeadersMapName: outboundHeaders, httpStatusVarName: httpStatus }}
"
    ))?);
    let main = &mut app.files[0].flows[0];
    let source = main.source.as_mut().context("Expected starter HTTP listener")?;
    if source.attrs.get("path").is_some_and(|path| path == "${http.path}") {
        files.insert(".mewl/config/common.yaml".into(), br#"http:
  host: localhost
  port: "8081"
  path: '/api/v1/*'
"#.to_vec());
    } else {
        source.attrs.insert("path".into(), "/api/v1/*".into());
    }
    source.attrs.remove("allowedMethods");
    source.children = serde_yaml::from_str(r#"
- http:response: { statusCode: '#[vars.httpStatus default 200]' }
  children:
    - http:headers: {}
      text: '#[vars.outboundHeaders default {}]'
- http:error-response: { statusCode: '#[vars.httpStatus default 500]' }
  children:
    - http:body: {}
      text: '#[payload]'
    - http:headers: {}
      text: '#[vars.outboundHeaders default {}]'
"#)?;
    main.on_error.clear();
    main.on_error_ref = Some(APIKIT_ERROR_HANDLER.into());
    let dispatch = main.steps.iter_mut().find(|step| step.component == "flow-ref")
        .context("Expected health flow reference in the starter")?;
    *dispatch = serde_yaml::from_str(&format!("apikit:router: {{ config-ref: {config} }}"))?;
    app.files[0].flows.push(serde_yaml::from_str(&format!(
        "name: {target}
steps:
  - flow-ref: {{ name: health-implementation }}
"
    ))?);
    app.files.push(apikit_error_handler_file()?);
    files.insert(format!(".mewl/{APIKIT_ERROR_SCRIPT}"), APIKIT_ERROR_SCRIPT_BYTES.to_vec());
    files.insert(format!(".mewl/{spec_path}"), spec.into_bytes());
    app.api = true;
    Ok(())
}

fn replace_starter_loggers(nodes: &mut [super::Node], template: &super::Node, logger: &super::defaults::LoggerDefaults) {
    for node in nodes {
        if matches!(node.component.as_str(), "logger" | "core:logger") {
            if let Some(message) = node.attrs.remove("message") {
                let level = node.attrs.remove("level").unwrap_or_else(|| "INFO".into());
                node.component.clone_from(&template.component);
                node.attrs.clone_from(&template.attrs);
                node.attrs.insert(logger.message_parameter.clone(), message);
                if let Some(parameter) = &logger.level_parameter {
                    node.attrs.insert(parameter.clone(), level);
                }
            }
        }
        replace_starter_loggers(&mut node.children, template, logger);
    }
}

pub(super) fn apply_starter_logger(app: &mut App, defaults: &InitDefaults) -> Result<()> {
    let Some(logger) = &defaults.logger else {
        return Ok(());
    };
    let dependency = logger.dependency.pinned().context("Expected a pinned logger dependency")?;
    let registry = super::models::overlay_dependencies(super::models::builtins(), std::slice::from_ref(dependency))?;
    if registry.modules.values().any(|module| module.dependency.as_ref().is_some_and(|model| {
        model.group == dependency.group && model.artifact == dependency.artifact && model.version == dependency.version
    })) {
        let rule = super::rule(&registry, &logger.component)
            .context("Look up the operation declared by logger.dependency in mewl model")?;
        ensure!(rule.role == Role::Processor, "{} is not a processor", logger.component);
        for key in std::iter::once(&logger.message_parameter).chain(&logger.level_parameter) {
            ensure!(rule.required.contains(key) || rule.optional.contains(key),
                "{} has no logger parameter {key:?}", logger.component);
        }
    }
    let template = super::authoring::lower(logger.component.clone(), logger.parameters.clone())
        .context("Invalid logger parameters")?;
    merge_dependencies(app, std::slice::from_ref(&logger.dependency))?;
    for file in &mut app.files {
        replace_starter_loggers(&mut file.configs, &template, logger);
        for flow in &mut file.flows {
            replace_starter_loggers(&mut flow.steps, &template, logger);
            for handler in &mut flow.on_error {
                replace_starter_loggers(&mut handler.steps, &template, logger);
            }
        }
    }
    if !logger.configs.is_empty() {
        app.files.push(super::FlowFile {
            name: "common/logger.xml".into(),
            configs: logger.configs.clone(),
            flows: Vec::new(),
        });
    }
    Ok(())
}

pub(super) fn starter(name: &str) -> Result<(App, Map<Vec<u8>>)> {
    let mut app: App = serde_yaml::from_str(include_str!("../sample/sample.mewl"))?;
    app.name = name.into();
    app.files[0].name = format!("{name}.xml");
    app.files[0].flows[0].name = name.into();
    let files = Map::from([(
        ".mewl/dw/health-check.dwl".into(),
        include_bytes!("../sample/resources/dw/health-check.dwl").to_vec(),
    )]);
    Ok((app, files))
}

#[derive(clap::Args, Clone, Copy, Default)]
pub(super) struct AgentSetup {
    /// Install the Mewl skill for Codex and agents that read .agents/skills.
    #[arg(long, visible_alias = "agents")]
    codex: bool,
    /// Install the Mewl skill for Claude Code in .claude/skills.
    #[arg(long)]
    claude: bool,
}

pub(super) fn local_api_spec(project: &Path, app: &App, files: &Map<Vec<u8>>) -> Option<String> {
    let mut specs = BTreeSet::new();
    for node in app.configuration_nodes().filter(|node| node.component == "apikit:config") {
        let Some(resource) = node.attrs.get("api").or_else(|| node.attrs.get("raml")) else {
            continue;
        };
        if resource.contains("${") || super::safe_resource_name(resource).is_err() {
            continue;
        }
        let packaged = format!("src/main/resources/{resource}");
        let candidates = [format!(".mewl/{resource}"), packaged, format!("resources/{resource}")];
        if let Some(path) = candidates.into_iter().find(|path| files.contains_key(path) || project.join(path).is_file()) {
            specs.insert(path);
        }
    }
    if specs.len() == 1 { specs.pop_first() } else { None }
}

pub(super) fn stage_existing_resources(project: &Path, app: &App, files: &mut Map<Vec<u8>>) -> Result<()> {
    let defaults = InitDefaults::load(project)?;
    let mut resources: BTreeSet<String> = app.resource_names().into_iter().map(str::to_owned).collect();
    for pattern in app.configuration_nodes().filter_map(|node| node.property_file()) {
        if super::properties::is_environment_file(pattern) {
            resources.extend(super::properties::environment_paths(pattern, &defaults));
        }
    }
    if local_api_spec(project, app, files).is_some() {
        for root in [project.join("resources/api"), project.join("src/main/resources/api")] {
            let mut paths = Vec::new();
            walk(&root, &root, &mut paths)?;
            for path in paths {
                resources.insert(format!("api/{}", relative(&root, &path)?));
            }
        }
    }
    for resource in resources {
        super::safe_resource_name(&resource)?;
        let destination = format!(".mewl/{resource}");
        if files.contains_key(&destination) || project.join(&destination).exists() {
            continue;
        }
        if let Some(bytes) = super::find_local_resource(project, &resource)? {
            files.insert(destination, bytes);
        }
    }
    Ok(())
}

pub(super) fn add_authored_api_files(base: &Path, app: &App, files: &mut Map<Vec<u8>>) -> Result<()> {
    let root = base.join(".mewl/api");
    if !local_api_spec(base, app, &Map::new()).is_some_and(|path| path.starts_with(".mewl/api/")) {
        return Ok(());
    }
    let mut paths = Vec::new();
    walk(&root, &root, &mut paths)?;
    for path in paths {
        let name = format!("src/main/resources/api/{}", relative(&root, &path)?);
        files.insert(name, fs::read(path)?);
    }
    Ok(())
}

pub(super) fn add_check_policy(project: &Path, app: Option<&App>, files: &mut Map<Vec<u8>>) -> Result<()> {
    match fs::symlink_metadata(project.join(CHECK_POLICY)) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let relative_spec = |spec: &str| {
        if let Some(relative) = spec.strip_prefix(".mewl/") {
            return relative.to_owned();
        }
        for prefix in ["resources/", "src/main/resources/"] {
            if let Some(relative) = spec.strip_prefix(prefix) {
                let authored = format!(".mewl/{relative}");
                if files.contains_key(&authored) || project.join(&authored).is_file() {
                    return relative.to_owned();
                }
            }
        }
        format!("../{spec}")
    };
    let legacy = project.join(LEGACY_CHECK_POLICY);
    if legacy.is_file() {
        let mut policy: serde_yaml::Value = load(&legacy)?;
        if let Some(spec) = policy.get("spec").and_then(serde_yaml::Value::as_str) {
            if !Path::new(spec).is_absolute() {
                policy["spec"] = serde_yaml::Value::String(relative_spec(spec));
            }
        }
        files.insert(CHECK_POLICY.into(), serde_yaml::to_string(&policy)?.into_bytes());
        return Ok(());
    }
    let spec = app.and_then(|app| local_api_spec(project, app, files));
    let spec = serde_json::to_string(&spec.as_deref().map(relative_spec))?;
    let template = include_str!("../api-checks.yaml");
    let (comment, policy) = template.split_once("\nspec: ").context("Missing spec in the bundled check policy")?;
    let (_, rules) = policy.split_once('\n').context("Missing rules in the bundled check policy")?;
    let policy = format!("{comment}\nspec: {spec}\n{rules}");
    files.insert(CHECK_POLICY.into(), policy.into_bytes());
    Ok(())
}

pub(super) fn add_agent_guides(
    project: &Path,
    filename: &str,
    agents: AgentSetup,
    files: &mut Map<Vec<u8>>,
) -> Result<()> {
    // Source links point to repository docs. In an installed skill the same docs
    // are bundled beside SKILL.md.
    let skill = include_str!("../skills/mewl/SKILL.md").replace("](../../docs/", "](docs/");
    let architecture = include_str!("../skills/mewl/references/api-led-architecture.md")
        .replace("](../../../docs/", "](../docs/");
    let skill_files: &[(&str, &[u8])] = &[
        ("SKILL.md", skill.as_bytes()),
        ("references/workflows.md", include_bytes!("../skills/mewl/references/workflows.md")),
        ("references/api-led-architecture.md", architecture.as_bytes()),
        ("docs/application-checks.md", include_bytes!("../docs/application-checks.md")),
        ("docs/authoring.md", include_bytes!("../docs/authoring.md")),
        ("docs/apikit-errors.md", include_bytes!("../docs/apikit-errors.md")),
        ("src/templates/api/error-handler.mewl", include_bytes!("templates/api/error-handler.mewl")),
        ("src/templates/api/apikit-error.dwl", include_bytes!("templates/api/apikit-error.dwl")),
        ("docs/check-practices.md", include_bytes!("../docs/check-practices.md")),
        ("docs/cli.md", include_bytes!("../docs/cli.md")),
        ("docs/project-checks.md", include_bytes!("../docs/project-checks.md")),
        ("docs/command-inventory.md", include_bytes!("../docs/command-inventory.md")),
        ("docs/munit.md", include_bytes!("../docs/munit.md")),
        ("docs/syntax.md", include_bytes!("../docs/syntax.md")),
        ("api-checks.yaml", include_bytes!("../api-checks.yaml")),
        ("sample/governance/readiness.openapi.yaml", include_bytes!("../sample/governance/readiness.openapi.yaml")),
        ("sample/sample.mewl", include_bytes!("../sample/sample.mewl")),
        ("sample/resources/dw/health-check.dwl", include_bytes!("../sample/resources/dw/health-check.dwl")),
        ("sample/multi-probe/health-probes.mewl", include_bytes!("../sample/multi-probe/health-probes.mewl")),
        ("sample/multi-probe/resources/api/health-probes.raml", include_bytes!("../sample/multi-probe/resources/api/health-probes.raml")),
        ("sample/multi-probe/resources/config/common.yaml", include_bytes!("../sample/multi-probe/resources/config/common.yaml")),
        ("sample/multi-probe/resources/dw/health-down.dwl", include_bytes!("../sample/multi-probe/resources/dw/health-down.dwl")),
        ("sample/multi-probe/resources/dw/probe-health.dwl", include_bytes!("../sample/multi-probe/resources/dw/probe-health.dwl")),
        ("sample/apikit/resources/api/sample.raml", include_bytes!("../sample/apikit/resources/api/sample.raml")),
    ];
    let mut skill_links = Vec::new();
    for (enabled, location, label) in [
        (agents.codex, ".agents/skills/mewl", "Codex and shared agents"),
        (agents.claude, ".claude/skills/mewl", "Claude Code"),
    ] {
        if !enabled {
            continue;
        }
        for &(relative, contents) in skill_files {
            let name = format!("{location}/{relative}");
            let path = output_path(project, &name)?;
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(_) => bail!("Expected a regular skill file at {}", path.display()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    files.insert(name, contents.to_vec());
                }
                Err(error) => return Err(error.into()),
            }
        }
        skill_links.push(format!("[{label}]({location}/SKILL.md)"));
    }
    for name in ["AGENTS.md", "Agent.md", "AGENT.md"] {
        match fs::symlink_metadata(project.join(name)) {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let skill = if skill_links.is_empty() {
        "Use the installed Mewl skill when available. The CLI also provides authoring guidance with mewl syntax.".into()
    } else {
        format!("Use the project-local Mewl skill for connector lookups and authoring. {}", skill_links.join(" · "))
    };
    let guide = format!(
        "# Working on this Mewl project\n\n{skill} \
         Edit `{filename}` for Mule changes. Keep external DataWeave in `.mewl/` and use `mewl generate` to write XML.\n\n\
         Run `mewl validate --json` and `mewl generate --dry-run --json` from the project root before applying changes with `mewl generate`. \
         Review the generated diff. Run Maven tests only when writing requested MUnit cases.\n\n\
         Group related variables into one Transform Message. Use an object variable for related values read together.\n\n\
         Run `mewl syntax application-checks` for Mule application practices and `mewl check` to check the API contract.\n"
    );
    files.insert("AGENTS.md".into(), guide.into_bytes());
    Ok(())
}

pub(super) fn add_starter_gitignore(project: &Path, files: &mut Map<Vec<u8>>) -> Result<()> {
    match fs::symlink_metadata(project.join(".gitignore")) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            files.insert(".gitignore".into(), b"/bin/\n/target/\n/.mewl/cache/\n".to_vec());
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(super) fn init(project: &Path, project_name: Option<&str>, with_config: bool, dependencies: &[super::DependencyReference], api: Option<ApiKind>, agents: AgentSetup) -> Result<PathBuf> {
    let project = project.canonicalize()?;
    let requested_name = project_name.map(starter_slug).transpose()?;
    let check_name = |existing_name: &str| -> Result<()> {
        if let Some(requested) = &requested_name {
            ensure!(
                requested == existing_name,
                "This folder already contains Mule application {existing_name:?}. --name {requested:?} only sets the name of a new application."
            );
        }
        Ok(())
    };
    if let Some(existing) = super::first_document(&project)? {
        let path = project.join(&existing);
        let extension = existing.extension().and_then(|ext| ext.to_str());
        let mewl = extension.is_some_and(|ext| ext.eq_ignore_ascii_case("mewl"));
        if mewl || super::load::<App>(&path).is_ok() {
            if requested_name.is_some() {
                check_name(&super::load::<App>(&path)?.name)?;
            }
            ensure!(api.is_none(), "--with-api requires a new starter project");
            let mut files = Map::new();
            let update = if with_config || !dependencies.is_empty() {
                edit_application(&path, dependencies, with_config, &mut files)?
            } else {
                None
            };
            add_agent_guides(&project, existing.to_string_lossy().as_ref(), agents, &mut files)?;
            let app: Option<App> = match &update {
                Some(text) => Some(serde_yaml::from_str(text)?),
                None => super::load(&path).ok(),
            };
            if let Some(app) = &app {
                stage_existing_resources(&project, app, &mut files)?;
            }
            add_check_policy(&project, app.as_ref(), &mut files)?;
            write_into(&project, files)?;
            if let Some(output) = update {
                replace_file(&path, output.as_bytes())?;
                println!("Updated {}", existing.display());
            } else {
                println!("Using existing {}", existing.display());
            }
            if !mewl {
                println!("Rename it to .mewl to enable the Mewl editor.");
            }
            return Ok(path);
        }
    }

    if has_mule_xml(&project)? {
        ensure!(api.is_none(), "--with-api requires a new starter project");
        ensure!(project.join("pom.xml").is_file(), "Add a pom.xml to export the existing Mule XML.");
        let registry = import_registry(&project)?;
        let mut paths = Vec::new();
        regular_files(&project.join("src/main/mule"), &mut paths)?;
        let mut files = Map::from([("pom.xml".into(), fs::read(project.join("pom.xml"))?)]);
        for path in paths {
            if path.extension().is_some_and(|ext| ext == "xml") {
                files.insert(relative(&project, &path)?, fs::read(&path)?);
            }
        }
        let mut app = super::import::application(&files, &registry)
            .context("Could not import this Mule project into shorthand")?;
        super::xml_name(&app.name).context("Invalid Maven artifactId for the .mewl filename")?;
        check_name(&app.name)?;
        merge_dependencies(&mut app, dependencies)?;
        let filename = format!("{}.mewl", app.name);
        let mut output = Map::new();
        if with_config {
            let defaults = InitDefaults::load(&project)?;
            add_environment_config(&mut app, Some(&project), &mut output, b"{}\n", &defaults)?;
        }
        output.insert(filename.clone(), serde_yaml::to_string(&app)?.into_bytes());
        add_agent_guides(&project, &filename, agents, &mut output)?;
        stage_existing_resources(&project, &app, &mut output)?;
        add_check_policy(&project, Some(&app), &mut output)?;
        write_into(&project, output)?;
        println!("Created {filename}");
        return Ok(project.join(filename));
    }

    ensure!(!project.join("pom.xml").exists(), "No Mule XML found in the existing Maven project.");
    let slug = requested_name
        .or_else(|| project.file_name().and_then(|name| name.to_str()).and_then(|name| starter_slug(name).ok()))
        .unwrap_or_else(|| "sample".into());
    let (mut app, mut files) = starter(&slug)?;
    merge_dependencies(&mut app, dependencies)?;
    let defaults = InitDefaults::load(&project)?;
    app.group = defaults.group_id.clone();
    if with_config {
        add_starter_config(&mut app, &mut files, &defaults)?;
    }
    if let Some(api) = api.or(defaults.api_format) {
        add_starter_api(&mut app, &mut files, api, project_name)?;
    }
    apply_starter_logger(&mut app, &defaults)?;
    let filename = format!("{}.mewl", app.name);
    files.insert(filename.clone(), serde_yaml::to_string(&app)?.into_bytes());
    add_agent_guides(&project, &filename, agents, &mut files)?;
    add_starter_gitignore(&project, &mut files)?;
    add_check_policy(&project, Some(&app), &mut files)?;
    write_into(&project, files)?;
    println!("Created {filename}");
    println!("Run mewl generate {filename} to create the Mule project.");
    Ok(project.join(filename))
}

pub(super) fn snapshot_files(manifest: Manifest, base: &Path, output: &Path) -> Result<Map<Vec<u8>>> {
    check_snapshot_format(&manifest)?;
    let mut files = super::portable::load(base, manifest.project_files_dir.as_deref(), &manifest.project_files)?;
    ensure!(files.contains_key("pom.xml"), "This snapshot requires its original project. Run mewl generate with --prepared pointing to it.");
    for (name, entry) in manifest.xml_files {
        ensure!(mule_xml(&name), "Expected a Mule XML snapshot path: {name}");
        files.insert(name, to_xml(&entry.nodes)?);
    }
    add_project_defaults(None, output, &mut files)?;
    Ok(files)
}

pub(super) fn resolve_install_pom(project: &Path, pom: &str) -> Result<Vec<u8>> {
    let workspace = tempfile::tempdir()?;
    super::models::resolve_dependencies_with_pom(project, workspace.path(), Some(pom))?;
    let models = super::models::cache_dependencies(workspace.path(), None)?;
    Ok(serde_json::to_vec(&Receipt { pom_sha256: digest(pom.as_bytes()), models })?)
}

pub(super) fn resolve_pom(pom: &[u8], assets: &Map<Vec<u8>>) -> Result<(Registry, Vec<u8>)> {
    let directory = tempfile::tempdir()?;
    validate_pom(pom)?;
    let mut files = Map::from([("pom.xml".into(), pom.to_vec())]);
    for (name, bytes) in assets.iter().filter(|(name, _)| name.starts_with(".mvn/")) {
        files.insert(name.clone(), bytes.clone());
    }
    write_into(directory.path(), files)?;
    prepare(directory.path())?;
    let registry = super::models::registry(Some(directory.path()))?;
    let receipt = fs::read(directory.path().join(RECEIPT))?;
    Ok((registry, receipt))
}

pub(super) fn merge_pom_dependencies(source: &str, declared: &[super::DeclaredDependency], original_model: &Registry) -> Result<String> {
    let doc = roxmltree::Document::parse(source)?;
    let root = doc.root_element();
    let child = |element: roxmltree::Node<'_, '_>, name| {
        element.children().find(|node| node.has_tag_name(name)).map(|node| node.range())
    };
    let deps = root.children().find(|node| node.has_tag_name("dependencies"));
    let mut edits = Vec::new();
    let mut additions = String::new();
    for dependency in declared {
        let matches = deps.into_iter().flat_map(|node| node.children()).filter(|node| node.has_tag_name("dependency")).find(|node| {
            let value = |name| node.children().find(|item| item.has_tag_name(name)).and_then(|item| item.text()).map(str::trim);
            value("groupId") == Some(&dependency.group)
                && value("artifactId") == Some(&dependency.artifact)
                && value("classifier") == dependency.classifier.as_deref()
                && value("type").unwrap_or("jar") == dependency.packaging.as_deref().unwrap_or("jar")
        });
        let version = esc(&dependency.version)?;
        if let Some(existing) = matches {
            if let Some(range) = child(existing, "version") {
                if source[range.clone()].contains("${") {
                    let installed = original_model.modules.values().filter_map(|module| module.dependency.as_ref())
                        .find(|entry| entry.group == dependency.group && entry.artifact == dependency.artifact);
                    let original = existing.children().find(|node| node.has_tag_name("version"))
                        .and_then(|node| node.text()).and_then(|value| super::import::pom_version(root, value.trim()));
                    if original.or_else(|| installed.map(|entry| entry.version.as_str())) == Some(dependency.version.as_str()) {
                        continue;
                    }
                }
                let tag = format!("<version>{version}</version>");
                if source[range.clone()] != tag {
                    edits.push((range, tag));
                }
            } else if let Some(artifact) = child(existing, "artifactId") {
                let indent = source[..artifact.start].rsplit_once('\n')
                    .map(|(_, prefix)| prefix)
                    .filter(|prefix| prefix.trim().is_empty());
                let separator = indent.map(|indent| format!("\n{indent}")).unwrap_or_default();
                edits.push((artifact.end..artifact.end, format!("{separator}<version>{version}</version>")));
            }
        } else {
            use std::fmt::Write;
            writeln!(additions, "    <dependency>")?;
            for (name, value) in [
                ("groupId", Some(dependency.group.as_str())),
                ("artifactId", Some(dependency.artifact.as_str())),
                ("version", Some(dependency.version.as_str())),
                ("type", dependency.packaging.as_deref()),
                ("classifier", dependency.classifier.as_deref()),
                ("scope", dependency.scope.as_deref()),
            ] {
                if let Some(value) = value {
                    writeln!(additions, "      <{name}>{}</{name}>", esc(value)?)?;
                }
            }
            writeln!(additions, "    </dependency>")?;
        }
    }
    if !additions.is_empty() {
        let (element, insert) = if let Some(deps) = deps {
            (deps, format!("\n{additions}  "))
        } else {
            (root, format!("\n  <dependencies>\n{additions}  </dependencies>\n"))
        };
        let range = element.range();
        if let Some(index) = source[range.clone()].rfind("</") {
            let index = range.start + index;
            edits.push((index..index, insert));
        } else if deps.is_some() {
            let end = range.end;
            edits.push((end - 2..end, format!(">{insert}</dependencies>")));
        } else {
            bail!("Expected an opening and closing Maven project element");
        }
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut output = source.to_owned();
    for (range, replacement) in edits {
        output.replace_range(range, &replacement);
    }
    validate_pom(output.as_bytes())?;
    Ok(output)
}

pub(super) const APIKIT_REPOSITORY: &str = "https://repository.mulesoft.org/nexus/content/repositories/public/";

pub(super) fn api_resolution_pom(source: &str) -> Result<Option<String>> {
    let document = roxmltree::Document::parse(source)?;
    let root = document.root_element();
    let has_apikit = root.children().filter(|node| node.has_tag_name("dependencies"))
        .flat_map(|node| node.children())
        .any(|node| node.has_tag_name("dependency") && node.children().any(|field| {
            field.has_tag_name("artifactId") && field.text().is_some_and(|value| value.trim() == "mule-apikit-module")
        }));
    if !has_apikit || source.contains(APIKIT_REPOSITORY.trim_end_matches('/')) {
        return Ok(None);
    }
    let repository = format!("\n    <repository><id>mewl-mule-public</id><url>{APIKIT_REPOSITORY}</url></repository>\n  ");
    let mut output = source.to_owned();
    if let Some(repositories) = root.children().find(|node| node.has_tag_name("repositories")) {
        let range = repositories.range();
        if let Some(end) = source[range.clone()].rfind("</") {
            output.insert_str(range.start + end, &repository);
        } else {
            output.replace_range(range.end - 2..range.end, &format!(">{repository}</repositories>"));
        }
    } else {
        let range = root.range();
        let end = source[range.clone()].rfind("</").context("Missing closing Maven project tag")?;
        output.insert_str(range.start + end, &format!("  <repositories>{repository}</repositories>\n"));
    }
    Ok(Some(output))
}

pub(super) fn validate_pom(pom: &[u8]) -> Result<()> {
    let document = roxmltree::Document::parse(std::str::from_utf8(pom)?)?;
    ensure!(document.root_element().has_tag_name("project"), "Expected a Maven POM project element");
    Ok(())
}

pub(super) fn snapshot_updates(project: &Path, manifest: Manifest) -> Result<Map<Vec<u8>>> {
    check_snapshot_format(&manifest)?;
    verify_artifacts(project)?;
    let mut updates = Map::new();
    for (name, snapshot) in manifest.xml_files {
        ensure!(mule_xml(&name), "Expected a Mule XML snapshot path: {name}");
        let path = output_path(project, &name)?;
        if existing_xml_file(&path)?.is_some() && parse_xml(&fs::read(path)?)? == snapshot.nodes {
            continue;
        }
        updates.insert(name, to_xml(&snapshot.nodes)?);
    }
    Ok(updates)
}

fn check_snapshot_format(manifest: &Manifest) -> Result<()> {
    ensure!(matches!(manifest.format.as_str(), "mewl-roundtrip-v1" | "rusty-roundtrip-v1" | "mulec-roundtrip-v1"),
        "Unknown structural YAML format");
    Ok(())
}

pub(super) fn restore(project:&Path,input:&Path,output:&Path)->Result<()>{
    let (files, changed) = restore_files(project, load(input)?)?;
    write_new(output,files)?;
    println!("Restored {changed} modified XML documents; run mvn clean verify on output.");Ok(())
}

pub(super) fn restore_files(project: &Path, m: Manifest) -> Result<(Map<Vec<u8>>, usize)> {
    check_snapshot_format(&m)?;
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
    Ok((files, changed))
}
#[cfg(test)]
#[path = "../tests/unit/project.rs"]
mod tests;
