# Rusty for VS Code

Published by Sravan Nerella.

Install the Rusty CLI and put `rusty` on PATH, or set `rusty.executable` to its full path. Open a YAML file with a `flows` or `format_version` field in a trusted workspace. Rusty shows errors as you edit. Press **Ctrl+Space** for connector components, required and optional parameters, and supported values.

Run `rusty prepare` in an existing Mule project or `rusty fetch http` for a standalone YAML file. Use **Rusty: Refresh Diagnostics** after updating the cache from a terminal.

To run the extension from source, install Node.js and run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```
