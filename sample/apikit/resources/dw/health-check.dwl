%dw 2.0
output application/json
---
{
  status: "up",
  message: "Application is ready",
  correlationId: correlationId,
  timestamp: now()
}
