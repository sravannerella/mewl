# MuleSoft and API contract check catalog

This catalog records **86 candidate checks** for a future `mewl check`. It covers Mule application source, RAML 1.0 and OpenAPI 3.0 through 3.2 contracts, legacy RAML 0.8 and OAS 2.0, Anypoint governance, security, deployment, and release evidence. It reflects the linked sources consulted in December 2026. Its scope is Mule REST API and integration projects. Connector-specific rules, other protocols, regulated controls, and organization policies can extend it.

The catalog is the human-readable rule inventory. The proposed checker would execute versioned Rust rules against project files and supplied evidence. [MuleSoft API Governance][GOV] also supports versioned rulesets and organization-specific governance profiles for published assets.

## How to read the checks

| Basis | Meaning |
| --- | --- |
| **Spec** | Check the applicable RAML or OpenAPI requirements using the declared version and context. Built-in recommendations and stricter style rules remain configurable. |
| **HTTP** | Apply HTTP semantics to a documented or exercised behavior. |
| **Mule** | Check a behavior or development practice documented by MuleSoft. Apply it to the connector, runtime, or deployment target in use. |
| **Team** | Apply an explicit project or organization decision, with a threshold or exception where appropriate. |

| Primary evidence | Count | How to verify |
| --- | ---: | --- |
| **Local** | 51 | Use a checkout, resolved local models, and supplied configuration. Evaluate observable facts and report missing inputs. |
| **CI** | 19 | Use a reproducible build, contract test, baseline diff, or integration report. |
| **Platform** | 8 | Verify with a versioned Anypoint deployment, Exchange, Runtime Manager, or API Manager export or observation. |
| **Review** | 8 | Record a design or operations review and its evidence. |

**PASS** means the required evidence satisfied the rule. **FAIL** means an observed violation. **SKIP** means the rule does not apply or evidence is unavailable, with a distinct reason for each case. Include the rule ID, source file and line or node path, reason, and suggested fix. Classify optional practices separately from contract errors.

## Apply the catalog deterministically

- Establish the target environment, contract versions, Mule runtime, Java version, connector versions, and selected policy before evaluation. When both Mewl YAML and generated XML are present, evaluate a canonical representation and associate findings with their source. Treat stale generated XML as a separate issue.
- Use version-aware contract validation and resolve RAML traits, resource types, overlays and libraries, and OAS references, parameters, schema dialect and security inheritance before cross-document checks. Validate compatibility with APIKit, API Designer, and the deployment target separately. A valid OAS 3.2 contract can still require different tooling from an OAS 3.0 project. [API Designer][DESIGN] · [APIKit release notes][APIKITVERS] · [OAS 3.2.0][OAS32]
- Read local files and pinned models by default. Resolve approved external dependencies as an explicit preparation step, recording their identity and version. Treat parser failures, unresolved property values and absent environment evidence distinctly. Never emit secret values in findings.
- Keep platform queries and test execution opt-in or accept supplied CI reports and deployment snapshots. Keep a rule version, configured threshold, and expiration/reason for exceptions. Use passing, failing, and skipped fixtures for each automated rule.
- For Anypoint parity, compare against the exact Exchange ruleset versions chosen by the organization. MuleSoft names **Anypoint API Best Practices**, **OpenAPI Best Practices**, **Authentication Security Best Practices**, and **Mule API Management Best Practices**. Use the published Exchange artifacts for the complete rule definitions of each selected ruleset. The Anypoint CLI exposes version-aware ruleset inspection and validation. [API Governance][GOV] · [Governance CLI][GOVCLI] · [Custom governance rulesets][RULESETS]

## Suggested first implementation

| Rule IDs | Reason to start here |
| --- | --- |
| API-01, API-02, API-04, API-08, API-09, API-10 | High-signal contract checks using a pinned dialect-aware validator and local fixtures. |
| MULE-02, MULE-04, MULE-09, MULE-13 | Catch broken references, floating versions, missing APIKit dispatch targets and shadowed error handlers before a runtime build. |
| MULE-11, SEC-01, SEC-03 | Check effective request timeout budgets, literal credentials and explicit insecure TLS settings under the chosen profile. |
| TEST-01, DES-12, SEC-06 | Start with imported MUnit, governance and policy evidence. The local checker can report what evidence is needed from CI or Anypoint. |

For example, an unset HTTP Request timeout can inherit Mule’s `defaultResponseTimeout` or the pinned connector default. A rule should compare the **effective timeout** with the configured budget. For On-Error ordering, an unconditional early `ANY` can shadow later handlers because Mule selects the first match. Treat a conditional handler according to its predicate. [HTTP Connector reference][HTTPREF] · [On-Error components][ONERROR]

