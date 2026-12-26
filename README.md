<p align="center">
  <img src="./vscode/icon.png" alt="Pink Mewl mascot" width="96">
</p>

<h1 align="center">Mewl</h1>

Write Mule flows in YAML, validate them against connector models, and generate Mule XML with the CLI. The VS Code extension adds completions, diagnostics, and browsable connector documentation.

[CLI reference](docs/cli.md) · [Syntax guide](docs/syntax.md) · [Sample projects](sample/README.md) · [VS Code setup](vscode/README.md) · [Agent skill](skills/README.md) · [Agent guidance](AGENTS.md)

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

The starter serves `GET /api/v1/health` on port 8081. Add `--with-config` for shared settings in `common.yaml` and separate files for dev, QA, and prod. Add `--with-api RAML` or `--with-api OAS` to scaffold a contract and APIKit router for the same endpoint. [Environment configuration](docs/authoring.md#environment-configuration)

## Common commands

| Goal | Command |
| --- | --- |
| Find Mule 4 connectors and Maven coordinates in public Anypoint Exchange | `mewl search amazon s3` |
| Find a connector version in saved nicknames or the local model cache | `mewl resolve salesforce` |
| Import an existing Mule project | `mewl .` |
| Add environment configuration and a dependency to an existing project | `mewl . --with-config --with-deps secure-properties:1.3.1` |
| Add a connector dependency | `mewl add-deps http:1.10.3 order-api.mewl` |
| Download declared dependencies and cache their models | `mewl install order-api.mewl` |
| Find components in the cached models | `mewl model --file order-api.mewl --module http --search listener` |
| Look up the Mewl syntax for an error handler | `mewl syntax on_error` |
| Check the YAML before generating | `mewl validate order-api.mewl --json` |
| Preview XML, POM, and resource changes | `mewl generate order-api.mewl --dry-run --json` |
| Check an API contract against Exchange rules | `mewl check --file api-checks.yaml --json` |
| Generate or update Mule XML | `mewl generate order-api.mewl` |
| Create an experimental MUnit test definition from existing flows | `mewl generate tests` |

Run `mewl .` beside an existing `pom.xml` and `src/main/mule` to import supported flows. Edit the resulting `.mewl` file, then run `mewl generate` in the same directory to update the listed XML files. Initialization creates a short `AGENTS.md` that points to the shared Mewl skill. Existing project guidance is preserved.

For connector details, use `mewl model --component http:listener` or add `--child` and `--parameters` to narrow the output further. Use `mewl model --full` for the complete registry.

For all commands, including batch initialization, connector nicknames, snapshots, and restore, see the [CLI reference](docs/cli.md).

MUnit generation is opt-in. Add expectations to the separate `.tests.mewl` definition, then rerun the command to generate parameterized suites. [Experimental MUnit and Postman guide](docs/munit.md)

Use `mewl resolve` to reuse a local version. For a new connector or an explicit upgrade, check the supported versions and Maven coordinates in the catalog. The GitHub docs provide connector details and links to release notes without an Anypoint account. [MuleSoft connector docs](https://github.com/mulesoft/docs-connectors) · [Version selection workflow](skills/mewl/references/workflows.md#choose-a-connector-version)

## VS Code

Install the VSIX and put `mewl` on your PATH. Open a `.mewl` file and use the refresh button to install dependencies and check the document. Use **Ctrl+Space** for completions or the book button to browse connector documentation beside the editor. See the [extension setup guide](vscode/README.md).

## Authoring reference

Use the local syntax guide with `mewl syntax`. The authoring reference covers the YAML layout, configuration, DataWeave, and flow scopes. [Write Mewl YAML](docs/authoring.md)

## Uninstall

For a prebuilt CLI, run `mewl uninstall` to remove the binary you're running. To remove an older prebuilt version from this project, pass its full path.

```sh
mewl uninstall /path/to/rusty
mewl uninstall /path/to/mulec
```

For a Cargo install, run `cargo uninstall mewl`. For an older Cargo install from this project, use its package name, `rusty` or `mulec`. On Windows, remove the prebuilt `mewl.exe` from its install folder after it exits.

Uninstalling leaves your connector cache and Mule projects in place. Mewl can reuse the previous default Rusty cache. If you had a custom cache path, set `MEWL_HOME` to that directory.

To remove the VS Code extension, uninstall **Mewl** from Extensions or run `code --uninstall-extension sravan-nerella.mewl`. The old Rusty VSIX can be removed with `code --uninstall-extension sravan-nerella.rusty-mule`.
