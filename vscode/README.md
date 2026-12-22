# Mewl for VS Code

Published by Sravan Nerella.

Install the Mewl CLI and put `mewl` on PATH, or set `mewl.executable` to its full path. Open a YAML file with a `flows` or `format_version` field in a trusted workspace. Mewl shows errors as you edit. Press **Ctrl+Space** for connector components, required and optional parameters, and supported values.

Run `mewl prepare` in an existing Mule project or `mewl fetch http` for a standalone YAML file. Use **Mewl: Refresh Diagnostics** after updating the cache from a terminal.

To run the extension from source, install Node.js and run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```
