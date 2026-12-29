# Mewl CLI recipes

These examples use `order-api.mewl`. Substitute the real project file and connector names. The commands run from the Mule project root.

## Choose a connector

1. Inspect the application’s dependencies and run `mewl connectors <name> --json` to look for a compatible cached connector. Check its model for the specific operation and authentication options.
2. If it is missing locally, run `mewl search <service> --json` for public Exchange assets and check the organization’s Exchange for private assets when you have access. A cache miss or public search miss does not establish that an organization’s connector is unavailable.
3. Prefer the Exchange connector when it supports the operation. For Stripe, inspect the Stripe connector model before designing an HTTP call. Install a compatible pinned coordinate with `mewl install <group:artifact:version>` and inspect the operation with `mewl model`.
4. Use `http:request` for an integration only when Exchange has no usable connector for the operation. If access or operation support is unknown, report what you could verify before choosing a fallback.

## Choose a connector version

1. Inspect the existing `.mewl` file or POM. Keep compatible project pins unless the user asks for a different version. Run `mewl connectors <name> --json` to see exact cached coordinates before adding or changing a dependency. A saved nickname can be resolved with `mewl resolve <nickname>`. The connector inventory confirms whether its model is cached.
2. For a new dependency without a requested version, use a saved compatible pin with a cached model or select the newest compatible stable version already cached for that artifact. Use the exact coordinate the user requests when specified. The inventory covers the local cache. Its selected marker identifies the active model, which may be older than another cached version.
3. When the user explicitly asks for the latest published release and the cache cannot establish that version, verify the full stable release and runtime compatibility using `mewl search` and the vendor's release notes as needed. If that exact version is already cached, reuse it. Install only missing models and leave unrelated pins and global nicknames as they are.

Use the local skill, model queries, and `mewl syntax` for authoring guidance. Look up vendor documentation only for metadata that is missing locally or for release verification. If a version cannot be confirmed, report the gap and retain any existing pin.

## Inspect a connector before authoring

Try these local model queries first. Run `mewl install order-api.mewl` if a needed connector model is missing or its pin changed.

```sh
mewl model --file order-api.mewl --module http --search listener
mewl model --file order-api.mewl --module http --role config
mewl model --file order-api.mewl --component http:listener-config --child http:listener-connection --parameters
mewl syntax on_error
mewl syntax routers
mewl syntax transform
```

Use `--module` with `--search` or `--role` to find a component. Then use `--component` for one qualified name. Repeat `--child` to follow a nested path. Use `--parameters` when you only need fields. Reserve `model --full` for tools that consume the full registry. If the JAR requires credentials, use the documentation for research and report that the model still needs installation. Use `mewl nicknames --json` to see saved mappings.

## Create or update an application

```sh
mewl . --name order-api --with-config --with-api RAML
mewl install order-api.mewl
mewl validate order-api.mewl --json
mewl generate order-api.mewl --dry-run --json
mewl generate order-api.mewl
```

Use `--with-api OAS` for an OpenAPI starter. In an existing Mule project, use `mewl . --with-config --with-deps secure-properties:1.3.1` to add environment files and a dependency declaration while preserving existing values. Choose a compatible pinned version for the project. Run `mewl syntax environment-config` for configuration syntax. Initialization creates source files and supporting resources. Generation applies the resulting POM and XML changes.

For an HTTP API, follow the [APIKit contract-first workflow](api-led-architecture.md#build-an-http-api). For APIKit dispatch, read `mewl syntax apikit` and inspect the actual contract before naming or mapping implementation flows. Look under `src/main/resources/api/` or `.mewl/api/` for the RAML or OAS root. If it is supplied by Maven, resolve the specification dependency identified by the APIKit config. Use `implementation/<method>-<endpoint>-impl.xml` for endpoint implementation and `common/<connector>-common.xml` for connector-specific reuse where applicable. For related Salesforce queries, pass a trusted SOQL template through `vars.soqlQuery` to a shared `salesforce:query` flow. Qualify connector components and inspect their model before supplying connector-specific parameters.

## Implement dependency readiness

1. Identify the upstream APIs and systems the application needs to serve requests. Trace `GET /api/v1/health` through APIKit to the implementation flow. Replace the starter's static liveness result when any upstream dependency is required.
2. On each health request, run one bounded, read-only operation against each required dependency using the same configuration and credentials as the business flows. Prefer a supported connector operation such as Salesforce Get Server Timestamp or a database `SELECT 1`. For an HTTP-only upstream, use its published health endpoint or a lightweight read-only GET. Apply a timeout and check the result against the upstream readiness contract.
3. For one dependency, run the probe in a Try scope. For multiple independent dependencies, use Scatter-Gather with bounded routes. Translate connection failures, timeouts, authorization failures, and an upstream down result into a local down result. Return HTTP 200 and `status: up` only when all required probes succeed. Otherwise return HTTP 503 and `status: down`.
4. Build the public payload from the probe results. Include `status`, a safe `message`, Mule's `correlationId`, and a `timestamp` produced with `now()`. Keep upstream error bodies and credentials out of the health response.
5. Before declaring readiness complete, trace both the success and failure paths and run `mewl validate`. Where the requested work includes runtime verification, verify both an available and an unavailable dependency. If credentials or endpoints are missing, report which live probe remains unverified.

## Handle secrets

1. Read the applicable project and user instructions for credential sources and deployment. Use only values and secret providers explicitly authorized for the environment and operation. If a credential or its approved source is unknown, continue with placeholders.
2. Keep credential fields wired to `${secure::property.name}`. Declare the compatible, pinned Mule Secure Configuration Properties module and configure the appropriate secure file or approved provider. Preserve existing encrypted entries. In generated examples, use blank values or clearly marked placeholders for missing values. Supply `mule.key` through the approved deployment settings or secret store.
3. Keep secret values out of `.mewl`, API examples, ordinary YAML files, source control, logs, command arguments, and sub-agent handoffs. Give each sub-agent property names and provider instructions. If credentials are absent, report the required property names and which runtime checks remained unverified.

## Verify each application

| Layer | What to verify |
| --- | --- |
| Mewl source | Run `mewl validate order-api.mewl --json` for structure and connector-model diagnostics. |
| API contract | If the project has an API contract or custom API or application rules, run `mewl check --json` for per-rule Pass, Fail, and Skip results. |
| Mule execution | Review route dispatch, response mapping, property resolution, logs, and retries with the application checklist. Run Maven tests only when writing requested MUnit cases. |

Follow the project’s `AGENTS.md`, any existing project policy, and the bundled practices from `mewl syntax application-checks`. In particular:

- Every application, including scheduler and batch apps, needs the documented health endpoint. Use bounded read-only Scatter-Gather probes when health depends on multiple upstream connectors. Return safe summaries with status, message, correlation ID, and the Mule timestamp.
- Add START and END logging to source flows, including failure coverage. Redact secrets and sensitive payload fields. Use the documented success and error envelopes for business endpoints.
- Retry only operations with known idempotency, and only for request timeouts, rate limiting, or service timeouts such as HTTP 504. Propagate other failures. Verify retry behavior with the relevant connector error types and tests.
