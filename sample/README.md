# Mewl samples

| Example | What it shows |
| --- | --- |
| [HTTP health check](sample.mewl) | A minimal listener at `/api/v1/health` and a reusable DataWeave subflow. |
| [RAML APIKit health check](apikit/sample.mewl) | A specification, router, and convention-named `get:\health:sample-api` flow for the versioned health endpoint. |
| [Parallel health probes](multi-probe/health-probes.mewl) | An APIKit readiness endpoint that uses Scatter-Gather to run two independent read-only probes. |

Copy the matching sample’s `.mewl` file and its adjacent `resources/` directory into a new directory. Run `mewl install`, `mewl validate`, and `mewl generate` from that directory.

## Parallel health probes

The sample calls two HTTP readiness endpoints using GET. Set the hosts and ports in [common.yaml](multi-probe/resources/config/common.yaml). The defaults expect local test services on ports 8082 and 8083 with a `GET /health` endpoint. Return a 2xx response from both for an overall HTTP 200 with `status: up`. A failed or timed-out probe yields HTTP 503 with `status: down`. Each route returns only an up/down indicator, and the public response carries the Mule correlation ID and timestamp.

Use the same route pattern for real connectors. Put a Salesforce server timestamp probe in `common/salesforce-common.xml` and a small read-only query, such as `SELECT 1` on databases that support it, in `common/database-common.xml`. Reference those flows from separate Scatter-Gather routes. Configure connector timeouts, global configs, and secure property references for the deployed system.
