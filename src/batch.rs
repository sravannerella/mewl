use super::{first_document, models, project, App, DependencyInput, DependencyReference, Map};
use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    thread,
};

struct Project {
    name: String,
    directory: PathBuf,
    dependencies: Vec<DependencyReference>,
}

struct FolderProject {
    directory: PathBuf,
    inputs: Vec<PathBuf>,
}

fn discover(root: &Path, include_policies: bool) -> Result<Vec<FolderProject>> {
    fn scan(directory: PathBuf, include_policies: bool, projects: &mut Vec<FolderProject>) -> Result<()> {
        let mut inputs = Vec::new();
        let mut yaml = Vec::new();
        let mut children = Vec::new();
        for entry in fs::read_dir(&directory).with_context(|| format!("Read folder {}", directory.display()))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let kind = entry.file_type()?;
            if name.starts_with('.') {
                continue;
            }
            if kind.is_dir() && !matches!(name.as_str(), "target" | "node_modules") {
                children.push(entry.path());
            } else if kind.is_file() && name.ends_with(".mewl") && !name.ends_with(".tests.mewl") {
                let source = fs::read(entry.path())?;
                let auxiliary = serde_yaml::from_slice::<serde_yaml::Value>(&source).is_ok_and(|value| {
                    value.get("name").is_none() && (value.get("fileName").is_some() || value.get("format").is_some())
                });
                if !auxiliary {
                    inputs.push(entry.path());
                }
            } else if kind.is_file() && (name.ends_with(".yaml") || name.ends_with(".yml"))
                && !matches!(name.as_str(), super::defaults::LEGACY_FILE | project::LEGACY_CHECK_POLICY)
            {
                yaml.push(entry.path());
            }
        }
        if inputs.is_empty() {
            for path in yaml {
                if serde_yaml::from_slice::<serde_yaml::Value>(&fs::read(&path)?).is_ok_and(|value| {
                    value.get("name").is_some() && value.get("group").is_some() && value.get("version").is_some()
                }) {
                    inputs.push(path);
                }
            }
        }
        if !inputs.is_empty() || (include_policies && super::api_check::default_policy(&directory).is_file()) {
            inputs.sort();
            projects.push(FolderProject { directory, inputs });
        }
        children.sort();
        for child in children {
            scan(child, include_policies, projects)?;
        }
        Ok(())
    }

    let mut projects = Vec::new();
    scan(root.canonicalize().with_context(|| format!("Open folder {}", root.display()))?, include_policies, &mut projects)?;
    ensure!(!projects.is_empty(), "No Mewl applications{} found in {}",
        if include_policies { " or check policies" } else { "" }, root.display());
    Ok(projects)
}

pub(super) fn validate_folder(folder: &Path, json: bool) -> Result<()> {
    let mut reports = Vec::new();
    let mut passed = 0;
    let mut failed = 0;
    for input in discover(folder, false)?.into_iter().flat_map(|project| project.inputs) {
        let (diagnostics, artifacts) = super::lint::validate_input(&input, super::input_project(&input).as_deref(), false);
        let valid = diagnostics.is_empty();
        if valid { passed += 1; } else { failed += 1; }
        if json {
            reports.push(serde_json::json!({"file": input, "diagnostics": diagnostics, "artifacts": artifacts}));
        } else if valid {
            println!("PASS {} ({artifacts} artifacts, structural only)", input.display());
        } else {
            for diagnostic in diagnostics {
                eprintln!("{}", diagnostic.text(&input));
            }
        }
    }
    if json {
        println!("{}", serde_json::json!({"version": 1, "applications": reports}));
    } else {
        println!("{passed} applications passed, {failed} failed");
    }
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}

