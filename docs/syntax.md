# Mewl authoring syntax

Read this guide locally with `mewl syntax`. Run `mewl syntax <topic>` to show one section. Use `mewl install order-api.mewl` to load pinned connector models, then use `mewl model --file order-api.mewl` with `--module`, `--search`, `--role`, or `--component` to look them up. The model describes Mule components and their parameters. The examples here show how to write them in Mewl YAML.

## layout

A Mewl file defines the project coordinates, dependencies, configurations, and flow files. This is a complete example.

```yaml
name: order-api
group: com.example
version: "1.0.0"
dependencies:
  - org.mule.connectors:mule-http-connector:1.10.3
configs:
  fileName: global.xml
  components:
    - http:listener-config:
        name: health-http
        connection: { host: localhost, port: 8081 }
files:
  - fileName: order-api.xml
    flows:
      - name: health
        source:
          http:listener: { config-ref: health-http, path: /api/v1/health }
        steps:
          - flow-ref: { name: health-implementation }
  - fileName: implementation/get-health.xml
    flows:
      - name: health-implementation
        kind: subflow
        steps:
          - set-payload: { value: '#[{status: "ok"}]', mimeType: application/json }
```

Paths in `fileName` are relative to `src/main/mule`. A flow may omit `source`. A subflow has `steps` and may be called with `flow-ref`. It has no source or local `on_error`.

## components

Start a component with its component name and put its parameters in the value mapping. Use `{}` when there are no parameters. Use bare names for Mule Core and qualified names for connectors. Put `children`, `description`, `display`, or `text` alongside the component key when applicable.

```yaml
- http:listener-config: { name: secure-http }
  children:
    - http:listener-connection: { host: localhost, port: 8443, protocol: HTTPS }
      children:
        - tls:context: {}
          children:
            - tls:key-store: { path: types/server.p12, password: "${tls.password}" }
```

A configuration goes under `configs.components`, an event source goes under `source`, and processors go in `steps`. Check a connector’s cached model for parameters, allowed values, compatible configuration types for `config-ref`, and nested children.

```sh
mewl model --file salesforce-sapi.mewl --module salesforce --search timestamp
mewl model --file salesforce-sapi.mewl --module salesforce --role config
mewl model --file salesforce-sapi.mewl --component salesforce:get-server-timestamp
mewl model --file salesforce-sapi.mewl --component salesforce:sfdc-config --child salesforce:basic-connection --parameters
```

## on_error

On a flow, place `on_error` beside `steps`. In a Try, place it inside the `try` mapping beside that Try's `steps`. Each list item uses `strategy` (`continue` or `propagate`), `error_type` (such as `ANY`), and a nonempty `steps` list. Use a specific error type before an `ANY` fallback.

```yaml
files:
  - fileName: order-api.xml
    flows:
      - name: order-api
        steps:
          - try:
              steps:
                - logger: { message: Processing request }
              on_error:
                - strategy: continue
                  error_type: ANY
                  steps:
                    - set-variable: { variableName: httpStatus, value: '#[500]' }
        on_error:
          - strategy: propagate
            error_type: ANY
            steps:
              - logger: { level: ERROR, message: "Unhandled flow error" }
```

`on-error-continue` and `on-error-propagate` are the generated Mule XML element names. In Mewl shorthand, use `on_error` with the corresponding `strategy` and spell the type field `error_type`.

Use Try for a connector error that needs local recovery or mapping. Let the flow's existing handler own other failures. When flows share the same policy, define a named global handler and reference it with `on_error_ref`. Each flow can use one handler form.

```yaml
files:
  - fileName: common/error.xml
    configs:
      - error-handler:
          name: shared-errors
          on_error:
            - strategy: propagate
              error_type: ANY
              steps:
                - logger: { level: ERROR, message: "Unhandled flow error" }
  - fileName: order-api.xml
    flows:
      - name: order-api
        steps:
          - logger: { message: Processing order }
        on_error_ref: shared-errors
```

The top-level `error-handler` maps to a named Mule global element. Use `on_error` to define its ordered handlers. The referencing flow emits `<error-handler ref="shared-errors"/>`.

## routers

Use `when` and `otherwise` inside Choice. Scatter-Gather and First Successful take `routes`, a list whose items are each a list of processors. Scatter-Gather requires at least two routes.

