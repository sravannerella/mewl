# Set up project checks

## Start a new API

Create `.mewl/defaults.yaml` in the destination directory before initializing. These settings are optional.

```yaml
group_id: com.example.integration
environments: [dev, qa, prod]
default_environment: dev
api_format: oas
response_structure: envelope
```

Run `mewl defaults` to see the effective settings. `api_format` accepts `raml` or `oas`. An explicit `--with-api` overrides it. Omit it to initialize without an API contract. `response_structure` guides new endpoint authoring and accepts `envelope`, `payload`, or `custom`; apply the chosen shape in the contract and DataWeave. Choose an existing contract’s response shape when extending it.

```sh
mewl . --name order-api --with-config --with-api OAS
mewl install
mewl validate --json
mewl check --json
mewl generate --dry-run --json
```

For an existing project, run `mewl .` beside its POM. Mewl imports or reuses the application source, creates `.mewl/api-checks.yaml`, and stages referenced resources. If the project ignores all of `.mewl/`, narrow the ignore rule to `.mewl/cache/` so Git can track the authored files. Review the plan before applying it with `mewl generate`.

## Configure a starter logger

Set `logger` in `.mewl/defaults.yaml` before initializing a project. Use the exact Mule plugin coordinate from your Exchange and the qualified operation and parameter names shown by `mewl model`. The following names illustrate a JSON Logger asset published in an organization’s Exchange. Replace the group, artifact, version, component, and parameters with those of your asset.

```yaml
logger:
  dependency: your.exchange.group:json-logger:1.0.0
  component: json-logger:logger
  message_parameter: message
  level_parameter: priority
  parameters:
    config-ref: app-json-logger
  configs:
    - json-logger:config: { name: app-json-logger }
```

Mewl pins the dependency and uses the operation for the starter’s logs, including the APIKit error log. `message_parameter` defaults to `message`. Set `level_parameter` to forward the starter’s INFO and ERROR levels. If omitted, the operation uses its own default. Put shared operation attributes in `parameters` and any required global connector configurations in `configs`. Mewl writes those under `common/logger.xml`.

Run `mewl install` with Maven access to the configured asset, then `mewl validate` to check the operation, its fields, and any config reference. You can inspect an asset before initialization with `mewl install --cache-only <group:artifact:version>` and `mewl model --component <prefix:operation>`. The same settings support an organization’s custom logger. They apply when creating a starter. Existing authored flows retain their logger operations.

## Configure API governance

Edit `.mewl/api-checks.yaml` and commit it with the contract. `spec` is relative to the policy. For example, a contract at `.mewl/api/order-api.yaml` uses `spec: api/order-api.yaml`. Leave `spec: null` to discover a single local APIKit contract, or use `--spec <path>` to choose an entry file for one run.

```yaml
spec: api/order-api.yaml
rules:
  owasp-api-security:
    broken-object-level-authorization-use-guids: false
```

Omitted rules are enabled. A disabled or inapplicable rule is reported as **Skip**. Use `mewl check --file path/to/policy.yaml` for a different policy. The first run with enabled rules needs Node.js, npm, curl, and access to the public registries to set up the pinned rules. Subsequent runs use the cached evaluator and rules. See the full catalog for rule IDs, prerequisites, and CI exit codes. [API governance rules](check-practices.md)

## Apply Mule application practices

Run `mewl install` when dependency pins change, then run `mewl validate --json`. For HTTP API projects, set `api: true` in the application source to require APIKit wiring. The API starter sets it automatically. Validation checks connector fields, references, resource paths, APIKit routing, and overlapping listeners.

Use `mewl syntax application-checks` as the application review checklist. Review health behavior, response envelopes, logging, secure properties, and retry decisions against it. The checklist includes runtime practices that need review or MUnit evidence. Use project rules for statically checkable requirements. The generation preview shows which files would change. Run Maven tests when writing requested MUnit coverage. [Application practices and coverage](application-checks.md)


## Add project rules

Add `api_rules` for contract operations and `application_rules` for Mule flows in the same `.mewl/api-checks.yaml`. Keep the existing `rules` mapping to enable or disable individual Exchange rules. Set `exchange: false` to run only the project rules. For an application-only policy, omit `spec` and `api_rules`.

```yaml
spec: api/order-api.yaml
application: ../order-api.mewl
exchange: true

api_rules:
  - id: list-orders-rate-limit
    message: Document the HTTP 429 response for listing orders.
    path: /orders
    method: GET
    require_fields: [responses.429]

application_rules:
  - id: source-flow-logging
    message: Every source flow must include a Logger.
    has_source: true
    require_components: [logger]
  - id: no-http-in-order-mapping
    message: Keep outbound HTTP calls outside the order mapping flow.
    flow: map-order-response
    forbid_components: [http:request]
```

- **API operations.** Omit `path` or `method` to include all matching operations. Use `require_fields` and `forbid_fields` for dot-separated mapping fields on an operation. Quote path templates if YAML requires it, and use the contract path without the base URI. These rules inspect local definitions. They do not expand RAML traits, includes, OpenAPI references, or inherited settings.
- **Mule flows.** Omit `flow` to check all matching flows. Use `has_source: true` for entry flows and `has_source: false` for flows without a source. Required and forbidden component checks include nested steps and inline error handlers. They do not follow flow references or infer what a Logger logs. Omit `application` to discover the Mewl source. Explicit paths are relative to the policy.
- **Reporting.** Every rule has a unique `id` and a `message`. Set `enabled: false` to skip a rule. A selector with no matching operations or flows reports **Skip**. Failures include the matching endpoint or flow. Use `mewl check --json` in CI.

The project rule format covers field presence and component usage. Rules that need values, sequence or count checks, cross-file analysis, or runtime evidence require a different checker or MUnit coverage.
