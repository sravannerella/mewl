# API checks from MuleSoft Exchange

Mewl evaluates the 67 rules published in the five pinned rulesets below through the AML validation engine. The OWASP asset covers the rules encoded in its 2019-based specification profile. The Exchange page also lists controls that require manual review.

## Run and configure

```sh
mewl check --file .mewl/api-checks.yaml
mewl check --file .mewl/api-checks.yaml --json
mewl check --file .mewl/api-checks.yaml --spec path/to/another-api.yaml
```

Set `spec` to the RAML or OpenAPI entry file relative to the policy. Run `mewl .` to create the project policy at `.mewl/api-checks.yaml`, or run `mewl check --file api-checks.yaml` from the repository root to check the [bundled OpenAPI readiness contract](../sample/governance/readiness.openapi.yaml). Set a rule to `false` to skip it. Omitted rules default to enabled. OpenAPI Best Practices is skipped for RAML. A passing rule has no findings in the selected specification. Published warning rules retain their severity and report **Fail** when they produce findings.

The first enabled run requires Node.js, npm, curl, and network access to npm and the public Exchange Maven endpoint for setup. Mewl verifies downloaded ruleset archives and caches the pinned validator and profiles under `MEWL_HOME`. The evaluator reads the specification and its local references without calling Anypoint or uploading the API. Keep referenced files within the project or the selected contract directory. Remote references require a local copy.

Rules run in one batch in catalog order. Text output is a table with green PASS and red FAIL in a color-capable terminal. Set `NO_COLOR` for plain text. JSON contains the same statuses and published severity as text. Exit codes are `0` for no failed rules, `1` for rule failures, and `2` for invalid input or a checker error.

## owasp-api-security 2.2.0

[Published ruleset](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/)

| Rule ID | Severity | Check |
| --- | --- | --- |
| [`broken-user-authentication-authenticate-api`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/broken-user-authentication-authenticate-api/) | violation | Security scheme must be applied at global or operation level. |
| [`broken-user-authentication-use-tls`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/broken-user-authentication-use-tls/) | violation | Use HTTPS for the API base URI. |
| [`excessive-data-exposure-mandatory-schema`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/excessive-data-exposure-mandatory-schema/) | violation | Use schemas or data types in the specification to determine the format of the response bodies. |
| [`improper-assets-management-environment-info`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/improper-assets-management-environment-info/) | violation | API must have a description. |
| [`improper-assets-management-version`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/improper-assets-management-version/) | violation | Declare an API version. |
| [`injection-pattern-on-string-parameters`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/injection-pattern-on-string-parameters/) | violation | Declare a pattern for applicable string parameters. |
| [`lack-of-resources-and-rate-limiting-too-many-requests`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/lack-of-resources-and-rate-limiting-too-many-requests/) | violation | Document a 429 response on operations that declare a 200 response. |
| [`use-https-for-scheme-protocol`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/use-https-for-scheme-protocol/) | violation | Exclude HTTP from the declared protocol schemes. |
| [`broken-object-level-authorization-use-guids`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/owasp-api-security/minor/2.2/pages/broken-object-level-authorization-use-guids/) | warning | Apply the published GUID pattern to parameters with names ending in id. |

## anypoint-best-practices 1.6.5

[Published ruleset](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/)

