use super::{input_project, load, models, DependencyReference, Role};
use anyhow::{ensure, Context, Result};
use clap::{Args, ValueEnum};
use serde::Deserialize;
use std::path::PathBuf;

const GUIDE: &str = include_str!("../docs/syntax.md");

pub(super) fn syntax(topic: Option<&str>) -> Result<()> {
    if let Some(topic) = topic {
        let topic = topic.replace('-', "_");
        let key = if topic == "try" { "on_error" } else { &topic };
        let section = GUIDE.split("\n## ").skip(1)
            .find(|section| section.lines().next() == Some(key))
            .with_context(|| format!("Unknown syntax topic `{topic}`. Run mewl syntax to see all topics."))?;
        println!("## {}", section.trim_end());
    } else {
        print!("{GUIDE}");
    }
    Ok(())
}

#[derive(Args)]
pub(super) struct ModelArgs {
    /// Use the connector models from a prepared Mule project.
    #[arg(long)]
    project: Option<PathBuf>,
    /// Select connector models declared in a .mewl file.
    #[arg(long, conflicts_with = "stdin")]
    file: Option<PathBuf>,
    /// Read connector declarations from stdin.
    #[arg(long)]
    stdin: bool,
    /// List components in the named connector module.
    #[arg(long)]
    module: Option<String>,
    /// Filter the component list by a case-insensitive name fragment.
    #[arg(long)]
    search: Option<String>,
    /// Filter the component list by its role.
    #[arg(long, value_enum)]
    role: Option<Role>,
    /// Print just one qualified component as JSON.
    #[arg(long, conflicts_with_all = ["module", "search", "role"])]
    component: Option<String>,
}

#[derive(Deserialize)]
struct ModelInput {
    #[serde(default)]
    dependencies: Vec<DependencyReference>,
}

pub(super) fn model(args: ModelArgs) -> Result<()> {
    let mut project = args.project;
    let filtered = args.module.is_some() || args.search.is_some() || args.role.is_some() || args.component.is_some();
    let input: Option<ModelInput> = if let Some(file) = &args.file {
        project = project.or_else(|| input_project(file));
        Some(load(file)?)
    } else if args.stdin {
        let parsed = serde_yaml::from_reader(std::io::stdin().lock());
        if filtered {
            Some(parsed.context("Invalid model input on stdin")?)
        } else {
            // The editor also requests the full model while declarations are incomplete.
            parsed.ok()
        }
    } else {
        None
    };
    let mut dependencies = Vec::new();
    let scoped = input.is_some();
    if let Some(input) = input {
        for reference in input.dependencies {
            match reference {
                DependencyReference::Pinned(dependency) => dependencies.push(dependency),
                DependencyReference::Nickname(name) => {
                    let resolved = models::resolve_reference(&name)?;
                    if filtered {
                        ensure!(resolved.is_some(), "Unknown connector nickname `{name}`. Supply a pinned coordinate or run mewl remember.");
                    }
                    dependencies.extend(resolved);
                }
            }
        }
    }
    let mut registry = if scoped {
        models::registry_for_dependencies(project.as_deref(), &dependencies)?
    } else {
        models::registry(project.as_deref())?
    };
    if scoped && filtered {
        registry.modules.retain(|_, module| module.dependency.as_ref().is_none_or(|identity| {
            dependencies.iter().any(|dep| dep.group == identity.group && dep.artifact == identity.artifact && dep.version == identity.version)
                || (dependencies.is_empty() && project.is_some())
        }));
    }
    if let Some(component) = args.component {
        let (prefix, name) = super::split(&component).context("Use --component with a qualified name such as core:logger")?;
        let rule = super::rule(&registry, &component)
            .with_context(|| format!("Cannot find `{component}` in the selected models. Run mewl install for the project or try mewl model --search {name}."))?;
        let module = &registry.modules[prefix];
        let mut detail = serde_json::to_value(rule)?;
        detail["component"] = component.as_str().into();
        if let Some(dependency) = &module.dependency {
            detail["dependency"] = serde_json::to_value(dependency)?;
        }
        if let Some(spec) = super::authoring::component(&component) {
            detail["mewl"] = serde_json::to_value(spec)?;
        }
        if matches!(component.as_str(), "core:try" | "core:error-handler" | "core:on-error-continue" | "core:on-error-propagate") {
            detail["syntax"] = "mewl syntax on_error".into();
        }
        println!("{}", serde_json::to_string_pretty(&detail)?);
    } else if filtered {
        if let Some(prefix) = &args.module {
            ensure!(registry.modules.contains_key(prefix),
                "Cannot find module `{prefix}` in the selected models. Run mewl install for the project.");
        }
        let search = args.search.map(|fragment| fragment.to_lowercase());
        let mut matched = false;
        for (prefix, module) in registry.modules.iter().filter(|(prefix, _)| args.module.as_ref().is_none_or(|selected| *prefix == selected)) {
            for (name, rule) in &module.components {
                let component = format!("{prefix}:{name}");
                if args.role.as_ref().is_none_or(|role| &rule.role == role)
                    && search.as_ref().is_none_or(|part| component.to_lowercase().contains(part))
                {
                    if let Some(role) = rule.role.to_possible_value() {
                        println!("{component}\t{}", role.get_name());
                        matched = true;
                    }
                }
            }
        }
        ensure!(matched, "No components match the requested filters.");
    } else {
        println!("{}", serde_json::to_string(&registry)?);
    }
    Ok(())
}
