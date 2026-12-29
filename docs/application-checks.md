# Mewl application checks

This policy applies to every Mule application authored in `.mewl`, including scheduler, batch, and FTP projects. It defines candidate rules for the planned application mode of `mewl check`. Agents should follow these rules when authoring code. The Exchange rulesets cover the API contract separately. See `mewl help check` for the contract checks.

For deterministic checks, read the `.mewl` source and the referenced DataWeave, API specifications, and Maven dependency metadata. Attach findings to the source file and node. For runtime behavior, use repeatable test evidence such as MUnit. Report **Skip** with the missing evidence when static analysis cannot establish the outcome. Missing expected source declarations are **Fail** when the relevant inputs are available.

Use existing test evidence where available. Create unit tests only when the user requests them.

| ID | Application check | Policy and evidence |
| --- | --- | --- |
| APP-01 | API specification available | Look for the API root under `src/main/resources/api/`. For a Mewl source-only project, also recognize the equivalent packaged resource under `.mewl/api/`. If the local root is absent, use the API specification dependency declared in `pom.xml`. Match the dependency to the APIKit configuration rather than treating an unrelated Maven dependency as evidence. Fail if neither source exists. If a declared artifact is unavailable, report its coordinate and the resolution gap. |
| APP-02 | APIKit wiring and endpoint coverage | Declare `api: true` for an HTTP API. Use one HTTP listener per APIKit configuration. Route each operation, including health, through that listener and its router to a native dispatch flow or explicit mapping. Keep additional listeners for distinct endpoints on non-overlapping routes. Run `mewl validate --json` before generation. |
| APP-03 | Mandatory health endpoint | Every application must expose and document `GET /api/v1/health`. The specification may express the same URL as a base path plus `/health`. For an app with required upstream systems, run a bounded, read-only probe of each on every health request. A static response only shows liveness. The health JSON carries `status` (`up` or `down`), `message`, `correlationId`, and `timestamp` from Mule DataWeave `now()`. Use external probe values only to assess connectivity. Check the route and schema locally. Verify `up` and `down` behavior in a test, with HTTP 200 when all required probes succeed and HTTP 503 when any probe fails, times out, or reports down. |
| APP-04 | Business response structure | Match the published API contract. When authoring a new contract, the default envelope carries a boolean `status`, `timestamp`, `correlationId`, `message`, and `data`. Add `_meta` when pagination or sorting applies to the envelope. Use `response_structure` in `.mewl/defaults.yaml` to choose another authoring default. The health endpoint uses its dedicated envelope. |
| APP-05 | Structured error data | For the default envelope, set `status: false` and put `errorType`, `errorIdentifier`, `errorMessage` from `error.description`, `detailedMessage` from `error.detailedDescription`, and a client-safe `errorPayload` from `error.errorMessage.payload` under `data`. For other contracts, map errors to their declared schema. Sanitize credentials and sensitive upstream data in either form. |
| APP-06 | START and END logging | Every flow with a source has a START logger and terminal END coverage for both success and failure. Use the Mule event correlation ID and approved request/response fields or summaries. Redact sensitive data. Inspect obvious missing loggers statically and use tests for conditional or referenced paths and for one END event per execution. |
| APP-07 | Group independent variable assignments | Use one Transform Message for all independent assignments in a processing stage. Replace runs of Set Variable and adjacent variable-only transforms. Use one object variable for related values accessed together, and give each variable a meaningful name. Preserve separate steps when one output reads another or when the event, error handling, or metadata would change. |
| APP-08 | Connector-specific shared flows | Put reusable connector-specific flows under `src/main/mule/common/`, such as `salesforce-common.xml` and `database-common.xml`. Verify placement and connector prefix where the connector calls can be traced. Review repeated operations for reuse. For Salesforce queries that differ only in SOQL, set `vars.soqlQuery` at the caller and run a single shared `salesforce:query` with a `#[vars.soqlQuery]` query child. Use approved templates and bound values where supported. Use Dynamic Evaluate only when the script itself varies. |
| APP-09 | Endpoint implementation files | Put endpoint implementations under `src/main/mule/implementation/` using `<method>-<endpoint>-impl.xml`, for example `implementation/get-customers-by-id-impl.xml` for `GET /customers/{id}`. Verify the implementation file through APIKit routing and flow references. The lower-case filename example illustrates a proposed normalization for nested paths and path parameters. |
| APP-10 | Global configurations | Put top-level connector, router, and property configurations in `global.xml`. Keep component-local configuration with the owning step. Check configuration placement in the Mewl `configs` and `files` declarations. |
| APP-11 | Secure properties dependency and references | When the application uses secrets, declare the Mule Secure Configuration Properties module dependency and configure the secure property source. Known credential fields must use `${secure::property.name}`. Check that declared references can be connected to the secure property source without exposing the values. Keep ordinary environment configuration in `common.yaml` where applicable. |
| APP-12 | Retry eligibility | Retry only operations whose idempotency is known, such as an ordinary GET or PUT. Review connector-specific operations for their actual side effects. Reuse of the HTTP method alone cannot establish the safety of a larger scope containing multiple operations. |
| APP-13 | Retry only approved failures | For eligible operations, retry request timeouts, rate limiting (HTTP 429), and service timeouts (including HTTP 504). HTTP 504 is the service-timeout exception for 5xx. Propagate other failures immediately, including 400, 401, 404, and other 5xx/internal server errors. An unconditional Until Successful around an operation that can emit both kinds of error does not meet the policy. Verify error classification and propagation using connector metadata and test evidence. |
| APP-14 | Read-only parallel health probes | When readiness depends on multiple connectors, use Scatter-Gather with one bounded, read-only probe per required dependency. Use safe operations such as a read-only GET, Salesforce server timestamp, or a database `SELECT 1`. Catch each route’s errors and return a small up/down result without exposing upstream payloads. Report overall `down` and HTTP 503 when any required probe fails. Validate route structure locally and use MUnit to exercise success, failure, and timeout. |

