# Mewl

Mewl generates Mule XML from YAML. The CLI and VS Code extension share connector models stored in a local SQLite database.

## Install

A prebuilt `mewl` binary runs without Rust. To build and install from source, install Rust and run `cargo install --path . --locked`. Put the binary on PATH so VS Code can find it.

`fetch` and `prepare` need Maven and a JDK (17 or newer) to load connector metadata. Validation, completion, and XML generation use the local cache.

## Commands

| Command | What it does |
| --- | --- |
| `mewl fetch http [version]` | Downloads and caches a connector globally. Omit the version for the latest release. Use `group:artifact` for other Maven coordinates. |
| `mewl prepare [project]` | Resolves the project's `pom.xml` and caches the exact connector versions Maven selected. Re-run after changing dependencies, parents, or active profiles. |
| `mewl validate greeting.yaml` | Checks the YAML against the cache. Add `--json` for agents and scripts. |
| `mewl emit greeting.yaml --project my-app` | Writes flow XML, `global.xml` when needed, and resources into an existing prepared Maven project. |
| `mewl plan greeting.yaml --output deps` | Creates a starter `pom.xml` for a new project from the connectors used in the YAML. |
| `mewl generate greeting.yaml --prepared deps --output app` | Creates a new Mule project using a prepared POM, the generated XML, and the resources. |

## Try the example

```sh
mewl fetch http 1.10.3
mewl validate examples/greeting.yaml
mewl plan examples/greeting.yaml --output deps
mewl prepare deps
mewl generate examples/greeting.yaml --prepared deps --output app
```

Keep connector dependencies in `pom.xml` so Maven and Mewl use the same versions. You can name the flow YAML anything. The example loads `resources/config.yaml` through `global.xml`, and uses `${...}` references in the flow definition. Use deployment properties or a Mule Secure Configuration Properties connector with `${secure::key}` references for secrets. Mewl creates output folders and preserves existing files. Use `resources/` next to the YAML or the Maven project's `src/main/resources/` for inputs.

The connector cache retains versions across projects. Mewl imports Mule Java extension models and their generated schemas, or embedded models with matching schemas. `MEWL_HOME` can override the cache location.

## VS Code

Install Mewl and the VSIX, then open the YAML. Press **Ctrl+Space** for component names, parameters, and available values. Mule applies omitted defaults. Use the [extension setup guide](vscode/README.md) to run from source.

## Uninstall

For a prebuilt CLI, run `mewl uninstall` to remove the binary you're running. To remove an older prebuilt version from this project, pass its full path.

```sh
mewl uninstall /path/to/rusty
mewl uninstall /path/to/mulec
```

For a Cargo install, run `cargo uninstall mewl`. For an older Cargo install from this project, use its package name, `rusty` or `mulec`. On Windows, remove the prebuilt `mewl.exe` from its install folder after it exits.

Uninstalling leaves your connector cache and Mule projects in place. Mewl can reuse the previous default Rusty cache. If you had a custom cache path, set `MEWL_HOME` to that directory.

To remove the VS Code extension, uninstall **Mewl** from Extensions or run `code --uninstall-extension sravan-nerella.mewl`. The old Rusty VSIX can be removed with `code --uninstall-extension sravan-nerella.rusty-mule`.
