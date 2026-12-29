# API-led Mule projects

Use the scope requested. A request to build a Salesforce System API is one application. A full API-led solution built from scratch has separate Experience, Process, and System applications. Confirm the scope before creating directories if the request leaves it unclear.

## Build an HTTP API

1. Start with the RAML or OpenAPI contract. Use the requested format or the existing contract. For a new contract with no requested format, read `api_format` from `mewl defaults`. If it is unset, use OAS and state that choice. Declare public methods, paths, input parameters, response schemas, and errors, including the required health endpoint. Apply the `response_structure` setting consistently in a new business contract and its DataWeave. The default is `envelope`. Use `payload` for a direct response or `custom` for a shape defined by the project contract. Preserve published contracts.
2. In a new application, use `mewl . --name "Salesforce System API" -c --with-api OAS` or choose `--with-api RAML`. Substitute the name from the request. If a source-only starter already exists, use the [application naming guidance](../SKILL.md#check-the-application-and-its-name). Add the contract to `.mewl/api/`, the pinned APIKit dependency, and the named APIKit config shown below. Review an existing contract before replacing it.
3. Set `api: true` in the root of the application source. Wire one HTTP listener to the APIKit router with the matching config reference. A listener on `/api/v1/*` pairs with an API base path of `/api/v1` and a contract resource of `/health`. Update the resolved listener path in `common.yaml` if it still points at a health-only path. Move the health logic behind APIKit and add a native dispatch flow per operation. The health implementation probes every required upstream system at request time. [Dependency probe workflow](workflows.md#implement-dependency-readiness) For example, `get:\health:salesforce-system-api-api` points to the health implementation. Use a plain or single-quoted YAML scalar for the flow name. For `GET /orders/{id}`, use `get:\orders\(id):salesforce-system-api-api`; the contract and explicit mappings retain `/orders/{id}`. Route business operations to flows under `implementation/`.
4. Before generation, trace every public operation from the contract through the listener, router, APIKit config, dispatch flow, and implementation. Check the specification and the listener's base path. Run `mewl validate --json` and then `mewl generate --dry-run --json`. Fix missing or duplicate APIKit entry points before applying the generated changes. A listener in an implementation flow bypasses APIKit and must be moved behind the entry flow.

Add this component under `configs.components`, adapting the name and resource path. Use `httpStatus` and `outboundHeaders` consistently in the listener's success and error responses. Reuse `APIKIT_ERROR_HANDLER` in `common/error.xml` for APIKit errors. [Reusable APIKit errors](../../../docs/apikit-errors.md)

```yaml
- apikit:config:
    name: salesforce-system-api-api
    api: api/salesforce-system-api.yaml
    outboundHeadersMapName: outboundHeaders
    httpStatusVarName: httpStatus
```

### Reuse contract definitions

Reuse the starter’s `apiErrorResponses` RAML trait or OpenAPI response components for the standard error envelope. Preserve the dedicated health responses.

- **RAML 1.0.** Declare reusable traits for pagination, sorting, and common error responses. Apply the relevant traits with `is` at the method level. Keep the shared error body in `types`. Keep operation-specific parameter constraints, success schemas, and additional statuses with the owning operation.
- **OpenAPI 3.** Define the shared query parameters under `components.parameters`, error responses under `components.responses`, and the error body under `components.schemas`. Reference them from the appropriate operations using `$ref`. Use named examples where a shared example is appropriate.
- Preserve existing method and path names, parameter names and constraints, HTTP statuses, media types, response bodies, and examples when extracting common definitions. Keep `_meta` on paginated or sorted responses and keep the dedicated health envelope separate from business errors. Check every reference and run the same contract and APIKit checks after the refactor.

For example, a RAML collection method can use `is: [paginated, sortable, clientErrors]`. In OpenAPI, reference `#/components/parameters/Page`, `#/components/parameters/SortBy`, and `#/components/responses/BadRequest` where those definitions apply. Keep resource-specific sort allowlists in the API definition and enforce them in the implementation.

### Salesforce System API example

For a request to retrieve opportunities, accounts, and leads, declare `GET /opportunities`, `GET /accounts`, and `GET /leads` along with `GET /health` under the API base path. If the user leaves the five fields up to you, state your choices and define them in both the projection and the response schema.

| Resource | Example fields |
| --- | --- |
| Opportunities | `Id`, `Name`, `StageName`, `CloseDate`, `Amount` |
| Accounts | `Id`, `Name`, `Type`, `Industry`, `BillingCity` |
| Leads | `Id`, `FirstName`, `LastName`, `Company`, `Status` |

Specify pagination and sorting in the contract and implement them in the Salesforce query. Validate page numbers and page sizes, enforce limits supported by the selected Salesforce pagination mechanism, allow only documented sort fields and directions, and use a stable tie-breaker such as `Id`. Use fixed object names and allowlisted SOQL identifiers. Return pagination or sorting details in `_meta`. Reuse a shared `salesforce:query` flow for the three projections. Confirm its operation and connection types against the pinned model.

For health, use a bounded read-only Salesforce probe, such as its server timestamp operation if exposed by the model. Use Mule's `now()` for the reported timestamp. When probe failures need to become a down result, catch them in a local Try. Use the flow-level or shared handler for business errors. Keep authentication placeholders and report when missing credentials prevent live verification.

## Experience API

- Own the consumer-facing RAML or OpenAPI contract. Define the channels, resource paths, inputs, pagination, response envelope, and client-facing errors.
- Validate requests at the boundary, apply the project's consumer authentication and authorization requirements, and translate downstream results into the consumer contract. Call the Process API for business operations.
- Keep transformations specific to the consumer here. Keep orchestration in the Process API and system connectors in the System API. Propagate the Mule event correlation ID and keep downstream implementation details out of client errors.

## Process API

- Own the contract for reusable business operations and the rules for validation, decision-making, orchestration, and aggregation. Expose operations that can serve more than one consumer.
- Call System APIs through their contracts. Specify call order, dependencies, timeouts, failure handling, and any required idempotency or compensation. Use parallel calls for independent work with defined partial-failure behavior.
- Keep channel-specific formatting in Experience and vendor-specific connector calls in System. Scope retries to eligible operations and preserve correlation across calls.

## System API

- Own the contract for a bounded system capability. Keep vendor authentication, connector configuration, queries, and vendor-specific error mapping in this application. Expose only the records and operations required by callers.
- Give callers a stable resource contract, predictable errors, and safe timeouts. Use read-only operations for readiness probes. Follow the project's secure configuration instructions and use placeholders when credentials are unavailable.
- Keep cross-system orchestration in Process. Use separate System API projects when the agreed design calls for distinct ownership, deployment, or access boundaries across systems.

## Plan and delegate

1. Record the project names, the direction of calls (Experience → Process → System), the owners of the API contracts, and which systems are in scope. Outline each cross-application request, response, error shape, security requirement, correlation ID, and deployment property. Agree on idempotency for operations that write data.
2. Initialize one directory per application. Each directory owns its own `.mewl` file, contract, application resources, and generated Mule XML and Maven POM.
3. As soon as the boundaries and contract drafts are clear, delegate Experience, Process, and System to separate sub-agents in parallel when the agent runner supports delegation. Give each agent a write scope limited to its application directory, the upstream and downstream contract drafts, property names and placeholders, and the instruction to create unit tests only when requested. Flag shared contract changes to the coordinating agent before applying them across directories. If sub-agents are unavailable, follow the same directory boundaries while implementing in dependency order.
4. Reconcile the cross-application contracts and verify caller URLs, methods, request and response fields, correlation IDs, and failure mappings. Use separate listener ports for concurrent local runs and environment-specific service URLs for deployment. Verify with Mewl validation, generation previews, and existing checks that can safely run in the available environment. Follow the [secret handling instructions](workflows.md#handle-secrets). Report any runtime paths blocked by missing credentials or unavailable systems.

## Batch initialization and generation

This example creates an OAS starter and environment configuration for three applications. Replace their starter API contracts with the agreed layer contracts before generating.

```sh
mewl . --output apps --with-config --with-api OAS --project orders-exp-api --project orders-prc-api --project orders-sys-api
```

Add connector dependencies to the application that uses them. Run `mewl install` and `mewl validate --json` in each application directory. When all apps validate, preview and then generate the projects from the parent directory.

```sh
mewl generate --output apps --project orders-exp-api --project orders-prc-api --project orders-sys-api --dry-run --json
mewl generate --output apps --project orders-exp-api --project orders-prc-api --project orders-sys-api
```

Each application follows the bundled practices from `mewl syntax application-checks`, including its own documented health endpoint. If the user asks for MUnit tests, use a separate test definition in each application that needs them.
