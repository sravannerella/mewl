---
name: mewl
description: Author, import, validate, and generate MuleSoft Mule applications and API-led projects using Mewl shorthand YAML and the Mewl CLI. Use when planning Experience, Process, and System APIs, working with .mewl files, changing Mule flows or APIKit routing, looking up pinned connector models, or syncing existing Mule XML into Mewl.
---

# Mewl

Use the project’s `.mewl` file as the source for the Mule XML files it manages. Mewl resolves connector metadata, validates the shorthand, and generates XML deterministically.

## Local documentation

Start with the reference that matches the task. The CLI bundles these guides with the installed skill so agents can read them locally.

| Task | Read |
| --- | --- |
| Author or fix shorthand YAML, DataWeave, or flow wiring | [Authoring guide](../../docs/authoring.md) and [syntax examples](../../docs/syntax.md) |
| Scaffold, install dependencies, validate, or generate | [CLI reference](../../docs/cli.md) and [workflow recipes](references/workflows.md) |
| Build or modify an HTTP API | [API-led architecture](references/api-led-architecture.md), [application practices](../../docs/application-checks.md), and [project checks and defaults](../../docs/project-checks.md) |
| Implement health and readiness | [Dependency probe workflow](references/workflows.md#implement-dependency-readiness) |
| Configure APIKit error handling | [Reusable APIKit handler and DataWeave](../../docs/apikit-errors.md) |
| Check an API contract | [API governance rules](../../docs/check-practices.md) and [project rule setup](../../docs/project-checks.md#add-project-rules) |
| Generate MUnit tests when requested | [MUnit guide](../../docs/munit.md) |

Use the bundled examples and the installed connector model for implementation details. Consult vendor documentation when the required metadata is missing locally.

## Choose the scope before implementing

- **One application.** If the request targets a particular Mule app, flow, endpoint, or API layer, work in that application's project. Use `mewl . --name <name>` when it needs a new directory.
- **Full API-led project from scratch.** Create at least three separately deployable Mule applications, one Experience API, one Process API, and one System API. Use repeated `mewl . --project` arguments to initialize their directories. Establish contracts and delegate each layer to a separate sub-agent as soon as the boundaries are clear. Follow the [API-led project workflow](references/api-led-architecture.md).
- Ask whether the user wants one application or the full project when the request is ambiguous and the answer would change what gets built. Follow explicit scope and reuse existing layers where the user asks to extend them.

## Check the application and its name

1. Before initialization, inspect the target directory for application `.mewl` files, a Mule `pom.xml`, `mule-artifact.json`, and existing Mule XML under `src/main/mule/`. A folder with only generic workspace files, Git metadata, or agent instructions is still a new application. If it already contains a Mule app, use its source name and Maven artifact ID unless the user asks to rename it.
2. For a new app, derive the name from the request and pass it explicitly with `mewl . --name`. For example, inside a folder named `Mule-test`, run `mewl . --name "Salesforce System API" -c --with-api OAS`. Use `salesforce-system-api` for the Mewl name, Maven artifact ID, main Mule XML, and API spec filename. Use **Salesforce System API** as the contract title. Check the generated paths before applying.
3. If the only Mule files are an unused starter named after the directory and the user asks for a new application, treat that as a naming mismatch. Inspect the starter first, then align its `.mewl` filename and `name`, main XML and entry flow names, and any APIKit config, dispatch names, and API resource paths. Keep one application definition. If there is existing app work beyond the starter, confirm the intended rename before changing its identity.

## Workflow

1. Start at each Mule application root. Read project guidance, including `Agent.md`, `AGENT.md`, and `AGENTS.md` when present. Inspect the `.mewl` file, the affected XML and resources, and the POM. Run `mewl --version` and use `mewl help <command>` for the installed version’s flags. If the CLI is missing, report the missing prerequisite before claiming validation or generation.
2. Initialize a new application with the name chosen above. For an XML-only application, run `mewl .` beside its POM to import supported XML. When a `.mewl` file already exists, `mewl .` reuses it. Compare affected XML for drift before editing. If a fresh import is needed for comparison, import a disposable copy with no `.mewl` file and reconcile the changes. Keep unrelated files outside the edit.
   For an HTTP API, including a single System API, follow the [APIKit contract-first workflow](references/api-led-architecture.md#build-an-http-api). A starter initialized with just `-c` has a health listener and configuration files. Add the API contract and router wiring before adding business endpoints.
3. Prefer an available Anypoint Exchange connector that supports the requested operation, including Stripe. Check the project’s pins and cache, then search Exchange before choosing `http:request`. Use HTTP only after confirming that no usable connector supports the operation. [Connector selection](references/workflows.md#choose-a-connector)
   Keep the project’s connector pins unless the request requires a change. Run `mewl connectors <name>` before choosing a new pin. Reuse a compatible cached version and query only the components you need with `mewl model`. Use the installed skill and `mewl syntax` locally. Consult the catalog only for missing or ambiguous metadata or when you must verify an explicitly requested latest release. [Connector version workflow](references/workflows.md#choose-a-connector-version)
   Add or change connector dependencies with `mewl install <connector>`. Pass `--file <project.mewl>` if needed, and use a version override when compatibility requires it.
4. Make all Mule component changes in the `.mewl` source. Never edit Mule XML directly. Import XML-only projects first and use `mewl generate` to write XML. Edit contracts, config, and external DataWeave under `.mewl/`.
5. Run `mewl validate <project.mewl> --json`, then `mewl generate <project.mewl> --dry-run --json`. Follow diagnostics to the source field and review the planned file changes. If Mewl reports XML drift, reconcile it before generating. Apply with `mewl generate <project.mewl>` from the project root, review the diff. Use `mewl validate` for application diagnostics and run `mewl check --json` when the project has an API contract or custom rules. Run Maven tests only when writing requested MUnit cases.

For a folder of applications, pass its path to `mewl validate <folder> --json`, `mewl generate <folder> --dry-run --json`, and `mewl check <folder> --json`. When the preview is correct, run `mewl generate <folder>` to write each project in its own directory.

## Authoring rules

- Use shorthand component keys. Core processors use bare names such as `logger` and `flow-ref`. Qualify connector components such as `http:listener` and `ee:dynamic-evaluate`. Use `files` to select paths under `src/main/mule` and keep shared configurations in `global.xml` when managed there.
- Use Try for connector-level recovery or error mapping. For other failures, use the flow's existing handler. For a policy shared by multiple flows, define a named global error handler and use `on_error_ref`. Use `on_error` for an inline handler on a flow or inside Try. Read `mewl syntax on_error` for the exact syntax. Use `routes` for Scatter-Gather and First Successful. A subflow has no source or local error handler.
- Use a single Transform Message per stage for independent variables. Combine successive Set Variable steps and variable-only transforms. When a flow reads several values together, group them in a DataWeave object such as `requestParams` with `page`, `pageSize`, and `sortField`. Keep separate steps for dependent outputs. Use meaningful names such as `soqlQuery` and `query-salesforce-records`, and set a short `display` when the generated Studio label needs more context. Keep literals and DataWeave of up to three lines of logic inline and use `.dwl` files for longer or reusable scripts. See `mewl syntax transform`.
- Read `.mewl/defaults.yaml` or run `mewl defaults` before choosing an API format, environment list, or response structure. Use the existing API contract for any published behavior. Keep shared runtime settings in `common.yaml` and environment-specific values in the corresponding files. For credentials, follow the [secret handling instructions](references/workflows.md#handle-secrets).
- Use the configured `logger` operation in `.mewl/defaults.yaml` when authoring new logs. Carry over its dependency, parameter mappings, and config reference. Verify the operation with `mewl model`. [Logger defaults](../../docs/project-checks.md#configure-a-starter-logger)
- A health endpoint for an app with required upstream dependencies must run a bounded, read-only probe on each request. A static starter transform reports process liveness only. Verify that the health dispatch reaches the probes and that probe failure yields HTTP 503 and `status: down`. [Dependency probe workflow](references/workflows.md#implement-dependency-readiness)
- Set root `api: true` when building an HTTP API. Use one HTTP listener entry flow per APIKit configuration and dispatch all that contract's routes through its router, including health. Run `mewl validate <project.mewl> --json` and require it to pass before generating. Follow the [APIKit workflow](references/api-led-architecture.md#build-an-http-api) and the bundled application practices.

Use the installed connector model for names, types, required fields, allowed children, and configuration references. Use project tests or runtime evidence for behavior that static validation cannot establish.

Create unit tests only when the user requests them, including MUnit suites, fixtures, mocks, and `.tests.mewl` files. Use static validation and existing checks as appropriate. Report runtime behavior that could not be verified.

## Experimental MUnit

When the user requests new MUnit tests, run `mewl generate tests` from the Mule project root to discover existing flows and create a separate `application.tests.mewl`. Add cases with explicit payload or HTTP status expectations, and mock external operations using test data. Rerun `mewl generate tests`, then run `mvn -f pom.mewl-tests.xml test`. Use `--postman` on generation when the user requests a collection for the same-app HTTP cases.
