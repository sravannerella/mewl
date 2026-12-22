use anyhow::{anyhow, bail, ensure, Context, Result};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{Read, Cursor}, path::{Path, PathBuf}};

mod project;
mod lint;

type Map<T> = BTreeMap<String, T>;
const CORE: &str = "http://www.mulesoft.org/schema/mule/core";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XSD: &str = "http://www.w3.org/2001/XMLSchema";

#[derive(Parser)]
#[command(version, about="Deterministic Mule XML generator (experimental)")]
struct Cli { #[command(subcommand)] command: Command }
#[derive(Subcommand)]
enum Command {
    /// Emit only the dependency POM for a new YAML application.
    Plan { input: PathBuf, #[arg(long)] registry: PathBuf, #[arg(long)] output: PathBuf },
    /// Resolve dependencies with Maven and hash the downloaded artifacts.
    Prepare { project: PathBuf },
    /// Convert existing Mule and MUnit XML to editable structural YAML.
    Reverse { project: PathBuf, #[arg(long)] output: PathBuf },
    /// Restore modified structural YAML to a new project, preserving other files.
    Restore { project: PathBuf, input: PathBuf, #[arg(long)] output: PathBuf },
    /// Inspect a local Mule connector JAR without loading Java classes.
    Inspect { jar: PathBuf, #[arg(long, default_value=".mulec/cache")] cache: PathBuf },
    /// Convert supported, flat XSD elements in a JAR into an explicit registry candidate.
    Import { jar: PathBuf, mapping: PathBuf, output: PathBuf },
    /// Validate the DSL and generate in memory.
    Validate { input: PathBuf, #[arg(long)] registry: Option<PathBuf>, #[arg(long)] json: bool, #[arg(long)] stdin: bool },
    /// Emit application XML for an existing, prepared Maven project.
    Emit { input: PathBuf, #[arg(long)] registry: Option<PathBuf>, #[arg(long)] project: PathBuf, #[arg(long)] output: Option<PathBuf> },
    /// Generate Mule XML, MUnit XML, POM, descriptor, and resources into a NEW directory.
    Generate { input: PathBuf, #[arg(long)] registry: PathBuf, #[arg(long)] prepared: PathBuf, #[arg(long)] output: PathBuf },
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dependency { group: String, artifact: String, version: String }
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Module { namespace: String, schema: String, #[serde(default)] dependency: Option<Dependency>, #[serde(default)] artifact_sha256: Option<String>, components: Map<Rule> }
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all="snake_case")]
enum Role { Config, Source, Processor, Child }
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    role: Role,
    #[serde(default)] required: Vec<String>,
    #[serde(default)] optional: Vec<String>,
    #[serde(default)] children: Vec<String>,
    #[serde(default)] required_children: Vec<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Registry { modules: Map<Module> }
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node { component: String, #[serde(default, rename = "parameters", alias = "attrs")] attrs: Map<String>, #[serde(default)] children: Vec<Node> }
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all="snake_case")]
enum FlowKind { Flow, Private, Subflow }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flow { name: String, kind: FlowKind, #[serde(default)] source: Option<Node>, steps: Vec<Node>, #[serde(default)] on_error: Vec<Handler> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Handler { strategy: String, error_type: String, steps: Vec<Node> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Test { name: String, flow: String, expected_expression: String, #[serde(default)] behavior: Vec<Node> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    #[serde(default = "default_format_version")] format_version: u32,
    name: String, group: String, version: String, mule_version: String, mule_maven_plugin: String, munit_version: String,
    #[serde(default)] configs: Vec<Node>, flows: Vec<Flow>, #[serde(default)] tests: Vec<Test>,
    #[serde(default)] resources: Vec<String>,
}

fn token(s: &str) -> bool {
    let mut cs=s.chars(); matches!(cs.next(),Some(c) if c.is_ascii_alphabetic() || c=='_') &&
        cs.all(|c| c.is_ascii_alphanumeric() || matches!(c,'_'|'-'|'.'))
}
fn xml_name(s: &str) -> Result<()> { ensure!(token(s), "Invalid XML name: {s}"); Ok(()) }
fn esc(s: &str) -> Result<String> {
    ensure!(s.chars().all(|c| matches!(c,'\t'|'\n'|'\r') || ('\u{20}'..='\u{d7ff}').contains(&c) || ('\u{e000}'..='\u{fffd}').contains(&c) || ('\u{10000}'..='\u{10ffff}').contains(&c)), "Invalid XML character");
    Ok(s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&apos;").replace('\t',"&#9;").replace('\n',"&#10;").replace('\r',"&#13;"))
}
fn attrs(m: &Map<String>) -> Result<String> {
    let mut out=String::new();
    for (k,v) in m { xml_name(k)?; out.push_str(&format!(" {k}=\"{}\"",esc(v)?)); } Ok(out)
}
fn load<T: for<'de> Deserialize<'de>>(path:&Path)->Result<T> {
    serde_yaml::from_slice(&fs::read(path)?).with_context(||format!("Invalid YAML: {}",path.display()))
}
fn digest(b:&[u8])->String { format!("{:x}",Sha256::digest(b)) }
fn split(s:&str)->Result<(&str,&str)> {
    let (p,n)=s.split_once(':').ok_or_else(||anyhow!("Component must be prefix:element: {s}"))?;
    xml_name(p)?; xml_name(n)?; Ok((p,n))
}
fn rule<'a>(reg:&'a Registry, id:&str)->Result<&'a Rule> {
    let (p,n)=split(id)?;
    reg.modules.get(p).and_then(|m|m.components.get(n)).ok_or_else(||anyhow!("Unknown component: {id}"))
}
fn default_format_version() -> u32 { 1 }

fn node_xml(n: &Node, used: &mut BTreeSet<String>) -> Result<String> {
    let (prefix, element) = split(&n.component)?;
    used.insert(prefix.to_owned());
    let tag = if prefix == "core" { element } else { &n.component };
    let attributes = attrs(&n.attrs)?;
    if n.children.is_empty() {
        return Ok(format!("<{tag}{attributes}/>\n"));
    }
    let mut nested = String::new();
    for child in &n.children {
        nested.push_str(&node_xml(child, used)?);
    }
    Ok(format!("<{tag}{attributes}>\n{nested}</{tag}>\n"))
}
fn doc(body:&str, used:&BTreeSet<String>,reg:&Registry)->Result<String>{
    let mut ns=format!("xmlns=\"{CORE}\" xmlns:xsi=\"{XSI}\"");
    let mut loc=format!("{CORE} {CORE}/current/mule.xsd");
    for p in used { if p=="core" {continue}
        xml_name(p)?; ensure!(p!="xsi" && p!="xml" && p!="xmlns","Reserved prefix");
        let m=reg.modules.get(p).context("Missing module")?;
        ns.push_str(&format!(" xmlns:{p}=\"{}\"",esc(&m.namespace)?));
        loc.push_str(&format!(" {} {}",m.namespace,m.schema));
    }
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mule {ns} xsi:schemaLocation=\"{}\">\n{body}</mule>\n",esc(&loc)?))
}
fn local_resource(base:&Path,name:&str)->Result<Vec<u8>>{
    let rel=Path::new(name);
    ensure!(!name.is_empty() && rel.components().all(|x|matches!(x,std::path::Component::Normal(_))),"Unsafe resource path: {name}");
    let root=base.join("resources").canonicalize()?;
    let file=root.join(rel).canonicalize()?;
    ensure!(file.starts_with(&root),"Resource escaped root");
    Ok(fs::read(file)?)
}
#[cfg(test)]
fn compile(a: &App, r: &Registry, base: &Path) -> Result<Map<Vec<u8>>> {
    lint::checked_compile(a, r, base)
}

fn compile_validated(a:&App,r:&Registry,base:&Path)->Result<Map<Vec<u8>>>{
    xml_name(&a.name)?;
    ensure!(!a.flows.is_empty(),"No flows");
    let mut fs_names=BTreeSet::new();
    for f in &a.flows { xml_name(&f.name)?; ensure!(fs_names.insert(f.name.clone()),"Duplicate flow {}",f.name); }
    let mut config_names=BTreeSet::new();
    for c in &a.configs { let name=c.attrs.get("name").context("Config needs name")?;
        xml_name(name)?; ensure!(config_names.insert(name.clone()),"Duplicate configuration {name}"); }
    let mut rs=BTreeSet::new(); let mut files=Map::new();
    for resource in &a.resources { ensure!(rs.insert(resource.clone()),"Duplicate resource"); files.insert(format!("src/main/resources/{resource}"),local_resource(base,resource)?); }
    let mut used=BTreeSet::new(); let mut body=String::new();
    for c in &a.configs { body.push_str(&node_xml(c,&mut used)?); }
    for f in &a.flows {
        ensure!(!f.steps.is_empty(),"Empty flow {}",f.name);
        ensure!(f.kind!=FlowKind::Flow || f.source.is_some(),"Flow {} requires source; use private for source-less flow",f.name);
        ensure!(f.kind==FlowKind::Flow || f.source.is_none(),"Source prohibited in {}",f.name);
        ensure!(f.kind!=FlowKind::Subflow || f.on_error.is_empty(),"Subflow cannot have an error handler");
        let tag=if f.kind==FlowKind::Subflow{"sub-flow"}else{"flow"};
        body.push_str(&format!("<{tag} name=\"{}\">\n",esc(&f.name)?));
        if let Some(n)=&f.source {body.push_str(&node_xml(n,&mut used)?);}
        for n in &f.steps {body.push_str(&node_xml(n,&mut used)?);}
        if !f.on_error.is_empty() {
            body.push_str("<error-handler>\n");
            for h in &f.on_error {
                let tag=match h.strategy.as_str(){"continue"=>"on-error-continue","propagate"=>"on-error-propagate",_=>bail!("Unknown error strategy")};
                ensure!(!h.steps.is_empty(),"Empty error handler");
                body.push_str(&format!("<{tag} type=\"{}\">\n",esc(&h.error_type)?));
                for n in &h.steps {body.push_str(&node_xml(n,&mut used)?);}
                body.push_str(&format!("</{tag}>\n"));
            } body.push_str("</error-handler>\n");
        }
        body.push_str(&format!("</{tag}>\n"));
    }
    files.insert("src/main/mule/application.xml".into(),doc(&body,&used,r)?.into_bytes());
    let mut test_used=BTreeSet::new();
    if !a.tests.is_empty(){
        test_used.insert("munit".into()); test_used.insert("munit-tools".into());
        let mut tests=String::from("<munit:config name=\"generated-suite\"/>\n"); let mut names=BTreeSet::new();
        for t in &a.tests{
            xml_name(&t.name)?; ensure!(names.insert(&t.name),"Duplicate test"); ensure!(fs_names.contains(&t.flow),"Unknown test flow {}",t.flow);
            ensure!(t.expected_expression.starts_with("#[")&&t.expected_expression.ends_with(']'),"Expected DataWeave expression");
            tests.push_str(&format!("<munit:test name=\"{}\">\n",esc(&t.name)?));
            if !t.behavior.is_empty(){ tests.push_str("<munit:behavior>\n"); for n in &t.behavior {tests.push_str(&node_xml(n,&mut test_used)?);} tests.push_str("</munit:behavior>\n"); }
            tests.push_str(&format!("<munit:execution><flow-ref name=\"{}\"/></munit:execution>\n<munit:validation><munit-tools:assert-that expression=\"#[payload]\" is=\"{}\"/></munit:validation>\n</munit:test>\n",esc(&t.flow)?,esc(&t.expected_expression)?));
        }
        files.insert("src/test/munit/generated-test-suite.xml".into(),doc(&tests,&test_used,r)?.into_bytes());
    }
    used.extend(test_used);
    let mut deps=String::new(); let mut dedup=BTreeSet::new();
    for prefix in &used { if let Some(d)=r.modules.get(prefix).and_then(|m|m.dependency.as_ref()){
        ensure!(dedup.insert((&d.group,&d.artifact)),"Duplicate Maven coordinates across modules");
        deps.push_str(&format!("<dependency><groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version><classifier>mule-plugin</classifier></dependency>\n",esc(&d.group)?,esc(&d.artifact)?,esc(&d.version)?));}}
    if !a.tests.is_empty(){ for n in ["munit-runner","munit-tools"]{deps.push_str(&format!("<dependency><groupId>com.mulesoft.munit</groupId><artifactId>{n}</artifactId><version>{}</version><classifier>mule-plugin</classifier><scope>test</scope></dependency>\n",esc(&a.munit_version)?));}}
    let munit=if a.tests.is_empty(){String::new()}else{format!("<plugin><groupId>com.mulesoft.munit.tools</groupId><artifactId>munit-maven-plugin</artifactId><version>{}</version><executions><execution><id>munit</id><phase>test</phase><goals><goal>test</goal></goals></execution></executions></plugin>",esc(&a.munit_version)?)};
    let pom=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><modelVersion>4.0.0</modelVersion><groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version><packaging>mule-application</packaging><build><plugins><plugin><groupId>org.mule.tools.maven</groupId><artifactId>mule-maven-plugin</artifactId><version>{}</version><extensions>true</extensions></plugin>{munit}</plugins></build><dependencies>{deps}</dependencies></project>\n",esc(&a.group)?,esc(&a.name)?,esc(&a.version)?,esc(&a.mule_maven_plugin)?);
    files.insert("pom.xml".into(),pom.into_bytes());
    files.insert("mule-artifact.json".into(),serde_json::to_vec_pretty(&serde_json::json!({"minMuleVersion":a.mule_version}))?);
    for (name,bytes) in &files { if name.ends_with(".xml"){roxmltree::Document::parse(std::str::from_utf8(bytes)?).with_context(||format!("XML output {name}"))?;} }
    let hashes:Map<String>=files.iter().map(|(k,v)|(k.clone(),digest(v))).collect();
    files.insert("mulec-lock.json".into(),serde_json::to_vec_pretty(&serde_json::json!({"compiler":env!("CARGO_PKG_VERSION"),"registry":digest(&serde_json::to_vec(r)?),"artifacts":hashes}))?);
    Ok(files)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportMapping { prefix:String, schema_entry:String, schema_uri:String, dependency:Dependency, roles:Map<Role> }
fn read_jar(path:&Path)->Result<(String,Map<Vec<u8>>)>{
    ensure!(fs::metadata(path)?.len()<=256*1024*1024,"JAR exceeds 256 MiB");
    let bytes=fs::read(path)?;
    let hash=digest(&bytes);
    let mut archive=zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut entries=Map::new(); let mut total=0u64;
    for i in 0..archive.len(){
        let mut f=archive.by_index(i)?;
        let name=f.name().to_owned(); let lname=name.to_ascii_lowercase();
        let relevant=lname.ends_with(".xsd") || (lname.ends_with(".json") && (lname.contains("extension")||lname.contains("mule-artifact")||lname.contains("classloader-model")));
        if !f.is_file() || !relevant{continue;}
        ensure!(f.size()<=8*1024*1024,"Metadata entry exceeds limit");
        let mut b=Vec::new(); (&mut f).take(8*1024*1024+1).read_to_end(&mut b)?;
        ensure!(b.len()<=8*1024*1024,"Metadata entry exceeds limit");
        total+=b.len() as u64; ensure!(total<=32*1024*1024,"Metadata exceeds aggregate limit");
        ensure!(entries.insert(name,b).is_none(),"Duplicate metadata entry");
    }
    Ok((hash,entries))
}
// Only supports inline, attribute-only XSD global elements; rejects inheritance,
// particles, refs, typed attributes and constraints rather than guessing.
fn import_flat(jar:&Path,m:&ImportMapping)->Result<Registry>{
    xml_name(&m.prefix)?;
    let (hash,entries)=read_jar(jar)?;
    let xsd=entries.get(&m.schema_entry).context("XSD not found: use inspect; Java model-loader adapter required for non-XSD connectors")?;
    let doc=roxmltree::Document::parse(std::str::from_utf8(xsd)?)?;
    let root=doc.root_element(); ensure!(root.has_tag_name((XSD,"schema")),"Not XSD");
    let ns=root.attribute("targetNamespace").context("XSD targetNamespace missing")?;
    let mut components=Map::new();
    for (name,role) in &m.roles{
        xml_name(name)?;
        let e=root.children().find(|n|n.has_tag_name((XSD,"element"))&&n.attribute("name")==Some(name.as_str())).context("Global element missing")?;
        ensure!(e.attributes().all(|a|a.name()=="name"),"Unsupported element metadata for {name}");
        let types:Vec<_>=e.children().filter(|x|x.is_element()&&!x.has_tag_name((XSD,"annotation"))).collect();
        ensure!(types.len()==1&&types[0].has_tag_name((XSD,"complexType")),"Unsupported element type for {name}");
        let ct=types[0]; ensure!(ct.attributes().len()==0,"Unsupported complex type options");
        let mut required=Vec::new(); let mut optional=Vec::new();
        for p in ct.children().filter(|x|x.is_element()&&!x.has_tag_name((XSD,"annotation"))){
            ensure!(p.has_tag_name((XSD,"attribute")),"Unsupported child/extension for {name}; specialized adapter required");
            ensure!(p.attributes().all(|a|matches!(a.name(),"name"|"type"|"use")),"Unsupported attribute constraint");
            ensure!(p.children().all(|x|!x.is_element()||x.has_tag_name((XSD,"annotation"))),"Unsupported attribute type");
            let k=p.attribute("name").context("Attribute name missing")?; xml_name(k)?;
            let ty=p.attribute("type").context("Explicit string type required")?;
            let (pre,local)=ty.split_once(':').context("Qualified type required")?;
            ensure!(local=="string"&&p.lookup_namespace_uri(Some(pre))==Some(XSD),"Only xs:string supported by flat importer");
            match p.attribute("use").unwrap_or("optional"){"required"=>required.push(k.into()),"optional"=>optional.push(k.into()),_=>bail!("Unsupported attribute use")}
        }
        components.insert(name.clone(),Rule{role:role.clone(),required,optional,children:vec![],required_children:vec![]});
    }
    ensure!(!components.is_empty(),"No imported components");
    Ok(Registry{modules:BTreeMap::from([(m.prefix.clone(),Module{namespace:ns.into(),schema:m.schema_uri.clone(),dependency:Some(m.dependency.clone()),artifact_sha256:Some(hash),components})])})
}
fn inspect(jar:&Path,cache:&Path)->Result<()>{
    let (hash,entries)=read_jar(jar)?;
    let mut report=Vec::new();
    let extension_model_loader = entries.get("META-INF/mule-artifact/mule-artifact.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .and_then(|descriptor| descriptor.get("extensionModelLoaderDescriptor").cloned());
    let raw_dir=cache.join(&hash);
    fs::create_dir_all(&raw_dir)?;
    for (name,b) in &entries {
        let entry_hash=digest(b);
        fs::write(raw_dir.join(&entry_hash),b)?;
        let mut record=serde_json::json!({"entry":name,"sha256":entry_hash,"bytes":b.len()});
        if name.ends_with(".xsd"){
            if let Ok(s)=std::str::from_utf8(b){if let Ok(d)=roxmltree::Document::parse(s){
                let r=d.root_element();
                record["namespace"]=serde_json::json!(r.attribute("targetNamespace"));
                record["global_elements"]=serde_json::json!(r.children().filter(|n|n.has_tag_name((XSD,"element"))).filter_map(|n|n.attribute("name")).collect::<Vec<_>>());
            }}
        }else if let Ok(v)=serde_json::from_slice::<serde_json::Value>(b){
            record["json_keys"]=serde_json::json!(v.as_object().map(|o|o.keys().cloned().collect::<Vec<_>>()));
        }
        report.push(record);
    }
    let scan=serde_json::json!({"jar_sha256":hash,"entries":report,"extension_model_loader":extension_model_loader,"status":"inspection only; no certification"});
    fs::create_dir_all(cache)?;
    let out=cache.join(format!("{hash}.json")); fs::write(&out,serde_json::to_vec_pretty(&scan)?)?;
    println!("{}",serde_json::to_string_pretty(&scan)?);
    Ok(())
}
fn build(input:&Path,registry:&Path)->Result<Map<Vec<u8>>> {
    let a:App=load(input)?; let r:Registry=load(registry)?;
    lint::checked_compile(&a,&r,input.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
}
fn main()->Result<()>{
    match Cli::parse().command{
        Command::Plan{input,registry,output}=>{
            let files=build(&input,&registry)?;
            project::write_new(&output, BTreeMap::from([("pom.xml".into(), files["pom.xml"].clone())]))
        },
        Command::Prepare{project}=>project::prepare(&project),
        Command::Reverse{project,output}=>project::reverse(&project,&output),
        Command::Restore{project,input,output}=>project::restore(&project,&input,&output),
        Command::Inspect{jar,cache}=>inspect(&jar,&cache),
        Command::Import{jar,mapping,output}=>{
            let m:ImportMapping=load(&mapping)?;
            let r=import_flat(&jar,&m)?;
            ensure!(!output.exists(),"Output already exists");
            fs::write(output,serde_yaml::to_string(&r)?)?; Ok(())
        }
        Command::Validate { input, registry, json, stdin } => {
            let registry = registry.unwrap_or_else(|| input.with_file_name("registry.yml"));
            lint::run(&input, &registry, json, stdin)
        },
        Command::Emit { input, registry, project, output } => {
            let app: App = load(&input)?;
            let registry = registry.unwrap_or_else(|| input.with_file_name("registry.yml"));
            let registry: Registry = load(&registry)?;
            let base = input.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let files = lint::checked_compile(&app, &registry, base)?;
            project::verify_emit(&project, &files["src/main/mule/application.xml"], &registry)?;
            let xml = &files["src/main/mule/application.xml"];
            if let Some(path) = output {
                let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path)
                    .with_context(|| format!("Cannot create {}", path.display()))?;
                std::io::Write::write_all(&mut file, xml)?;
            } else {
                std::io::Write::write_all(&mut std::io::stdout().lock(), xml)?;
            }
            Ok(())
        },
        Command::Generate{input,registry,prepared,output}=>{
            let files=build(&input,&registry)?;
            project::verify_prepared(&prepared,&files["pom.xml"])?;
            let r:Registry=load(&registry)?;
            project::verify_registry_artifacts(&prepared,&files["pom.xml"],&r)?;
            project::write_new(&output,files)?;
            println!("Generated into {} (runtime validation pending)",output.display());Ok(())
        }
    }
}
#[cfg(test)]
#[path = "../tests/unit/compiler.rs"]
mod tests;
