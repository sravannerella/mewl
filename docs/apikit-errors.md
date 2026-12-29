# Reuse APIKit error handling

Mewl’s RAML and OAS starters define `APIKIT_ERROR_HANDLER` in `common/error.xml` and reference it from the main flow.

```yaml
on_error_ref: APIKIT_ERROR_HANDLER
```

The global handler propagates each APIKit error with its HTTP status and the standard JSON envelope. The top-level fields are `status: false`, `timestamp`, `correlationId`, `message`, and `data`. Unexpected errors use HTTP 500 and the same envelope.

| Field under `data` | Mule source |
| --- | --- |
| `errorType` | Error namespace and identifier, for example `APIKIT:BAD_REQUEST` |
| `errorIdentifier` | `error.errorType.identifier` |
| `errorMessage` | `error.description` |
| `detailedMessage` | `error.detailedDescription` |
| `errorPayload` | `error.errorMessage.payload`, or `null` if absent |

The shared DataWeave script sets the public `message` for each APIKit error.

New contracts define `ErrorEnvelope` and `ErrorDetails` once. Apply the RAML `apiErrorResponses` trait to other operations or reference the OpenAPI `components.responses` entries. The health endpoint retains its dedicated `Health` body for HTTP 200 and 503.

| APIKit error | HTTP status | Message |
| --- | --- | --- |
| `BAD_REQUEST` | 400 | Bad request |
| `NOT_FOUND` | 404 | Resource not found |
| `METHOD_NOT_ALLOWED` | 405 | Method not allowed |
| `NOT_ACCEPTABLE` | 406 | Not acceptable |
| `UNSUPPORTED_MEDIA_TYPE` | 415 | Unsupported media type |
| Unexpected error | 500 | Unexpected error |
| `NOT_IMPLEMENTED` | 501 | Not Implemented |

In an existing application, add `on_error_ref: APIKIT_ERROR_HANDLER` to the entry flow. When the named handler is missing, generation supplies it in `src/main/mule/common/error.xml` and packages the shared script. Keep an HTTP listener error response that uses `#[vars.httpStatus default 500]` for status, `#[payload]` for the body, and `#[vars.outboundHeaders default {}]` for headers.

To customize the handler, add the example as one entry under the application's `files:` list and save the script at `.mewl/dw/apikit-error.dwl`. The source example is a file entry that belongs inside an application. [Global handler source](../src/templates/api/error-handler.mewl) · [Shared DataWeave](../src/templates/api/apikit-error.dwl)
