# Write Mewl YAML

Declare connectors as a nickname, `nickname:version`, or `group:artifact:version`. Each line can use a different group ID. This shorthand uses the `mule-plugin` classifier. The mapping form supports other classifiers, types, and scopes.

```yaml
dependencies:
  - org.mule.connectors:mule-http-connector:1.10.3

configs:
  fileName: global.xml
  components:
    - http:listener-config:
        name: health-http
        connection: { host: localhost, port: "8081" }
```

All config components go in one file under `src/main/mule`. Set `configs.fileName` once or omit it to use `global.xml`.

Use `files` to group flows by their output path relative to `src/main/mule`. See the [sample YAML](../sample/sample.mewl).

```yaml
files:
  - fileName: greeting-api.xml
    flows:
      - name: greeting
        steps:
          - logger: { message: Hello }
```

Mule Core components support short names such as `logger` and `flow-ref`. Use qualified names such as `http:listener` and `vm:listener` for connector components. When a bare connector name has one match, VS Code offers a Quick Fix. When several match, validation lists the qualified choices.

Use the component name as the key and its parameters as the value. Write `logger: {}` for a component without parameters. Optional metadata such as `description` sits beside the component key.

Transform accepts DataWeave paths relative to `resources/`, a scalar such as `httpStatus: 500`, or an inline expression such as `payload: "#[payload.name]"`. Use `{ text: ... }` for a full inline DataWeave script and `{ resource: ... }` when a file path doesn’t end in `.dwl`.

```yaml
- transform:
    payload: dw/payload.dwl
    attributes: dw/attributes.dwl
    variables:
      orderId: dw/order-id.dwl
      httpStatus: 500
- choice:
    when:
      - expression: "#[payload != null]"
        steps:
          - logger: { message: Received payload }
    otherwise:
      - logger: { message: Empty payload }
- scatter-gather:
    routes:
      - - logger: { message: First route }
      - - logger: { message: Second route }
```

Use `steps` inside `foreach`, `try`, `async`, and `until-successful`. `first-successful` and `round-robin` also accept `routes`. Use `on_error` within a flow or Try. Each handler has a `strategy` of `continue` or `propagate`, an `error_type`, and `steps`. A Scheduler source accepts `fixed-frequency` or `cron`. Batch jobs use `batch:process-records` with one or more `batch:step` children.

Add API Autodiscovery under `configs.components` when deploying a managed API. Supply your API Manager instance ID and the flow it manages.

```yaml
- api-gateway:autodiscovery: { apiId: "${api.id}", flowRef: order-api }
```

A flow can omit `source`. Use `kind: subflow` for a Mule subflow. Add an optional `description` to a flow, component, or error handler to emit `doc:description`.

Put resource files under `resources/` and reference them directly from components. For example, `resource: dw/health-check.dwl` copies `resources/dw/health-check.dwl` to `src/main/resources/dw/health-check.dwl` on generation. Mewl adds missing references such as `${test.path}` as nested blank keys in `config/common.yaml` on generation or when you save a Mewl file in VS Code. Existing values are preserved. To use another property file, declare `configuration-properties` under `configs.components` and set `file`.
