# Working on this Mewl project

Edit the project’s `.mewl` file to add or change Mule flows. Treat the XML listed under `files` as generated output. Keep unrelated Mule files and existing deployment configuration intact. See [AGENTS.md](AGENTS.md) for the CLI workflow and command reference.

- Use shorthand for Mule Core components such as `logger` and `flow-ref`. Qualify connector components, for example `http:listener`.
- Use the project’s existing connector versions. Run `mewl install` after changing dependencies. In VS Code, open **Mewl: Show Connector Model** to look up valid components, required parameters, and allowed values. For one nested connection, use `mewl model --component <parent> --child <child> --parameters` with `--file <project.mewl>`.
- Keep DataWeave scripts under `resources/dw/` and reference them with paths such as `dw/response.dwl`. Use `{ text: ... }` for inline DataWeave scripts or a scalar for a literal such as `httpStatus: 500`.
- Run `mewl syntax` for the local authoring guide. For flow or Try error handlers, run `mewl syntax on_error` and use `strategy`, `error_type`, and `steps` under `on_error`.
- Run `mewl validate --json` and fix diagnostics. Then run `mewl generate` to update the Mule XML and review the diff.
