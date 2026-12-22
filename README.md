# Rusty

Rusty generates Mule XML from YAML. The CLI and VS Code extension share connector models stored in a local SQLite database.

## Install

A prebuilt `rusty` binary runs without Rust. To build and install from source, install Rust and run `cargo install --path . --locked`. Put the binary on PATH so VS Code can find it.

`fetch` and `prepare` need Maven and a JDK (17 or newer) to load connector metadata. Validation, completion, and XML generation use the local cache.

## Commands

| Command | What it does |
| --- | --- |
| `rusty fetch http [version]` | Downloads and caches a connector globally. Omit the version for the latest release. Use `group:artifact` for other Maven coordinates. |
| `rusty prepare [project]` | Resolves the project's `pom.xml` and caches the exact connector versions Maven selected. Re-run after changing dependencies, parents, or active profiles. |
| `rusty validate greeting.yaml` | Checks the YAML against the cache. Add `--json` for agents and scripts. |
| `rusty emit greeting.yaml --project my-app` | Writes flow XML, `global.xml` when needed, and resources into an existing prepared Maven project. |
| `rusty plan greeting.yaml --output deps` | Creates a starter `pom.xml` for a new project from the connectors used in the YAML. |
| `rusty generate greeting.yaml --prepared deps --output app` | Creates a new Mule project using a prepared POM, the generated XML, and the resources. |

## Try the example

```sh
rusty fetch http 1.10.3
rusty validate examples/greeting.yaml
rusty plan examples/greeting.yaml --output deps
rusty prepare deps
rusty generate examples/greeting.yaml --prepared deps --output app
```

Keep connector dependencies in `pom.xml` so Maven and Rusty use the same versions. You can name the flow YAML anything. The example loads `resources/config.yaml` through `global.xml`, and uses `${...}` references in the flow definition. Use deployment properties or a Mule Secure Configuration Properties connector with `${secure::key}` references for secrets. Rusty creates output folders and preserves existing files. Use `resources/` next to the YAML or the Maven project's `src/main/resources/` for inputs.

The connector cache retains versions across projects. Rusty imports Mule Java extension models and their generated schemas, or embedded models with matching schemas. `RUSTY_HOME` can override the cache location.

## VS Code

Install Rusty and the VSIX, then open the YAML. Press **Ctrl+Space** for component names, parameters, and available values. Mule applies omitted defaults. Use the [extension setup guide](vscode/README.md) to run from source.
