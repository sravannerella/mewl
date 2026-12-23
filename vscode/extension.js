const { execFile } = require("node:child_process");
const { existsSync } = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");
const { isMap, isPair, isSeq, parseDocument, visit } = require("yaml");

const { documentKind, formatYaml } = require("./language");

const mewlDocuments = { language: "mewl", scheme: "file" };

function isApplication(document) {
  return document.uri.scheme === "file" && document.languageId === "mewl" &&
    documentKind(document.getText()) === "application";
}

function formatDocument(document, _options, token) {
  const source = document.getText();
  if (token.isCancellationRequested) {
    return [];
  }
  const eol = document.eol === vscode.EndOfLine.CRLF ? "\r\n" : "\n";
  const formatted = formatYaml(source, eol);
  if (formatted === undefined || formatted === source) {
    return [];
  }
  const range = new vscode.Range(document.positionAt(0), document.positionAt(source.length));
  return [vscode.TextEdit.replace(range, formatted)];
}

function cli(document, args, source, callback, timeout = 10000) {
  const folder = vscode.workspace.getWorkspaceFolder(document.uri)?.uri.fsPath;
  const executable = vscode.workspace.getConfiguration("mewl", document.uri).get("executable", "mewl");
  const child = execFile(executable, args, {
    cwd: folder ?? path.dirname(document.fileName), timeout, maxBuffer: 16 * 1024 * 1024, windowsHide: true,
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

function readModel(document, token) {
  const project = projectFor(document.fileName);
  const dependencies = parseDocument(document.getText()).get("dependencies", true);
  const declared = Array.isArray(dependencies?.items)
    ? dependencies.items.map(item => item?.toJSON?.()).filter(item => item != null)
    : [];
  const yaml = declared.length ? JSON.stringify({ dependencies: declared }) : undefined;
  const args = ["model", ...(project ? ["--project", project] : []), ...(yaml ? ["--stdin"] : [])];
  return new Promise(resolve => {
    const child = cli(document, args, yaml, (error, stdout) => {
      cancellation.dispose();
      if (error || token.isCancellationRequested) {
        return resolve(null);
      }
      try {
        const model = JSON.parse(stdout);
        return resolve(model?.modules ? model : null);
      } catch {
        return resolve(null);
      }
    });
    const cancellation = token.onCancellationRequested(() => child.kill());
  });
}

function activate(context) {
  const diagnostics = vscode.languages.createDiagnosticCollection("mewl");
  const pending = new Map();
  const output = vscode.window.createOutputChannel("Mewl");
  const modelDocuments = new Map();
  const diagnosticFixes = new Map();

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
    diagnosticFixes.delete(document.uri.toString());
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
        const fixes = [];
        const items = report.diagnostics.map(item => {
          const diagnostic = editorDiagnostic(document, yaml, item);
          if (item.code === "connector-namespace-required" && typeof item.replacement === "string") {
            fixes.push({ range: diagnostic.range, replacement: item.replacement });
          }
          if (item.code === "connector-reference-unresolved" && typeof item.dependency_reference === "string") {
            fixes.push({ range: diagnostic.range, nickname: item.dependency_reference });
          }
          return diagnostic;
        });
        diagnosticFixes.set(key, { version: document.version, fixes });
        diagnostics.set(document.uri, items);
      });
    }, 250);
  }

  function refresh() {
    vscode.workspace.textDocuments.forEach(schedule);
  }

  async function install(uri) {
    const document = uri
      ? vscode.workspace.textDocuments.find(open => open.uri.toString() === uri)
      : vscode.window.activeTextEditor?.document;
    if (!document || !isApplication(document)) {
      vscode.window.showWarningMessage("Open a Mewl application YAML file to install its dependencies.");
      return;
    }
    const succeeded = await vscode.window.withProgress({
      location: vscode.ProgressLocation.Notification,
      title: "Mewl: Installing dependencies",
    }, () => new Promise(resolve => {
      cli(document, ["install", document.fileName, "--stdin"], document.getText(), (error, stdout, stderr) => {
        if (stdout.trim()) { output.appendLine(stdout.trim()); }
        if (stderr.trim()) { output.appendLine(stderr.trim()); }
        if (error) { output.appendLine(error.message); }
        resolve(!error);
      }, 300000);
    }));
    refresh();
    if (succeeded) {
      vscode.window.showInformationMessage("Mewl dependencies are ready.");
    } else {
      vscode.window.showErrorMessage("Mewl couldn’t install all dependencies. Check the Maven error in the Mewl output channel.");
      output.show(true);
    }
  }

  async function openModel(uri, field) {
    const document = vscode.workspace.textDocuments.find(open => open.uri.toString() === uri);
    if (!document || !isApplication(document) || typeof field?.component !== "string" ||
        !Array.isArray(field.ancestors)) {
      return;
    }
    const cancellation = new vscode.CancellationTokenSource();
    try {
      const model = await readModel(document, cancellation.token);
      if (!model) {
        vscode.window.showWarningMessage("Install dependencies to view the connector model.");
        return;
      }
      const rule = componentRule(model, field.component, parentRule(model, field.ancestors));
      if (!rule) {
        return;
      }
      const module = model.modules[field.component.split(":")[0]];
      const coordinate = module?.dependency;
      const version = coordinate ? ` (${coordinate.version})` : "";
      const modelUri = vscode.Uri.from({ scheme: "mewl-model", path: `/${field.component.replace(":", "-")}${version}.json`,
        query: JSON.stringify([uri, field.ancestors]) });
      modelDocuments.set(modelUri.toString(), JSON.stringify({
        component: field.component,
        ...(coordinate && { dependency: coordinate }),
        ...(module && { namespace: module.namespace, schema: module.schema }),
        ...rule,
      }, null, 2));
      await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(modelUri), { preview: true });
    } finally {
      cancellation.dispose();
    }
  }

  async function resolveReference(uri, version, offset) {
    const document = vscode.workspace.textDocuments.find(open => open.uri.toString() === uri);
    const stored = diagnosticFixes.get(uri);
    if (!document || document.version !== version || stored?.version !== version) {
      return;
    }
    const fix = stored.fixes.find(item => item.nickname && document.offsetAt(item.range.start) === offset);
    if (!fix) {
      return;
    }
    const value = await vscode.window.showInputBox({
      title: `Resolve connector reference ${fix.nickname}`,
      prompt: "Enter the connector's pinned Maven coordinate",
      placeHolder: "group:artifact:version",
      validateInput(input) {
        const coordinate = input.trim();
        return /^[A-Za-z0-9._-]+:[A-Za-z0-9._-]+:[A-Za-z0-9._-]+$/.test(coordinate) &&
          !/:(LATEST|RELEASE)$/i.test(coordinate) ? undefined : "Enter group:artifact:version with an exact version.";
      },
    });
    if (!value || document.isClosed || document.version !== version) {
      return;
    }
    const coordinate = value.trim();
    const edit = new vscode.WorkspaceEdit();
    edit.replace(document.uri, fix.range, coordinate);
    if (!await vscode.workspace.applyEdit(edit)) {
      vscode.window.showWarningMessage("Mewl couldn’t replace the connector reference.");
      return;
    }
    const answer = await vscode.window.showInformationMessage(
      `Remember "${fix.nickname}" as a nickname for ${coordinate}?`, "Remember", "Skip",
    );
    if (answer === "Remember") {
      cli(document, ["remember", "--", fix.nickname, coordinate], undefined, (error, stdout, stderr) => {
        if (error) {
          output.appendLine(stderr.trim() || error.message);
          vscode.window.showErrorMessage("Mewl couldn’t remember the nickname. See the Mewl output channel.");
        } else if (stdout.trim()) {
          output.appendLine(stdout.trim());
        }
      });
    }
  }

  const watcher = vscode.workspace.createFileSystemWatcher("**/{pom.xml,mewl-models.json,rusty-models.json}");
  context.subscriptions.push(diagnostics, output, watcher,
    vscode.commands.registerCommand("mewl.refresh", refresh),
    vscode.commands.registerCommand("mewl.install", install),
    vscode.commands.registerCommand("mewl.openModel", openModel),
    vscode.commands.registerCommand("mewl.resolveReference", resolveReference),
    vscode.workspace.registerTextDocumentContentProvider("mewl-model", {
      provideTextDocumentContent: uri => modelDocuments.get(uri.toString()),
    }),
    vscode.languages.registerCodeActionsProvider(mewlDocuments, {
      provideCodeActions(document, _range, context) {
        const reported = context.diagnostics.filter(item => item.source === "Mewl");
        const missing = reported.filter(item => item.code === "dependency-unresolved");
        const actions = [];
        if (missing.length) {
          const action = new vscode.CodeAction("Install Mewl dependencies", vscode.CodeActionKind.QuickFix);
          action.command = { title: action.title, command: "mewl.install", arguments: [document.uri.toString()] };
          action.diagnostics = missing;
          action.isPreferred = true;
          actions.push(action);
        }
        const stored = diagnosticFixes.get(document.uri.toString());
        if (stored?.version === document.version) {
          for (const diagnostic of reported.filter(item => item.code === "connector-namespace-required")) {
            const fix = stored.fixes.find(item => item.range.isEqual(diagnostic.range));
            if (fix) {
              const action = new vscode.CodeAction(`Use ${fix.replacement}`, vscode.CodeActionKind.QuickFix);
              action.edit = new vscode.WorkspaceEdit();
              action.edit.replace(document.uri, fix.range, fix.replacement);
              action.diagnostics = [diagnostic];
              action.isPreferred = true;
              actions.push(action);
            }
          }
        }
        for (const diagnostic of reported.filter(item => item.code === "connector-reference-unresolved")) {
          const fix = stored?.version === document.version &&
            stored.fixes.find(item => item.nickname && item.range.isEqual(diagnostic.range));
          if (fix) {
            const action = new vscode.CodeAction(`Resolve connector reference "${fix.nickname}"`, vscode.CodeActionKind.QuickFix);
            action.command = {
              title: action.title, command: "mewl.resolveReference",
              arguments: [document.uri.toString(), document.version, document.offsetAt(fix.range.start)],
            };
            action.diagnostics = [diagnostic];
            action.isPreferred = true;
            actions.push(action);
          }
        }
        return actions;
      },
    }, { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }),
    vscode.languages.registerDocumentFormattingEditProvider(
      [mewlDocuments, { language: "mewl", scheme: "untitled" }],
      { provideDocumentFormattingEdits: formatDocument },
    ),
    vscode.languages.registerCompletionItemProvider(mewlDocuments, {
      async provideCompletionItems(document, position, token) {
        if (!isApplication(document) || token.isCancellationRequested) {
          return [];
        }
        const version = document.version;
        const model = await readModel(document, token);
        return model && version === document.version ? completions(document, position, model) : [];
      },
    }, ":"),
    vscode.languages.registerHoverProvider(mewlDocuments, {
      async provideHover(document, position, token) {
        if (!isApplication(document) || token.isCancellationRequested) {
          return undefined;
        }
        const field = hoveredField(document, position);
        if (!field) {
          return undefined;
        }
        const version = document.version;
        const model = await readModel(document, token);
        return model && version === document.version ? modelHover(document, field, model) : undefined;
      },
    }),
    vscode.workspace.onDidOpenTextDocument(schedule),
    vscode.workspace.onDidChangeTextDocument(event => schedule(event.document)),
    vscode.workspace.onDidCloseTextDocument(document => {
      cancel(document.uri);
      diagnosticFixes.delete(document.uri.toString());
      diagnostics.delete(document.uri);
      modelDocuments.delete(document.uri.toString());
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

const roles = { source: "source", configs: "config", components: "config", steps: "processor", children: "child" };

function componentSection(parents) {
  return [...parents].reverse().find(parent => isPair(parent) && roles[parent.key?.value])?.key?.value;
}

function componentId(model, id, parent, role) {
  if (id.includes(":")) {
    return id;
  }
  const qualified = `core:${id}`;
  if (parent) {
    return parent.children.includes(qualified) ? qualified : undefined;
  }
  const rule = model.modules.core?.components[id];
  return rule && (!role || rule.role === role) ? qualified : undefined;
}

function componentRule(model, id, parent, role) {
  const qualified = componentId(model, id, parent, role);
  if (!qualified) {
    return undefined;
  }
  const colon = qualified.indexOf(":");
  return parent?.children_by_element?.[qualified] ??
    model.modules[qualified.slice(0, colon)]?.components[qualified.slice(colon + 1)];
}

function componentShape(map) {
  const component = map.get("component", true);
  if (typeof component?.value === "string") {
    return { component, parameters: map.get("parameters", true) ?? map.get("attrs", true) };
  }
  const compact = map.items.length === 1 && map.items[0];
  return typeof compact?.key?.value === "string"
    ? { component: compact.key, parameters: compact.value }
    : {};
}

function isComponentPosition(parents) {
  const parent = parents.at(-1);
  return isSeq(parent) || (isPair(parent) && parent.key?.value === "source");
}

function ancestorComponents(parents) {
  return parents.flatMap((parent, index) => {
    if (!isMap(parent) || !isComponentPosition(parents.slice(0, index))) {
      return [];
    }
    const section = componentSection(parents.slice(0, index));
    const component = section && componentShape(parent).component?.value;
    return component ? [{ component, role: roles[section] }] : [];
  });
}

function parentRule(model, components) {
  return components.reduce((rule, field) => componentRule(model, field.component, rule, field.role), undefined);
}

function hoveredField(document, position) {
  const yaml = parseDocument(document.getText());
  const offset = document.offsetAt(position);
  const containsCursor = node => node?.range && offset >= node.range[0] && offset < node.range[1];
  let field;
  visit(yaml, {
    Scalar(_key, scalar, parents) {
      const role = roles[componentSection(parents)];
      if (role && isComponentPosition(parents) && typeof scalar.value === "string" && containsCursor(scalar)) {
        field = {
          component: scalar.value,
          role,
          ancestors: ancestorComponents(parents),
          range: scalar.range,
        };
      }
    },
    Map(_key, map, parents) {
      if (!isComponentPosition(parents)) {
        return;
      }
      const role = roles[componentSection(parents)];
      const { component, parameters } = componentShape(map);
      if (!role || typeof component?.value !== "string") {
        return;
      }
      const parameter = isMap(parameters) && parameters.items.find(pair =>
        containsCursor(pair.key) || containsCursor(pair.value));
      const hoverNode = parameter
        ? (containsCursor(parameter.key) ? parameter.key : parameter.value)
        : component;
      if (containsCursor(hoverNode)) {
        field = {
          component: component.value,
          role,
          parameter: parameter?.key?.value,
          ancestors: ancestorComponents(parents),
          range: hoverNode.range,
        };
      }
    },
  });
  return field;
}

function modelHover(document, field, model) {
  const enclosing = parentRule(model, field.ancestors);
  const qualified = componentId(model, field.component, enclosing, field.role);
  const rule = qualified && componentRule(model, qualified, enclosing, field.role);
  if (!rule) {
    return undefined;
  }
  const contents = new vscode.MarkdownString();
  const args = encodeURIComponent(JSON.stringify([document.uri.toString(), {
    component: qualified, ancestors: field.ancestors,
  }]));
  contents.isTrusted = { enabledCommands: ["mewl.openModel"] };
  contents.appendMarkdown(`[View model docs](command:mewl.openModel?${args})\n\n`);
  if (field.parameter !== undefined) {
    const required = rule.required.includes(field.parameter);
    if (!required && !rule.optional.includes(field.parameter)) {
      return undefined;
    }
    const metadata = rule.parameters?.[field.parameter];
    contents.appendCodeblock(`${field.component} · ${field.parameter}`, "text");
    contents.appendText(required ? "Required parameter" : "Optional parameter");
    if (metadata?.default != null) {
      contents.appendText(`\n\nDefault: ${metadata.default}`);
    }
    if (metadata?.choices?.length) {
      contents.appendText(`\n\nAllowed values: ${metadata.choices.join(", ")}`);
    }
    if (metadata?.description) {
      contents.appendText(`\n\n${metadata.description}`);
    }
    if (field.parameter === "tlsContext" && rule.children?.includes("tls:context")) {
      contents.appendText("\n\nReference a named TLS context here. For inline settings, add tls:context under children.");
    }
  } else {
    contents.appendCodeblock(field.component, "text");
    contents.appendText(`Role: ${rule.role}`);
    if (rule.required.length) {
      contents.appendText(`\n\nRequired parameters: ${rule.required.join(", ")}`);
    }
    if (rule.optional.length) {
      contents.appendText(`\n\nOptional parameters: ${rule.optional.join(", ")}`);
    }
    if (rule.required_children?.length) {
      contents.appendText(`\n\nRequired children: ${rule.required_children.join(", ")}`);
    }
    if (rule.children?.length) {
      contents.appendText(`\n\nAvailable children: ${rule.children.join(", ")}`);
    }
  }
  return new vscode.Hover(contents, new vscode.Range(
    document.positionAt(field.range[0]), document.positionAt(field.range[1]),
  ));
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

function childCompletion(name, parent, model, position, replacement, line, context = {}) {
  const short = name.slice(name.indexOf(":") + 1);
  const spelling = !replacement.includes(":") && componentId(model, short, parent, "child") === name ? short : name;
  const item = completionItem(spelling, vscode.CompletionItemKind.Class, position, replacement, name);
  const rule = componentRule(model, name, parent);
  const prefix = context.bare ? `${line.endsWith("-") ? " " : ""}component: ` : "";
  if (context.bare && replacement) {
    item.filterText = prefix + spelling;
  }
  if (!rule || context.trailingText) {
    item.insertText = prefix + spelling;
    return item;
  }

  const indentation = /^\s*-/.test(line) ? "  " : "";
  const snippet = new vscode.SnippetString().appendText(prefix + spelling);
  appendChildFields(snippet, rule, model, indentation, context.map, new Set([name]));
  item.insertText = snippet;
  return item;
}

function appendChildFields(snippet, rule, model, indentation, map, stack) {
  if (!map?.has("parameters") && !map?.has("attrs")) {
    if (rule.required.length) {
      snippet.appendText(`\n${indentation}parameters:`);
      for (const field of rule.required) {
        const parameter = rule.parameters?.[field];
        snippet.appendText(`\n${indentation}  ${field}: "`);
        snippet.appendPlaceholder(parameter?.default ?? parameter?.choices?.[0] ?? "");
        snippet.appendText('"');
      }
    } else if (rule.optional.length) {
      snippet.appendText(`\n${indentation}# parameters:`);
    }
    for (const field of rule.optional) {
      const value = rule.parameters?.[field]?.default;
      const suggested = value == null ? "" : ` ${JSON.stringify(value)}`;
      snippet.appendText(`\n${indentation}  # ${field}:${suggested}`);
    }
  }
  if (map?.has("children") || !rule.children?.length) {
    return;
  }
  const required = new Set(rule.required_children ?? []);
  snippet.appendText(`\n${indentation}${required.size ? "" : "# "}children:`);
  for (const child of rule.children) {
    snippet.appendText(`\n${indentation}  ${required.has(child) ? "" : "# "}- component: ${child}`);
    const nested = required.has(child) && !stack.has(child) && componentRule(model, child, rule);
    if (nested) {
      stack.add(child);
      appendChildFields(snippet, nested, model, indentation + "    ", undefined, stack);
      stack.delete(child);
    }
  }
}

function completions(document, position, model) {
  const source = document.getText();
  const yaml = parseDocument(source);
  const cursor = document.offsetAt(position);
  const fullLine = document.lineAt(position.line).text;
  const line = fullLine.slice(0, position.character);
  const trailingText = fullLine.slice(position.character).trim();
  const indent = line.match(/^\s*/)[0].length;
  const activeField = line.trim().match(/^(?:-\s*)?([\w.-]+):\s*(.*)$/);
  const bareEntry = line.match(/^\s*-\s*((?:comp\w*)?)$/);
  let childList;
  let context;
  visit(yaml, {
    Pair(_key, pair, parents) {
      if (!bareEntry || pair.key?.value !== "children" || !pair.value?.range) {
        return;
      }
      const [start, , end] = pair.value.range;
      if (indent === document.positionAt(start).character && cursor >= start &&
          (cursor <= end || !source.slice(end, cursor - line.trim().length).trim())) {
        childList = parentRule(model, ancestorComponents(parents));
      }
    },
    Map(_key, map, parents) {
      const component = map.items.find(pair => pair.key?.value === "component");
      if (!component?.key?.range || component.key.range[0] > cursor) {
        return;
      }
      const componentPosition = document.positionAt(component.key.range[0]);
      const parameter = map.items.find(pair => ["parameters", "attrs"].includes(pair.key?.value));
      const mapEnd = map.range?.[2] ?? component.value?.range?.[2] ?? cursor;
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
      if (!mode && !activeField && typeof component.value?.value === "string" &&
          componentPosition.line < position.line && indent === componentPosition.character &&
          cursor >= mapEnd && !source.slice(mapEnd, cursor - line.trim().length).trim()) {
        mode = "fields";
      }
      if (!mode || (context && context.offset > component.key.range[0])) {
        return;
      }
      const enclosingRule = parentRule(model, ancestorComponents(parents));
      const section = componentSection(parents);
      context = { offset: component.key.range[0], mode, parentRule: enclosingRule, section, parameter, component: component.value?.value, map };
    },
  });

  const kinds = vscode.CompletionItemKind;
  if (childList && bareEntry) {
    return childList.children.map(name => childCompletion(
      name, childList, model, position, bareEntry[1], line, { bare: true, trailingText },
    ));
  }
  const configs = yaml.get("configs", true);
  const configList = isMap(configs) ? configs.get("components", true) : configs;
  const configEntry = line.match(/^\s*-\s*((?:comp\w*)?)$/);
  let configReplacement;
  if (configEntry && configList?.range) {
    const [start, , end] = configList.range;
    if (indent === document.positionAt(start).character && cursor >= start &&
        (cursor <= end || !source.slice(end, cursor - line.trim().length).trim())) {
      configReplacement = configEntry[1];
    }
  }
  if (!activeField && configReplacement === undefined) {
    const unfinished = configList?.items?.find(item => {
      if (!isMap(item) || item.has("component") || !item.range) {
        return false;
      }
      const [start, , end] = item.range;
      return position.line > document.positionAt(start).line &&
        indent === document.positionAt(start).character &&
        cursor >= end && !source.slice(end, cursor - line.trim().length).trim();
    });
    if (unfinished) {
      configReplacement = line.trim();
    }
  }
  if (configReplacement !== undefined) {
    return Object.entries(model.modules).flatMap(([prefix, module]) =>
      Object.entries(module.components).filter(([, rule]) => rule.role === "config")
        .map(([name]) => {
          const component = `${prefix}:${name}`;
          const spelling = componentId(model, name, undefined, "config") === component ? name : component;
          const item = completionItem(spelling, kinds.Class, position, configReplacement, component);
          if (configReplacement) {
            item.filterText = `component: ${spelling}`;
          }
          item.insertText = `${line.endsWith("-") ? " " : ""}component: ${spelling}`;
          return item;
        }));
  }
  if (context?.mode === "component") {
    const role = roles[context.section];
    const names = context.section === "children" && context.parentRule
      ? context.parentRule.children
      : Object.entries(model.modules).flatMap(([prefix, module]) =>
        Object.entries(module.components).filter(([, rule]) => !role || rule.role === role)
          .map(([name]) => `${prefix}:${name}`));
    if (role === "child") {
      return names.map(name => childCompletion(name, context.parentRule, model, position, activeField[2], line, {
        map: context.map, trailingText,
      }));
    }
    return names.map(name => {
      const short = name.slice(name.indexOf(":") + 1);
      const spelling = !activeField[2].includes(":") && componentId(model, short, undefined, role) === name ? short : name;
      return completionItem(spelling, kinds.Class, position, activeField[2], name);
    });
  }
  if (!context) {
    return [];
  }
  const rule = componentRule(model, context.component, context.parentRule, roles[context.section]);
  if (!rule) {
    return [];
  }
  if (context.mode === "fields") {
    const fields = [];
    if (!context.parameter && (rule.required.length || rule.optional.length)) {
      fields.push(["parameters", "Connector parameters"]);
    }
    if (!context.map.has("children") && rule.children?.length) {
      fields.push(["children", "Nested connector components"]);
    }
    if (context.section === "configs" && !context.map.has("fileName")) {
      fields.push(["fileName", "Output path under src/main/mule"]);
    }
    return fields.map(([name, detail]) => {
      const item = completionItem(name, kinds.Property, position, line.trim(), detail);
      item.insertText = name === "fileName" ? "fileName: " : `${name}:\n  `;
      return item;
    });
  }
  if (activeField) {
    if (activeField[1] === "tlsContext" && rule.children?.includes("tls:context")) {
      return (configList?.items ?? []).filter(isMap).map(componentShape)
        .filter(({ component }) => component && componentId(model, component.value, undefined, "config") === "tls:context")
        .map(({ parameters }) => parameters?.get?.("name"))
        .filter(name => typeof name === "string" && name.length)
        .map(name => completionItem(name, kinds.EnumMember, position, activeField[2], "Named TLS context"));
    }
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
        if (isMap(closest) && !closest.has("component") && closest.items.length === 1) {
          const compact = closest.items[0];
          if (key === "component") {
            closest = compact.key;
          }
          if (key === "parameters" && compact.value?.range) {
            traversed.push(compact.key.value);
            closest = compact.value;
            continue;
          }
        }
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
