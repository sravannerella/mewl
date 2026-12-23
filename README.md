# Mewl

Mewl generates Mule XML from YAML. The CLI and VS Code extension share connector models stored in a local SQLite database.

## Install

A prebuilt `mewl` binary runs without Rust. To build and install from source, install Rust and run `cargo install --path .`. Put the binary on PATH so VS Code can find it.

`fetch` and `prepare` need Maven and a JDK (17 or newer) to load connector metadata. Validation, completion, and XML generation use the local cache.

## Commands

Run these commands from your Mule project directory. Replace `greeting.yaml` with the path to your YAML.

| Step | Command | Result |
| --- | --- | --- |
| Start or import a project | `mewl .` | Creates starter YAML or exports an existing Mule project to YAML. Existing projects also have their connector models prepared. |
| 1. Fetch a connector | `mewl fetch http 1.10.3` | Downloads the specified version and prints the SQLite model location. The version is required. |
| 2. Create a POM | `mewl plan greeting.yaml` | Writes a formatted `pom.xml` in the current directory. Skip this step if you already have a POM. |
| 3. Prepare the project | `mewl prepare` | Caches the versions resolved from the current POM. Run it again after changing Maven dependencies, parents, or active profiles. |
| 4. Validate YAML | `mewl validate greeting.yaml --project .` | Checks the YAML against the current project's connector models. Add `--json` for machine-readable diagnostics. |
| 5. Generate the project | `mewl generate greeting.yaml` | Scaffolds the Mule project or updates the selected XML in a project that already has Mule XML. |
| 6. Build | `mvn package` | Builds the Mule application JAR. |

Start in an empty directory with `mewl .`, then run `mewl generate application.yaml`. The starter pins the HTTP Connector, configures a listener on port 8081, and includes the DataWeave resource for `GET /health`. Generation resolves the YAML’s Maven dependencies. With an existing POM, run `mewl prepare` before generating. Set `MEWL_HOME` to choose the connector cache directory.

## Arrange your flow files

Use `files` to group flows by their output path relative to `src/main/mule`. See the [sample YAML](sample/application.yaml).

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

Run `mewl .` from the directory with `pom.xml` and `src/main/mule`. Maven resolves the POM’s connector versions and Mewl exports supported XML to `application.yaml`. If that filename contains different YAML, Mewl writes `application.imported.yaml`.

After editing the export, run `mewl generate application.yaml` in the same project. Each `files[].fileName` replaces the corresponding Mule XML file, and a nonempty `configs` section replaces `global.xml`. Remove a file entry from the YAML to leave its XML as-is. In-place generation only writes the selected XML files. To write a separate project, use `mewl generate application.yaml --prepared . --output regenerated`.

Exports embed the original `pom.xml` and project assets under `project_files`. Keep the YAML to rebuild the project with `mewl generate application.yaml` in a directory without a POM. The embedded POM preserves dependency versions, classifiers, scopes, exclusions, properties, and profiles. Maven still needs access to any private repositories or external parent POMs referenced by the export. For hand-written YAML, use `dependencies` to declare Maven coordinates.

For XML beyond the flow DSL, Mewl exports `application.snapshot.yaml`. Edit it and run `mewl generate application.snapshot.yaml` to update selected XML in place or rebuild the project from its embedded assets. An older snapshot can use its original project through `--prepared`.

The [sample YAML](sample/application.yaml) shows how to reference an embedded DataWeave file in an EE Transform.

```yaml
- component: ee:set-payload
  parameters:
    resource: dw/healthcheck.dwl
```

## VS Code

Install the VSIX and open a Mewl YAML file. Open a `.mewl.yaml` file or choose **Mewl** as the language mode to use Mewl as the default formatter. For a regular YAML file, choose **Format Document With… → Mewl**.

With the CLI installed, Mewl uses the project's connector models for diagnostics, hovers, and **Ctrl+Space** completions. See the [extension setup guide](vscode/README.md).

## Uninstall

For a prebuilt CLI, run `mewl uninstall` to remove the binary you're running. To remove an older prebuilt version from this project, pass its full path.

```sh
mewl uninstall /path/to/rusty
mewl uninstall /path/to/mulec
```

For a Cargo install, run `cargo uninstall mewl`. For an older Cargo install from this project, use its package name, `rusty` or `mulec`. On Windows, remove the prebuilt `mewl.exe` from its install folder after it exits.

Uninstalling leaves your connector cache and Mule projects in place. Mewl can reuse the previous default Rusty cache. If you had a custom cache path, set `MEWL_HOME` to that directory.

To remove the VS Code extension, uninstall **Mewl** from Extensions or run `code --uninstall-extension sravan-nerella.mewl`. The old Rusty VSIX can be removed with `code --uninstall-extension sravan-nerella.rusty-mule`.
