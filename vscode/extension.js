const { execFile } = require("node:child_process");
const { existsSync } = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");
const { isMap, isPair, parseDocument, visit } = require("yaml");

function isApplication(document) {
  return document.uri.scheme === "file" && document.languageId === "yaml" &&
    /^(?:format_version|flows|files)\s*:/m.test(document.getText());
}

function cli(document, args, source, callback) {
  const folder = vscode.workspace.getWorkspaceFolder(document.uri)?.uri.fsPath;
  const executable = vscode.workspace.getConfiguration("mewl", document.uri).get("executable", "mewl");
  const child = execFile(executable, args, {
    cwd: folder ?? path.dirname(document.fileName), timeout: 10000, maxBuffer: 16 * 1024 * 1024, windowsHide: true,
  }, callback);
  child.stdin.on("error", () => {});
  child.stdin.end(source);
  return child;
}

function projectFor(file) {
  let folder = path.dirname(file);
  while (true) {
    if (existsSync(path.join(folder, "pom.xml"))) {
      return folder;
    }
    const parent = path.dirname(folder);
    if (parent === folder) {
      return undefined;
    }
    folder = parent;
  }
}

function activate(context) {
  const diagnostics = vscode.languages.createDiagnosticCollection("mewl");
  const pending = new Map();
  const output = vscode.window.createOutputChannel("Mewl");

  function cancel(uri) {
    const job = pending.get(uri.toString());
    if (job) {
      pending.delete(uri.toString());
      clearTimeout(job.timer);
      job.child?.kill();
    }
  }

  function schedule(document) {
    cancel(document.uri);
    if (!isApplication(document)) {
      diagnostics.delete(document.uri);
      return;
    }
    const key = document.uri.toString();
    const job = {};
    pending.set(key, job);
    job.timer = setTimeout(() => {
      const source = document.getText();
      job.child = cli(document, ["validate", document.fileName, "--json", "--stdin"], source, (error, stdout, stderr) => {
        if (pending.get(key) !== job) {
          return;
        }
        pending.delete(key);
        if (document.isClosed) {
          return;
        }
        let report;
        try {
          report = JSON.parse(stdout);
          if (report.version !== 1 || !Array.isArray(report.diagnostics)) {
            throw new Error("Unsupported Mewl diagnostics format");
          }
        } catch (protocolError) {
          output.appendLine(stderr.trim() || error?.message || protocolError.message);
          const message = error?.code === "ENOENT"
            ? "Install Mewl or set mewl.executable to its path."
            : "Mewl validation failed. See the Mewl output channel.";
          diagnostics.set(document.uri, [editorDiagnostic(document, null, { message, code: "cli" })]);
          return;
        }
        const yaml = parseDocument(source);
        diagnostics.set(document.uri, report.diagnostics.map(item => editorDiagnostic(document, yaml, item)));
      });
    }, 250);
  }

  function refresh() {
    vscode.workspace.textDocuments.forEach(schedule);
  }

  const watcher = vscode.workspace.createFileSystemWatcher("**/{pom.xml,mewl-models.json,rusty-models.json}");
  context.subscriptions.push(diagnostics, output, watcher,
    vscode.commands.registerCommand("mewl.refresh", refresh),
    vscode.languages.registerCompletionItemProvider({ language: "yaml", scheme: "file" }, {
      async provideCompletionItems(document, position, token) {
        if (!isApplication(document)) {
          return [];
        }
        const project = projectFor(document.fileName);
        const args = project ? ["model", "--project", project] : ["model"];
        const model = await new Promise(resolve => {
          const child = cli(document, args, undefined, (error, stdout) => {
            cancelRequest.dispose();
            if (error || token.isCancellationRequested) {
              return resolve(null);
            }
            try {
              return resolve(JSON.parse(stdout));
            } catch {
              return resolve(null);
            }
          });
          const cancelRequest = token.onCancellationRequested(() => child.kill());
        });
        return model ? completions(document, position, model) : [];
      },
    }, ":"),
    vscode.workspace.onDidOpenTextDocument(schedule),
    vscode.workspace.onDidChangeTextDocument(event => schedule(event.document)),
    vscode.workspace.onDidCloseTextDocument(document => {
      cancel(document.uri);
      diagnostics.delete(document.uri);
    }),
    vscode.workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration("mewl")) {
        refresh();
      }
    }),
    watcher.onDidCreate(refresh), watcher.onDidChange(refresh), watcher.onDidDelete(refresh),
    { dispose() { for (const document of vscode.workspace.textDocuments) cancel(document.uri); } });
  refresh();
}

function componentRule(model, id, parent) {
  const colon = id.indexOf(":");
  if (colon < 0) {
    return undefined;
  }
  return parent?.children_by_element?.[id] ??
    model.modules[id.slice(0, colon)]?.components[id.slice(colon + 1)];
}

function completionItem(label, kind, position, replacement, detail, documentation) {
  const item = new vscode.CompletionItem(label, kind);
  item.detail = detail;
  item.documentation = documentation;
  if (replacement) {
    const start = position.translate(0, -replacement.length);
    item.range = new vscode.Range(start, position);
    item.filterText = label;
  }
  return item;
}

