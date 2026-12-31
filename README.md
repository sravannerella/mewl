<p align="center">
  <img src="vscode/icon.png" alt="Mewl mascot" width="96">
</p>

<h1 align="center">Mewl</h1>

Write Mule applications in shorthand YAML. Validate them against connector models and generate Mule XML from VS Code or the CLI.

[Download](https://github.com/sravannerella/mewl/releases/latest) · [CLI reference](docs/cli.md) · [Syntax](docs/syntax.md) · [Examples](sample/README.md) · [Report an issue](https://github.com/sravannerella/mewl/issues)

> Mewl is an early release. Run `git init` and make a baseline commit before generating so you can review and recover changes. [Report an issue](https://github.com/sravannerella/mewl/issues/new)

## Prerequisites

| Requirement | When you need it |
| --- | --- |
| **JDK 17** | Install Mule connector dependencies and build Mule projects. Verify with `java -version`. |
| **Apache Maven 3.9.6 or newer** | Install connector dependencies and build Mule projects. Verify with `mvn -version` and check that Maven reports Java 17. |
| **Rust toolchain with Cargo** | Build the Mewl CLI from source. Verify with `cargo --version`. [Install Rust](https://rustup.rs/) |

## Quick start

1. Download the VSIX for your platform and run **Extensions: Install from VSIX…** in VS Code. [Download the extension](https://github.com/sravannerella/mewl/releases/latest)
2. In a trusted project folder, open the Command Palette (**Ctrl+Shift+P** or **Cmd+Shift+P**) and run **Mewl: Setup CLI**. VS Code reuses a working CLI, installs its bundled copy, or downloads and verifies the CLI for that extension version.
3. Run the Mewl commands **Initialize → Install → Validate → Generate**.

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

## Anypoint Platform credentials

`mewl search` and the VS Code Connector Explorer search public Anypoint Exchange without credentials. For a project with private Exchange dependencies, use an Anypoint Connected App with the client credentials grant and read access to the relevant organization. [Connected Apps](https://docs.mulesoft.com/access-management/connected-apps-overview)

Supply `ANYPOINT_CLIENT_ID` and `ANYPOINT_CLIENT_SECRET` through your local environment or CI secret store. Set `ANYPOINT_ORG_ID` for tools that need to target your Anypoint organization. Mewl’s public search currently runs anonymously even when these variables are set.

For Maven downloads, add this entry under `<servers>` in your user `~/.m2/settings.xml`. Match the `<id>` to the Exchange repository ID in your project’s POM and use the Exchange Maven URL for your organization. Keep the real values in your secret store. [Exchange Maven authentication](https://docs.mulesoft.com/exchange/to-publish-assets-maven)

```xml
<server>
  <id>anypoint-exchange</id>
  <username>~~~Client~~~</username>
  <password>${env.ANYPOINT_CLIENT_ID}~?~${env.ANYPOINT_CLIENT_SECRET}</password>
</server>
```

## Standalone CLI

Install Mewl with Homebrew on Apple Silicon or Intel macOS, or on Linux x86-64.

```sh
brew install sravannerella/mewl/mewl
mewl --version
```

Use `brew upgrade mewl` to update or `brew uninstall mewl` to remove it. The tap requires public access to the release archives. [GitHub Releases](https://github.com/sravannerella/mewl/releases/latest)

On **Windows x64**, use **Mewl: Setup CLI** in VS Code. Once Mewl is listed in the WinGet community catalog, install the standalone CLI from PowerShell.

```powershell
winget install --id SravanNerella.Mewl --exact --source winget
mewl --version
```

Until the catalog listing is available, download the Windows x64 archive, extract `mewl.exe`, and add its folder to your user `PATH`. The release workflow includes a Windows ZIP and `SravanNerella.Mewl.yaml` for WinGet submission. [GitHub Releases](https://github.com/sravannerella/mewl/releases/latest) · [WinGet submission guide](https://learn.microsoft.com/en-us/windows/package-manager/package/submit)

To build the CLI from a source checkout, run `cargo install --locked --path .` from the repository root.

For a standalone binary from GitHub Releases, run `mewl update` to install the latest stable CLI or `mewl update --check` to see what is available. If your CLI predates the command, install a newer release once through your original installation method. Homebrew, WinGet, Cargo, and the VS Code extension manage their own copies.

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
