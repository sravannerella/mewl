# Mewl command inventory

The final two columns are recommendations for future CLI organization.

| Command | Function | Keep for future use? | Possible consolidation |
| --- | --- | --- | --- |
| `mewl .` | Initialize one or more applications, import existing Mule flows, and optionally install agent guidance. | Yes | Keep as the project entry point. |
| `mewl install` | Add and install connector pins, sync a POM, or cache models alone. | Yes | Covers project, Maven-only, and cache-only installs. |
| `mewl validate` | Validate Mewl source, connector fields, resources, and supported APIKit wiring. | Yes | Keep a standalone read-only gate. |
| `mewl generate` | Preview or apply Mule XML, POM, and resource changes, including batch and POM-only generation. | Yes | Covers in-place updates and POM-only generation. |
| `mewl generate tests` | Experimentally author and generate MUnit suites and optional Postman collections. | Yes, experimental | Already grouped under `generate`. |
| `mewl check` | Run Exchange and custom API endpoint and Mule flow rules. | Yes | Keep separate from source validation. |
| `mewl defaults` | Show effective project and authoring defaults. | Yes | Could become `mewl config show` if more config operations are added. |
| `mewl search` | Find published connectors in Anypoint Exchange. | Yes | Could become `mewl connectors search`. |
| `mewl connectors` | List cached connector versions and selected models. | Yes | Could become `mewl connectors list` if connector commands are grouped. |
| `mewl upgrade connectors` | Select the latest stable models for locally known connector identities. | Yes | Could also fit under `mewl connectors upgrade`. |
| `mewl update` | Check for or install the latest stable standalone CLI. | Yes | Keep as the CLI installation command. |
| `mewl resolve` | Resolve a nickname or version override to an exact Maven coordinate. | Yes, for automation | Could become `mewl connectors resolve`. |
| `mewl model` | Inspect connector components and parameters. | Yes | Absorb local JAR inspection from `inspect`. |
| `mewl nicknames` | List saved connector aliases and coordinates. | Yes | Group with `remember` and `forget` under `nicknames list/set/remove`. |
| `mewl remember` | Create or update a pinned connector alias. | Yes, as a capability | `mewl nicknames set`. |
| `mewl forget` | Remove a connector alias. | Yes, as a capability | `mewl nicknames remove`. |
| `mewl sync-properties` | Write missing property placeholders to common YAML. | Optional | Could become `mewl generate --properties-only`. Keep the editor fast path. |
| `mewl syntax` | Read bundled syntax and application practice examples offline. | Yes | Keep available for agents and humans. |
| `mewl inspect` | Scan a local connector JAR. | Optional | `mewl model --jar <file>`. |
| `mewl reverse` | Export a structural XML snapshot for exact round trips. | Optional | Keep as a named snapshot mode under an import or export command. |
| `mewl restore` | Rebuild a project from a structural snapshot. | Optional | `mewl generate --prepared <dir>` already covers structural snapshot generation. |
| `mewl uninstall` | Remove a standalone prebuilt binary. | Yes, for standalone installs | Package-managed installs can use their package manager. |
| `mewl help` | Show the command list or command-specific help. | Yes | `--help` and `-h` already provide equivalent help. |

`mewl -v` and `mewl --version` report the CLI version. `mewl i` is an alias for `mewl install`.
