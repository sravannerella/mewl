# Mewl for VS Code

Published by Sravan Nerella.

## Language mode and formatting

Open `application.yaml` or another Mewl application YAML file. Recognized Mewl YAML files and files ending in `.mewl`, `.mewl.yaml`, or `.mewl.yml` use the **Mewl** language mode with YAML syntax highlighting. You can also select **Mewl** from the language picker. Set `mewl.autoLanguageMode` to `false` to keep regular YAML files in YAML mode.

Use **Format Document** in Mewl mode or choose **Format Document With… → Mewl** in a regular YAML file. Formatting uses two-space indentation and preserves YAML values, comments, and multiline DataWeave. The formatter supports Mewl application YAML and structural YAML snapshots and runs locally in VS Code.

## Connector-aware editing

Install the Mewl CLI and put `mewl` on PATH, or set `mewl.executable` to its full path. In a trusted workspace, the extension runs diagnostics as you edit. Hover over a component or parameter for model details. Press **Ctrl+Space** for component names, parameters, and allowed values. Standalone YAML uses the cached connector versions declared under `dependencies` with Mewl CLI 0.7.0 or newer.

Click the refresh icon in the Mewl editor toolbar or run **Mewl: Install Dependencies** from the Command Palette. Mewl installs dependencies from the open YAML and reruns diagnostics. Unresolved dependencies offer an **Install Mewl dependencies** Quick Fix. Maven errors appear in the Mewl output channel. Hover over a component or attribute and select **View model docs** to open the cached model.

For inline TLS, add `tls:context` under the HTTP connection's `children`. Press **Ctrl+Space** within its `parameters` to see supported settings, or within its `children` to add stores. The HTTP parameter `tlsContext` takes a named TLS context reference.

## Run from source

Install Node.js, then run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```
