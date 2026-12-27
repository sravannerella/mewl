# Mewl CLI recipes

These examples use `order-api.mewl`. Substitute the real project file and connector names. The commands run from the Mule project root.

## Choose a connector version

1. **An exact version was requested.** Use that version. `mewl resolve <nickname>:<version>` reuses the connector identity with the requested version. An exact `group:artifact:version` can go directly into `dependencies`. Check its runtime and Java requirements if they matter to the change.
2. **The request says “latest.”** Look up the newest stable release for the exact Mule 4 connector in its official release notes. Confirm the full published patch version and compatibility with the project. If the newest release requires a runtime or Java upgrade, report that dependency before changing the pin. Update the project declaration to the verified literal coordinate and check the generated POM. Preserve a saved global nickname unless the user also asks to change it.
3. **No version was requested.** Reuse the project’s pinned version from `.mewl` or the POM. For a new dependency, run `mewl resolve <connector>` to look up its saved nickname or cached model offline. A saved nickname takes precedence over the cache. If the local match is missing or ambiguous, look up the connector in the catalog or docs.

When Anypoint credentials are unavailable, use the [MuleSoft GitHub connector docs](https://github.com/mulesoft/docs-connectors). Open the connector’s version directory and read `antora.yml` for its Exchange group ID, asset ID, minimum runtime, and link to its release notes. A directory such as `12.1/` identifies a minor series. Follow the release-notes link or find the connector’s Maven installation page to confirm the exact patch release. If the docs give only a minor series, report the gap and retain any existing pin until the full version is confirmed. For public Exchange metadata, `mewl search amazon s3 --json` also works anonymously.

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

For an HTTP API, follow the [APIKit contract-first workflow](api-led-architecture.md#build-an-http-api). For APIKit dispatch, read `mewl syntax apikit` and inspect the actual contract before naming or mapping implementation flows. Look under `src/main/resources/api/` or `resources/api/` for the RAML or OAS root. If it is supplied by Maven, resolve the specification dependency identified by the APIKit config. Use `implementation/<method>-<endpoint>-impl.xml` for endpoint implementation and `common/<connector>-common.xml` for connector-specific reuse where applicable. For related Salesforce queries, pass a trusted SOQL template through `vars.salesforceQuery` to a shared `salesforce:query` flow. Qualify connector components and inspect their model before supplying connector-specific parameters.

## Handle secrets

1. Read the applicable project and user instructions for credential sources and deployment. Use only values and secret providers explicitly authorized for the environment and operation. If a credential or its approved source is unknown, continue with placeholders.
2. Keep credential fields wired to `${secure::property.name}`. Declare the compatible, pinned Mule Secure Configuration Properties module and configure the appropriate secure file or approved provider. Preserve existing encrypted entries. In generated examples, use blank values or clearly marked placeholders for missing values. Supply `mule.key` through the approved deployment settings or secret store.
3. Keep secret values out of `.mewl`, API examples, ordinary YAML files, source control, logs, command arguments, and sub-agent handoffs. Give each sub-agent property names and provider instructions. If credentials are absent, report the required property names and which runtime checks remained unverified.

## Verify each application

| Layer | What to verify |
| --- | --- |
| Mewl source | Run `mewl validate order-api.mewl --json` for structure and connector-model diagnostics. |
| API contract | If the project has an API rules policy, run `mewl check --file api-checks.yaml --json` for per-rule Pass, Fail, and Skip results. |
| Mule execution | Run existing Maven and MUnit checks where available and safe for the target environment. Review route dispatch, response mapping, property resolution, logs, and retries using available evidence. Create new unit tests only when requested. |

Follow the project’s `AGENTS.md`, any existing project policy, and the [Mewl application practices](https://github.com/sravannerella/mule-rusty/blob/main/docs/application-checks.md). In particular:

- Every application, including scheduler and batch apps, needs the documented health endpoint. Use bounded read-only Scatter-Gather probes when health depends on multiple upstream connectors. Return safe summaries with status, message, correlation ID, and the Mule timestamp.
- Add START and END logging to source flows, including failure coverage. Redact secrets and sensitive payload fields. Use the documented success and error envelopes for business endpoints.
- Retry only operations with known idempotency, and only for request timeouts, rate limiting, or service timeouts such as HTTP 504. Propagate other failures. Verify retry behavior with the relevant connector error types and tests.
