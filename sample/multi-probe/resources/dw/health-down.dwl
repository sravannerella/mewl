%dw 2.0
output application/json
---
{
  status: "down",
  message: "A required dependency is unavailable",
  correlationId: correlationId,
  timestamp: now()
}
