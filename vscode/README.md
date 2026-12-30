# Mewl for VS Code

Mewl adds formatting, IntelliSense, connector model documentation, and commands for Mule projects.

## Install

Download the VSIX for your platform. In VS Code, run **Extensions: Install from VSIX…** and open a trusted workspace. The extension reuses Mewl on your `PATH` or sets up its bundled CLI. To use a custom path, set `mewl.executable`. [Mewl Releases](https://github.com/sravannerella/mewl/releases/latest)

Search for **Mewl** in VS Code Settings to edit CLI setup.

| Setting | What it does |
| --- | --- |
| `mewl.executable` | Use a custom executable path. Leave it as `mewl` to search PATH and standard Homebrew locations. |
| `mewl.cli.autoSetup` | Install the bundled CLI when needed. Enabled by default. Turn it off to require manual setup. |

When a command can’t find Mewl, choose **Restore CLI** to install the bundled binary or, if the bundle is missing, download and verify the matching release. If you set a custom executable path, **Open Settings** lets you correct it.

## Commands

Open the Command Palette and type `Mewl`. You can also type `>Mewl` in Quick Open.

| Command | What it does |
| --- | --- |
| **Mewl: Initialize** | Creates a starter `.mewl` file or imports an existing Mule project. |
| **Mewl: Install** | Saves the Mewl file, installs connector models, and updates `pom.xml` for Maven and IDE imports. |
| **Mewl: Validate** | Checks the Mewl application and refreshes diagnostics. |
| **Mewl: Format** | Formats the active Mewl document. |
| **Mewl: Generate** | Generates or updates the Mule project. |
| **Mewl: Show Nicknames** | Lists saved nicknames. Pick an entry to edit its Maven coordinate. |
| **Mewl: Code Check** | Runs API best-practice checks using the project’s `.mewl/api-checks.yaml` or a selected YAML policy. |
| **Mewl: Uninstall** | Uninstalls the extension and asks whether to remove its managed CLI. |

Right-click a folder in the Explorer to validate, generate, or check all Mewl projects inside it. These commands use the active application when invoked from the palette with a Mewl app open. Folder commands require a CLI build that supports directory arguments.

Press **Ctrl+Space** for suggestions. Hover over a config for a connection example and a link to its model docs. The book icon opens **Connector Explorer**. Pick a project connector or cached version on the left to see its details on the right. In a narrow editor, details appear below the list. Use **Home** to return from a component or cached model to the project connectors.

If you run the extension from source in an **Extension Development Host**, run `npm ci` from the repository’s `vscode/` directory and restart the host after pulling changes. This installs the extension’s Node dependencies. If a command still reports “command not found,” look for a Mewl activation error under **Developer: Show Logs… → Extension Host**.

Search namespaces, components, or parameters from the sticky toolbar. Open a namespace to see its configurations, sources, processors, and nested components. The copy buttons copy a Mewl syntax skeleton or an exact Maven coordinate. Cached models are grouped by connector, and expanded rows stay open when you refresh.

Choose **Fetch model** beside a connector version to cache that exact model. Declared Maven coordinates appear under **Uncached connector models** until their models are available. Later installs reuse models from the same Mewl SQLite cache.

In the model viewer, use **Find connectors in Anypoint Exchange** to search for connectors such as `salesforce composite`. Choose **Download model** to cache the listed version for later, or **Add to project** to pin it in the open application and update its dependencies.

Downloaded models open in the viewer after the download finishes. Use **Cached connector models** or **View model** in Exchange results to reopen an exact cached version, including connectors outside the current project.

Successful installs refresh diagnostics and open model docs. For terminal installs, run the same CLI with the same `MEWL_HOME` as VS Code uses so both see the same cache. Use **Remember By** on a pinned dependency to save a nickname.

Use the **Mewl: Uninstall** command to choose whether to delete the managed CLI. The standard VS Code Extensions uninstall action cannot ask about CLI cleanup and keeps that installation.

[Quick start and screenshots](https://github.com/sravannerella/mewl#quick-start)
