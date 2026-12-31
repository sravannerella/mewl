# Mewl CLI reference

See the [command inventory](command-inventory.md) for future consolidation options. Run commands from the Mule project directory. Use `mewl -v` or `mewl --version` to check the installed CLI and `mewl help <command>` to see its exact arguments. For commands that accept an optional input file, pass the project’s `.mewl` path explicitly when multiple files are present. With no input, Mewl chooses the first `.mewl` file alphabetically, then checks for `.yaml` and `.yml` files.

Maven and JDK 17 or newer are needed to resolve connector dependencies and load their models. Set `MEWL_HOME` to select the connector cache and nickname database. Mewl prints the database path after installation.

Use `mewl check` to run pinned Exchange rules and project-defined API operation and Mule flow rules. Add `--json` for machine-readable results. See the [API checks catalog](check-practices.md) for rule IDs, or follow the [project checks setup](project-checks.md).

For HTTP APIs, use root `api: true` to require APIKit wiring even before a contract exists. API starters set it automatically. Validation also recognizes a local API contract paired with an HTTP listener. Both `mewl validate` and `mewl generate` check for a reachable router, multiple listener entry flows for the same APIKit configuration, and overlapping listener routes.

## Project defaults

Place `defaults.yaml` in the project’s `.mewl/` directory. A legacy root `mewl.defaults.yaml` is also accepted. For a new application, create it in the destination folder before running `mewl .`.

```yaml
group_id: com.example.integration
environments: [dev, staging, prod]
default_environment: staging
api_format: oas
response_structure: envelope
```

Run `mewl defaults` to see the effective values, or use `--project <dir>` to read another folder. With no file, Mewl uses dev, QA, and prod, selects dev, and adds an API contract only when asked. Set `api_format` to `raml` or `oas` to scaffold APIKit by default for new applications. An explicit `--with-api` takes precedence. Use `-c` to create the selected environment files. Existing property values and environment selectors are preserved.

Set `group_id` to set the new application's Maven group. It defaults to `com.example`. For an existing application, the `.mewl` source and POM retain their group.

