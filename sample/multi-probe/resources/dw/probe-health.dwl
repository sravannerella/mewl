%dw 2.0
output application/json
var probes = payload pluck ((route) -> route.payload)
var ready = sizeOf(probes) == 2 and isEmpty(probes filter ((probe) -> probe.up != true))
---
{
  status: if (ready) "up" else "down",
  message: if (ready) "Application is ready" else "A required dependency is unavailable",
  correlationId: correlationId,
  timestamp: now()
}
