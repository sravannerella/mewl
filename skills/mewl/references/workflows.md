# Mewl CLI recipes

These examples use `order-api.mewl`. Substitute the real project file and connector names. The commands run from the Mule project root.

## Inspect a connector before authoring

To discover a connector, run `mewl search amazon s3 --json`. Choose a compatible pinned coordinate from Exchange and add it to `dependencies`. A project that already uses the connector should keep its pinned version unless the task calls for an upgrade.

```sh
mewl install order-api.mewl
mewl model --file order-api.mewl --module http --search listener
mewl model --file order-api.mewl --module http --role config
mewl model --file order-api.mewl --component http:listener-config --child http:listener-connection --parameters
mewl syntax on_error
mewl syntax routers
mewl syntax transform
```

Use `--module` with `--search` or `--role` to find a component. Then use `--component` for one qualified name. Repeat `--child` to follow a nested path. Use `--parameters` when you only need fields. If a connector is unresolved, check its Maven coordinate or saved nickname and rerun `install`. Use `mewl nicknames --json` to see saved mappings. Avoid parsing the entire model when a targeted query is available.

## Create or update an application

```sh
mewl . --name order-api --with-config --with-api RAML
mewl install order-api.mewl
mewl validate order-api.mewl --json
mewl generate order-api.mewl
```

Use `--with-api OAS` for an OpenAPI starter. In an existing Mule project, use `mewl . --with-config --with-deps secure-properties:1.3.1` to add environment files and a dependency declaration while preserving existing values. Choose a compatible pinned version for the project. Run `mewl syntax environment-config` for configuration syntax. Initialization creates source files and supporting resources. Generation applies the resulting POM and XML changes.

For APIKit dispatch, read `mewl syntax apikit` and inspect the actual contract before naming or mapping implementation flows. Look under `src/main/resources/api/` or `resources/api/` for the RAML or OAS root. If it is supplied by Maven, resolve the specification dependency identified by the APIKit config. Use `implementation/<method>-<endpoint>-impl.xml` for endpoint implementation and `common/<connector>-common.xml` for connector-specific reuse where applicable. For related Salesforce queries, pass a trusted SOQL template through `vars.salesforceQuery` to a shared `salesforce:query` flow. Qualify connector components and inspect their model before supplying connector-specific parameters.

## Verify the three layers

| Layer | What to verify |
| --- | --- |
| Mewl source | Run `mewl validate order-api.mewl --json` for structure and connector-model diagnostics. |
| API contract | If the project has an API rules policy, run `mewl check --file api-checks.yaml --json` for per-rule Pass, Fail, and Skip results. |
| Mule execution | Run the project’s Maven and MUnit checks where available. Review route dispatch, response mapping, property resolution, logs, and retries using test evidence. |

Use the full application policy from the project’s `AGENT.md` or from `docs/application-checks.md` in the Mewl repository. In particular:

- Every application, including scheduler and batch apps, needs the documented health endpoint. Use bounded read-only Scatter-Gather probes when health depends on multiple upstream connectors. Return safe summaries with status, message, correlation ID, and the Mule timestamp.
- Add START and END logging to source flows, including failure coverage. Redact secrets and sensitive payload fields. Use the documented success and error envelopes for business endpoints.
- Retry only operations with known idempotency, and only for request timeouts, rate limiting, or service timeouts such as HTTP 504. Propagate other failures. Verify retry behavior with the relevant connector error types and tests.
