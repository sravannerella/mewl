# Mewl

Mewl generates Mule XML from YAML. The CLI and VS Code extension use the bundled Mule Core model and connector models stored in a local SQLite database.

## Prerequisites

- Maven and JDK 17 or newer to resolve connector dependencies and load models.
- Rust and Cargo if installing from source.

## Installation

Install from the repository root.

```sh
cargo install --path .
```

A prebuilt binary runs without Rust. Put `mewl` on PATH so VS Code can find it.

## Commands

Run these commands from your Mule project directory. For `plan`, `prepare`, `install`, `validate`, `generate`, `add-deps`, and `sync-properties`, omit the filename to use the first `.mewl` file in alphabetical order. If there is no `.mewl` file, Mewl checks `.yaml` and `.yml`. Pass a path to select a different file.

| Step | Command | Result |
| --- | --- | --- |
| Start or import | `mewl .` | Creates a starter or exports an existing Mule project. Adds project agent guidance in `AGENT.md`. |
| Start a named project | `mewl . --name order-api` | Creates `order-api.mewl` with an `order-api.xml` flow file. |
| Include starter configuration | `mewl . --name order-api --with-config` | Stores HTTP host, port, and path in `resources/config/common.yaml` and uses property references in the starter. |
| Add connectors while initializing | `mewl . --with-deps salesforce,database,vm` | Adds nicknames or pinned coordinates to the document. |
| Add connectors later | `mewl add-deps salesforce:11.1.0,vm order-api.mewl` | Updates the document's dependency entries. |
| Start with APIKit | `mewl . --name order-api --with-api RAML` | Adds APIKit and writes `resources/api/order-api.raml`. Use `OAS` for OpenAPI YAML. |
| Fill missing properties | `mewl sync-properties` | Adds nested blank keys for property references to `common.yaml`. |
| Write a Maven POM | `mewl plan` | Creates the POM from the YAML. |
| Install dependencies | `mewl install` | Resolves Maven dependencies, caches connector models, and prints the database path. |
| Prepare an existing project | `mewl prepare` | Uses the YAML when available, or prepares the current POM. |
| Validate YAML | `mewl validate` | Checks the YAML against installed models. Add `--json` for machine-readable diagnostics. |
| Generate Mule files | `mewl generate` | Creates the Mule project or updates the selected XML in an existing project. |

In a new directory, run `mewl .`, `mewl install`, and `mewl generate`. The starter uses the directory name unless you pass `--name` and serves `GET /health` on port 8081. APIKit starters serve `GET /api/health` and put the implementation in `implementation/get-health.xml`. Set `MEWL_HOME` to choose the connector cache directory.

## Start several projects

Repeat `--project` for each app. Use `with` to list connector names or pinned Maven coordinates.

```sh
mewl . --output projects \
  --project "salesforce-sapi with salesforce,object-store" \
  --project "composite-sapi with salesforce composite" \
  --project "db-sapi=backend/db-sapi with database,vm,object-store"
```

Mewl uses remembered nicknames and the installed model cache to select exact versions. Use `nickname:version` to override a connector version, or specify a full coordinate. `--with-deps` adds connectors to every project in a batch and `--with-api` gives each project its own named API spec.

```sh
mewl . --output projects \
  --project 'salesforce-sapi,com.mulesoft.connectors:mule-salesforce-connector:12.1.2,org.mule.connectors:mule-objectstore-connector:1.3.4' \
  --project 'composite-sapi,com.mulesoft.connectors:mule-salesforce-composite-connector:3.2.1' \
  --project 'db-sapi=backend/db-sapi,org.mule.connectors:mule-db-connector:1.16.9,org.mule.connectors:mule-vm-connector:2.0.5,org.mule.connectors:mule-objectstore-connector:1.3.4'

mewl generate --output projects \
  --project salesforce-sapi \
  --project composite-sapi \
  --project db-sapi=backend/db-sapi
```

Init creates an editable `<project-name>.mewl` with a starter flow in each directory. Generate uses those files and writes a separate POM and Mule XML for each project. The default directory is the project name under `--output`. Use `name=path` to choose another directory. Named single-project init also accepts `--projectName` as an alias for `--name`.

Unknown names stay in `dependencies` and are underlined in VS Code. Use **Resolve connector reference** to enter the Maven coordinate. VS Code then asks whether to remember the nickname. From a terminal, replace the entry in your `.mewl` file and optionally save the nickname. Run `remember` again with the same nickname to update its coordinate.

```sh
mewl nicknames
mewl nicknames --json
mewl remember "my-salesforce" com.mulesoft.connectors:mule-salesforce-connector:12.1.2
mewl forget "my-salesforce"
```

Hover over a pinned dependency in VS Code and choose **Remember By** to save it directly.

## YAML layout

Declare connectors as a nickname, `nickname:version`, or `group:artifact:version`. Each line can use a different group ID. This shorthand uses the `mule-plugin` classifier. The mapping form supports other classifiers, types, and scopes.

