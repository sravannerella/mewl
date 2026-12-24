# Mewl application checks

This policy applies to every Mule application authored in `.mewl`, including scheduler, batch, and FTP projects. It defines candidate rules for the application mode of `mewl check`. The Exchange rulesets cover the API contract separately. [API contract checks](check-practices.md)

For deterministic checks, read the `.mewl` source and the referenced DataWeave, API specifications, and Maven dependency metadata. Attach findings to the source file and node. For runtime behavior, use repeatable test evidence such as MUnit. Report **Skip** with the missing evidence when static analysis cannot establish the outcome. Missing expected source declarations are **Fail** when the relevant inputs are available.

| ID | Application check | Policy and evidence |
| --- | --- | --- |
| APP-01 | API specification available | Look for the API root under `src/main/resources/api/`. For a Mewl source-only project, also recognize the equivalent packaged resource under `resources/api/`. If the local root is absent, use the API specification dependency declared in `pom.xml`. Match the dependency to the APIKit configuration rather than treating an unrelated Maven dependency as evidence. Fail if neither source exists. If a declared artifact is unavailable, report its coordinate and the resolution gap. |
| APP-02 | APIKit wiring and endpoint coverage | Verify the HTTP Listener reaches an APIKit Router and resolves to the configuration that points to the selected RAML or OAS root. Compare every implemented HTTP method and path, including health, with the resolved contract. Resolve the listener base path, spec path templates, and APIKit dispatch convention or explicit mappings. Check that declared operations have implementation flows. |
| APP-03 | Mandatory health endpoint | Every application must expose and document `GET /api/v1/health`. The specification may express the same URL as a base path plus `/health`. The health JSON carries `status` (`up` or `down`), `message`, `correlationId`, and `timestamp`. Check the route and schema locally. Verify `up` and `down` behavior in a test, with HTTP 200 and 503 respectively as the proposed status convention. |
| APP-04 | Business response envelope | Business endpoint responses carry a boolean `status`, `timestamp`, `correlationId`, `message`, and `data`. Add `_meta` when pagination or sorting is applied. Check the schema in the API contract and verify representative success and failure responses in MUnit. The health endpoint uses its dedicated envelope. |
| APP-05 | Structured error data | An error response sets `status: false` and uses `data` for the error type, identifier, message, detailed description, and a client-safe representation of `error.errorMessage.payload`. Use test evidence to confirm the shape and protect credentials and sensitive upstream data. Treat sanitization as part of the mapping before the response is returned. |
| APP-06 | START and END logging | Every flow with a source has a START logger and terminal END coverage for both success and failure. Use the Mule event correlation ID and approved request/response fields or summaries. Redact sensitive data. Inspect obvious missing loggers statically and use tests for conditional or referenced paths and for one END event per execution. |
| APP-07 | Prefer one Transform for variable assignments | Flag consecutive independent Set Variables as an advisory and prefer a single Transform with named variables. Preserve sequential assignments when a later step reads or reassigns an earlier variable. A safe automated suggestion requires clear data dependencies. |
| APP-08 | Connector-specific shared flows | Put reusable connector-specific flows under `src/main/mule/common/`, such as `salesforce-common.xml` and `database-common.xml`. Verify placement and connector prefix where the connector calls can be traced. Review repeated operations for reuse. For Salesforce queries, prefer a shared operation with approved query templates and bound parameters. Use Dynamic Evaluate when the DataWeave script itself needs to vary. |
| APP-09 | Endpoint implementation files | Put endpoint implementations under `src/main/mule/implementation/` using `<method>-<endpoint>-impl.xml`, for example `implementation/get-customers-by-id-impl.xml` for `GET /customers/{id}`. Verify the implementation file through APIKit routing and flow references. The lower-case filename example illustrates a proposed normalization for nested paths and path parameters. |
| APP-10 | Global configurations | Put top-level connector, router, and property configurations in `global.xml`. Keep component-local configuration with the owning step. Check configuration placement in the Mewl `configs` and `files` declarations. |
| APP-11 | Secure properties dependency and references | When the application uses secrets, declare the Mule Secure Configuration Properties module dependency and configure the secure property source. Known credential fields must use `${secure::property.name}`. Check that declared references can be connected to the secure property source without exposing the values. Keep ordinary environment configuration in `common.yaml` where applicable. |
| APP-12 | Retry eligibility | Retry only operations whose idempotency is known, such as an ordinary GET or PUT. Review connector-specific operations for their actual side effects. Reuse of the HTTP method alone cannot establish the safety of a larger scope containing multiple operations. |
| APP-13 | Retry only approved failures | For eligible operations, retry request timeouts, rate limiting (HTTP 429), and service timeouts (including HTTP 504). HTTP 504 is the service-timeout exception for 5xx. Propagate other failures immediately, including 400, 401, 404, and other 5xx/internal server errors. An unconditional Until Successful around an operation that can emit both kinds of error does not meet the policy. Verify error classification and propagation using connector metadata and test evidence. |

Component labels remain optional. The response and logging rules use the Mule event correlation ID as their value source.

## Retry decision table

| Operation | Observed failure | Decision |
| --- | --- | --- |
| Idempotent | Request timeout or service timeout (including HTTP 504) | Bounded retry |
| Idempotent | HTTP 429 | Bounded retry |
| Idempotent | HTTP 400, 401, 404, other 5xx, or another error outside the allowlist | Propagate |
| Non-idempotent or idempotency unknown | Any failure | Propagate |

Test a successful retry and retry exhaustion. Test that the disallowed errors escape without a second attempt and that non-idempotent operations make a single attempt. Use bounded retry attempts and delay under the application's timeout budget.
