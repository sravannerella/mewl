<p align="center">
  <img src="vscode/icon.png" alt="Mewl mascot" width="96">
</p>

<h1 align="center">Mewl</h1>

Write Mule applications in shorthand YAML. Validate them against connector models and generate Mule XML from VS Code or the CLI.

[Download](https://github.com/sravannerella/mewl/releases/latest) · [CLI reference](docs/cli.md) · [Syntax](docs/syntax.md) · [Examples](sample/README.md) · [Report an issue](https://github.com/sravannerella/mewl/issues)

> Mewl is an early release. Run `git init` and make a baseline commit before generating so you can review and recover changes. [Report an issue](https://github.com/sravannerella/mewl/issues/new)

## Quick start

1. Download the VSIX for your platform and run **Extensions: Install from VSIX…** in VS Code. The extension sets up its bundled CLI when Mewl is missing. If the bundle is absent, run **Mewl: Set Up CLI** to download and verify the matching release. Sign in to GitHub if prompted.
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

Mewl has a Homebrew tap for macOS (Apple Silicon or Intel) and Linux (x86-64). The repository currently requires GitHub access. Sign in with `gh auth login` and configure Git with `gh auth setup-git`.

```sh
brew tap sravannerella/mewl https://github.com/sravannerella/mewl.git
archives=$(mktemp -d)
gh release download v0.23.0 --repo sravannerella/mewl --pattern 'mewl-0.23.0-*.tar.gz' --dir "$archives"
HOMEBREW_MEWL_ARCHIVES="$archives" brew install sravannerella/mewl/mewl
mewl --version
```

When release assets are publicly accessible, `brew install sravannerella/mewl/mewl` downloads them directly. For a private release, use the version in the [Homebrew formula](Formula/mewl.rb) when downloading the archives. Use the same environment variable with `brew upgrade mewl` to upgrade. Remove with `brew uninstall mewl`. [GitHub Releases](https://github.com/sravannerella/mewl/releases/latest)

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

[Project checks and defaults](docs/project-checks.md) · [Reusable APIKit errors](docs/apikit-errors.md) · [Command inventory](docs/command-inventory.md)

## Install the agent skill

Install the standalone CLI, then run one of these commands from your Mule project.

```sh
mewl . --codex    # Codex and other agents that read .agents/skills
mewl . --claude   # Claude Code
```

Use both flags to set up both locations. Start a new agent session and ask it to use the **mewl** skill. [Agent setup](skills/README.md)
