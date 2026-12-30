<p align="center">
  <img src="vscode/icon.png" alt="Mewl mascot" width="96">
</p>

<h1 align="center">Mewl</h1>

Write Mule applications in shorthand YAML. Validate them against connector models and generate Mule XML from VS Code or the CLI.

[Download](https://github.com/sravannerella/mewl/releases/latest) · [CLI reference](docs/cli.md) · [Syntax](docs/syntax.md) · [Examples](sample/README.md) · [Report an issue](https://github.com/sravannerella/mewl/issues)

> Mewl is an early release. Run `git init` and make a baseline commit before generating so you can review and recover changes. [Report an issue](https://github.com/sravannerella/mewl/issues/new)

## Quick start

1. Download the VSIX for your platform and run **Extensions: Install from VSIX…** in VS Code. The extension looks for Mewl on its PATH and in standard Homebrew locations, then uses its bundled CLI if needed. Search for **Mewl** in Settings to change the CLI path or turn off automatic setup.
2. Open a trusted project folder. Press **Ctrl+Shift+P** or **Cmd+Shift+P** and type `Mewl`. You can also press **Ctrl+P** or **Cmd+P**, then type `>Mewl`.
3. Run **Mewl: Initialize → Install → Validate → Generate**. Install Maven and a compatible JDK for connector dependencies.

![Mewl commands in the VS Code Command Palette](docs/images/vscode-commands.png)

## Connector nicknames

Hover over a pinned dependency and click **Remember By**. Use **Mewl: Show Nicknames** to pick a saved nickname and edit its `group:artifact:version`.

| Remember a dependency | Edit a nickname |
| --- | --- |
| ![Remember By on a dependency hover](docs/images/vscode-remember-by.png) | ![Edit the saved Maven coordinate](docs/images/vscode-edit-nickname.png) |

<details>
<summary>See the saved nickname list</summary>

![Saved connector nicknames and their Maven coordinates](docs/images/vscode-nicknames.png)

</details>

## Standalone CLI

Install Mewl with Homebrew on Apple Silicon or Intel macOS, or on Linux x86-64.

```sh
brew install sravannerella/mewl/mewl
mewl --version
```

Use `brew upgrade mewl` to update or `brew uninstall mewl` to remove it. The tap requires public access to the release archives. [GitHub Releases](https://github.com/sravannerella/mewl/releases/latest)

```sh
mewl .
mewl install
mewl validate
mewl generate
```

Use **Mewl: Uninstall** when you want VS Code to ask whether to also remove its managed CLI. For a manual installation, run `mewl uninstall`.

Run `mewl generate tests` to start a separate MUnit definition from existing flows. [Experimental MUnit and Postman guide](docs/munit.md)

Use `mewl install <connector>` to add and install a dependency in the current application, or `mewl install --project .` to load models from an existing POM. Use `mewl generate --pom-only` for a POM-only update.

Run `mewl check` to evaluate Exchange rules and your own API endpoint and Mule flow rules.

To work on several applications at once, pass their parent folder to `mewl validate`, `mewl generate`, or `mewl check`. In VS Code, right-click a folder in the Explorer for those commands.

[Project checks and defaults](docs/project-checks.md) · [Reusable APIKit errors](docs/apikit-errors.md) · [Command inventory](docs/command-inventory.md)

## Install the agent skill

Install the standalone CLI, then run one of these commands from your Mule project.

```sh
mewl . --codex    # Codex and other agents that read .agents/skills
mewl . --claude   # Claude Code
```

Use both flags to set up both locations. Start a new agent session and ask it to use the **mewl** skill. [Agent setup](skills/README.md)
