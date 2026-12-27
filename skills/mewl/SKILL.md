---
name: mewl
description: Author, import, validate, and generate MuleSoft Mule applications and API-led projects using Mewl shorthand YAML and the Mewl CLI. Use when planning Experience, Process, and System APIs, working with .mewl files, changing Mule flows or APIKit routing, looking up pinned connector models, or syncing existing Mule XML into Mewl.
---

# Mewl

Use the project’s `.mewl` file as the source for the Mule XML files it manages. Mewl resolves connector metadata, validates the shorthand, and generates XML deterministically.

## Choose the scope before implementing

- **One application.** If the request targets a particular Mule app, flow, endpoint, or API layer, work in that application's project. Use `mewl . --name <name>` when it needs a new directory.
- **Full API-led project from scratch.** Create at least three separately deployable Mule applications, one Experience API, one Process API, and one System API. Use repeated `mewl . --project` arguments to initialize their directories. Establish contracts and delegate each layer to a separate sub-agent as soon as the boundaries are clear. Follow the [API-led project workflow](references/api-led-architecture.md).
- Ask whether the user wants one application or the full project when the request is ambiguous and the answer would change what gets built. Follow explicit scope and reuse existing layers where the user asks to extend them.

## Workflow

1. Start at each Mule application root. Read project guidance, including `Agent.md`, `AGENT.md`, and `AGENTS.md` when present. Inspect the `.mewl` file, the affected XML and resources, and the POM. Run `mewl --version` and use `mewl help <command>` for the installed version’s flags. If the CLI is missing, report the missing prerequisite before claiming validation or generation.
2. For a new project, run `mewl . --name order-api`. For an XML-only project, run `mewl .` beside its POM to import supported XML. When a `.mewl` file already exists, `mewl .` reuses it. Compare affected XML for drift before editing. If a fresh import is needed for comparison, import a disposable copy with no `.mewl` file and reconcile the changes. Keep unrelated files outside the edit.
   For an HTTP API, including a single System API, follow the [APIKit contract-first workflow](references/api-led-architecture.md#build-an-http-api). A starter initialized with just `-c` has a health listener and configuration files. Add the API contract and router wiring before adding business endpoints.
3. Follow the [connector version workflow](references/workflows.md#choose-a-connector-version). Keep the project’s existing pin, then use `mewl resolve <connector>` for a saved nickname or cached version. An explicit version takes precedence. A request for “latest” calls for checking the official release documentation and updating the project’s exact pin. Start with MuleSoft’s GitHub connector docs when Anypoint credentials are unavailable. Inspect the local model before installing. Run `mewl install <project.mewl>` for missing or changed models, then query only the component and nested fields you need.
4. Edit the `.mewl` file for structural changes. A small change can be made directly in XML if the task calls for it. Mirror direct changes to managed XML in its `.mewl` source before regenerating. Edit an external `.dwl` file directly when its location and wiring stay the same.
5. Run `mewl validate <project.mewl> --json`, then `mewl generate <project.mewl> --dry-run --json`. Follow diagnostics to the source field and review the planned file changes. If Mewl reports XML drift, reconcile it before generating. Apply with `mewl generate <project.mewl>` from the project root, review the diff, and run the relevant project tests.

## Authoring rules

- Use shorthand component keys. Core processors use bare names such as `logger` and `flow-ref`. Qualify connector components such as `http:listener` and `ee:dynamic-evaluate`. Use `files` to select paths under `src/main/mule` and keep shared configurations in `global.xml` when managed there.
- Use Try for connector-level recovery or error mapping. For other failures, use the flow's existing handler. For a policy shared by multiple flows, define a named global error handler and use `on_error_ref`. Use `on_error` for an inline handler on a flow or inside Try. Read `mewl syntax on_error` for the exact syntax. Use `routes` for Scatter-Gather and First Successful. A subflow has no source or local error handler.
- Give each Transform payload, attributes output, and variable its own `.dwl` resource. Reference its path from the Transform mapping. Keep shared settings in `common.yaml` and environment-specific values in the appropriate dev, QA, or prod file. For credentials, follow the [secret handling instructions](references/workflows.md#handle-secrets).
- For HTTP changes, update the API contract and check that APIKit routes every implemented endpoint. Keep required health at `GET /api/v1/health`. Use the Mule event correlation ID and DataWeave `now()` for the health timestamp. Follow the project’s application rules for logging, error envelopes, retries, and health probes.

Use the installed connector model for names, types, required fields, allowed children, and configuration references. Use project tests or runtime evidence for behavior that static validation cannot establish.

Create unit tests only when the user requests them, including MUnit suites, fixtures, mocks, and `.tests.mewl` files. Use static validation and existing checks as appropriate. Report runtime behavior that could not be verified.

## Experimental MUnit

When the user requests new MUnit tests, run `mewl generate tests` from the Mule project root to discover existing flows and create a separate `application.tests.mewl`. Add cases with explicit payload or HTTP status expectations, and mock external operations using test data. Rerun `mewl generate tests`, then run `mvn -f pom.mewl-tests.xml test`. Use `--postman` on generation when the user requests a collection for the same-app HTTP cases.
