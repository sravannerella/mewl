# Mewl for VS Code

Published by Sravan Nerella.

## Language mode and formatting

Open a project-named file such as `order-api.mewl`. VS Code uses **Mewl** language mode with YAML syntax highlighting. Rename older Mewl `.yaml` or `.yml` files to `.mewl` to enable the extension.

Use **Format Document** in Mewl mode. Formatting uses two-space indentation and preserves YAML values, comments, and multiline DataWeave. The formatter supports Mewl application YAML and structural YAML snapshots and runs locally in VS Code.

## Connector-aware editing

Install the Mewl CLI and put `mewl` on PATH, or set `mewl.executable` to its full path. In a trusted workspace, the extension runs diagnostics as you edit. Hover over a component or parameter for model details. Press **Ctrl+Space** for component names, parameters, and allowed values. Core components support short names such as `logger`. Connector components use qualified names such as `http:listener`. With Mewl CLI 0.11.0 or newer, the extension offers a Quick Fix for an old bare connector name when there is one match.

Click the refresh icon in the Mewl editor toolbar or run **Mewl: Install Dependencies** from the Command Palette. Mewl installs dependencies from the open YAML and reruns diagnostics. Hover over an unresolved dependency error and select **Install connector models**. Maven errors appear in the Mewl output channel. Hover over a component or attribute and select **View model docs** to open the component model beside the editor. Use the book toolbar button to browse connector documentation, then expand a component to see its parameters and valid children. Ctrl/Cmd-click a file path to open the referenced file. With CLI 0.16 or later, saving a Mewl file adds missing property keys to `config/common.yaml`.

Hover over a pinned dependency and choose **Remember By** to save a nickname. For an unknown nickname, choose **Resolve connector reference** and enter its pinned Maven coordinate. The extension asks whether to remember the nickname for future projects.

Use **Ctrl+Space** for root properties, component names, shorthand parameters, and nested children. Inside `transform`, completion offers `payload`, `attributes`, and `variables`, plus DataWeave file paths. A source’s `config-ref` suggests compatible config names. Hover over document keys for help. Accept a template with **Enter** to insert required fields as editable placeholders. Optional fields and allowed values are available through completion.

For inline TLS, add `tls:context` under the HTTP connection's `children`. Press **Ctrl+Space** within its `parameters` to see supported settings, or within its `children` to add stores. The HTTP parameter `tlsContext` takes a named TLS context reference.

## Model search and connector nicknames

Open **Mewl: Show Connector Model** and use the search box to find components, parameters, and descriptions. **Refresh model** reloads the current application's model from the CLI cache. Refresh can see dependency edits without reopening the panel.

Use **Connector nicknames** in the model panel or **Mewl: Manage Connector Nicknames** in the Command Palette. Select a saved nickname to edit its `group:artifact:version`. The new coordinate applies where projects use that nickname. Install dependencies to cache a newly selected connector version.

Dynamic Evaluate is available as `ee:dynamic-evaluate` in the Mule EE Core model. Use `mewl syntax dynamic_evaluate` for an example.

## Run from source

Install Node.js, then run these commands from the repository root.

```sh
npm --prefix vscode ci
code --extensionDevelopmentPath="$PWD/vscode" .
```
