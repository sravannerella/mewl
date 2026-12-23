<img src="vscode/icon.png" alt="Pink Mewl mascot" width="96" align="right">

# Mewl

Write Mule flows in YAML, validate them against connector models, and generate Mule XML with the CLI. The VS Code extension adds completions, diagnostics, and browsable connector documentation.

[CLI reference](docs/cli.md) · [Syntax guide](docs/syntax.md) · [Sample project](sample/sample.mewl) · [VS Code setup](vscode/README.md) · [Agent guidance](AGENTS.md)

## Quick start

Install Maven and JDK 17 or newer for connector resolution. A prebuilt binary runs on its own. To install from source with Rust and Cargo, run this from the repository root.

```sh
cargo install --path .
```

Then start a project in a new directory.

```sh
mkdir order-api
cd order-api
mewl . --name order-api
mewl install order-api.mewl
mewl validate order-api.mewl --json
mewl generate order-api.mewl
```

The starter serves `GET /health` on port 8081. Add `--with-config` at initialization to put the HTTP settings in `resources/config/common.yaml`. Add `--with-api RAML` or `--with-api OAS` for an APIKit starter that serves `GET /api/health`.

## Common commands

| Goal | Command |
| --- | --- |
| Import an existing Mule project | `mewl .` |
| Add a connector dependency | `mewl add-deps http:1.10.3 order-api.mewl` |
| Download declared dependencies and cache their models | `mewl install order-api.mewl` |
| Find components in the cached models | `mewl model --file order-api.mewl --module http --search listener` |
| Look up the Mewl syntax for an error handler | `mewl syntax on_error` |
| Check the YAML before generating | `mewl validate order-api.mewl --json` |
| Generate or update Mule XML | `mewl generate order-api.mewl` |

Run `mewl .` beside an existing `pom.xml` and `src/main/mule` to import supported flows. Edit the resulting `.mewl` file, then run `mewl generate` in the same directory to update the listed XML files. Initialization adds `AGENT.md` for project authoring rules and `AGENTS.md` for the agent workflow and command reference.

For all commands, including batch initialization, connector nicknames, snapshots, and restore, see the [CLI reference](docs/cli.md).

## VS Code

Install the VSIX and put `mewl` on your PATH. Open a `.mewl` file and use the refresh button to install dependencies and check the document. Use **Ctrl+Space** for completions or the book button to browse connector documentation beside the editor. See the [extension setup guide](vscode/README.md).

## Write Mewl YAML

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

## Uninstall

For a prebuilt CLI, run `mewl uninstall` to remove the binary you're running. To remove an older prebuilt version from this project, pass its full path.

```sh
mewl uninstall /path/to/rusty
mewl uninstall /path/to/mulec
```

For a Cargo install, run `cargo uninstall mewl`. For an older Cargo install from this project, use its package name, `rusty` or `mulec`. On Windows, remove the prebuilt `mewl.exe` from its install folder after it exits.

Uninstalling leaves your connector cache and Mule projects in place. Mewl can reuse the previous default Rusty cache. If you had a custom cache path, set `MEWL_HOME` to that directory.

To remove the VS Code extension, uninstall **Mewl** from Extensions or run `code --uninstall-extension sravan-nerella.mewl`. The old Rusty VSIX can be removed with `code --uninstall-extension sravan-nerella.rusty-mule`.
