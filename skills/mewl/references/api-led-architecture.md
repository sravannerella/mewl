# API-led Mule projects

Use this workflow for a full API-led solution built from scratch. A request for one endpoint, one application, or one API layer stays within that application's scope. Confirm the scope before creating directories if the request leaves it unclear.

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

Each application follows the [Mewl application practices](https://github.com/sravannerella/mule-rusty/blob/main/docs/application-checks.md), including its own documented health endpoint. If the user asks for MUnit tests, use a separate test definition in each application that needs them.