function completions(document, position, model) {
  const source = document.getText();
  const yaml = parseDocument(source);
  const cursor = document.offsetAt(position);
  const line = document.lineAt(position.line).text.slice(0, position.character);
  const indent = line.match(/^\s*/)[0].length;
  const activeField = line.trim().match(/^(?:-\s*)?([\w.-]+):\s*(.*)$/);
  let context;
  visit(yaml, {
    Map(_key, map, parents) {
      const component = map.items.find(pair => pair.key?.value === "component");
      if (!component?.key?.range || component.key.range[0] > cursor) {
        return;
      }
      const componentPosition = document.positionAt(component.key.range[0]);
      const parameter = map.items.find(pair => ["parameters", "attrs"].includes(pair.key?.value));
      let mode;
      if (componentPosition.line === position.line && activeField?.[1] === "component") {
        mode = "component";
      } else if (parameter?.key?.range && typeof component.value?.value === "string") {
        const parameterPosition = document.positionAt(parameter.key.range[0]);
        const end = parameter.value?.range?.[2] ?? parameter.key.range[2] + 1;
        const between = source.slice(end, cursor);
        if (parameterPosition.line < position.line && indent > parameterPosition.character &&
            (cursor <= end || !between.trim() || !between.slice(0, between.lastIndexOf("\n")).trim())) {
          mode = "parameter";
        }
      }
      if (!mode || (context && context.offset > component.key.range[0])) {
        return;
      }
      const ancestors = parents.filter(parent => isMap(parent) && typeof parent.get("component") === "string");
      const parentRule = ancestors.reduce((rule, parent) => componentRule(model, parent.get("component"), rule), undefined);
      const section = [...parents].reverse().find(parent => isPair(parent) &&
        ["source", "configs", "steps", "children"].includes(parent.key?.value))?.key?.value;
      context = { offset: component.key.range[0], mode, parentRule, section, parameter, component: component.value?.value };
    },
  });

  const kinds = vscode.CompletionItemKind;
  if (context?.mode === "component") {
    const role = { source: "source", configs: "config", steps: "processor", children: "child" }[context.section];
    const names = context.section === "children" && context.parentRule
      ? context.parentRule.children
      : Object.entries(model.modules).flatMap(([prefix, module]) =>
        Object.entries(module.components).filter(([, rule]) => !role || rule.role === role)
          .map(([name]) => `${prefix}:${name}`));
    return names.map(name => completionItem(name, kinds.Class, position, activeField[2], role));
  }
  if (context?.mode !== "parameter") {
    return [];
  }
  const rule = componentRule(model, context.component, context.parentRule);
  if (!rule) {
    return [];
  }
  if (activeField) {
    const metadata = rule.parameters?.[activeField[1]];
    const choices = metadata?.choices?.length ? metadata.choices : metadata?.default != null ? [metadata.default] : [];
    return choices.map(value => completionItem(value, kinds.EnumMember, position, activeField[2],
      value === metadata.default ? "Mule default" : undefined, metadata.description));
  }

  const present = new Set(context.parameter.value?.items?.map(pair => pair.key?.value) ?? []);
  return [...rule.required, ...rule.optional].filter(name => !present.has(name)).map(name => {
    const metadata = rule.parameters?.[name];
    const required = rule.required.includes(name);
    const detail = required ? "Required" : metadata?.default != null ? `Default: ${metadata.default}` : "Optional";
    const item = completionItem(name, kinds.Property, position, line.trim(), detail, metadata?.description);
    item.insertText = `${name}: `;
    item.sortText = `${required ? "0" : "1"}${name}`;
    item.command = { command: "editor.action.triggerSuggest", title: "Show parameter values" };
    return item;
  });
}

function editorDiagnostic(document, yaml, item) {
  let range;
  if (Number.isInteger(item.line) && Number.isInteger(item.column)) {
    const start = document.validatePosition(new vscode.Position(Math.max(0, item.line - 1), Math.max(0, item.column - 1)));
    range = new vscode.Range(start, document.positionAt(document.offsetAt(start) + 1));
  } else if (yaml && Array.isArray(item.path) && item.path.length) {
    const traversed = [];
    let closest = yaml.contents;
    for (const segment of item.path) {
      const key = segment === "parameters" &&
        !yaml.hasIn([...traversed, segment]) && yaml.hasIn([...traversed, "attrs"]) ? "attrs" : segment;
      const next = yaml.getIn([...traversed, key], true);
      if (!next?.range) {
        break;
      }
      traversed.push(key);
      closest = next;
    }
    if (closest?.range) {
      const [start, end] = closest.range;
      range = new vscode.Range(document.positionAt(start), document.positionAt(end));
    }
  }
  const diagnostic = new vscode.Diagnostic(range ?? document.lineAt(0).range, item.message, vscode.DiagnosticSeverity.Error);
  diagnostic.source = "Mewl";
  diagnostic.code = item.code;
  return diagnostic;
}

module.exports = { activate };
