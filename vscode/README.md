# Mewl for VS Code

Published by Sravan Nerella.

## Language mode and formatting

Open `application.yaml` or another Mewl application YAML file. Files ending in `.mewl`, `.mewl.yaml`, or `.mewl.yml` open in the **Mewl** language mode with YAML syntax highlighting. You can also select **Mewl** from the language picker.

Use **Format Document** in Mewl mode or choose **Format Document With… → Mewl** in a regular YAML file. Formatting uses two-space indentation and preserves YAML values, comments, and multiline DataWeave. The formatter supports Mewl application YAML and structural YAML snapshots and runs locally in VS Code.

## Connector-aware editing

Install the Mewl CLI and put `mewl` on PATH, or set `mewl.executable` to its full path. In a trusted workspace, the extension runs diagnostics as you edit. Hover over a component or parameter for model details. Press **Ctrl+Space** for component names, parameters, and allowed values. Standalone YAML uses the cached connector versions declared under `dependencies` with Mewl CLI 0.5.0 or newer.

Run `mewl prepare` in an existing Mule project or `mewl fetch http 1.10.3` for a standalone YAML file that uses that connector. Use **Mewl: Refresh Diagnostics** after updating the model cache from a terminal.

## Run from source

Install Node.js, then run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```
