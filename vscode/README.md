# Mewl for VS Code

Mewl adds formatting, IntelliSense, connector model documentation, and commands for Mule projects.

## Install

Download the VSIX for your platform. In VS Code, run **Extensions: Install from VSIX…** and open a trusted workspace. The extension reuses Mewl on your `PATH` or sets up its bundled CLI. To use a custom path, set `mewl.executable`. [Mewl Releases](https://github.com/sravannerella/mewl/releases/latest)

If the CLI is missing, run **Mewl: Set Up CLI**. If the extension has no bundled binary, the command downloads the release matching the extension version and platform, verifies its SHA-256 checksum, and installs it for VS Code. If prompted, sign in with a GitHub account that can read the Mewl repository.

## Commands

Open the Command Palette and type `Mewl`. You can also type `>Mewl` in Quick Open.

| Command | What it does |
| --- | --- |
| **Mewl: Set Up CLI** | Finds, installs, or restores the Mewl CLI. |
| **Mewl: Initialize** | Creates a starter `.mewl` file or imports an existing Mule project. |
| **Mewl: Install** | Saves the Mewl file, installs connector models, and updates `pom.xml` for Maven and IDE imports. |
| **Mewl: Validate** | Checks the Mewl application and refreshes diagnostics. |
| **Mewl: Format** | Formats the active Mewl document. |
| **Mewl: Generate** | Generates or updates the Mule project. |
| **Mewl: Show Nicknames** | Lists saved nicknames. Pick an entry to edit its Maven coordinate. |
| **Mewl: Code Check** | Runs API best-practice checks using the project’s `.mewl/api-checks.yaml` or a selected YAML policy. |
| **Mewl: Uninstall** | Uninstalls the extension and asks whether to remove its managed CLI. |

Press **Ctrl+Space** for suggestions. Hover over a config for a connection example and a link to its model docs. The book icon opens the connector model. Use **Home** in a component page to return to the connector list and saved nicknames.

Successful installs refresh diagnostics and open model docs. For terminal installs, run the same CLI with the same `MEWL_HOME` as VS Code uses so both see the same cache. Use **Remember By** on a pinned dependency to save a nickname.

Use the **Mewl: Uninstall** command to choose whether to delete the managed CLI. The standard VS Code Extensions uninstall action cannot ask about CLI cleanup and keeps that installation.

[Quick start and screenshots](https://github.com/sravannerella/mewl#quick-start)