pub(super) fn check_folder(folder: &Path, json: bool) -> Result<i32> {
    let mut reports = Vec::new();
    let mut exit = 0;
    for project in discover(folder, true)? {
        let policy = super::api_check::default_policy(&project.directory);
        if !json {
            println!("Checks for {}", project.directory.display());
        }
        let result = if project.inputs.len() > 1 {
            Err(anyhow::anyhow!("Multiple application files in {}; keep one application per project directory", project.directory.display()))
        } else {
            super::api_check::run_policy(&policy, None, project.inputs.first().map(PathBuf::as_path), json)
        };
        match result {
            Ok((failed, report)) => {
                exit = exit.max(i32::from(failed));
                if let Some(report) = report {
                    reports.push(serde_json::json!({"project": project.directory, "status": if failed { "fail" } else { "pass" }, "report": report}));
                }
            }
            Err(error) => {
                exit = 2;
                if json {
                    reports.push(serde_json::json!({"project": project.directory, "status": "error", "error": format!("{error:#}")}));
                } else {
                    eprintln!("{}: {error:#}", project.directory.display());
                }
            }
        }
    }
    if json {
        println!("{}", serde_json::json!({"version": 1, "projects": reports}));
    }
    Ok(exit)
}

pub(super) fn plan_folder(folder: &Path, options: super::preflight::Options, pom_only: bool) -> Result<Vec<project::FileChange>> {
    let mut inputs = Vec::new();
    for project in discover(folder, false)? {
        ensure!(project.inputs.len() == 1, "Multiple application files in {}; keep one application per project directory", project.directory.display());
        inputs.push((project.inputs.into_iter().next().context("Missing application file")?, project.directory));
    }
    plan_inputs(&inputs, options, pom_only)
}

fn destination(path: &Path) -> Result<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in std::path::absolute(path)?.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            part => normalized.push(part.as_os_str()),
        }
    }
    let ancestor = normalized
        .ancestors()
        .find(|path| path.exists())
        .context("The project directory has no existing parent")?;
    ensure!(
        ancestor.is_dir(),
        "{} is not a directory",
        ancestor.display()
    );
    Ok(ancestor
        .canonicalize()?
        .join(normalized.strip_prefix(ancestor)?))
}

fn parse_projects(arguments: &[String], root: &Path, initializing: bool) -> Result<Vec<Project>> {
    let mut projects: Vec<Project> = Vec::new();
    let mut names = BTreeSet::new();
    for argument in arguments {
        let (address, references) = argument
            .split_once(" with ")
            .or_else(|| argument.split_once(','))
            .map_or((argument.as_str(), None), |(address, references)| {
                (address, Some(references))
            });
        let address = address.trim();
        let (name, path) = match address.split_once('=') {
            Some((name, path)) => {
                ensure!(!path.trim().is_empty(), "Missing project path for {name}");
                (name, Some(Path::new(path)))
            }
            None => (address, None),
        };
        let name = project::starter_slug(name)
            .with_context(|| format!("Invalid project name {name:?}"))?;
        ensure!(names.insert(name.clone()), "Duplicate project name {name}");
        let directory = destination(&root.join(path.unwrap_or(Path::new(&name))))?;
        for previous in &projects {
            ensure!(
                !directory.starts_with(&previous.directory)
                    && !previous.directory.starts_with(&directory),
                "Project paths overlap: {} and {}",
                previous.directory.display(),
                directory.display()
            );
        }
        let mut dependencies = Vec::new();
        let mut artifacts = BTreeSet::new();
        for reference in references.into_iter().flat_map(|value| value.split(',')) {
            ensure!(
                initializing,
                "Set dependencies for {name} during init or in its .mewl file"
            );
            let reference =
                DependencyReference::try_from(DependencyInput::Coordinate(reference.trim().into()))
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("Invalid dependency for {name}"))?;
            let reference = match reference {
                DependencyReference::Nickname(nickname) => {
                    match models::resolve_reference(&nickname)? {
                        Some(dependency) => DependencyReference::Pinned(dependency),
                        None => {
                            eprintln!(
                                "Couldn't find the connector reference `{nickname}` for {name}."
                            );
                            DependencyReference::Nickname(nickname)
                        }
                    }
                }
                pinned => pinned,
            };
            if let Some(dependency) = reference.pinned() {
                ensure!(
                    artifacts.insert((dependency.group.clone(), dependency.artifact.clone())),
                    "Duplicate dependency {}:{} for {name}",
                    dependency.group,
                    dependency.artifact
                );
            }
            dependencies.push(reference);
        }
        projects.push(Project {
            name,
            directory,
            dependencies,
        });
    }
    Ok(projects)
}