```yaml
- choice:
    when:
      - expression: "#[payload != null]"
        steps:
          - logger: { message: Has payload }
    otherwise:
      - logger: { message: Empty payload }
- scatter-gather:
    routes:
      - - logger: { message: First route }
      - - logger: { message: Second route }
```

## scheduler

A Scheduler source takes one scheduling strategy. Use a `fixed-frequency` mapping or a `cron` mapping.

```yaml
source:
  scheduler:
    fixed-frequency: { frequency: 5, timeUnit: MINUTES }
```

## transform

Use one Transform Message per stage for all independent variable assignments. Replace runs of Set Variable and adjacent variable-only transforms with one `transform.variables` mapping. Group values that are read together in one DataWeave object, such as `vars.requestParams.page` and `vars.requestParams.pageSize`. Keep a separate stage when an output depends on a prior variable or a changed Mule event. Give variables meaningful camelCase names and flow references action-oriented targets. Mewl generates Studio labels for transforms and flow references. Set `display` to override a label.

Keep literals and expressions with up to three lines of logic inline. Use a `#[...]` expression or `{ text: ... }` for a complete inline script. Put longer or reused scripts in a `.dwl` resource and reference their paths.

```yaml
- transform:
    variables:
      requestParams: '#[{ page: 1, pageSize: 20, sortField: "Name" }]'
      soqlQuery: dw/account-query.dwl
  display: Prepare account query and page metadata
- flow-ref: { name: query-salesforce-records }
  display: Query Salesforce records
- transform:
    payload: dw/account-response.dwl
    variables:
      httpStatus: 200
      recordCount: '#[sizeOf(payload)]'
  display: Build account response
```


## environment_config

Use `mewl . --with-config` to add configuration for the environments in `.mewl/defaults.yaml`. With no file, the built-in environments are dev, QA, and prod. Run `mewl defaults` to inspect the effective settings. Add `--with-deps secure-properties:1.3.1` when the project needs environment-specific encrypted values.

```yaml
configs:
  components:
    - global-property: { name: mule.env, value: dev }
    - configuration-properties: { file: 'config/${mule.env}.yaml' }
    - configuration-properties: { file: config/common.yaml }
    - secure-properties:config:
        name: EnvironmentSecrets
        file: 'config/secure-${mule.env}.yaml'
        key: '${mule.key}'
```

Put shared values in `common.yaml` and environment-specific values in `dev.yaml`, `qa.yaml`, or `prod.yaml`. Use encrypted values in the corresponding `secure-*.yaml` files and `${secure::property.name}` references in flows. Set `mule.env` and supply `mule.key` at deployment. Mewl copies the matching resources into `src/main/resources/config/` when generating.

## dynamic_evaluate

Use `ee:dynamic-evaluate` to evaluate a trusted DataWeave script selected by an expression. Keep variable inputs in the optional `ee:parameters` child. The Mule EE runtime supplies this component.

```yaml
- ee:dynamic-evaluate:
    expression: "#[vars.trustedScript]"
    target: result
  children:
    - ee:parameters: {}
      text: '#[{orderId: vars.orderId}]'
```

## apikit

Set root `api: true` to require a named APIKit config and an HTTP entry flow that reaches its router. Mewl sets this flag when you initialize with `--with-api`. Use one HTTP listener per APIKit config. Contract operations live in dispatch and implementation flows without separate listeners.

The APIKit starter uses a listener and router in the main flow and references `APIKIT_ERROR_HANDLER` from `common/error.xml`. The handler sets the JSON error payload and status used by the listener. [Reusable APIKit errors](apikit-errors.md) APIKit dispatches to a flow named by the HTTP method, resource path, and APIKit config name. For example, `get:\health:sample-api` handles `GET /health` for the `sample-api` config. Use backslashes for path separators and parentheses for parameters in native flow names. For example, keep `/orders/{id}` in RAML or OpenAPI and name its dispatch flow `get:\orders\(id):sample-api`. Use a plain or single-quoted YAML scalar. Explicit APIKit mapping resources use contract paths with braces.

```yaml
files:
  - fileName: sample.xml
    flows:
      - name: sample
        source:
          http:listener: { config-ref: health-http, path: '/api/v1/*' }
        steps:
          - apikit:router: { config-ref: sample-api }
        on_error_ref: APIKIT_ERROR_HANDLER
      - name: get:\health:sample-api
        steps:
          - flow-ref: { name: health-implementation }
```