## Contract foundations

| ID | Check | Basis and evidence | What to verify | Sources |
| --- | --- | --- | --- | --- |
| API-01 | Declared format and version | Spec · Local | Parse RAML 1.0 and the declared OAS version with a version-specific validator. Check the RAML API header and distinguish API documents from typed fragments. Identify legacy RAML 0.8 and OAS 2.0 explicitly. | [RAML 1.0 specification][RAML], [RAML 0.8 specification][RAML08], [OAS 2.0][OAS20], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| API-02 | Required fields and permitted shapes | Spec · Local | Validate required metadata, field types, operations, responses, and extensions against the declared dialect. For example, RAML requires a title. OAS document and operation requirements depend on version. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| API-03 | Unique document keys | Team · Local | Detect duplicate YAML or JSON object keys before converting documents to maps. Preserve file and key location. YAML requires distinct keys. For JSON, enforce unique names as an interoperability policy. | [RAML 1.0 specification][RAML], [YAML 1.2.2][YAML], [RFC 8259 object names][RFCJSON] |
| API-04 | Resolved references and imports | Spec · Local | Resolve local references using the intended document base, fragment and target kind. Check RAML includes and library aliases. Distinguish unresolved external references from broken local references. Preserve valid recursive schemas. | [RAML 1.0 specification][RAML], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| API-05 | Supported schema dialect | Spec · Local | Validate schemas using the declared JSON Schema or RAML semantics, including OAS 3.0’s limited schema vocabulary and its nullable rules, and 3.1+ dialect selection. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [JSON Schema 2020-12 validation][JSON] |
| API-06 | Examples match their contracts | Spec · Local | Validate resolvable examples against the effective schema and media type after references and inheritance. Apply RAML example strictness and OAS rules applicable to the selected version. Treat explicitly relaxed example validation according to that dialect and project policy. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [JSON Schema 2020-12 validation][JSON] |
| API-07 | Local references are reproducible | Team · Local | Require vendored or explicitly versioned external schema, fragment, and spec dependencies. Validate their resolved copies in CI. | [API Governance][GOV], [Exchange asset creation][EXCHANGE] |
| API-08 | Valid and distinct path templates | Spec · Local | Check OAS leading slashes and duplicate equivalent templates, such as /orders/{id} and /orders/{name}. Check RAML resource grammar and expanded nested paths. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31] |
| API-09 | URI and server parameter integrity | Spec · Local | Match effective parameters to template variables. Apply OAS path required=true and path parameter rules, OAS server-variable requirements, and RAML's inferred resource URI parameters. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31] |
| API-10 | Stable operation identifiers | Spec · Local | Check uniqueness and case sensitivity when an OAS operationId is present. Requiring an ID for each operation is an opt-in client-generation rule. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| API-11 | Parameter names, location, and encoding | Spec · Local | Check effective uniqueness by name and location, style/explode or content rules by dialect, case semantics for headers, and valid array/object serialization. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [RAML 1.0 specification][RAML] |
| API-12 | Media and response declarations | Spec · Local | Validate declared media types, status keys, response shapes, and body declarations against the applicable specification. Keep protocol-specific content checks separate. | [RAML 1.0 specification][RAML], [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [RFC 9110][HTTP] |
| RAML-01 | Typed fragment compatibility | Spec · Local | Check header and root shape for libraries, data types, named examples, traits, resource types, overlays and extensions. Resolve includes in context. | [RAML 1.0 specification][RAML] |
| RAML-02 | Expand reusable declarations correctly | Spec · Local | Check trait/resource-type references, required template parameters, optional methods and application order using a RAML-aware processor. | [RAML 1.0 specification][RAML] |
| RAML-03 | Resolve effective types and facets | Spec · Local | Validate inheritance, unions, array item definitions, required properties and facets. Apply RAML type grammar to schemas and examples. | [RAML 1.0 specification][RAML] |
| RAML-04 | Overlay and extension behavior | Spec · Local | Resolve extends, validate master and fragment types, and enforce the different modification rules for overlays and extensions. | [RAML 1.0 specification][RAML] |
| RAML-05 | Resolve security inheritance | Spec · Local | Check security scheme names and legal scheme parameters at expanded API/resource/method scopes, including the effect of explicit unsecured alternatives. | [RAML 1.0 specification][RAML] |
| RAML-06 | Legacy RAML 0.8 semantics and migration | Spec · Local | Detect the RAML 0.8 header. Validate legacy schemas, traits and resource types with a compatible parser. Review the expanded behavior when migrating to RAML 1.0. | [RAML 0.8 specification][RAML08], [RAML 1.0 specification][RAML], [API Designer][DESIGN] |
| OAS-01 | Component, Link, and callback references | Spec · Local | Check reference targets, parameter placement, component key syntax, operationRef/operationId targets and callback expressions. Include webhooks when supported by the selected version. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| OAS-02 | Resolve effective security | Spec · Local | Check referenced security schemes and schema rules for requirement values. Evaluate alternative requirements, multiple schemes in one requirement, and the effects of operation overrides, an empty security array and an empty requirement object. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| OAS-03 | Schema composition and discriminators | Spec · Local | Validate schema composition, discriminator target mappings and version-specific read/write semantics. Apply the correct request or response context for examples. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [JSON Schema 2020-12 validation][JSON] |
| OAS-04 | Representation features by version | Spec · Local | Validate version-specific features including servers, webhooks, Schema dialect controls and 3.2-only features. Track deployment tool compatibility separately. | [OAS 3.0.4][OAS30], [OAS 3.1.2][OAS31], [OAS 3.2.0][OAS32] |
| OAS-05 | Legacy OAS 2.0 semantics and migration | Spec · Local | Detect swagger: 2.0 and validate host, basePath, schemes, consumes/produces, definitions, and securityDefinitions using the 2.0 model. Review the equivalent routing, payload and security behavior when converting to OAS 3.x. | [OAS 2.0][OAS20], [OAS 3.0.4][OAS30], [API Designer][DESIGN] |

## API design and governance

| ID | Check | Basis and evidence | What to verify | Sources |
| --- | --- | --- | --- | --- |
| DES-01 | Useful operation and model documentation | Team · Local | Require a summary or description, parameter descriptions, and representative request/response examples for configured public endpoints. Rate quality and accessibility in review. | [API Governance][GOV], [API Designer][DESIGN] |
| DES-02 | Resource naming and endpoint conventions | Team · Local | Apply the selected naming convention, consistent path casing, tags, URL version conventions, and operationId style. Use documented exceptions for action-like endpoints. | [API Governance][GOV], [RAML 1.0 specification][RAML], [OAS 3.1.2][OAS31] |
| DES-03 | HTTP method and status semantics | HTTP · CI | Exercise the chosen method behavior and status contract, including 201/Location expectations when applicable, 202 asynchronous completion, and body restrictions for HEAD and 204/304. | [RFC 9110][HTTP] |
| DES-04 | Known successes and failures are documented | Team · Local | Require a documented success and the applicable client, authorization, throttling and service-failure responses, based on each endpoint profile. Treat default responses according to the profile. | [API Governance][GOV], [RAML 1.0 specification][RAML], [OAS 3.1.2][OAS31], [RFC 9110][HTTP] |
| DES-05 | Consistent error representation | Team · Local | Validate the selected shared error schema and media type. Use application/problem+json and the RFC 9457 schema when adopted, with safe public detail and a documented trace identifier. | [API Governance][GOV], [RFC 9457][PROBLEM] |
| DES-06 | Collection and payload controls | Team · Local | Check profile-defined pagination controls, maximum page size, documented filter/sort inputs, schema lengths and bounds for designated public endpoints. Verify server enforcement in CI. | [API Governance][GOV], [JSON Schema 2020-12 validation][JSON], [OWASP API Security Top 10][OWASP] |
| DES-07 | Retry and idempotency contract | Team · Review | Classify idempotent operations, explicit client retries and any idempotency key used for writes. Review duplicate handling, replay window and failure semantics. | [RFC 9110][HTTP], [Until Successful][RETRY], [Idempotent Message Validator][IDEMP] |
| DES-08 | Cache and conditional request semantics | Team · CI | Test chosen cache controls and conditional request handling for cacheable resources. Confirm private or sensitive responses use appropriate directives. | [RFC 9110][HTTP], [RFC 9111][CACHE] |
| DES-09 | Compatible API changes | Team · CI | Diff the resolved contract against a pinned release baseline. Flag removed operations, stricter requests, incompatible response changes and security contract changes. Review behavioral compatibility beyond structural diffs. | [API Governance][GOV], [Exchange lifecycle][LIFECYCLE], [OAS 3.1.2][OAS31], [RAML 1.0 specification][RAML] |
| DES-10 | Published specification and lifecycle | Mule · Platform | Verify the versioned Exchange asset, lifecycle state, published documentation and consuming-team migration details. Check policy-approved deprecation and retirement dates. | [Exchange asset creation][EXCHANGE], [Exchange lifecycle][LIFECYCLE] |
| DES-11 | API layering and reuse | Team · Review | Review System, Process, and Experience boundaries where the architecture uses API-led connectivity. Check ownership, reuse of contracts or fragments, and cross-layer coupling. | [API-led connectivity][APILED], [API Governance][GOV], [API Designer][DESIGN] |
| DES-12 | Governance ruleset version and conformance | Mule · CI | Validate against pinned Exchange ruleset versions or bundled equivalents. Record ruleset ID, version and severity mapping. Compare conformance with the published governance profile when available. | [API Governance][GOV], [Governance CLI][GOVCLI], [Custom governance rulesets][RULESETS] |
| DES-13 | HTTPS for declared public endpoints | Team · Local | Require https for explicit production URLs or schemes. Treat relative server URLs and environment templates as unresolved until intended deployment is supplied. | [API Governance][GOV], [Mule TLS][TLS], [RAML 1.0 specification][RAML], [OAS 3.1.2][OAS31] |
| DES-14 | Explicit public operations | Team · Local | Require effective authentication or a documented public-endpoint exception. Evaluate inherited rules and anonymous alternatives for both formats. Confirm enforcement separately. | [API Governance][GOV], [Authentication guidance][AUTH], [RAML 1.0 specification][RAML], [OAS 3.1.2][OAS31] |

## Mule project, runtime, and integration

| ID | Check | Basis and evidence | What to verify | Sources |
| --- | --- | --- | --- | --- |
| MULE-01 | Consistent source and project layout | Mule · Local | Check the configured project root, Mule XML under src/main/mule, resources and application descriptor. Recognize XML-only and Mewl-authored projects. Keep generated XML tied to its declared source. | [Developing Mule apps][APP], [Packaging a Mule app][PACKAGE], [Mewl syntax reference][MEWL] |
| MULE-02 | Well-formed, resolvable Mule configuration | Mule · Local | Validate XML namespaces and versions with cached connector metadata. Resolve applicable flow refs, config-ref, error-handler refs, file resources and packaged DataWeave scripts. Check duplicate scoped names where Mule requires uniqueness. | [Developing Mule apps][APP], [Packaging a Mule app][PACKAGE], [Mewl syntax reference][MEWL] |
| MULE-03 | Explicit compatibility baseline | Mule · CI | Check declared Mule runtime, Java, Maven plugin, connector, APIKit and MUnit versions for the target. Build with the target Java and validate deployment compatibility evidence rather than inferring compatibility from metadata alone. | [Mule Java support][JAVA], [Mule Maven Plugin][MAVEN], [APIKit REST XML reference][APIKIT], [APIKit release notes][APIKITVERS], [MUnit][MUNIT] |
| MULE-04 | Reproducible Maven dependencies | Team · Local | Require effective pinned connector and build plugin versions. Resolve inheritance, properties and dependency management when available. Flag ranges and production snapshots under the selected release policy. | [Mule Maven Plugin][MAVEN], [Mule Java support][JAVA] |
| MULE-05 | Correct application POM and packaged resources | Mule · CI | Verify packaging, Mule Maven plugin use, deployable artifact and expected contents. Confirm runtime config, specifications, scripts and descriptors are present. | [Mule Maven Plugin][MAVEN], [Packaging a Mule app][PACKAGE] |
| MULE-06 | Configuration separated by environment | Mule · Local | Locate inline endpoints and environment-specific settings subject to policy. Resolve placeholders through known property files, build settings and declared deployment overrides. | [Property sources][PROPS] |
| MULE-07 | Application property consistency | Mule · Local | Detect duplicate or conflicting declarations within the same precedence layer and missing required property resources. Follow Mule's documented precedence. Mark runtime-only keys without supplied values as unresolved evidence. | [Property sources][PROPS], [Secure Configuration Properties][SECUREPROPS] |
| MULE-08 | Flow and scope architecture | Team · Review | Review source boundaries, global configuration reuse, cohesive flows, clear names, DataWeave module reuse and appropriate factored subflows. Avoid inferring design quality from flow length alone. | [Developing Mule apps][APP], [DataWeave modules][DWMODULES] |
| MULE-09 | APIKit wiring and resource coverage | Mule · Local | Match router config-ref and packaged API spec. Resolve explicitly mapped flows or convention-named flows, including media-type and path distinctions for the installed APIKit version. Detect missing operation implementations and duplicate dispatch targets. | [APIKit REST XML reference][APIKIT], [APIKit for REST][APIKITREST] |
| MULE-10 | APIKit version and validation controls | Mule · CI | Verify chosen contract dialect and parser against the installed module. Test accepted and rejected requests and document explicitly disabled or tightened validation settings for the selected environment. | [APIKit REST XML reference][APIKIT], [APIKit for REST][APIKITREST], [APIKit release notes][APIKITVERS], [API Designer][DESIGN] |
| MULE-11 | HTTP timeouts and response validation | Team · Local | Check effective HTTP response timeouts against project budgets using connector metadata, local properties, and defaults. Review configured success-status validators, redirects and actual handling of downstream timeouts in tests. | [HTTP Request][HTTPREQ], [HTTP Connector reference][HTTPREF] |
| MULE-12 | Deliberate listener error responses | Team · CI | Verify response and error-response mappings, status and headers. Exercise representative APIKit routing, validation and downstream errors against the public contract. | [HTTP Listener][HTTPLIST], [APIKit error handling][APIKITERR] |
| MULE-13 | Reachable error handlers | Mule · Local | Flag handlers shadowed by an earlier unconditional ANY in the same handler list. Account for when predicates and applicable type hierarchy. | [On-Error components][ONERROR], [Mule errors][ERRORS] |
| MULE-14 | Meaningful error mapping and ownership | Mule · CI | Exercise Continue/Propagate and error mapping in Try and flow scopes. Verify fallback status, type, rollback or commit, and logging where expected. | [On-Error components][ONERROR], [Mule errors][ERRORS], [Try scopes][TRY], [Transactions][TX] |
| MULE-15 | Bounded retries with retryable failures | Team · Local | Evaluate retry and interval configuration against the time budget. Check nested retry multiplication where enumerable. Review operation safety and transient-error filtering. | [Until Successful][RETRY], [HTTP Request][HTTPREQ] |
| MULE-16 | Replay, deduplication and acknowledgements | Mule · CI | Exercise redelivery, idempotency keys, durable state and dead-letter behavior on applicable sources. Verify duplicate requests and failures before acknowledgements or commits. | [Idempotent Message Validator][IDEMP], [Redelivery policy][REDELIVERY], [Transactions][TX], [Object Store v2][STORE] |
| MULE-17 | Transaction ownership and resource compatibility | Mule · Review | Check atomicity boundaries, resource enlistment, local versus XA support, and remote side effects. Test failures and rollback on the target integration. | [Transactions][TX], [Try scopes][TRY], [On-Error components][ONERROR] |
| MULE-18 | Scheduled workload overlap | Team · Local | Check overlap and time-zone settings for designated scheduled jobs. Require agreement on overlap, backlog and runtime replica behavior based on the workload. | [Scheduler][SCHED], [CloudHub 2.0 deployment][CLOUD] |
| MULE-19 | Batch job failure and resource limits | Team · Review | Review failed-record thresholds, record acceptance, aggregation, block size and completion reporting. Load-test with representative record volumes. | [Batch jobs][BATCH] |
| MULE-20 | Streaming and buffering | Mule · CI | Test repeatable versus nonrepeatable stream use, memory/file storage and fan-out with realistic payloads. Verify actual HTTP/DataWeave behavior and response consumption. | [Mule streaming][STREAM], [DataWeave streaming][DW], [HTTP Request][HTTPREQ] |
| MULE-21 | Database bindings and query bounds | Mule · Local | Check statically known input bindings against declared SQL parameters, and applicable query timeout, fetch size, and row limits. Route dynamic identifier construction to review for controlled allowlists. | [Database Connector Select][DB] |
| MULE-22 | Concurrency and downstream limits | Team · CI | Profile worker sizing, maxConcurrency where configured, connection-pool bounds and throughput under peak and retry load. Measure downstream saturation and memory use. | [Mule execution engine][EXEC], [HTTP Connector reference][HTTPREF], [Database Connector Select][DB], [Mule streaming][STREAM] |
| MULE-23 | HTTP connection pool and idle limits | Team · Local | Evaluate known request connection-pool and idle timeout settings against approved budgets for the target topology. Compare the effective keep-alive settings with the documented load-balancer limits when available. | [HTTP Connector reference][HTTPREF], [CloudHub 2.0 networking][CLOUDNET] |
| MULE-24 | DataWeave script reuse and resolution | Team · Local | Verify packaged script and module paths where statically resolvable. Exercise representative empty, null, malformed and large inputs in CI. | [DataWeave modules][DWMODULES], [DataWeave streaming][DW] |
| MULE-25 | API-led change coordination | Team · Review | Require dependency owners and downstream impact review for breaking or high-risk changes across APIs or shared connectors. | [API Governance][GOV], [Exchange asset creation][EXCHANGE] |

## Security and operational controls

| ID | Check | Basis and evidence | What to verify | Sources |
| --- | --- | --- | --- | --- |
| SEC-01 | Secrets externalized in connector configurations | Mule · Local | Flag literal values in known credential fields and test fixtures according to policy. Accept approved secure references and redact values, excerpts and diagnostic context. | [Secure Configuration Properties][SECUREPROPS], [Property sources][PROPS] |
| SEC-02 | Secure property source and key separation | Mule · Local | Verify secure property configuration and packaged encrypted property files where used. Keep decryption keys and plaintext values in approved deployment secret mechanisms. | [Secure Configuration Properties][SECUREPROPS], [Protected CloudHub properties][CLOUDSEC] |
| SEC-03 | Production TLS verification | Mule · Local | Flag literal insecure=true on applicable trust stores under the production profile. Inspect TLS protocol policy where statically known and verify effective certificates and trust in deployment. | [Mule TLS][TLS] |
| SEC-04 | Sensitive logging and safe error responses | Team · Local | Flag direct logging of configured sensitive headers or known secret fields. Review arbitrary DataWeave logging, payloads and error bodies for redaction and exposure. | [Mule logging][LOG], [APIKit error handling][APIKITERR], [OWASP API Security Top 10][OWASP] |
| SEC-05 | Query values are parameterized | Mule · Local | Flag direct string interpolation from known input in value positions where bindings can be verified. Review dynamic identifiers separately. | [Database Connector Select][DB] |
| SEC-06 | Authentication and authorization enforcement | Mule · Platform | Verify API instance attachment, applied authentication policies, credential handling and scoped access. Use CI evidence for object-, function- and property-level authorization. | [API Autodiscovery][DISC], [Gateway policies][POL], [API Governance][GOV], [OWASP API Security Top 10][OWASP] |
| SEC-07 | Least privilege for integrations and deployment | Team · Platform | Check deployed service accounts, roles, connector permissions and promotion identities against approved scope. Review segregation of duties and access review evidence. | [Gateway policies][POL], [Runtime Fabric deployment][RTF], [OWASP API Security Top 10][OWASP] |
| SEC-08 | Resource consumption controls | Team · Platform | Verify deployed rate limiting or SLA policies, quotas, request size limits and timeouts at the correct layer. Confirm limits on expensive operations and workflow abuse controls using authorized functional checks. | [Gateway policies][POL], [HTTP Listener][HTTPLIST], [OWASP API Security Top 10][OWASP] |
| SEC-09 | Controlled outbound destinations and external APIs | Team · Review | Review destination allowlists, runtime egress policy and explicit validation of data from untrusted upstream services. Inspect configured static destinations where applicable. | [CloudHub 2.0 networking][CLOUDNET], [OWASP API Security Top 10][OWASP] |
| SEC-10 | Inventory and dependency risk | Team · CI | Generate an inventory or SBOM and compare against an approved, versioned advisory snapshot and license rules. Retain deployment evidence for retired API versions and endpoints. | [Mule Maven Plugin][MAVEN], [Exchange lifecycle][LIFECYCLE], [OWASP API Security Top 10][OWASP] |
| SEC-11 | Browser and gateway controls | Team · Platform | For browser-facing APIs, confirm configured CORS origins, methods and credential policy. Verify TLS termination point, policy order and approved network boundaries against deployment evidence. | [Gateway policies][POL], [CloudHub 2.0 networking][CLOUDNET], [Mule TLS][TLS], [OWASP API Security Top 10][OWASP] |
| SEC-12 | XML external entity handling | Mule · Local | Flag production XML entity expansion enabled in applicable APIKit parser settings unless an approved use case and compensating controls are recorded. Confirm the effective setting in the pinned APIKit version. | [APIKit REST XML reference][APIKIT], [OWASP API Security Top 10][OWASP] |
| OPS-01 | Structured, correlated logging | Mule · Local | Check project-owned logger patterns, known correlation fields and production levels where configuration is available. Verify cross-service propagation and platform overrides with deployment evidence. | [Mule logging][LOG], [Correlation IDs][CORR] |
| OPS-02 | Flow and connector metrics | Mule · Platform | Check dashboards and alert routing for errors, latency, throughput and resource saturation. Record ownership and test notification delivery. | [Anypoint Monitoring][MON] |
| OPS-03 | CloudHub or Runtime Fabric deployment configuration | Mule · Platform | Verify environment and target, runtime/Java, replicas, CPU and memory, network/ingress, protected properties and approval settings appropriate to the target. | [CloudHub 2.0 deployment][CLOUD], [CloudHub 2.0 Maven deployment][CLOUDMAVEN], [CloudHub 2.0 networking][CLOUDNET], [Runtime Fabric deployment][RTF], [Protected CloudHub properties][CLOUDSEC] |
| OPS-04 | Deployment recovery and continuity | Team · Review | Review rollback to pinned artifacts and specs, alert ownership, persistent state recovery and rollback drills. Validate documented backup/restore and data retention procedures. | [CloudHub 2.0 deployment][CLOUD], [Runtime Fabric deployment][RTF], [Object Store v2][STORE], [Exchange lifecycle][LIFECYCLE] |
| OPS-05 | Stable API Manager autodiscovery | Mule · Local | Resolve autodiscovery's flowRef to its intended entry flow and check that the API instance property is declared. The referenced entry flow uses an HTTP Listener. Verify the instance ID and policy attachment in the target environment. | [API Autodiscovery][DISC], [Gateway policies][POL] |
| OPS-06 | Console and operational endpoints | Team · Platform | Review exposure and authentication of APIKit consoles, health endpoints and operations routes. Check actual ingress rules per environment. | [APIKit REST XML reference][APIKIT], [CloudHub 2.0 networking][CLOUDNET], [OWASP API Security Top 10][OWASP] |

## Testing and release

| ID | Check | Basis and evidence | What to verify | Sources |
| --- | --- | --- | --- | --- |
| TEST-01 | Repeatable automated MUnit suite | Mule · CI | Run MUnit in Maven CI under the intended runtime and Java versions. Verify the test report and failure behavior. | [MUnit][MUNIT], [MUnit Maven plugin][MUNITMAVEN], [Mule Java support][JAVA] |
| TEST-02 | Targeted test assertions and mocks | Mule · CI | Check the suite covers output, state, and error outcomes. Mock appropriate connector calls, verify interactions, and keep dedicated integration tests for real connector and security-policy behavior. | [MUnit][MUNIT], [MUnit mocks][MUNITMOCK] |
| TEST-03 | Risk-based coverage gates | Team · CI | Enforce configured application/resource/flow coverage thresholds if adopted. Track changed, critical and error paths separately from aggregate coverage. | [MUnit coverage][COVERAGE], [MUnit Maven plugin][MUNITMAVEN] |
| TEST-04 | Contract and negative behavior | Team · CI | Run contract tests for success, invalid input, authentication/authorization failures, response headers, pagination, schema examples and error envelopes. Run spec compatibility checks before publish. | [API Designer][DESIGN], [APIKit error handling][APIKITERR], [OAS 3.1.2][OAS31], [RAML 1.0 specification][RAML] |
| TEST-05 | Safe and repeatable promotion | Team · CI | Promote the same versioned artifact across environments, track source revision and dependency inputs, retain validation and test evidence, and run supported post-deploy smoke checks. | [Mule Maven Plugin][MAVEN], [CloudHub 2.0 Maven deployment][CLOUDMAVEN], [Exchange asset creation][EXCHANGE] |
| TEST-06 | Performance and recovery qualification | Team · CI | Test realistic payload sizes, concurrency, retry storms, queue/batch backlog, timeouts and recovery behavior. Keep documented budgets and environment assumptions. | [Batch jobs][BATCH], [Mule streaming][STREAM], [Until Successful][RETRY], [Anypoint Monitoring][MON] |

[APIKIT]: https://docs.mulesoft.com/apikit/latest/apikit-4-xml-reference
[APIKITERR]: https://docs.mulesoft.com/apikit/latest/apikit-error-handling-reference
[APIKITREST]: https://docs.mulesoft.com/apikit/latest/apikit-4-for-rest
[APIKITVERS]: https://docs.mulesoft.com/release-notes/apikit/apikit-release-notes
[APILED]: https://www.mulesoft.com/lp/whitepaper/api/api-led-connectivity
[APP]: https://docs.mulesoft.com/mule-runtime/latest/mule-app-dev
[AUTH]: https://api-security.owasp.org/editions/2023/en/0x11-t10/
[BATCH]: https://docs.mulesoft.com/mule-runtime/latest/batch-processing-concept
[CACHE]: https://www.rfc-editor.org/rfc/rfc9111.html
[CLOUD]: https://docs.mulesoft.com/cloudhub-2/ch2-deploy
[CLOUDMAVEN]: https://docs.mulesoft.com/mule-runtime/latest/deploy-to-cloudhub-2
[CLOUDNET]: https://docs.mulesoft.com/cloudhub-2/ch2-networking-guide
[CLOUDSEC]: https://docs.mulesoft.com/cloudhub-2/ch2-protect-app-props
[CORR]: https://docs.mulesoft.com/mule-runtime/latest/correlation-id
[COVERAGE]: https://docs.mulesoft.com/munit/latest/munit-coverage-report
[DB]: https://docs.mulesoft.com/db-connector/latest/database-connector-select
[DESIGN]: https://docs.mulesoft.com/design-center/design-create-publish-api-specs
[DISC]: https://docs.mulesoft.com/mule-gateway/mule-gateway-autodiscovery-overview
[DW]: https://docs.mulesoft.com/dataweave/latest/dataweave-streaming
[DWMODULES]: https://docs.mulesoft.com/dataweave/latest/dataweave-create-module
[ERRORS]: https://docs.mulesoft.com/mule-runtime/latest/mule-error-concept
[EXCHANGE]: https://docs.mulesoft.com/exchange/to-create-an-asset
[EXEC]: https://docs.mulesoft.com/mule-runtime/latest/execution-engine
[GOV]: https://docs.mulesoft.com/api-governance/
[GOVCLI]: https://docs.mulesoft.com/anypoint-cli/latest/api-governance
[HTTP]: https://www.rfc-editor.org/rfc/rfc9110.html
[HTTPLIST]: https://docs.mulesoft.com/http-connector/latest/http-listener-ref
[HTTPREF]: https://docs.mulesoft.com/http-connector/latest/http-documentation
[HTTPREQ]: https://docs.mulesoft.com/http-connector/latest/http-request-ref
[IDEMP]: https://docs.mulesoft.com/mule-runtime/latest/idempotent-message-validator
[JAVA]: https://docs.mulesoft.com/general/java-support
[JSON]: https://json-schema.org/draft/2020-12/json-schema-validation
[LIFECYCLE]: https://docs.mulesoft.com/exchange/lifecycle
[LOG]: https://docs.mulesoft.com/mule-runtime/latest/logging-in-mule
[MAVEN]: https://docs.mulesoft.com/mule-runtime/latest/mmp-concept
[MEWL]: syntax.md
[MON]: https://docs.mulesoft.com/monitoring/
[MUNIT]: https://docs.mulesoft.com/munit/latest/
[MUNITMAVEN]: https://docs.mulesoft.com/munit/latest/munit-maven-plugin
[MUNITMOCK]: https://docs.mulesoft.com/munit/latest/mock-event-processor
[OAS20]: https://spec.openapis.org/oas/v2.0.html
[OAS30]: https://spec.openapis.org/oas/v3.0.4.html
[OAS31]: https://spec.openapis.org/oas/v3.1.2.html
[OAS32]: https://spec.openapis.org/oas/v3.2.0.html
[ONERROR]: https://docs.mulesoft.com/mule-runtime/latest/on-error-scope-concept
[OWASP]: https://api-security.owasp.org/editions/2023/en/0x11-t10/
[PACKAGE]: https://docs.mulesoft.com/mule-runtime/latest/package-a-mule-application
[POL]: https://docs.mulesoft.com/mule-gateway/policies-included-directory
[PROBLEM]: https://www.rfc-editor.org/rfc/rfc9457.html
[PROPS]: https://docs.mulesoft.com/mule-runtime/latest/configuring-properties
[RAML]: https://raw.githubusercontent.com/raml-org/raml-spec/master/versions/raml-10/raml-10.md
[RAML08]: https://raw.githubusercontent.com/raml-org/raml-spec/master/versions/raml-08/raml-08.md
[REDELIVERY]: https://docs.mulesoft.com/mule-runtime/latest/redelivery-policy
[RETRY]: https://docs.mulesoft.com/mule-runtime/latest/until-successful-scope
[RFCJSON]: https://www.rfc-editor.org/rfc/rfc8259.html#section-4
[RTF]: https://docs.mulesoft.com/runtime-fabric/latest/deploy-to-runtime-fabric
[RULESETS]: https://docs.mulesoft.com/api-governance/create-custom-rulesets
[SCHED]: https://docs.mulesoft.com/mule-runtime/latest/scheduler-concept
[SECUREPROPS]: https://docs.mulesoft.com/mule-runtime/latest/secure-configuration-properties
[STORE]: https://docs.mulesoft.com/object-store/
[STREAM]: https://docs.mulesoft.com/mule-runtime/latest/streaming-about
[TLS]: https://docs.mulesoft.com/mule-runtime/latest/tls-configuration
[TRY]: https://docs.mulesoft.com/mule-runtime/latest/try-scope-concept
[TX]: https://docs.mulesoft.com/mule-runtime/latest/transaction-management
[YAML]: https://yaml.org/spec/1.2.2/
