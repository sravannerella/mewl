use super::{first_document, project, App, DeclaredDependency, DependencyInput, Map};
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
    dependencies: Vec<DeclaredDependency>,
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
        let mut pieces = argument.split(',');
        let address = pieces.next().unwrap_or_default();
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
        for coordinate in pieces {
            ensure!(
                initializing,
                "Set dependencies for {name} during init or in its .mewl file"
            );
            let dependency =
                DeclaredDependency::try_from(DependencyInput::Coordinate(coordinate.trim().into()))
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("Invalid dependency for {name}"))?;
            ensure!(
                artifacts.insert((dependency.group.clone(), dependency.artifact.clone())),
                "Duplicate dependency {}:{} for {name}",
                dependency.group,
                dependency.artifact
            );
            dependencies.push(dependency);
        }
        projects.push(Project {
            name,
            directory,
            dependencies,
        });
    }
    Ok(projects)
}

pub(super) fn init(arguments: &[String], root: &Path) -> Result<()> {
    let mut starters = Vec::new();
    for Project {
        name,
        directory,
        dependencies,
    } in parse_projects(arguments, root, true)?
    {
        let starter = format!(
            "format_version: 1\nname: {name}\ngroup: com.example\nversion: '1.0.0'\nfiles:\n  - fileName: {name}.xml\n    flows:\n      - name: {name}\n        steps:\n          - logger: {{ message: Started {name} }}\n"
        );
        let mut app: App = serde_yaml::from_str(&starter)?;
        app.dependencies = dependencies;
        let yaml = serde_yaml::to_string(&app)?.into_bytes();
        let input = directory.join("application.mewl");
        if input.is_file() && fs::read(&input)? == yaml {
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
        starters.push((directory, yaml));
    }
    for (directory, yaml) in starters {
        project::write_generated(&directory, Map::from([("application.mewl".into(), yaml)]))?;
        println!("Created {}", directory.join("application.mewl").display());
    }
    Ok(())
}

pub(super) fn generate(arguments: &[String], root: &Path) -> Result<()> {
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

    // Bound the number of JVMs while independent projects resolve Maven artifacts.
    let mut failures = Vec::new();
    for chunk in inputs.chunks(3) {
        thread::scope(|scope| {
            let workers: Vec<_> = chunk
                .iter()
                .map(|(input, directory)| {
                    (
                        directory,
                        scope.spawn(move || super::generate(input, None, directory)),
                    )
                })
                .collect();
            for (directory, worker) in workers {
                match worker.join() {
                    Ok(Ok(())) => {}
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
    Ok(())
}
