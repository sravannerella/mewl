# Working with Mewl

Use a project-named `.mewl` file when creating a Mule application or changing flows managed by Mewl. Mewl reads YAML and generates Mule XML. For an existing project, run `mewl .` in the directory with the POM and Mule XML to import supported flows. Treat the generated XML as output for the files listed in the Mewl document.

## Write flows

- Declare connectors with a pinned `group:artifact:version`. Reuse the versions from an existing project's POM.
- Use the component name as the first key and place its attributes in that key's mapping. Use `{}` for an empty mapping. Core names such as `logger` can be bare. Qualify connector and Enterprise Edition names, such as `http:listener` and `ee:transform`.
- Put `children`, `description`, `documentation`, and `text` beside the component key. Use `files` to select the XML paths under `src/main/mule`.
- Put DataWeave files under `resources/` and reference them with `resource` inside the transform. Use `text: |` for inline DataWeave. For example

```yaml
steps:
  - logger: { message: Processing order }
  - ee:transform: {}
    children:
      - ee:message: {}
        children:
          - ee:set-payload: { resource: dw/order.dwl }
```

## Generate and verify

1. Run `mewl . --name order-api` for a fresh project. Add `--with-config` when the starter needs `resources/config/common.yaml`.
2. Run `mewl install order-api.mewl` when connector versions change. Use `mewl model --project .` to inspect a prepared project or `mewl model --stdin < order-api.mewl` to look up cached versions declared by the document. Use the connector model to check required attributes, allowed values, and child components.
3. Run `mewl validate order-api.mewl --json` and fix diagnostics before running `mewl generate order-api.mewl`.
4. Review the generated XML paths and dependency versions. Keep unrelated project files outside the change.

For repository work, update the CLI and extension together when changing the Mewl syntax. Exclude generated `target/` and `node_modules/` directories from commits.