| Rule ID | Severity | Check |
| --- | --- | --- |
| [`api-must-have-title`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/api-must-have-title/) | violation | Provide the title for the API. |
| [`base-url-pattern-server`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/base-url-pattern-server/) | violation | Include the API segment and major version in the base server URL, such as /api/v1. |
| [`camel-case-fields`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/camel-case-fields/) | violation | Use camelCase for schema field names. |
| [`define-path-params`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/define-path-params/) | violation | Declare the parameters referenced in the path template. |
| [`define-path-template-variables`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/define-path-template-variables/) | violation | Use declared path parameters in the path template. |
| [`duplicated-entry-in-enum`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/duplicated-entry-in-enum/) | violation | Enum values must be unique. |
| [`media-type-headers-response`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/media-type-headers-response/) | violation | Declare Content-Type for responses covered by the rule. |
| [`no-2xx-response`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/no-2xx-response/) | violation | Describe a 2xx response for each operation. |
| [`no-eval-in-markdown`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/no-eval-in-markdown/) | violation | Keep eval() out of Markdown documentation. |
| [`no-script-tags-in-markdown`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/no-script-tags-in-markdown/) | violation | Keep script tags out of Markdown documentation. |
| [`operations-must-have-identifiers`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/operations-must-have-identifiers/) | violation | Provide identifiers or display names for the operations. |
| [`path-declarations-must-exist`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/path-declarations-must-exist/) | violation | Provide parameter declarations for templated paths. |
| [`path-not-include-query`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/path-not-include-query/) | violation | Declare query parameters separately from endpoint paths. |
| [`provide-examples`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/provide-examples/) | violation | Always include examples in requests and responses. |
| [`resource-use-lowercase`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/resource-use-lowercase/) | violation | Use lowercase endpoint paths. |
| [`use-schemas-requests`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/use-schemas-requests/) | violation | Use schemas or data types in the specification to determine the format of the request bodies. |
| [`use-schemas-responses`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/use-schemas-responses/) | violation | Use schemas or data types in the specification to determine the format of the response bodies. |
| [`api-must-have-description`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/api-must-have-description/) | warning | Provide the description for the API. |
| [`api-must-have-documentation`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/api-must-have-documentation/) | warning | Provide the documentation for the API. |
| [`date-only-representation`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/date-only-representation/) | warning | Use ISO 8601 calendar dates for date-only fields. |
| [`date-time-representation`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/date-time-representation/) | warning | Use the published ISO 8601 formats for date-time fields. |
| [`headers-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/headers-must-have-descriptions/) | warning | Describe headers. |
| [`heterogeneous-union`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/heterogeneous-union/) | warning | Use compatible types in unions. |
| [`nil-union-antipattern`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/nil-union-antipattern/) | warning | Prefer optional properties to nullable unions in the covered cases. |
| [`node-shapes-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/node-shapes-must-have-descriptions/) | warning | Describe object schemas. |
| [`non-scalar-url-parameters`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/non-scalar-url-parameters/) | warning | Use scalar values for URL parameters covered by the rule. |
| [`not-anonymous-types`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/not-anonymous-types/) | warning | Reference named schemas for covered response types. |
| [`open-schemas-ignored`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/open-schemas-ignored/) | warning | Use closed object schemas in contexts covered by the rule. |
| [`operations-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/operations-must-have-descriptions/) | warning | Provide descriptions for the operations. |
| [`path-keys-no-trailing-slash`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/path-keys-no-trailing-slash/) | warning | Use the canonical path without a trailing slash. |
| [`preferred-media-type-representations`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/preferred-media-type-representations/) | warning | Use the published preferred media representations. |
| [`property-shape-ranges-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/property-shape-ranges-must-have-descriptions/) | warning | Provide descriptions for properties. |
| [`query-params-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/query-params-must-have-descriptions/) | warning | Describe query parameters. |
| [`request-response-antipattern`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/request-response-antipattern/) | warning | Avoid using request and response fields in the object shapes covered by the rule. |
| [`responses-must-have-descriptions`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/responses-must-have-descriptions/) | warning | Describe responses. |
| [`standard-delete-status-codes`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/standard-delete-status-codes/) | warning | Avoid non-standard status codes for DELETE operations. |
| [`standard-get-status-codes`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/standard-get-status-codes/) | warning | Avoid non-standard status codes for GET operations. |
| [`standard-post-status-codes`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/standard-post-status-codes/) | warning | Avoid non-standard status codes for POST operations. |
| [`standard-put-status-codes`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/standard-put-status-codes/) | warning | Use PUT response codes allowed by the published ruleset. |
| [`unsupported-response-schema-shapes`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/anypoint-best-practices/minor/1.6/pages/unsupported-response-schema-shapes/) | warning | Use supported response schema shapes. |

## https-enforcement 1.3.1

[Published ruleset](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/https-enforcement/minor/1.3/)

| Rule ID | Severity | Check |
| --- | --- | --- |
| [`use-https-for-callbacks`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/https-enforcement/minor/1.3/pages/use-https-for-callbacks/) | violation | Use HTTPS callback URLs. |
| [`use-https-for-scheme-protocol`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/https-enforcement/minor/1.3/pages/use-https-for-scheme-protocol/) | violation | Exclude HTTP from the declared protocol schemes. |
| [`use-https-for-urls`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/https-enforcement/minor/1.3/pages/use-https-for-urls/) | violation | Use HTTPS server URLs or schemes according to the published profile. |

## required-examples 1.2.1

[Published ruleset](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/required-examples/minor/1.2/)

| Rule ID | Severity | Check |
| --- | --- | --- |
| [`provide-examples-on-parameters`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/required-examples/minor/1.2/pages/provide-examples-on-parameters/) | violation | Always include examples in parameters and headers. |
| [`provide-examples-on-payloads`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/required-examples/minor/1.2/pages/provide-examples-on-payloads/) | violation | Provide examples for request and response payloads. |

## openapi-best-practices 1.2.0

[Published ruleset](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/)

| Rule ID | Severity | Check |
| --- | --- | --- |
| [`operation-default-response`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-default-response/) | violation | Do not use a default response. Provide a valid status code. |
| [`operation-operationId`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-operationId/) | violation | Operation 'the selected value' must have and operationId field describing the actions that are being performed in hyphen-case. |
| [`operation-operationId-hyphen-case`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-operationId-hyphen-case/) | violation | The 'the selected value' operation ID must be a lower-hyphen-case string. |
| [`info-contact`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/info-contact/) | warning | Include contact information of the person responsible for maintaining this API, so they can answer any questions. |
| [`info-description`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/info-description/) | warning | Provide a description for the API. |
| [`info-license`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/info-license/) | warning | You should include licensing information. |
| [`license-url`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/license-url/) | warning | The 'the selected value' license URL should be provided. |
| [`openapi-tags`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/openapi-tags/) | warning | Please add tags to your API to have better documentation. |
| [`operation-description`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-description/) | warning | Operation 'the selected value' should have a description. |
| [`operation-singular-tag`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-singular-tag/) | warning | Use only one tag for operation 'the selected value' to avoid duplicate content. |
| [`operation-tag-defined`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-tag-defined/) | warning | Declare operation tags in the API tag list. |
| [`operation-tags`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/operation-tags/) | warning | Operation 'the selected value' needs to have tags defined. |
| [`tag-description`](https://anypoint.mulesoft.com/exchange/68ef9520-24e9-4cf2-b2f5-620025690913/openapi-best-practices/minor/1.2/pages/tag-description/) | warning | Tags should have a description. |
