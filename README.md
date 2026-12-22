# Mule Rusty

Mule Rusty turns `application.yml` into Mule XML. The Rust CLI (`mulec`) and VS Code extension use the same connector registry to catch errors as you edit.

## Install and validate

Install Rust, then run these commands from the repository root.

```sh
cargo install --path . --locked
mulec validate examples/application.yml
```

The CLI looks for `registry.yml` next to the YAML file. Use `--registry` to choose a different registry or `--json` for machine-readable errors.

## Generate Mule XML

Install Maven and a Mule-compatible JDK, and configure your Mule Maven repositories. These commands generate XML for an existing Mule project.

```sh
mulec prepare /path/to/mule-project
mulec emit examples/application.yml --project /path/to/mule-project --output application.xml
```

`prepare` resolves dependencies from the project's `pom.xml`. `emit` writes a new XML file. Copy it into `src/main/mule` and place any referenced resources under `src/main/resources`.

These commands generate a complete project from the included example.

```sh
mulec plan examples/application.yml --registry examples/registry.yml --output deps
mulec prepare deps
mulec generate examples/application.yml --registry examples/registry.yml --prepared deps --output app
```

Run `mvn verify` from `app` to build and test it. The example uses a hand-authored registry, and its MUnit tests require access to the Mule EE Maven repository.

## Use the VS Code extension

Install the CLI and Node.js, then run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```

Open `examples/application.yml` in the Extension Development Host and edit it to see live diagnostics. If VS Code cannot find `mulec`, set `rustyMule.executable` to its full path.

Run `mulec --help` for other commands or `cargo test --locked` to test the CLI.
