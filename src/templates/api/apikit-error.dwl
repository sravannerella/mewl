%dw 2.0
output application/json
var errorType = error.errorType.namespace ++ ":" ++ error.errorType.identifier
var messages = {
  "APIKIT:BAD_REQUEST": "Bad request",
  "APIKIT:NOT_FOUND": "Resource not found",
  "APIKIT:METHOD_NOT_ALLOWED": "Method not allowed",
  "APIKIT:NOT_ACCEPTABLE": "Not acceptable",
  "APIKIT:UNSUPPORTED_MEDIA_TYPE": "Unsupported media type",
  "APIKIT:NOT_IMPLEMENTED": "Not Implemented"
}
---
{
  status: false,
  timestamp: now(),
  correlationId: correlationId,
  message: messages[(errorType)] default "Unexpected error",
  data: {
    errorType: errorType,
    errorIdentifier: error.errorType.identifier,
    errorMessage: error.description,
    detailedMessage: error.detailedDescription,
    errorPayload: error.errorMessage.payload default null
  }
}
