# Rusty Mule YAML

Open an `application.yml` or `application.yaml` in a trusted VS Code workspace. The extension validates the live buffer with the Rust CLI and displays diagnostics in Problems and in the editor. It refreshes when a workspace YAML file changes so registry edits are picked up.

Install the CLI from the parent directory with `cargo install --path . --locked`. Put `mulec` on PATH or set `rustyMule.executable` to its absolute path. The registry defaults to `registry.yml` next to the application. Use `rustyMule.registry` for a different file.

For extension development, run `npm ci` in this directory and launch VS Code with `code --extensionDevelopmentPath="$PWD"`.