Set an optional `logger` block to scaffold a JSON Logger or custom Exchange module in place of Mule’s built-in Logger. [Logger defaults and example](project-checks.md#configure-a-starter-logger)

Use `response_structure` to guide authoring for new business endpoints. `envelope` uses Mewl's standard response, `payload` returns the API payload directly, and `custom` uses the shape defined by the project contract. Apply the chosen shape in both the contract and DataWeave. This setting leaves existing responses and the dedicated health response intact.

New `mule-artifact.json` files use `minMuleVersion: 4.10.0`. Existing descriptors are preserved. New starters ignore `bin/` and `target/` when there is no existing `.gitignore`. If an IDE uses `bin/` for compiled output, set its output directory under `target/` in the IDE's project settings.

## Generate or update a project

1. For a new application, pass the requested name explicitly. For example, `mewl . --name "Salesforce System API" --with-api OAS` uses the `salesforce-system-api` slug for the source file, Maven artifact ID, main XML, and specification filename, regardless of the folder name. The contract title keeps the supplied name. Run `mewl .` beside an existing project's `pom.xml` and `src/main/mule` to import its flows under its current identity.
2. Edit `order-api.mewl` and its referenced resources. Keep the project's pinned connector versions unless the change requires a different version.
3. Run `mewl install order-api.mewl` when dependencies are new or changed. Use `mewl model --file order-api.mewl --module http --role config` to find configuration components and `mewl model --file order-api.mewl --component http:listener-config` for details. Read `mewl syntax` for the authoring structure.
4. Run `mewl validate order-api.mewl --json` and fix the reported diagnostics. Then run `mewl generate order-api.mewl` and review the XML, POM, and resource changes.

| Command | When to use it |
| --- | --- |
| `mewl . --name order-api --with-config` | Create a starter and its configuration. Add `--with-api RAML` or `--with-api OAS` for APIKit, `--with-deps <refs>` for comma-separated dependencies, or `--output <dir>` for another directory. |
| `mewl . -n order-api -c -i` | Create a named starter with config and install its connector dependencies. Short flags are `-n` for `--name`, `-c` for `--with-config`, `-d` for `--with-deps`, `-p` for `--project`, `-o` for `--output`, and `-i` for `--install`. Use `mewl i` to run `mewl install` separately. |
| `mewl . --codex` | Initialize or reuse the project, write `AGENTS.md` when there is no existing guide, and install the skill in `.agents/skills/mewl/`. `--agents` is an alias. |
| `mewl . --claude` | Initialize or reuse the project and install the skill in `.claude/skills/mewl/`. Combine with `--codex` for both. |
| `mewl . --with-config --with-deps secure-properties:1.3.1` | Run from an existing Mule project. Import or reuse its `.mewl` file, add dependency declarations, and create missing regular and secure environment files. Run `mewl install` and `mewl generate` to apply the changes to the project. |
| `mewl . --output projects --project "api with http" --project "worker=jobs/worker"` | Start multiple projects. Repeat `--project` using `NAME[=PATH][ with CONNECTOR[,CONNECTOR...]]`. |
| `mewl generate --pom-only --output staging` | Write the Maven POM. Combine with `--dry-run --json` to preview POM changes. |
| `mewl validate order-api.mewl --json` | Check the authoring file, literal types, resources, and supported APIKit wiring. Add `--project <dir>` to use Maven project context. Use `--stdin` with the logical input path to validate unsaved content. |
| `mewl generate order-api.mewl` | Generate or update the project. Run it from the Mule project root for in-place updates. Use `--output <dir>` for another destination and `--prepared <project-dir>` to use an existing Maven project as the source. |
| `mewl generate order-api.mewl --dry-run --json` | Preview file creations and updates without writing project files or running Maven. Run `mewl install` first when the required dependency models are missing. Omit `--json` for text output. |
| `mewl generate --output projects --project api --project worker=jobs/worker` | Generate the initialized projects under a shared directory. |
| `mewl validate ./apps --json` | Recursively validate applications. JSON lists each file and its diagnostics under `applications`. |
| `mewl generate ./apps --dry-run --json` | Preview every application's in-place generation. Omit `--dry-run --json` to apply the batch. |
| `mewl check ./apps --json` | Run each project's own check policy. JSON lists each report or error under `projects`. |
| `mewl generate tests --file orders.tests.mewl --postman` | Experimental. Start a separate MUnit definition from existing flows or generate suites from its cases. Omit `--postman` to generate MUnit only. [MUnit guide](munit.md) |
| `mewl sync-properties order-api.mewl` | Add missing property references as blank keys in `common.yaml`. Review the file after synchronization. |

Folder commands include the selected folder and nested projects. They skip hidden directories, `target`, `node_modules`, tests, file-entry fragments, and reverse snapshots. Keep one application source per project directory for generation and checks. A generation planning failure prevents the batch from writing project files. Checks continue through all projects and use each project's local policy.

## Manage dependencies and models

Run `mewl connectors [name]` to see the connector versions already cached under `MEWL_HOME`. Add `--json` for automation. A selected entry is the active model for its namespace prefix. Check exact coordinates before adding or upgrading a dependency.

| Command | When to use it |
| --- | --- |
| `mewl upgrade connectors [name]` | Find the newest stable release of each connector known to the model cache or saved nicknames. Select the cached model or download and load it. Existing app coordinates and nickname pins retain their exact versions. |
| `mewl search amazon s3` | Find Mule 4 connectors and modules in public Anypoint Exchange. Copy a pinned coordinate into `dependencies` or save it with `mewl remember`. |
| `mewl resolve salesforce` | Print an exact Maven coordinate using a saved nickname or an unambiguous cached connector. Use `mewl resolve salesforce:12.1.3` to request a specific version. Resolution is offline. |
| `mewl install http:1.10.3,vm --file order-api.mewl` | Add or update connector pins, resolve dependencies, and update the POM after successful resolution. Omit `--file` to use the current application. |
| `mewl install order-api.mewl` | Download declared dependencies, cache connector models, and sync the project’s `pom.xml` for Maven and IDE imports. Use `--stdin` with the logical input path to cache models from a draft without writing a POM. |
| `mewl install --project .` | Resolve dependencies directly from an existing Maven POM and record its connector models. |
| `mewl install --cache-only http:1.12.3` | Reuse an exact connector model from SQLite or fetch it when missing. This command works without an application file. |
| `mewl syntax on_error` | Read the bundled example for flow and Try error handlers. Run `mewl syntax` for the whole authoring guide. |
| `mewl model --file order-api.mewl --module http --search listener` | List matching components. Use `--role config` to filter by role or `--component http:listener` to get one component’s metadata. |
| `mewl model --file salesforce-sapi.mewl --component salesforce:sfdc-config --child salesforce:basic-connection --parameters` | Read the parameters for a nested connection in its parent context. Repeat `--child` for a deeper path. Use `--parameters` with any `--component` for just its parameter metadata. |
| `mewl model --file order-api.mewl` | List the built-in and project connector modules. Add `--full` to export the recursive JSON registry for tooling. Use `--full` with `--component` for recursive details on one component. |
| `mewl inspect connector.jar --cache .mewl/cache` | Inspect a local connector JAR and write its scan report to a cache directory. |
| `mewl remember my-http org.mule.connectors:mule-http-connector:1.10.3` | Save or update a nickname for a pinned Maven coordinate in the local cache. |
| `mewl nicknames --json` | List saved nicknames and their Maven coordinates. Omit `--json` for text output. |
| `mewl forget my-http` | Remove a saved nickname. |

Upgrades check the public Maven version lists, with Exchange search as a fallback. Upgrade each application separately with `mewl install <nickname>:<version>`, then run `mewl validate ./apps` to validate them together. Update a saved alias with `mewl remember`.

A connector name uses a saved nickname or an installed model when available. For a first install of a built-in connector name, Mewl looks up a stable release and records the exact coordinate. Pass an explicit version to choose a different release.

Search uses the public Exchange Graph API and requires internet access. Run `mewl search` to browse, `mewl search salesforce --limit 5 --offset 5` to view another page, or add `--json` for the same connector results as a JSON array. Results include Maven coordinates, Exchange links, and the minimum Mule version when available. Choose a version compatible with your project before adding it. [Exchange Graph API documentation](https://docs.mulesoft.com/exchange/to-search-with-graph-api)

Successful shorthand generation records the hashes of managed XML in `target/mewl-generated-xml.json`. Later previews and generation flag edits that would be overwritten. Reconcile the `.mewl` source first. Use `--allow-xml-drift` when you intend to replace the edits. The first generation establishes the baseline.

## Export, restore, and maintain

Use `mewl update` with a standalone CLI from GitHub Releases. Mewl checks the latest stable version, verifies the platform archive’s SHA-256, and runs the staged binary to confirm its version before replacing the installed copy. Use `mewl update --check` to check for a newer release without replacing the executable. On Windows, the previous executable is kept as a backup.

For a managed installation, use its original installer. For Homebrew run `brew upgrade mewl`. For WinGet run `winget upgrade --id SravanNerella.Mewl --exact` once Mewl is available in the catalog. For Cargo, reinstall from an updated source checkout. Update the VS Code extension to refresh its bundled CLI.

| Command | When to use it |
| --- | --- |
| `mewl update [--check]` | Update the standalone CLI to the latest stable GitHub release or check its availability. |
| `mewl reverse . --output snapshots/backup.mewl` | Create a structural snapshot of an existing project and export its assets alongside the snapshot. |
| `mewl restore . snapshots/backup.mewl --output restored` | Restore the snapshot against its original, unchanged project. Run `mewl install --project .` first and use a new output directory. |
| `mewl uninstall [binary]` | Remove the running prebuilt binary or the specified older binary. Use `cargo uninstall mewl` for a Cargo install. |
| `mewl help <command>` | Print usage, supported flags, and accepted values for the installed version. |