pub(super) fn init(arguments: &[String], root: &Path, with_config: bool, common: &[DependencyReference], api: Option<project::ApiKind>, agents: project::AgentSetup) -> Result<Vec<PathBuf>> {
    let mut starters = Vec::new();
    let mut inputs = Vec::new();
    for Project {
        name,
        directory,
        dependencies,
    } in parse_projects(arguments, root, true)?
    {
        let defaults = super::defaults::InitDefaults::load(&directory)?;
        let api = api.or(defaults.api_format);
        let (mut app, mut files) = if api.is_some() {
            project::starter(&name)?
        } else {
            let yaml = format!(
                "name: {name}\ngroup: com.example\nversion: '1.0.0'\nfiles:\n  - fileName: {name}.xml\n    flows:\n      - name: {name}\n        steps:\n          - logger: {{ message: Started {name} }}\n"
            );
            (serde_yaml::from_str::<App>(&yaml)?, Map::new())
        };
        app.group = defaults.group_id.clone();
        project::merge_dependencies(&mut app, common)?;
        project::merge_dependencies(&mut app, &dependencies)?;
        if with_config {
            project::add_starter_config(&mut app, &mut files, &defaults)?;
        }
        if let Some(api) = api {
            project::add_starter_api(&mut app, &mut files, api, None)?;
        }
        project::apply_starter_logger(&mut app, &defaults)?;
        let filename = format!("{name}.mewl");
        let yaml = serde_yaml::to_string(&app)?.into_bytes();
        let input = directory.join(&filename);
        inputs.push(input.clone());
        let mut guides = Map::new();
        project::add_agent_guides(&directory, &filename, agents, &mut guides)?;
        if input.is_file() && fs::read(&input)? == yaml {
            project::stage_existing_resources(&directory, &app, &mut guides)?;
            project::add_check_policy(&directory, Some(&app), &mut guides)?;
            if !guides.is_empty() {
                starters.push((directory, None, guides));
            }
            continue;
        }
        ensure!(
            !input.exists()
                && !directory.join("pom.xml").exists()
                && !project::has_mule_xml(&directory)?
                && (!directory.is_dir() || first_document(&directory)?.is_none()),
            "Project {} already exists in {}",
            name,
            directory.display()
        );
        project::add_starter_gitignore(&directory, &mut files)?;
        project::add_check_policy(&directory, Some(&app), &mut files)?;
        files.insert(filename.clone(), yaml);
        files.extend(guides);
        starters.push((directory, Some(filename), files));
    }
    for (directory, filename, files) in starters {
        project::write_generated(&directory, files)?;
        if let Some(filename) = filename {
            println!("Created {}", directory.join(filename).display());
        }
    }
    Ok(inputs)
}

pub(super) fn plan_generation(arguments: &[String], root: &Path, options: super::preflight::Options) -> Result<Vec<project::FileChange>> {
    let mut inputs = Vec::new();
    for project in parse_projects(arguments, root, false)? {
        ensure!(
            project.directory.is_dir(),
            "Initialize {} first",
            project.directory.display()
        );
        let input = first_document(&project.directory)?
            .with_context(|| format!("No .mewl file found in {}", project.directory.display()))?;
        inputs.push((project.directory.join(input), project.directory));
    }
    plan_inputs(&inputs, options, false)
}

fn plan_inputs(inputs: &[(PathBuf, PathBuf)], options: super::preflight::Options, pom_only: bool) -> Result<Vec<project::FileChange>> {
    // Bound the number of JVMs while independent projects resolve Maven artifacts.
    let mut failures = Vec::new();
    let mut changes = Vec::new();
    for chunk in inputs.chunks(3) {
        thread::scope(|scope| {
            let workers: Vec<_> = chunk
                .iter()
                .map(|(input, directory)| {
                    (
                        directory,
                        scope.spawn(move || {
                            if pom_only { super::plan_pom(input, directory) }
                            else { super::plan_generation(input, None, directory, options) }
                        }),
                    )
                })
                .collect();
            for (directory, worker) in workers {
                match worker.join() {
                    Ok(Ok(files)) => changes.extend(files),
                    Ok(Err(error)) => failures.push(format!("{}: {error:#}", directory.display())),
                    Err(_) => {
                        failures.push(format!("{}: generation worker failed", directory.display()))
                    }
                }
            }
        });
    }
    if !failures.is_empty() {
        bail!("Batch generation failed for:\n{}", failures.join("\n"));
    }
    Ok(changes)
}
