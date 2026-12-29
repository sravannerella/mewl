# Mewl samples

| Example | What it shows |
| --- | --- |
| [HTTP health check](sample.mewl) | A liveness-only listener at `/api/v1/health` and a reusable DataWeave subflow. |
| [RAML APIKit health check](apikit/sample.mewl) | A liveness-only specification, router, and convention-named `get:\health:sample-api` flow for the versioned health endpoint. |
| [Governance-ready OpenAPI contract](governance/readiness.openapi.yaml) | A readiness API contract with XML responses that passes all 67 checks in the repository policy. |
| [Parallel health probes](multi-probe/health-probes.mewl) | An APIKit readiness endpoint that uses Scatter-Gather to run two independent read-only probes. |

From the repository root, run `mewl check --file api-checks.yaml` to verify the OpenAPI contract. The contract illustrates governance rules with XML responses. The parallel probe application below uses its own RAML contract.

Copy the matching application sample’s `.mewl` file and its adjacent `resources/` directory into a new directory. Run `mewl install`, `mewl validate`, and `mewl generate` from that directory.

## Parallel health probes

The sample calls two HTTP readiness endpoints using GET. Set the hosts and ports in [common.yaml](multi-probe/resources/config/common.yaml). The defaults expect local test services on ports 8082 and 8083 with a `GET /health` endpoint. Return a 2xx response from both for an overall HTTP 200 with `status: up`. A failed or timed-out probe yields HTTP 503 with `status: down`. Each route returns only an up/down indicator, and the public response carries the Mule correlation ID and timestamp.

Use the same route pattern for real connectors. Put a Salesforce server timestamp probe in `common/salesforce-common.xml` and a small read-only query, such as `SELECT 1` on databases that support it, in `common/database-common.xml`. Reference those flows from separate Scatter-Gather routes. Configure connector timeouts, global configs, and secure property references for the deployed system.

## Shared Salesforce query

When two endpoints differ only in their SOQL, assign the trusted query in the endpoint and invoke one shared connector flow. Keep the endpoint-specific response Transform in a separate `.dwl` file. These snippets assume a configured Salesforce connection named `salesforce-config`.

```yaml
files:
  - fileName: implementation/get-accounts-impl.xml
    flows:
      - name: list-accounts
        kind: subflow
        steps:
          - set-variable:
              variableName: salesforceQuery
              value: SELECT Id, Name, Type, Industry FROM Account
          - flow-ref: { name: query-salesforce }
          - transform: { payload: dw/accounts-response.dwl }
  - fileName: implementation/get-opportunities-impl.xml
    flows:
      - name: list-opportunities
        kind: subflow
        steps:
          - set-variable:
              variableName: salesforceQuery
              value: SELECT Id, Name, StageName, Amount FROM Opportunity
          - flow-ref: { name: query-salesforce }
          - transform: { payload: dw/opportunities-response.dwl }
  - fileName: common/salesforce-common.xml
    flows:
      - name: query-salesforce
        kind: subflow
        steps:
          - salesforce:query: { config-ref: salesforce-config }
            children:
              - salesforce:salesforce-query: {}
                text: '#[vars.salesforceQuery]'
```
