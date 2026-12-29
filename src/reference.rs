use super::{input_project, load, models, DependencyReference, Role};
use anyhow::{ensure, Context, Result};
use clap::{Args, ValueEnum};
use serde::Deserialize;
use std::path::PathBuf;

const GUIDE: &str = include_str!("../docs/syntax.md");

pub(super) fn syntax(topic: Option<&str>) -> Result<()> {
    if let Some(topic) = topic {
        let topic = topic.replace('-', "_");
        if topic == "application_checks" {
            print!("{}", include_str!("../docs/application-checks.md"));
            return Ok(());
        }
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
    /// Print the absolute path to the connector model database.
    #[arg(long, exclusive = true)]
    cache_path: bool,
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
    /// Select a nested child of --component. Repeat to follow a deeper path.
    #[arg(long, requires = "component")]
    child: Vec<String>,
    /// Print only the selected component's parameter names and metadata.
    #[arg(long, requires = "component")]
    parameters: bool,
    /// Include the full registry or recursively expanded component details.
    #[arg(long, conflicts_with_all = ["module", "search", "role", "parameters"])]
    full: bool,
}

#[derive(Deserialize)]
struct ModelInput {
    #[serde(default)]
    dependencies: Vec<DependencyReference>,
}

pub(super) fn model(args: ModelArgs) -> Result<()> {
    if args.cache_path {
        println!("{}", models::home()?.join("models.sqlite3").display());
        return Ok(());
    }
    let mut project = args.project;
    let filtered = args.module.is_some() || args.search.is_some() || args.role.is_some() || args.component.is_some();
    let input: Option<ModelInput> = if let Some(file) = &args.file {
        project = project.or_else(|| input_project(file));
        Some(load(file)?)
    } else if args.stdin {
        let parsed = serde_yaml::from_reader(std::io::stdin().lock());
        if !args.full {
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
                    dependencies.extend(models::resolve_reference(&name)?);
                }
            }
        }
    }
    let prefixes: Vec<_> = args.module.as_deref().into_iter().chain(
        args.component.iter().chain(&args.child).filter_map(|component| super::split(component).ok().map(|(prefix, _)| prefix))
    ).collect();
    let builtin = !prefixes.is_empty() && prefixes.iter().all(|prefix| models::builtins().modules.contains_key(*prefix));
    let registry = if builtin {
        models::builtins()
    } else {
        models::lookup_registry(project.as_deref(), scoped.then_some(&dependencies), (!prefixes.is_empty()).then_some(&prefixes))?
    };
    if let Some(component) = args.component {
        let (prefix, name) = super::split(&component).context("Use --component with a qualified name such as core:logger")?;
        let mut rule = super::rule(&registry, &component)
            .with_context(|| format!("Cannot find `{component}` in the selected models. Run mewl install for the project or try mewl model --search {name}."))?;
        let module = &registry.modules[prefix];
        let mut selected = component.as_str();
        for child in &args.child {
            ensure!(rule.children.contains(child) || rule.children_by_element.contains_key(child),
                "`{child}` is not a child of `{selected}`. Available children: {}.", rule.children.join(", "));
            rule = rule.children_by_element.get(child)
                .or_else(|| super::rule(&registry, child).ok())
                .with_context(|| format!("No model is available for child `{child}` under `{selected}`."))?;
            selected = child;
        }
        let mut detail = if args.parameters {
            serde_json::json!({
                "required": rule.required,
                "optional": rule.optional,
                "parameters": rule.parameters,
            })
        } else if args.full {
            serde_json::to_value(rule)?
        } else {
            serde_json::json!({
                "role": rule.role, "required": rule.required, "optional": rule.optional,
                "parameters": rule.parameters, "children": rule.children,
                "required_children": rule.required_children, "allowed_config_types": rule.allowed_config_types,
                "allows_text": rule.allows_text
            })
        };
        detail["component"] = selected.into();
        if !args.child.is_empty() {
            detail["path"] = serde_json::to_value(std::iter::once(&component).chain(&args.child).collect::<Vec<_>>())?;
        }
        if args.parameters {
            println!("{}", serde_json::to_string_pretty(&detail)?);
            return Ok(());
        }
        if let Some(dependency) = &module.dependency {
            detail["dependency"] = serde_json::to_value(dependency)?;
        }
        if let Some(spec) = super::authoring::component(selected) {
            detail["mewl"] = serde_json::to_value(spec)?;
        }
        if matches!(selected, "core:try" | "core:error-handler" | "core:on-error-continue" | "core:on-error-propagate") {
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
    } else if args.full {
        println!("{}", serde_json::to_string(&registry)?);
    } else {
        for (prefix, module) in &registry.modules {
            println!("{prefix}\t{} components", module.components.len());
        }
    }
    Ok(())
}