```yaml
dependencies:
  - org.mule.connectors:mule-http-connector:1.10.3

configs:
  fileName: global.xml
  components:
    - http:listener-config:
        name: health-http
        connection: { host: localhost, port: "8081" }
```

All config components go in one file under `src/main/mule`. Set `configs.fileName` once or omit it to use `global.xml`.

Use `files` to group flows by their output path relative to `src/main/mule`. See the [sample YAML](sample/sample.mewl).

```yaml
files:
  - fileName: greeting-api.xml
    flows:
      - name: greeting
        steps:
          - logger: { message: Hello }
```

Mule Core components support short names such as `logger` and `flow-ref`. Use qualified names such as `http:listener` and `vm:listener` for connector components. When a bare connector name has one match, VS Code offers a Quick Fix. When several match, validation lists the qualified choices.

Use the component name as the key and its parameters as the value. Write `logger: {}` for a component without parameters. Optional metadata such as `description` sits beside the component key.

Transform accepts DataWeave paths relative to `resources/`, a scalar such as `httpStatus: 500`, or an inline expression such as `payload: "#[payload.name]"`. Use `{ text: ... }` for a full inline DataWeave script and `{ resource: ... }` when a file path doesn’t end in `.dwl`.

```yaml
- transform:
    payload: dw/payload.dwl
    attributes: dw/attributes.dwl
    variables:
      orderId: dw/order-id.dwl
      httpStatus: 500
- choice:
    when:
      - expression: "#[payload != null]"
        steps:
          - logger: { message: Received payload }
    otherwise:
      - logger: { message: Empty payload }
- scatter-gather:
    routes:
      - - logger: { message: First route }
      - - logger: { message: Second route }
```

Use `steps` inside `foreach`, `try`, `async`, and `until-successful`. `first-successful` and `round-robin` also accept `routes`. Use `on_error` within a flow or Try. Each handler has a `strategy` of `continue` or `propagate`, an `error_type`, and `steps`. A Scheduler source accepts `fixed-frequency` or `cron`. Batch jobs use `batch:process-records` with one or more `batch:step` children.

Add API Autodiscovery under `configs.components` when deploying a managed API. Supply your API Manager instance ID and the flow it manages.

```yaml
- api-gateway:autodiscovery: { apiId: "${api.id}", flowRef: order-api }
```

A flow can omit `source`. Use `kind: subflow` for a Mule subflow. Add an optional `description` to a flow, component, or error handler to emit `doc:description`.

Put resource files under `resources/` and reference them directly from components. For example, `resource: dw/health-check.dwl` copies `resources/dw/health-check.dwl` to `src/main/resources/dw/health-check.dwl` on generation. Mewl adds missing references such as `${test.path}` as nested blank keys in `config/common.yaml` on generation or when you save a Mewl file in VS Code. Existing values are preserved. To use another property file, declare `configuration-properties` under `configs.components` and set `file`.

## Import an existing project

Run `mewl .` beside the existing `pom.xml` and `src/main/mule`. Mewl uses the Maven artifact ID to name the file and writes `<project-name>.mewl` with project agent guidance. Existing Mewl documents and agent guidance are reused. Unsupported XML produces an error before a file is written. Configurations within an existing XML file are represented by that file's `configs` list.

After editing the export, run `mewl generate` in the same project. Each listed XML file is updated in place. Run `mewl reverse . --output backup.mewl` to explicitly create a structural snapshot and its `.mewl/` assets for round-trip export.

## VS Code

Install the VSIX and open a Mewl YAML file. Files ending in `.mewl` open in **Mewl** language mode and use the Mewl formatter. Rename older files, such as `application.yaml`, to `application.mewl` to enable editor support. The file contents still use YAML syntax.

With Mewl CLI 0.7 or later installed, click the refresh icon in the Mewl editor toolbar to install dependencies and check the YAML. Unresolved dependencies offer an **Install Mewl dependencies** Quick Fix. Use **Ctrl+Space** for completions. Click the book icon to browse the application’s connector documentation beside the editor. Expand a component to see its parameters, defaults, and allowed values. Hover and choose **View model docs** for a component, or Ctrl/Cmd-click a resource path to open the file. See the [extension setup guide](vscode/README.md).

## Uninstall

For a prebuilt CLI, run `mewl uninstall` to remove the binary you're running. To remove an older prebuilt version from this project, pass its full path.

```sh
mewl uninstall /path/to/rusty
mewl uninstall /path/to/mulec
```

For a Cargo install, run `cargo uninstall mewl`. For an older Cargo install from this project, use its package name, `rusty` or `mulec`. On Windows, remove the prebuilt `mewl.exe` from its install folder after it exits.

Uninstalling leaves your connector cache and Mule projects in place. Mewl can reuse the previous default Rusty cache. If you had a custom cache path, set `MEWL_HOME` to that directory.

To remove the VS Code extension, uninstall **Mewl** from Extensions or run `code --uninstall-extension sravan-nerella.mewl`. The old Rusty VSIX can be removed with `code --uninstall-extension sravan-nerella.rusty-mule`.
