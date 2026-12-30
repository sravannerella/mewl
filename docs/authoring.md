# Write Mewl YAML

Prefer a compatible Anypoint Exchange connector that supports the requested operation. Inspect existing dependencies and cached models, then search Exchange. Use `http:request` when no usable Exchange connector supports that operation.

Declare connectors as a nickname, `nickname:version`, or `group:artifact:version`. Each line can use a different group ID. This shorthand uses the `mule-plugin` classifier. The mapping form supports other classifiers, types, and scopes.

```yaml
dependencies:
  - org.mule.connectors:mule-http-connector:1.12.3

configs:
  fileName: global.xml
  components:
    - http:listener-config:
        name: health-http
        connection: { host: localhost, port: "8081" }
```

Root configuration components go under `configs.fileName`, which defaults to `global.xml`. Put a reusable error handler in a separate `files[].configs` entry when it belongs in a dedicated file such as `common/error.xml`.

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

Put independent variable assignments for the same stage in one Transform Message. Use an object variable for values the flow reads together, such as pagination and sorting settings. Keep literals and up to three lines of DataWeave logic inline. Keep longer or shared scripts in `.dwl` resources relative to `.mewl/` or `src/main/resources/`. Use `{ resource: ... }` for files with another extension.

```yaml
- transform:
    payload: dw/payload.dwl
    attributes: dw/attributes.dwl
    variables:
      orderId: dw/order-id.dwl
      httpStatus: 200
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

A flow can omit `source`. Use `kind: subflow` for a Mule subflow. Add an optional `description` to a flow, component, or error handler to emit `doc:description`. Set `display` beside the component key to emit `doc:name`. Existing `documentation.name` values are still accepted.

Put resource files under `.mewl/` and reference them directly from components. For example, `resource: dw/health-check.dwl` copies `.mewl/dw/health-check.dwl` to `src/main/resources/dw/health-check.dwl` on generation. Mewl adds missing references such as `${test.path}` as nested blank keys in `config/common.yaml` on generation or when you save a Mewl file in VS Code. Existing values are preserved. To use another property file, declare `configuration-properties` under `configs.components` and set `file`.

## API checks

Initialization creates `.mewl/api-checks.yaml` with the project’s APIKit contract path when one is available. With `--with-api`, the starter contract is named after the project. For an app without a contract, `mewl check --file .mewl/api-checks.yaml` can discover a single local APIKit contract once added. Set `spec` explicitly or pass `--spec` to select one.

## Environment configuration

Run `mewl . --with-config` to create `config/common.yaml` for shared settings and `config/dev.yaml`, `config/qa.yaml`, and `config/prod.yaml` for environment-specific values. New files go under `.mewl/config/`. On initialization, Mewl stages referenced resources from existing Maven projects and older `resources/` directories under `.mewl/`. Generation copies authored resources to `src/main/resources/`.

If you declare the Secure Configuration Properties module, `--with-config` also adds `config/secure-dev.yaml`, `config/secure-qa.yaml`, and `config/secure-prod.yaml` as empty YAML files. For example, run `mewl . --with-config --with-deps secure-properties:1.3.1` to add both kinds of files. Run `mewl install` to resolve the module before generating.

The generated Mule configuration uses `${mule.env}` in the file paths and defaults to `dev` for newly configured projects. Set `mule.env` to `qa` or `prod` in the deployment properties, or start a local runtime with `-Dmule.env=qa`. Keep environment-specific keys in the selected environment file and shared keys in `common.yaml`. Property sync leaves keys already present in environment files there. Supply `mule.key` through deployment secret settings and add encrypted values to the secure files.

## Secure Configuration Properties

Declare the exact Secure Configuration Properties module version in `dependencies` or the project's `pom.xml`, then run `mewl install` to load metadata from that version's connector JAR. In VS Code, **Install connector models** on an unresolved dependency runs the same installation. A declared dependency identifies the module version. Installation supplies its configuration and child component model.

```yaml
dependencies:
  - com.mulesoft.modules:mule-secure-configuration-property-module:1.3.1
configs:
  fileName: global.xml
  components:
    - secure-properties:config:
        name: Secrets
        file: config/secure.yaml
        key: "${mule.key}"
```

Supply `mule.key` through the deployment secret configuration. Package the encrypted property resource at the declared path under `src/main/resources/` or `.mewl/`, and refer to its keys with `${secure::sf.password}`. Match the module's encryption settings to the encrypted file. Use `mewl model --component secure-properties:config --child secure-properties:encrypt --parameters` to inspect options for the installed model.
