# Working on this Mewl project

See [AGENTS.md](AGENTS.md) for the CLI command reference. Keep unrelated files and deployment settings intact.

## Choose the source to edit

- For a structural change, work in the project's `.mewl` file. This includes adding or restructuring endpoints or flows, changing connector wiring, and changing shared error handling. On an XML-only project, run `mewl .` from the Mule project root to import the current XML. If a `.mewl` file already exists, compare it with the affected XML and reconcile drift before generating. `mewl .` reuses an existing authoring file. If a fresh import is needed for comparison, import a disposable project copy with no `.mewl` file and merge the relevant changes back.
- For a small XML edit, such as changing a logger message or a single setting, edit the affected XML directly when appropriate. If that file is managed by Mewl, mirror the change in its `.mewl` source before the next generation. Keep shared behavior changes in the authoring file.
- For an external DataWeave script, edit the `.dwl` file directly when its location, output target and flow wiring stay the same. In an existing Mule project, edit the deployed resource under `src/main/resources/` and update a starter copy under `resources/` if both are maintained. Edit `.mewl` when moving a script, changing how the flow invokes it, or changing inline DataWeave.

## Author and verify

- Use shorthand for Mule Core components such as `logger` and `flow-ref`. Qualify connector components, for example `http:listener`.
- Reuse the project's connector versions. Run `mewl install` after changing dependencies. In VS Code, open **Mewl: Show Connector Model** to look up parameters and supported children. In the CLI, use `mewl model --file <project.mewl> --component <parent> --child <child> --parameters` for nested connection attributes.
- Add environment configuration with `mewl . --with-config`. Use `common.yaml` for shared settings and `dev.yaml`, `qa.yaml`, and `prod.yaml` for environment-specific settings. Set `mule.env` at deployment. Declare the Secure Configuration Properties module for `secure-<environment>.yaml` files. Keep encrypted values in those files and supply `mule.key` at deployment.
- Put every DataWeave Transform output in its own `.dwl` file. Reference the file from `transform.payload`, `transform.attributes`, or the appropriate entry in `transform.variables`. Do not use inline `text`, scalar Transform output values, or inline `#[...]` for these outputs. Use `src/main/resources/dw/` in an existing Mule project or `resources/dw/` in a Mewl starter.
- Share repeated Salesforce operations. When endpoints differ only in SOQL, set a trusted query in `vars.salesforceQuery` in each endpoint and call the same `query-salesforce` flow under `common/salesforce-common.xml`. That flow runs the single `salesforce:query` with `#[vars.salesforceQuery]` in its `salesforce:salesforce-query` child. Keep caller-specific mappings in the endpoint. Use approved query templates and bound values where supported.
- Set the health response's `timestamp` with `now()` in the Mule application's response DataWeave script. A Salesforce server timestamp or database result can establish connectivity without becoming the response timestamp.
- Run `mewl syntax` for the local authoring guide. Use `mewl syntax on_error` for flow and Try handlers. Put `strategy`, `error_type`, and `steps` under `on_error`.
- After a structural change, run `mewl validate <project.mewl> --json` and fix diagnostics. Run `mewl generate <project.mewl>` from the project root, review the XML and resource diff, and run applicable tests. For direct resource or XML edits, run the relevant project tests and review the source diff.
