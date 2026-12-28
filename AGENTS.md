# Working with Mewl

Use a project-named `.mewl` file when creating a Mule application or changing flows managed by Mewl. Mewl reads YAML and generates Mule XML. For an existing project, run `mewl .` in the directory with the POM and Mule XML to import supported flows. Treat the generated XML as output for the files listed in the Mewl document.

Use the [Mewl skill](skills/mewl/SKILL.md) for the portable authoring workflow. See [agent setup](skills/README.md) to install it in another project.

## Write flows

- Declare connectors with a pinned `group:artifact:version` or a saved nickname. Use `nickname:version` to choose an exact version. Reuse the versions from an existing project's POM.
- Use the component name as the first key and place its attributes in that key's mapping. Use `{}` for an empty mapping. Core names such as `logger` can be bare. Qualify connector names such as `http:listener`. Use the `transform` shorthand for Enterprise Edition DataWeave transforms.
- Put `children`, `description`, `display`, and `text` beside the component key. Use `files` to select the XML paths under `src/main/mule`.
- Use one Transform Message per stage for independent variable assignments. Group values that are read together in a DataWeave object. Preserve the order of dependent assignments. Keep literals and up to three lines of DataWeave logic inline. Use `.dwl` resources for longer or reused scripts.
- Use clear variable names and action-oriented flow names. Reuse a flow such as `query-salesforce-records` when only the SOQL changes. Set a trusted `vars.soqlQuery` in the caller and reference it from the shared `salesforce:salesforce-query` child. Generate health timestamps with Mule's `now()`.

```yaml
steps:
  - logger: { message: Processing order }
  - transform: { payload: dw/order.dwl }
```

Use `when` and `otherwise` on Choice, `routes` on Scatter-Gather and First Successful, and `steps` on processor scopes. Use `on_error` on flows or Try with a list of `strategy`, `error_type`, and `steps`. Run `mewl syntax on_error` for complete examples. For managed APIs, configure `api-gateway:autodiscovery` with an API Manager instance ID and a real flow reference.

## Generate and verify

Use the [local syntax guide](docs/syntax.md) or `mewl syntax` for the authoring format. Use the [CLI reference](docs/cli.md) for all subcommands, their arguments, and when to run them. Check the installed version with `mewl --version` and use `mewl help <command>` for exact flags.

1. Run `mewl . --name order-api` for a fresh project. Add `--with-config` when the starter needs `.mewl/config/common.yaml`.
2. Run `mewl install order-api.mewl` when required connector models are missing. Use `mewl model --file order-api.mewl --module http --role config` to list configurations, then use `--component http:listener-config` for one component. Use `--child <qualified-name> --parameters` for nested attributes.
3. Run `mewl validate order-api.mewl --json`, fix diagnostics, and preview planned changes with `mewl generate order-api.mewl --dry-run --json` before generating.
4. Review the generated XML paths and dependency versions. Keep unrelated project files outside the change.

For repository work, update the shared authoring schema in `vscode/mewl-schema.json` when changing Mewl syntax, IntelliSense, or hover help. Exclude generated `target/` and `node_modules/` directories from commits.
