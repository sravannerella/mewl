# Mewl

Mewl generates Mule XML from YAML. The CLI and VS Code extension share connector models stored in a local SQLite database.

## Install

A prebuilt `mewl` binary runs without Rust. To build and install from source, install Rust and run `cargo install --path . --locked`. Put the binary on PATH so VS Code can find it.

`fetch` and `prepare` need Maven and a JDK (17 or newer) to load connector metadata. Validation, completion, and XML generation use the local cache.

## Commands

Run these commands from your Mule project directory. Replace `greeting.yaml` with the path to your YAML.

| Step | Command | Result |
| --- | --- | --- |
| Start or import a project | `mewl .` | Creates the health check starter, or resolves an existing Mule project’s POM and exports its XML to YAML. |
| 1. Fetch a connector | `mewl fetch http 1.10.3` | Downloads the specified version and prints the SQLite model location. The version is required. |
| 2. Create a POM | `mewl plan greeting.yaml` | Writes a formatted `pom.xml` in the current directory. Skip this step if you already have a POM. |
| 3. Prepare the project | `mewl prepare` | Caches the versions resolved from the current POM. Run it again after changing Maven dependencies, parents, or active profiles. |
| 4. Validate YAML | `mewl validate greeting.yaml --project .` | Checks the YAML against the current project's connector models. Add `--json` for machine-readable diagnostics. |
| 5. Generate the project | `mewl generate greeting.yaml` | Writes Mule XML and project defaults in the current directory. |
| 6. Build | `mvn package` | Builds the Mule application JAR. |

In a directory without a POM, `mewl generate greeting.yaml` can create both the POM and the Mule files using previously fetched models. With an existing POM, run `mewl prepare` before generation. Use `mewl model` to review the cached models as JSON. Set `MEWL_HOME` to choose the cache directory.

## Arrange your flow files

Use `files` to group flows by their output path relative to `src/main/mule`. See the [greeting example](examples/greeting.yaml).

```yaml
files:
  - fileName: greeting-api.xml
    flows:
      - name: greeting
        steps:
          - component: core:logger
            parameters:
              message: Hello
```

A flow can omit `source`. Use `kind: subflow` for a Mule subflow. Add an optional `description` to a flow, component, or error handler to emit `doc:description`.

List files under `resources` to copy them into `src/main/resources`. Use the `config/` subdirectory for configuration files. To load a property file, declare `core:configuration-properties` under `configs` and set its `file` parameter. The `resources` and legacy `properties` lists copy files without adding XML to `global.xml`.

## Import an existing project

Run `mewl .` from the directory with `pom.xml` and `src/main/mule`. Maven resolves the POM’s connector versions and Mewl exports supported XML to `application.yaml`. If that filename contains different YAML, Mewl writes `application.imported.yaml`. To regenerate an edited import into a separate directory, run `mewl generate application.yaml --prepared . --output regenerated` with the exported filename.

For XML beyond the flow DSL, Mewl exports `application.snapshot.yaml` to preserve its structure. Use `mewl restore . application.snapshot.yaml --output restored` to write an edited snapshot to a new project.

New projects include `mule-artifact.json` with Java 17 and secure property names, plus the default `src/main/resources/log4j2.xml`. The starter POM uses the Mule runtime and plugin versions from the sample. Configure your deployment target and supply secret values outside version control.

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
