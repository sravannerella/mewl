# Experimental MUnit generation

Run these commands from a Mule Maven project with existing flows in `src/main/mule`. If the project only has an application `.mewl` file, run `mewl generate` first.

```sh
mewl generate tests
# Add cases and expectations to application.tests.mewl.
mewl generate tests --dry-run
mewl generate tests
mvn -f pom.mewl-tests.xml test
```

The first run creates a starter with the discovered flows and empty case lists. Once you supply expectations, Mewl generates one native MUnit test per suite and runs each case through MUnit parameterization. Use `--file orders.tests.mewl` to choose the definition path and `--project path/to/orders` to select a project. Each project uses one test definition as its source for generated test files. The application workflow keeps its own `.mewl`, Mule XML, and `pom.xml`.

## Test definition

```yaml
version: 1
tests:
  - name: account-lookup
    flow: lookup-account
    mocks:
      - functionality: salesforce
        name: lookup-result
        processor: salesforce:query
        attributes: { config-ref: salesforce-config }
        payload: [{ Id: test-account }]
    cases:
      - name: lookup-by-name
        input: { name: Example }
        expect: { payload: [{ Id: test-account }] }
      - name: lookup-by-id
        input: { id: test-account }
        expect: { payload: [{ Id: test-account }] }
  - name: health
    flow: api-main
    http: { method: GET, path: /api/v1/health, port: 8081 }
    cases:
      - name: healthy
        expect: { status: 200 }
```

Use the names of actual flows or subflows. A suite without `http` invokes its target directly. An HTTP suite enables the target flow’s listener in MUnit and sends JSON requests to `127.0.0.1`. The port can be omitted for a literal listener port. For a property-backed port, supply the value the listener uses in the test environment. HTTP cases can add request `headers` and assert the response status, JSON payload, or both. An explicit `payload: null` asserts a null payload.

Mocks apply to the entire suite. A mock must match a processor in the target flow or a flow it reaches through a static flow reference. Use `payload` to return JSON or `error` with a Mule error type such as `HTTP:CONNECTIVITY`. Configure test-safe connection settings and mock external calls before running the suite.

## Generated files

| Path | Purpose |
| --- | --- |
| `src/test/munit/mewl-*.xml` | Native MUnit suites |
| `src/test/resources/config/mewl/` | Native MUnit parameterization YAML |
| `src/test/resources/fixtures/mewl/` | JSON inputs and expectations |
| `src/test/resources/mocks/<functionality>/` | Mock responses grouped by integration |
| `pom.mewl-tests.xml` | Test POM derived from the project POM, with MUnit dependencies and plugin |
| `.mewl/generated-tests.json` | Tracks generated files so regeneration can preserve edits and remove obsolete outputs |

Use Maven and a JDK supported by the Mule project to run the tests. Mewl reuses the version declared by the existing MUnit runner or plugin and otherwise defaults to 3.3.0. Set `munit_version` in the test definition to choose a version for the entries Mewl adds. Existing MUnit entries are copied as written.

## Postman collection

```sh
mewl generate tests --file orders.tests.mewl --postman
```

Import `postman/mewl-tests.postman_collection.json` into Postman. The collection includes the HTTP cases and their assertions. Run it against a separately started local test instance. MUnit mocks are active only during Maven test execution.