Component labels remain optional. The response and logging rules use the Mule event correlation ID as their value source.

## Contract reuse

Use RAML traits for shared pagination, sorting, and error response behavior, and shared RAML types for response bodies. In OpenAPI, reuse `components.parameters`, `components.responses`, and `components.schemas` with `$ref`. When extracting shared definitions, preserve each operation's status codes, media types, response shapes, and parameter constraints. Validate the resolved contract and verify APIKit still dispatches every method and path.

When required upstream systems exist, trace the health operation to an actual probe before accepting the implementation. A static starter response can establish process liveness. A readiness response must depend on a bounded read-only call to each required dependency and return HTTP 503 with `status: down` on failure or timeout. [Runnable parallel probe example](../sample/multi-probe/health-probes.mewl)

## Choose the error handler scope

Use a Try scope around a connector call when that call needs specific recovery or translation. Continue only when the flow has a valid fallback, such as an explicit down result from a readiness probe. Use the flow's existing error handler for other failures. If multiple flows need the same handler, define it once in global configuration and reference it with `on_error_ref`. Place specific handlers before a catch-all and keep the response envelope and failure logging in the layer that owns them.

## What to verify at each stage

| Stage | Evidence |
| --- | --- |
| `mewl validate` | Component placement, known literal types, resource paths, and APIKit dispatch for contracts Mewl can inspect. Mewl reads local RAML and OAS definitions and explicit flow mappings. A Maven contract can be inspected when a literal `resource::...:zip:...` reference resolves from the local Maven repository. Included resources and unresolved references can limit static coverage. |
| `mewl generate --dry-run --json` | Review which XML, POM, and resources would change and check for edits to managed XML. |
| `mewl check --file .mewl/api-checks.yaml` | Check the API contract against governance rules and run project-defined API endpoint and Mule flow rules. |
| Maven and MUnit | Exercise APIKit dispatch, DataWeave outputs, property resolution, correlation IDs, failure logging, timeouts, and retry behavior. |

Keep the listener and router in a small entry flow and put business work in endpoint implementation flows. Use connector-specific shared flows for reusable operations. Keep values that vary by environment in property files and load credentials through Secure Configuration Properties. Log safe summaries and the event correlation ID. Use bounded, read-only checks for readiness. Keep retry rules tied to a specific idempotent action and verify that disallowed failures produce a single attempt.

## DataWeave authoring

Keep literals and DataWeave expressions with up to three lines of logic inline. Use external `.dwl` files for longer or shared scripts. Use action-oriented flow names and give Flow Reference and Transform Message steps short labels that describe their purpose.

## Retry decision table

| Operation | Observed failure | Decision |
| --- | --- | --- |
| Idempotent | Request timeout or service timeout (including HTTP 504) | Bounded retry |
| Idempotent | HTTP 429 | Bounded retry |
| Idempotent | HTTP 400, 401, 404, other 5xx, or another error outside the allowlist | Propagate |
| Non-idempotent or idempotency unknown | Any failure | Propagate |

Use existing or requested test coverage to verify a successful retry, retry exhaustion, and that disallowed errors and non-idempotent operations make a single attempt. Use bounded retry attempts and delay under the application's timeout budget.
