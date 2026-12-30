const { execFile } = require("node:child_process");
const { existsSync, readdirSync, statSync, watch } = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");
const { isMap, isPair, isScalar, isSeq, parseDocument, visit } = require("yaml");

const authoring = require("./mewl-schema.json");
const { modelCoordinate, renderModel } = require("./model-preview");
const { documentKind, formatYaml } = require("./language");
const { cliEnvironment, createRuntime, executableSetting } = require("./cli-runtime");

const mewlDocuments = { language: "mewl", scheme: "file" };
let runtime;

function configuredExecutable(uri) {
  return vscode.workspace.getConfiguration("mewl", uri).get("executable", "mewl");
}

function isApplication(document) {
  return document.uri.scheme === "file" && document.languageId === "mewl" &&
    !document.fileName.toLowerCase().endsWith(".tests.mewl") &&
    documentKind(document.getText()) === "application";
}

function cliExecutable(configured) {
  return configured === "mewl" ? runtime?.executable ?? configured : executableSetting(configured);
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

function cli(document, args, source, callback, timeout = 10000, cwd) {
  const file = document?.uri.scheme === "file" ? document.fileName : undefined;
  const folder = cwd ?? (file
    ? projectFor(file) ?? path.dirname(file)
    : vscode.workspace.workspaceFolders?.[0]?.uri.fsPath);
  const configured = configuredExecutable(document?.uri ?? (folder && vscode.Uri.file(folder)));
  const executable = cliExecutable(configured);
  const child = execFile(executable, args, {
    cwd: folder, env: cliEnvironment(), timeout, maxBuffer: 16 * 1024 * 1024, windowsHide: true,
  }, callback);
  child.stdin?.on("error", () => {});
  child.stdin?.end(source);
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

const modelCache = new Map();

function readModel(document, token, coordinate) {
  const project = coordinate ? undefined : projectFor(document.fileName);
  const dependencies = coordinate ? undefined : parseDocument(document.getText()).get("dependencies", true);
  const declared = coordinate ? [coordinate] : (dependencies?.items ?? [])
    .map(item => item?.toJSON?.()).filter(item => item != null);
  const source = JSON.stringify({ dependencies: declared });
  const configured = configuredExecutable(document.uri);
  const executable = cliExecutable(configured);
  const key = JSON.stringify([project ?? path.dirname(document.fileName), executable, source]);
  if (!modelCache.has(key)) {
    const args = ["model", ...(project ? ["--project", project] : []), "--stdin", "--full"];
    const request = new Promise(resolve => {
      function complete(error, stdout) {
        try {
          const model = error ? null : JSON.parse(stdout);
          resolve(model?.modules ? model : null);
        } catch {
          resolve(null);
        }
      }
      cli(document, args, source, (error, stdout, stderr) => {
        if (error && /unexpected argument.*--full/.test(stderr)) {
          cli(document, args.slice(0, -1), source, complete);
        } else {
          complete(error, stdout);
        }
      });
    });
    modelCache.set(key, request);
    if (modelCache.size > 32) {
      modelCache.delete(modelCache.keys().next().value);
    }
    request.then(model => {
      if (!model && modelCache.get(key) === request) {
        modelCache.delete(key);
      }
    });
  }
  return modelCache.get(key).then(model => token.isCancellationRequested ? null : model);
}

async function activate(context) {
  const diagnostics = vscode.languages.createDiagnosticCollection("mewl");
  const pending = new Map();
  const output = vscode.window.createOutputChannel("Mewl");
  const diagnosticFixes = new Map();
  const connectorInstalls = new Set();
  runtime = createRuntime(context);
  async function ensureCli() {
    try {
      const preferred = configuredExecutable(vscode.window.activeTextEditor?.document.uri);
      const autoSetup = vscode.workspace.getConfiguration("mewl").get("cli.autoSetup", true);
      await runtime.ensure(preferred, autoSetup);
    } catch (error) {
      output.appendLine("CLI setup: " + error.message);
    }
  }
  await ensureCli();

  function showCliUnavailable(uri = vscode.window.activeTextEditor?.document.uri) {
    const preferred = configuredExecutable(uri);
    const choices = preferred === "mewl" ? ["Restore CLI", "Open Settings"] : ["Open Settings"];
    return vscode.window.showErrorMessage("VS Code couldn’t find the Mewl CLI.", ...choices).then(choice => {
      if (choice === "Restore CLI") { return setupCli(uri); }
      if (choice === "Open Settings") {
        return vscode.commands.executeCommand("workbench.action.openSettings", "@id:mewl.executable");
      }
    });
  }

  function withinFolder(file, folder) {
    const relative = path.relative(folder, file);
    return !path.isAbsolute(relative) && relative !== ".." && !relative.startsWith(".." + path.sep);
  }

  async function saveApplications(folder) {
    for (const document of vscode.workspace.textDocuments) {
      if (document.isDirty && isApplication(document) && withinFolder(document.fileName, folder) &&
          !await document.save()) { return false; }
    }
    return true;
  }

  async function workspaceProject(document) {
    if (document && isApplication(document)) {
      return projectFor(document.fileName) ?? path.dirname(document.fileName);
    }
    const activeFolder = document && vscode.workspace.getWorkspaceFolder(document.uri);
    if (activeFolder) { return activeFolder.uri.fsPath; }
    const roots = vscode.workspace.workspaceFolders ?? [];
    if (roots.length === 1) { return roots[0].uri.fsPath; }
    if (roots.length > 1) {
      return (await vscode.window.showWorkspaceFolderPick({ placeHolder: "Choose a Mule project" }))?.uri.fsPath;
    }
    vscode.window.showWarningMessage("Open a folder to run this Mewl command.");
  }

  async function runProjectCommand(label, args, document, folder) {
    const result = await vscode.window.withProgress({
      location: vscode.ProgressLocation.Notification,
      title: "Mewl: " + label,
    }, () => new Promise(resolve => {
      cli(document, args, undefined, (error, stdout, stderr) => {
        output.appendLine("mewl " + args.join(" "));
        if (stdout.trim()) { output.appendLine(stdout.trim()); }
        if (stderr.trim()) { output.appendLine(stderr.trim()); }
        if (error && !stderr.trim()) { output.appendLine(error.message); }
        if (error?.code === "ENOENT") {
          void showCliUnavailable(document?.uri ?? vscode.Uri.file(folder));
        }
        resolve(!error);
      }, 300000, folder);
    }));
    output.show(true);
    return result;
  }

  async function appCommand(label, action, uri) {
    const active = vscode.window.activeTextEditor?.document;
    const document = !uri && active && isApplication(active) ? active : undefined;
    const folder = uri?.fsPath ?? await workspaceProject(active);
    if (!folder) { return; }
    if (document?.isDirty && !await document.save()) { return; }
    const batch = !document && action !== "install";
    if (batch && !await saveApplications(folder)) { return; }
    const input = document?.fileName ?? (batch ? folder : undefined);
    await runProjectCommand(label, [action, ...(input ? [input] : [])], document, folder);
    refresh();
  }

  async function initialize() {
    const active = vscode.window.activeTextEditor?.document;
    const folder = await workspaceProject(active);
    if (!folder || !await runProjectCommand("Initializing", ["."], active, folder)) { return; }
    const files = readdirSync(folder, { withFileTypes: true })
      .filter(entry => entry.isFile() && entry.name.endsWith(".mewl") && !entry.name.endsWith(".tests.mewl"))
      .map(entry => entry.name);
    const name = files.length === 1 ? files[0] : files.length > 1 && await vscode.window.showQuickPick(files, {
      placeHolder: "Open a Mewl application",
    });
    if (name) { await vscode.window.showTextDocument(vscode.Uri.file(path.join(folder, name))); }
  }

  async function codeCheck(uri) {
    const active = vscode.window.activeTextEditor?.document;
    const folder = uri?.fsPath ?? await workspaceProject(active);
    if (!folder) { return; }
    if (uri || !active || !isApplication(active)) {
      if (await saveApplications(folder)) {
        await runProjectCommand("Running best-practice checks", ["check", folder], undefined, folder);
      }
      return;
    }
    if (active.isDirty && !await active.save()) { return; }
    const authoredPolicy = path.join(folder, ".mewl", "api-checks.yaml");
    const defaultPolicy = existsSync(authoredPolicy) ? authoredPolicy : path.join(folder, "api-checks.yaml");
    const policy = existsSync(defaultPolicy) ? vscode.Uri.file(defaultPolicy)
      : (await vscode.window.showOpenDialog({
        defaultUri: vscode.Uri.file(folder),
        filters: { YAML: ["yaml", "yml"] },
        openLabel: "Choose Mewl check policy",
      }))?.[0];
    if (policy) { await runProjectCommand("Running best-practice checks", ["check", "--file", policy.fsPath], active, folder); }
  }

  async function uninstall() {
    try {
      const managed = await runtime.hasManaged();
      const choice = await vscode.window.showWarningMessage("Uninstall Mewl for VS Code?", {
        modal: true,
        detail: managed
          ? "Choose whether to also remove the CLI installed by the extension. Your projects and connector models are kept."
          : "The extension will be removed. Any CLI you installed separately is kept.",
      }, ...(managed ? ["Remove Extension and CLI", "Keep CLI"] : ["Uninstall Extension"]));
      if (!choice) { return; }
      if (choice === "Remove Extension and CLI") {
        for (const document of vscode.workspace.textDocuments) { cancel(document.uri); }
        await runtime.remove();
      }
      await vscode.commands.executeCommand("workbench.extensions.uninstallExtension", context.extension.id);
    } catch (error) {
      output.appendLine("Uninstall: " + error.message);
      vscode.window.showErrorMessage("Mewl uninstall could not finish. See the Mewl output channel.");
    }
  }

  async function setupCli(uri = vscode.window.activeTextEditor?.document.uri) {
    try {
      const preferred = configuredExecutable(uri);
      await vscode.window.withProgress({
        location: vscode.ProgressLocation.Notification,
        title: "Setting up the Mewl CLI",
      }, () => runtime.reinstall(preferred, async () => {
        const session = await vscode.authentication.getSession("github", ["repo"], {
          createIfNone: true,
        });
        return session?.accessToken;
      }));
      vscode.window.showInformationMessage("The Mewl CLI is ready.");
      refresh();
    } catch (error) {
      output.appendLine("CLI setup: " + error.message);
      vscode.window.showErrorMessage(`Mewl CLI setup failed. ${error.message}`);
    }
  }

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
    watchModelCache(document);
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

  const openModelPanels = new Set();
  const cacheWatchers = new Map();
  const cacheLookups = new Set();
  let cacheTimer;
  let shuttingDown = false;

  function refresh() {
    modelCache.clear();
    vscode.workspace.textDocuments.forEach(schedule);
    for (const reload of openModelPanels) {
      void reload();
    }
  }

  function watchModelCache(document) {
    const root = projectFor(document.fileName) ?? path.dirname(document.fileName);
    const configured = configuredExecutable(document.uri);
    const executable = cliExecutable(configured);
    const key = JSON.stringify([root, executable]);
    if (cacheLookups.has(key)) {
      return;
    }
    cacheLookups.add(key);
    cli(document, ["model", "--cache-path"], undefined, (error, stdout) => {
      const database = stdout.trim();
      if (shuttingDown || error || !path.isAbsolute(database) || cacheWatchers.has(database)) {
        return;
      }
      try {
        const file = path.basename(database);
        const watcher = watch(path.dirname(database), (_event, changed) => {
          if (!changed || changed === file || changed === file + "-wal") {
            clearTimeout(cacheTimer);
            cacheTimer = setTimeout(refresh, 200);
          }
        });
        watcher.on("error", failure => {
          output.appendLine("Model cache watch: " + failure.message);
          cacheWatchers.delete(database);
          cacheLookups.delete(key);
          watcher.close();
        });
        cacheWatchers.set(database, watcher);
      } catch (failure) {
        cacheLookups.delete(key);
        output.appendLine("Model cache watch: " + failure.message);
      }
    });
  }

  async function install(uri) {
    const document = uri
      ? vscode.workspace.textDocuments.find(open => open.uri.toString() === uri.toString())
      : vscode.window.activeTextEditor?.document;
    if (!document || !isApplication(document)) {
      return appCommand("Installing dependencies", "install");
    }
    if (document.isDirty && !await document.save()) {
      return;
    }
    const failure = await vscode.window.withProgress({
      location: vscode.ProgressLocation.Notification,
      title: "Mewl: Installing dependencies",
    }, () => new Promise(resolve => {
      cli(document, ["install", document.fileName], undefined, (error, stdout, stderr) => {
        if (stdout.trim()) { output.appendLine(stdout.trim()); }
        if (stderr.trim()) { output.appendLine(stderr.trim()); }
        if (error) { output.appendLine(error.message); }
        resolve(error);
      }, 300000);
    }));
    refresh();
    if (!failure) {
      vscode.window.showInformationMessage("Mewl dependencies are ready.");
    } else if (failure.code === "ENOENT") {
      void showCliUnavailable(document.uri);
    } else {
      vscode.window.showErrorMessage("Mewl couldn’t install all dependencies. Check the Maven error in the Mewl output channel.");
      output.show(true);
    }
  }

  async function openModel(uri, field) {
    let document = uri
      ? vscode.workspace.textDocuments.find(open => open.uri.toString() === uri)
      : vscode.window.activeTextEditor?.document;
    if (!document || !isApplication(document) || (field &&
        (typeof field.component !== "string" || !Array.isArray(field.ancestors)))) {
      return;
    }
    const project = path.basename(document.fileName, ".mewl");
    const cancellation = new vscode.CancellationTokenSource();
    let selection = field;
    let panel;
    let request = 0;
    let fetchable = new Set();
    let cachedSelection;
    let inventory = [];
    const fetching = new Set();
    let discovery = { query: "", results: [] };
    let searchChild;
    let searchRequest = 0;
    async function readInventory() {
      return new Promise(resolve => {
        cli(document, ["connectors", "--json"], undefined, (error, stdout, stderr) => {
          try {
            if (error) { throw new Error(stderr.trim() || error.message); }
            const entries = JSON.parse(stdout);
            if (!Array.isArray(entries)) { throw new Error("Invalid connector cache response"); }
            resolve(entries.filter(entry => typeof entry?.coordinate === "string" &&
              typeof entry.prefix === "string" && !validateCoordinate(entry.coordinate)));
          } catch (failure) {
            output.appendLine("Connector cache: " + failure.message);
            resolve([]);
          }
        });
      });
    }

    async function readDocs() {
      const coordinate = cachedSelection;
      const [model, cachedModels] = await Promise.all([
        readModel(document, cancellation.token, coordinate),
        readInventory(),
      ]);
      if (!model) {
        return null;
      }
      inventory = cachedModels;
      const dependencies = parseDocument(document.getText()).get("dependencies", true);
      const declared = isSeq(dependencies) ? dependencies.items.map(dependencyCoordinate).filter(Boolean) : [];
      const exchange = { ...discovery, declared, cachedModels };
      if (coordinate) {
        const module = Object.entries(model.modules).find(([, entry]) => modelCoordinate(entry) === coordinate);
        if (!module) { throw new Error(`Cached model unavailable for ${coordinate}`); }
        fetchable = new Set([coordinate]);
        return assets => renderModel(project, { modules: Object.fromEntries([module]) }, null, [], [],
          { ...exchange, cachedView: coordinate, assets });
      }
      const cached = new Set(Object.values(model.modules).map(modelCoordinate).filter(Boolean));
      fetchable = new Set([...cached, ...declared]);
      const missing = [...new Set(declared)].filter(coordinate => !cached.has(coordinate));
      const rule = selection && componentRule(model, selection.component, parentRule(model, selection.ancestors));
      if (rule) {
        const component = selection.component;
        return assets => renderModel(project, model, { component, rule }, [], [], { ...exchange, assets });
      }
      selection = undefined;
      const nicknames = await readNicknames(document);
      return assets => renderModel(project, model, null, nicknames, missing, { ...exchange, assets });
    }

    function searchExchange(input) {
      const query = typeof input === "string" ? input.trim() : "";
      if (!query || query.length > 100) { return; }
      const generation = ++searchRequest;
      searchChild?.kill();
      discovery = { query, results: [], loading: true };
      searchChild = cli(document, ["search", "--json", "--limit", "20", "--", query], undefined,
        (error, stdout, stderr) => {
          if (generation !== searchRequest || cancellation.token.isCancellationRequested) { return; }
          searchChild = undefined;
          try {
            if (error) { throw new Error(stderr.trim() || error.message); }
            const results = JSON.parse(stdout);
            if (!Array.isArray(results)) { throw new Error("Invalid connector search response"); }
            discovery = { query, results: results.filter(result =>
              typeof result?.coordinate === "string" && !validateCoordinate(result.coordinate)) };
          } catch (failure) {
            output.appendLine("Exchange search: " + failure.message);
            discovery = { query, results: [], error: "Couldn’t search Exchange. See the Mewl output channel." };
            if (error?.code === "ENOENT") { void showCliUnavailable(document.uri); }
          }
          void reload();
        }, 20000);
    }

    async function fetchModel(coordinate, addToProject = false) {
      if (typeof coordinate !== "string" || validateCoordinate(coordinate) || fetching.has(coordinate)) {
        return;
      }
      const found = discovery.results.some(result => result.coordinate === coordinate);
      if (!found && (addToProject || !fetchable.has(coordinate))) { return; }
      function reportFailure(message) {
        if (!cancellation.token.isCancellationRequested) {
          void panel.webview.postMessage({ type: "fetchModelError", coordinate, message });
        }
      }
      const folder = projectFor(document.fileName) ?? path.dirname(document.fileName);
      if (addToProject && connectorInstalls.has(folder)) {
        reportFailure("Another connector is being added to this project. Try again when it finishes.");
        return;
      }
      fetching.add(coordinate);
      if (addToProject) { connectorInstalls.add(folder); }
      try {
        if (addToProject && document.isClosed) {
          document = await vscode.workspace.openTextDocument(document.uri);
        }
        if (addToProject && (!isApplication(document) || (document.isDirty && !await document.save()))) {
          reportFailure("Save the Mewl application before adding the connector.");
          return;
        }
        const args = addToProject ? ["install", "--file", document.fileName] : ["install", "--cache-only"];
        const ok = await runProjectCommand(addToProject ? "Adding connector to project" : "Fetching connector model",
          [...args, "--", coordinate], document, folder);
        if (ok) {
          if (addToProject) {
            cachedSelection = undefined;
          } else if (!fetchable.has(coordinate)) {
            cachedSelection = coordinate;
            selection = undefined;
          }
          refresh();
          void vscode.window.showInformationMessage(addToProject
            ? `Installed ${coordinate} in ${project}.` : `Connector model ready for ${coordinate}.`);
        } else {
          reportFailure("Couldn’t install the connector. See the Mewl output channel.");
        }
      } catch (error) {
        output.appendLine("Connector install: " + error.message);
        reportFailure("Couldn’t open the application. See the Mewl output channel.");
      } finally {
        fetching.delete(coordinate);
        if (addToProject) { connectorInstalls.delete(folder); }
      }
    }

    async function reload() {
      const generation = ++request;
      let docs;
      try {
        if (document.isClosed) {
          document = await vscode.workspace.openTextDocument(document.uri);
        }
        docs = isApplication(document) && await readDocs();
      } catch (error) {
        output.appendLine(String(error));
      }
      if (generation !== request || cancellation.token.isCancellationRequested) {
        return;
      }
      if (docs) {
        panel.title = selection?.component ?? "Connector Explorer";
        panel.webview.html = docs(explorerAssets());
      } else {
        panel.webview.postMessage({ type: "refreshError", message: "Couldn’t reload the model. Install dependencies and try again." });
      }
    }

    const codiconDirectory = context.asAbsolutePath(path.join("node_modules", "@vscode", "codicons", "dist"));
    function explorerAssets() {
      return {
        source: panel.webview.cspSource,
        codicon: panel.webview.asWebviewUri(vscode.Uri.file(path.join(codiconDirectory, "codicon.css"))).toString(),
      };
    }

    try {
      watchModelCache(document);
      const docs = await readDocs();
      if (!docs) {
        vscode.window.showWarningMessage("Install dependencies to view the connector model.");
        return;
      }
      panel = vscode.window.createWebviewPanel("mewl.connectorModel", selection?.component ?? "Connector Explorer",
        { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
        { enableFindWidget: true, enableScripts: true, localResourceRoots: [vscode.Uri.file(codiconDirectory)] });
      panel.webview.html = docs(explorerAssets());
      openModelPanels.add(reload);
      const subscription = panel.webview.onDidReceiveMessage(async message => {
        if (message?.type === "nicknames") {
          await manageNicknames(document);
        } else if (message?.type === "settings") {
          await vscode.commands.executeCommand("workbench.action.openSettings", "@ext:SravanNerella.mewl");
        } else if (message?.type === "copy") {
          if (typeof message.text !== "string" || !message.text || message.text.length > 8192) { return; }
          try {
            await vscode.env.clipboard.writeText(message.text);
            void panel.webview.postMessage({ type: "copyResult", message: "Copied to clipboard." });
          } catch (error) {
            output.appendLine("Explorer clipboard: " + error.message);
            void panel.webview.postMessage({ type: "copyResult", message: "Couldn’t copy to the clipboard." });
          }
        } else if (message?.type === "fetchModel") {
          await fetchModel(message.coordinate);
        } else if (message?.type === "searchExchange") {
          searchExchange(message.query);
        } else if (message?.type === "addConnector") {
          await fetchModel(message.coordinate, true);
        } else if (message?.type === "viewCachedModel") {
          if (inventory.some(entry => entry.coordinate === message.coordinate)) {
            cachedSelection = message.coordinate;
            selection = undefined;
            await reload();
          }
        } else if (message?.type === "home") {
          cachedSelection = undefined;
          selection = undefined;
          await reload();
        } else if (message?.type === "refresh") {
          refresh();
        }
      });
      panel.onDidDispose(() => {
        openModelPanels.delete(reload);
        searchChild?.kill();
        cancellation.cancel();
        cancellation.dispose();
        subscription.dispose();
      });
    } finally {
      if (!panel) {
        cancellation.dispose();
      }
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
      validateInput: validateCoordinate,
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
    const nickname = fix.nickname.split(":")[0];
    const answer = await vscode.window.showInformationMessage(
      `Remember "${nickname}" as a nickname for ${coordinate}?`, "Remember", "Skip",
    );
    if (answer === "Remember") {
      remember(document, nickname, coordinate);
    }
  }

  function remember(document, nickname, coordinate) {
    return new Promise(resolve => {
      cli(document, ["remember", "--", nickname, coordinate], undefined, (error, stdout, stderr) => {
        if (error) {
          output.appendLine(stderr.trim() || error.message);
          vscode.window.showErrorMessage("Mewl couldn’t remember the nickname. See the Mewl output channel.");
        } else {
          if (stdout.trim()) { output.appendLine(stdout.trim()); }
          refresh();
        }
        resolve(!error);
      });
    });
  }

  async function readNicknames(document) {
    return new Promise(resolve => {
      cli(document, ["nicknames", "--json"], undefined, (error, stdout, stderr) => {
        try {
          if (error?.code === "ENOENT") {
            output.appendLine(error.message);
            void showCliUnavailable(document?.uri);
            resolve(undefined);
            return;
          }
          if (error) { throw new Error(stderr.trim() || error.message); }
          resolve(Object.entries(JSON.parse(stdout)).map(([label, description]) => ({ label, description })));
        } catch (failure) {
          output.appendLine(String(failure));
          resolve(null);
        }
      });
    });
  }

  async function manageNicknames(document = vscode.window.activeTextEditor?.document) {
    const nicknames = await readNicknames(document);
    if (nicknames === undefined) { return; }
    if (!nicknames) {
      if (await vscode.window.showErrorMessage("Mewl couldn’t list nicknames.", "Show Output") === "Show Output") {
        output.show(true);
      }
      return;
    }
    if (!nicknames.length) {
      vscode.window.showInformationMessage("No Mewl connector nicknames saved.");
      return;
    }
    const selected = await vscode.window.showQuickPick(nicknames, {
      title: "Mewl Connector Nicknames",
      placeHolder: "Select a nickname to edit its Maven coordinate",
      matchOnDescription: true,
    });
    if (!selected) {
      return;
    }
    const coordinate = await vscode.window.showInputBox({
      title: `Edit coordinate for ${selected.label}`,
      prompt: "Enter an exact Maven coordinate",
      value: selected.description,
      validateInput: validateCoordinate,
    });
    if (coordinate && coordinate.trim() !== selected.description &&
        await remember(document, selected.label, coordinate.trim())) {
      vscode.window.showInformationMessage(`Updated Mewl nickname ${selected.label}.`);
    }
  }

  async function rememberBy(uri, index, expected) {
    const document = vscode.workspace.textDocuments.find(open => open.uri.toString() === uri);
    if (!document || !isApplication(document) || !Number.isInteger(index) || index < 0) {
      return;
    }
    const entry = parseDocument(document.getText()).getIn(["dependencies", index], true);
    const coordinate = dependencyCoordinate(entry);
    if (!coordinate || coordinate !== expected) {
      return;
    }
    const artifact = coordinate.split(":")[1];
    const nickname = await vscode.window.showInputBox({
      title: "Remember connector by nickname",
      prompt: `Save a nickname for ${coordinate}. Reusing a nickname updates its coordinate.`,
      value: artifact.replace(/^mule-/, "").replace(/-connector$/, ""),
      validateInput: value => /[A-Za-z0-9]/.test(value) && !value.includes(":")
        ? undefined : "Enter a connector nickname.",
    });
    if (nickname) {
      remember(document, nickname.trim(), coordinate);
    }
  }

  const watcher = vscode.workspace.createFileSystemWatcher("**/{*.mewl,pom.xml,mewl-models.json,rusty-models.json}");
  context.subscriptions.push(diagnostics, output, watcher, {
    dispose() {
      shuttingDown = true;
      clearTimeout(cacheTimer);
      for (const cacheWatcher of cacheWatchers.values()) {
        cacheWatcher.close();
      }
    },
  },
    vscode.commands.registerCommand("mewl.initialize", initialize),
    vscode.commands.registerCommand("mewl.generate", uri => appCommand("Generating project", "generate", uri)),
    vscode.commands.registerCommand("mewl.validate", uri => appCommand("Validating project", "validate", uri)),
    vscode.commands.registerCommand("mewl.format", () => {
      if (vscode.window.activeTextEditor?.document.languageId === "mewl") {
        return vscode.commands.executeCommand("editor.action.formatDocument");
      }
      vscode.window.showWarningMessage("Open a Mewl document to format it.");
    }),
    vscode.commands.registerCommand("mewl.check", codeCheck),
    vscode.commands.registerCommand("mewl.uninstall", uninstall),
    vscode.commands.registerCommand("mewl.setupCli", setupCli),
    vscode.commands.registerCommand("mewl.refresh", refresh),
    vscode.commands.registerCommand("mewl.install", install),
    vscode.commands.registerCommand("mewl.openModel", openModel),
    vscode.commands.registerCommand("mewl.showModel", () => openModel()),
    vscode.commands.registerCommand("mewl.manageNicknames", () => manageNicknames()),
    vscode.languages.registerDocumentLinkProvider(mewlDocuments, { provideDocumentLinks: fileLinks }),
    vscode.commands.registerCommand("mewl.resolveReference", resolveReference),
    vscode.commands.registerCommand("mewl.rememberBy", rememberBy),
    vscode.languages.registerCodeActionsProvider(mewlDocuments, {
      provideCodeActions(document, _range, context) {
        const reported = context.diagnostics.filter(item => item.source === "Mewl");
        const actions = [];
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
        const root = rootCompletionItems(document, position);
        if (root) {
          return root;
        }
        const version = document.version;
        const model = await readModel(document, token);
        return model && version === document.version ? completions(document, position, model) : [];
      },
    }, ":", "{", ","),
    vscode.languages.registerHoverProvider(mewlDocuments, {
      async provideHover(document, position, token) {
        if (!isApplication(document) || token.isCancellationRequested) {
          return undefined;
        }
        const structural = dependencyHover(document, position) ?? layoutHover(document, position);
        const dependencyError = diagnostics.get(document.uri)?.find(item =>
          item.code === "dependency-unresolved" && item.range.contains(position));
        if (dependencyError) {
          return installModelHover(document, dependencyError, structural);
        }
        if (structural) {
          return structural;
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
    vscode.workspace.onDidSaveTextDocument(document => {
      if (!isApplication(document) || !document.getText().includes("${")) {
        return;
      }
      cli(document, ["sync-properties", document.fileName], undefined, (error, stdout, stderr) => {
        if (stdout.trim()) { output.appendLine(stdout.trim()); }
        if (error) {
          output.appendLine(stderr.trim() || error.message);
          vscode.window.showWarningMessage("Mewl couldn’t update common.yaml. See the Mewl output channel.");
        }
        schedule(document);
      });
    }),
    vscode.workspace.onDidOpenTextDocument(schedule),
    vscode.workspace.onDidChangeTextDocument(event => schedule(event.document)),
    vscode.workspace.onDidCloseTextDocument(document => {
      cancel(document.uri);
      diagnosticFixes.delete(document.uri.toString());
      diagnostics.delete(document.uri);
    }),
    vscode.workspace.onDidChangeConfiguration(async event => {
      if (event.affectsConfiguration("mewl")) {
        if (event.affectsConfiguration("mewl.executable") || event.affectsConfiguration("mewl.cli.autoSetup")) {
          await ensureCli();
        }
        refresh();
      }
    }),
    watcher.onDidCreate(refresh), watcher.onDidChange(refresh), watcher.onDidDelete(refresh),
    { dispose() { for (const document of vscode.workspace.textDocuments) cancel(document.uri); } });
  refresh();
}

function fileLinks(document) {
  if (!isApplication(document)) {
    return [];
  }
  const directory = path.dirname(document.fileName);
  const project = projectFor(document.fileName) ?? directory;
  const links = [];
  visit(parseDocument(document.getText()), {
    Scalar(key, scalar, parents) {
      const value = scalar.value;
      const pair = parents.at(-1);
      if (typeof value !== "string" || !scalar.range || key === "key" ||
          value.includes("${") || value.includes("\0") || (!path.isAbsolute(value) && /^[A-Za-z][\w+.-]*:/.test(value))) {
        return;
      }
      const field = isPair(pair) && pair.key?.value;
      const resource = ["resource", "file", "api", "raml", "payload", "attributes"].includes(field) ||
        /\.(dwl|raml|yaml|yml|xml|properties)$/i.test(value);
      if (!resource && field !== "fileName") {
        return;
      }
      const roots = field === "fileName"
        ? [path.join(project, "src/main/mule")]
        : [path.join(directory, ".mewl"), path.join(project, "src/main/resources"), path.join(directory, "resources"), directory];
      const candidates = path.isAbsolute(value) ? [value] : roots.map(root => path.resolve(root, value));
      const file = candidates.find(candidate => {
        try {
          return statSync(candidate, { throwIfNoEntry: false })?.isFile();
        } catch {
          return false;
        }
      });
      if (file) {
        const [start, end] = scalar.range;
        links.push(new vscode.DocumentLink(new vscode.Range(document.positionAt(start), document.positionAt(end)),
          vscode.Uri.file(file)));
      }
    },
  });
  return links;
}

const roles = { source: "source", configs: "config", components: "config", steps: "processor", routes: "processor", children: "child", otherwise: "processor" };
const aliases = new Map(Object.entries(authoring.components)
  .filter(([, spec]) => spec.alias).map(([name, spec]) => [spec.alias, name]));

function componentSection(parents) {
  return [...parents].reverse().find(parent => isPair(parent) && roles[parent.key?.value])?.key?.value;
}

function componentId(model, id, parent, role) {
  if (id.includes(":")) {
    return id;
  }
  const qualified = aliases.get(id) ?? `core:${id}`;
  const [prefix, name] = qualified.split(":");
  const rule = model.modules[prefix]?.components[name];
  if (parent) {
    return parent.children.includes(qualified) || (parent.processorScope && rule?.role === "processor") ? qualified : undefined;
  }
  return rule && (!role || rule.role === role) ? qualified : undefined;
}

function componentRule(model, id, parent, role) {
  const qualified = componentId(model, id, parent, role);
  if (!qualified) {
    return undefined;
  }
  const colon = qualified.indexOf(":");
  const rule = parent?.children_by_element?.[qualified] ??
    model.modules[qualified.slice(0, colon)]?.components[qualified.slice(colon + 1)];
  const scope = authoring.processorScopes.includes(qualified) ||
    authoring.components[qualified]?.properties?.steps?.format === "steps";
  return rule && scope ? { ...rule, processorScope: true } : rule;
}

function componentShape(map) {
  const first = map.items[0];
  const key = first?.key?.value;
  return typeof key === "string" && !["component", "parameters", "attrs", "children", "text",
    "description", "display", "documentation", "fileName"].includes(key)
    ? { component: first.key, parameters: first.value }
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

function validateCoordinate(input) {
  const coordinate = input.trim();
  return /^[A-Za-z0-9._-]+:[A-Za-z0-9._-]+:[A-Za-z0-9._-]+$/.test(coordinate) &&
    !/:(LATEST|RELEASE)$/i.test(coordinate) ? undefined : "Enter group:artifact:version with an exact version.";
}

function dependencyCoordinate(entry) {
  const coordinate = isMap(entry) && entry.get("classifier") === "mule-plugin" &&
    (!entry.has("type") || entry.get("type") === "jar") && !entry.has("scope")
    ? ["group", "artifact", "version"].map(key => entry.get(key) ?? "").join(":")
    : entry?.value;
  return typeof coordinate === "string" && coordinate.trim() === coordinate &&
    !validateCoordinate(coordinate) ? coordinate : undefined;
}

function installModelHover(document, diagnostic, structural) {
  const args = encodeURIComponent(JSON.stringify([document.uri.toString()]));
  const contents = new vscode.MarkdownString();
  contents.isTrusted = { enabledCommands: ["mewl.install"] };
  contents.appendMarkdown(`[Install connector models](command:mewl.install?${args})`);
  return new vscode.Hover([contents, ...(structural?.contents ?? [])], diagnostic.range);
}

function dependencyHover(document, position) {
  const dependencies = parseDocument(document.getText()).get("dependencies", true);
  const offset = document.offsetAt(position);
  const index = dependencies?.items?.findIndex(entry =>
    entry?.range && offset >= entry.range[0] && offset < entry.range[1]);
  if (index == null || index < 0) {
    return undefined;
  }
  const entry = dependencies.items[index];
  const coordinate = dependencyCoordinate(entry);
  if (!coordinate) {
    return undefined;
  }
  const contents = new vscode.MarkdownString();
  contents.isTrusted = { enabledCommands: ["mewl.rememberBy"] };
  const args = encodeURIComponent(JSON.stringify([document.uri.toString(), index, coordinate]));
  contents.appendMarkdown(`[Remember By](command:mewl.rememberBy?${args})\n\n`);
  contents.appendCodeblock(coordinate, "text");
  contents.appendText(authoring.root.dependencies.description);
  return new vscode.Hover(contents, new vscode.Range(
    document.positionAt(entry.range[0]), document.positionAt(entry.range[1]),
  ));
}

function layoutHover(document, position) {
  const yaml = parseDocument(document.getText());
  const offset = document.offsetAt(position);
  let hover;
  visit(yaml, {
    Pair(_key, pair, parents) {
      const key = pair.key?.value;
      const range = pair.key?.range;
      if (!range || offset < range[0] || offset >= range[1]) {
        return;
      }
      const field = parents.at(-1) === yaml.contents ? authoring.root[key] :
        key === "fileName" && parents.some(parent => isPair(parent) && ["configs", "files"].includes(parent.key?.value))
          ? authoring.configs.fileName : undefined;
      if (field) {
        const contents = new vscode.MarkdownString();
        contents.appendText(`${key} · ${field.type}\n\n${field.description}`);
        hover = new vscode.Hover(contents, new vscode.Range(document.positionAt(range[0]), document.positionAt(range[1])));
      }
    },
  });
  return hover;
}

function hoveredField(document, position) {
  const yaml = parseDocument(document.getText());
  const offset = document.offsetAt(position);
  const containsCursor = node => node?.range && offset >= node.range[0] && offset < node.range[1];
  let field;
  visit(yaml, {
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
          connectionType: isMap(parameter?.value) ? parameter.value.items[0]?.key?.value : undefined,
          ancestors: ancestorComponents(parents),
          range: hoverNode.range,
        };
      }
    },
  });
  return field;
}

function appendConnectionExample(contents, model, field, qualified, rule) {
  const inline = authoring.components[qualified]?.properties?.connection;
  if (inline) {
    contents.appendText(`\n\n${inline.description} Put the connection fields directly under the \`connection\` key.`);
    return true;
  }
  const connections = (rule.children ?? []).filter(child => child.endsWith("-connection"));
  const child = connections.find(name => name === field.connectionType || name.split(":").at(-1) === field.connectionType)
    ?? connections[0];
  if (!child) {
    return false;
  }
  const connectionRule = componentRule(model, child, rule);
  const required = connectionRule?.required ?? [];
  const body = required.length ? "\n" + required.map(key => `        ${key}: "<value>"`).join("\n") : " {}";
  contents.appendText("\n\nPut the connector connection under a sibling \`children:\` list. Use a qualified component name.");
  contents.appendCodeblock(`- ${qualified}: { name: example }\n  children:\n    - ${child}:${body}`, "yaml");
  if (connectionRule?.children?.length) {
    contents.appendText(`\n\nFor nested settings inside ${child}, use its own children list. Available children: ${connectionRule.children.join(", ")}.`);
  }
  return true;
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
  if (field.component === "core:try") {
    contents.appendMarkdown("Use `on_error` inside `try` with `strategy`, `error_type`, and `steps`. See `mewl syntax on_error`.\n\n");
  }
  if (field.parameter !== undefined) {
    const required = rule.required.includes(field.parameter);
    if (!required && !rule.optional.includes(field.parameter)) {
      if (field.parameter === "connection" && field.role === "config") {
        if (appendConnectionExample(contents, model, field, qualified, rule)) {
          return new vscode.Hover(contents, new vscode.Range(
            document.positionAt(field.range[0]), document.positionAt(field.range[1]),
          ));
        }
      }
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
    if (field.role === "config") {
      appendConnectionExample(contents, model, field, qualified, rule);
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

function schemaItems(fields, position, prefix, present = new Set()) {
  return Object.entries(fields).filter(([name]) => !present.has(name)).map(([name, metadata]) => {
    const item = completionItem(name, vscode.CompletionItemKind.Property, position, prefix, metadata.type, metadata.description);
    item.insertText = [ "Object", "Array" ].includes(metadata.type) ? `${name}:\n  ` : `${name}: `;
    item.command = { command: "editor.action.triggerSuggest", title: "Show available values" };
    return item;
  });
}

function rootCompletionItems(document, position) {
  const line = document.lineAt(position.line).text;
  const prefix = line.slice(0, position.character);
  if (!/^[\w]*$/.test(prefix) || line.slice(position.character).trim()) {
    return undefined;
  }
  const root = parseDocument(document.getText()).contents;
  return schemaItems(authoring.root, position, prefix, new Set(isMap(root) ? root.items.map(pair => pair.key?.value) : []));
}

function appendShorthand(snippet, spelling, rule, model, indentation, stack, tabstop = false) {
  const required = rule?.required ?? [];
  snippet.appendText(`${spelling}: {`);
  for (const [index, field] of required.entries()) {
    snippet.appendText(`${index ? ", " : " "}${field}: `);
    appendParameterValue(snippet, rule, field);
  }
  if (required.length) {
    snippet.appendText(" ");
  } else if (tabstop && rule?.optional.length && !rule.required_children?.length) {
    snippet.appendTabstop(0);
  }
  snippet.appendText("}");
  if (!rule?.required_children?.length) {
    if (tabstop && !required.length && !rule?.optional.length && (rule?.children?.length || rule?.allows_text)) {
      snippet.appendText(`\n${indentation}`).appendTabstop(0);
    }
    return;
  }
  snippet.appendText(`\n${indentation}children:`);
  for (const child of rule.required_children) {
    const nested = stack.has(child) ? undefined : componentRule(model, child, rule);
    snippet.appendText(`\n${indentation}  - `);
    if (nested) {
      stack.add(child);
    }
    appendShorthand(snippet, child, nested, model, indentation + "    ", stack);
    if (nested) {
      stack.delete(child);
    }
  }
}

function appendParameterValue(snippet, rule, field) {
  const parameter = rule.parameters?.[field];
  const initial = parameter?.default ?? parameter?.choices?.[0] ?? "";
  snippet.appendText('"');
  snippet.appendPlaceholder(JSON.stringify(String(initial)).slice(1, -1));
  snippet.appendText('"');
}

function roleComponents(model, role) {
  return Object.entries(model.modules).flatMap(([prefix, module]) =>
    Object.entries(module.components).filter(([, rule]) => !role || rule.role === role)
      .map(([name]) => `${prefix}:${name}`));
}

function compactComponentItems(model, { parent, role, prefix, inlineSource, addDash, route }, position, line) {
  const names = parent
    ? [...new Set([...parent.children, ...(parent.processorScope ? roleComponents(model, "processor") : [])])]
    : roleComponents(model, role);
  return names.map(name => {
    const short = authoring.components[name]?.alias ?? name.slice(name.indexOf(":") + 1);
    const spelling = !prefix.includes(":") && componentId(model, short, parent, role) === name ? short : name;
    const item = completionItem(spelling, vscode.CompletionItemKind.Class, position, prefix, name);
    const rule = componentRule(model, name, parent, role);
    const shorthand = authoring.components[name];
    const typedRule = shorthand && (shorthand.properties.when || shorthand.properties.routes)
      ? { ...rule, required_children: [] }
      : rule;
    const nested = !!typedRule?.required_children?.length;
    const sourceBlock = inlineSource && nested;
    const flowSource = inlineSource && !nested;
    const spacing = /^\s*(?:-\s*){1,2}$/.test(line) && line.endsWith("-") || (flowSource && !prefix && line.endsWith(":")) ? " " : "";
    const snippet = new vscode.SnippetString().appendText(
      spacing + (sourceBlock ? "\n  " : flowSource ? "{ " : route ? (addDash ? "- - " : "- ") : addDash ? "- " : ""),
    );
    const indentation = route || /^\s*-\s+-/.test(line) ? "    " :
      sourceBlock || addDash || /^\s*-/.test(line) ? "  " : "";
    if (!flowSource && shorthand && (shorthand.alias || shorthand.properties.when || shorthand.properties.routes)) {
      snippet.appendText(`${spelling}:\n${indentation}  `).appendTabstop(0);
    } else {
      appendShorthand(snippet, spelling, typedRule, model, indentation, new Set([name]), true);
    }
    if (flowSource) {
      snippet.appendText(" }");
    }
    item.insertText = snippet;
    return item;
  });
}

function compactAttributeFragment(document, position, source, cursor, line, indent, key, parameters) {
  const [start, , end] = parameters?.range ?? [];
  if (parameters?.flow) {
    if (cursor <= start || cursor > end || (cursor === end && source[end - 1] === "}")) {
      return undefined;
    }
    const last = parameters.items.findLast(pair => pair.key?.range && pair.key.range[0] <= cursor);
    const valueEnd = last?.value?.range?.[1];
    if (valueEnd != null && /^\s*,/.test(source.slice(valueEnd, cursor))) {
      return source.slice(valueEnd, cursor).replace(/^\s*,\s*/, "");
    }
    return source.slice(last?.key?.range?.[0] ?? start + 1, cursor).trimStart();
  }
  const keyPosition = document.positionAt(key.range[0]);
  if (position.line <= keyPosition.line || indent <= keyPosition.character) {
    return undefined;
  }
  if (end != null && cursor > end && source.slice(end, cursor - line.trim().length).trim()) {
    return undefined;
  }
  return line.trim();
}

function parameterItems(rule, position, replacement, present, blockPrefix = "") {
  const kinds = vscode.CompletionItemKind;
  return [...rule.required, ...rule.optional].filter(name => !present.has(name)).map(name => {
    const metadata = rule.parameters?.[name];
    const required = rule.required.includes(name);
    const type = metadata?.type ?? (metadata?.choices?.every(value => value === "true" || value === "false") ? "Boolean" : "String");
    const detail = `${type} · ${required ? "Required" : metadata?.default != null ? `Default: ${metadata.default}` : "Optional"}`;
    const item = completionItem(name, kinds.Property, position, replacement, detail, metadata?.description);
    item.insertText = `${blockPrefix}${name}: `;
    item.sortText = `${required ? "0" : "1"}${name}`;
    item.command = { command: "editor.action.triggerSuggest", title: "Show parameter values" };
    return item;
  });
}

function parameterValues(rule, position, name, replacement) {
  const metadata = rule.parameters?.[name];
  const choices = metadata?.choices?.length ? metadata.choices : metadata?.default != null ? [metadata.default] : [];
  return choices.map(value => completionItem(value, vscode.CompletionItemKind.EnumMember, position, replacement,
    value === metadata.default ? "Mule default" : undefined, metadata.description));
}

function configNodes(yaml) {
  const configs = yaml.get("configs", true);
  const grouped = isMap(configs) ? configs.get("components", true) : configs;
  const files = yaml.get("files", true);
  return [...(grouped?.items ?? []),
    ...(files?.items ?? []).flatMap(file => isMap(file) ? file.get("configs", true)?.items ?? [] : [])]
    .filter(isMap).map(componentShape);
}

function configReferences(yaml, model, type, rule, position, prefix) {
  const connector = type.split(":")[0];
  const allowed = rule.allowed_config_types ?? [];
  const names = configNodes(yaml).flatMap(({ component, parameters }) => {
    const id = component && componentId(model, component.value, undefined, "config");
    const name = parameters?.get?.("name");
    return id && typeof name === "string" && id.startsWith(`${connector}:`) && (!allowed.length || allowed.includes(id))
      ? [name] : [];
  });
  return [...new Set(names)].map(name =>
    completionItem(name, vscode.CompletionItemKind.Reference, position, prefix, "Compatible configuration"));
}

function dataWeaveFiles(document, yaml) {
  const base = path.dirname(document.fileName);
  const project = projectFor(document.fileName);
  const roots = [path.join(base, ".mewl"), path.join(base, "resources"), path.join(base, "src/main/resources")];
  if (project) {
    roots.push(path.join(project, "src/main/resources"));
  }
  const assets = yaml.get("project_files_dir") ?? ".mewl";
  if (typeof assets === "string" && !path.isAbsolute(assets) && !assets.split(/[\\/]/).includes("..")) {
    roots.push(path.join(base, assets, "src/main/resources"));
  }
  const files = new Set();
  function list(root, folder) {
    let entries;
    try {
      entries = readdirSync(folder, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      const child = path.join(folder, entry.name);
      if (entry.isDirectory()) {
        list(root, child);
      } else if (entry.isFile() && entry.name.endsWith(".dwl")) {
        files.add(path.relative(root, child).split(path.sep).join("/"));
      }
    }
  }
  for (const root of new Set(roots)) {
    list(root, root);
  }
  return [...files].sort();
}

function dataWeaveItems(document, yaml, position, prefix) {
  return dataWeaveFiles(document, yaml).map(file =>
    completionItem(file, vscode.CompletionItemKind.File, position, prefix, "DataWeave resource"));
}

function flowNames(yaml) {
  const files = yaml.get("files", true)?.items ?? [];
  const flows = [...(yaml.get("flows", true)?.items ?? []),
    ...files.flatMap(file => file.get?.("flows", true)?.items ?? [])];
  return flows.map(flow => flow.get?.("name")).filter(name => typeof name === "string");
}

function completions(document, position, model) {
  const source = document.getText();
  const yaml = parseDocument(source);
  const cursor = document.offsetAt(position);
  const fullLine = document.lineAt(position.line).text;
  const line = fullLine.slice(0, position.character);
  const fragment = line.trim();
  const trailingText = fullLine.slice(position.character).trim();
  const indent = line.match(/^\s*/)[0].length;
  const entry = line.match(/^\s*-\s*([\w.:-]*)$/);
  let componentContext;
  let attributeContext;
  let metadataContext;
  let schemaContext;
  let values;
  let resourcePrefix;
  let branchStart;
  let routeContext;
  let handlerStart;
  visit(yaml, {
    Seq(_key, sequence, parents) {
      const routes = parents.at(-2);
      if (!isSeq(parents.at(-1)) || !isPair(routes) || routes.key?.value !== "routes" ||
          !sequence.range || trailingText) {
        return;
      }
      const routeEntry = line.match(/^\s*(?:-\s+)?-\s*([\w.:-]*)$/);
      const [start, , end] = sequence.range;
      if (routeEntry && cursor >= start &&
          (cursor <= end || !source.slice(end, cursor - fragment.length).trim())) {
        routeContext = { role: "processor", prefix: routeEntry[1] };
      }
    },
    Pair(_key, pair, parents) {
      const field = pair.key?.value;
      if (!pair.key?.range) {
        return;
      }
      const key = document.positionAt(pair.key.range[0]);
      const end = pair.value?.range?.[2] ?? pair.key.range[2] + 1;
      const following = position.line > key.line && indent > key.character &&
        (cursor <= end || !source.slice(end, cursor - fragment.length).trim());
      if (field === "kind" && parents.some(item => isPair(item) && item.key?.value === "flows") &&
          key.line === position.line) {
        const current = fragment.match(/^kind:\s*([\w-]*)$/)?.[1];
        if (current !== undefined) {
          values = { items: authoring.flow.kind.choices, prefix: current, detail: authoring.flow.kind.type };
        }
      }
      if (field === "configs" && !isSeq(pair.value) && following && /^[\w]*$/.test(fragment)) {
        const base = isMap(pair.value) ? document.positionAt(pair.value.range[0]).character : key.character + 2;
        if (indent === base) {
          schemaContext = { fields: authoring.configs, existing: pair.value };
        }
      }
      const owner = ancestorComponents(parents).at(-1);
      const ownerId = owner && componentId(model, owner.component, undefined, owner.role);
      const childName = ownerId && authoring.components[ownerId]?.properties?.[field]?.component;
      const routeField = ownerId && authoring.components[ownerId]?.properties?.[field]?.format === "routes";
      if (routeField && !trailingText) {
        const first = isSeq(pair.value) && document.positionAt(pair.value.range[0]).character;
        if (entry && (position.line > key.line) && (following || first === indent && cursor <= end)
            && !isSeq(pair.value?.items?.at(-1))) {
          routeContext = { role: "processor", prefix: entry[1], route: true };
        } else if (!fragment && following && (first === false || first === indent)) {
          routeContext = { role: "processor", prefix: "", route: true, addDash: true };
        }
      }
      if (field === "on_error" && !trailingText && (following || position.line > key.line && cursor <= end)) {
        if (entry && (!isSeq(pair.value) || indent === document.positionAt(pair.value.range[0]).character)) {
          handlerStart = { prefix: entry[1], dash: false };
        } else if (!fragment && !isSeq(pair.value)) {
          handlerStart = { prefix: "", dash: true };
        }
      }
      if (field === "strategy" && key.line === position.line &&
          parents.some(item => isPair(item) && item.key?.value === "on_error")) {
        const current = fragment.match(/^(?:-\s*)?strategy:\s*([\w-]*)$/)?.[1];
        if (current !== undefined) {
          values = { items: authoring.handler.strategy.choices, prefix: current, detail: "String" };
        }
      }
      if (ownerId === "core:choice" && field === "when" && following && !trailingText) {
        if (entry && isSeq(pair.value) &&
            indent === document.positionAt(pair.value.range[0]).character) {
          branchStart = { prefix: entry[1], dash: false };
        } else if (!fragment && !isSeq(pair.value)) {
          branchStart = { prefix: "", dash: true };
        }
      }
      if (childName && pair.key.range[1] < cursor) {
        const afterKey = source.slice(pair.key.range[1], cursor);
        const openMap = !isMap(pair.value) && /^:[ \t]*$/.test(afterKey);
        const fragment = openMap ? "" :
          compactAttributeFragment(document, position, source, cursor, line, indent, pair.key, pair.value);
        const rule = componentRule(model, childName, componentRule(model, ownerId, undefined, owner.role), "child");
        if (rule && fragment !== undefined) {
          attributeContext = { rule, fragment, parameters: pair.value, openMap, qualified: childName };
        }
      }
      if (field === "variables" && following &&
          ancestorComponents(parents).some(node => ["transform", "ee:transform"].includes(node.component))) {
        const current = fragment.match(/^[\w.-]+:\s*([\w.\/-]*)$/)?.[1];
        if (current !== undefined) {
          resourcePrefix = current;
        }
      }
      const section = pair.key?.value;
      const role = roles[section];
      if (!role || trailingText) {
        return;
      }
      const parent = section === "children" ? parentRule(model, ancestorComponents(parents)) : undefined;
      if (section === "source") {
        const sameLine = key.line === position.line;
        const prefix = sameLine ? line.match(/^\s*source:\s*([\w.:-]*)$/)?.[1] : fragment;
        if ((sameLine || following) && typeof prefix === "string" && /^[\w.:-]*$/.test(prefix) && !isMap(pair.value)) {
          componentContext = { role, prefix, inlineSource: sameLine };
        }
      } else if (entry && isSeq(pair.value) && pair.value.range) {
        const [start] = pair.value.range;
        if (indent === document.positionAt(start).character && cursor >= start &&
            (cursor <= end || !source.slice(end, cursor - fragment.length).trim())) {
          componentContext = { role, parent, prefix: entry[1] };
        }
      } else if (!fragment && following && (parent || ["components", "steps", "otherwise"].includes(section))) {
        const startsAtIndent = !isSeq(pair.value) || indent === document.positionAt(pair.value.range[0]).character;
        if (startsAtIndent && cursor >= end) {
          componentContext = { role, parent, prefix: "", addDash: true };
        }
      }
    },
    Map(_key, map, parents) {
      if (isSeq(parents.at(-1)) && isPair(parents.at(-2)) && parents.at(-2).key?.value === "when" &&
          map.range && /^[\w]*$/.test(fragment) && indent === document.positionAt(map.range[0]).character &&
          cursor >= map.range[0] && (cursor <= map.range[2] || !source.slice(map.range[2], cursor - fragment.length).trim())) {
        schemaContext = { fields: authoring.branch, existing: map };
      }
      const parentField = isSeq(parents.at(-1)) && isPair(parents.at(-2)) && parents.at(-2).key?.value;
      const fields = parentField === "on_error" ? authoring.handler : parentField === "flows" ? authoring.flow : undefined;
      if (fields && map.range && /^[\w]*$/.test(fragment) &&
          indent === document.positionAt(map.range[0]).character && cursor >= map.range[0] &&
          (cursor <= map.range[2] || !source.slice(map.range[2], cursor - fragment.length).trim())) {
        schemaContext = { fields, existing: map };
      }
      if (!isComponentPosition(parents)) {
        return;
      }
      const { component: key, parameters } = componentShape(map);
      const role = roles[componentSection(parents)];
      if (!role || !key?.range || key.range[1] >= cursor) {
        return;
      }
      const parent = parentRule(model, ancestorComponents(parents));
      const qualified = componentId(model, key.value, parent, role);
      const rule = qualified && componentRule(model, qualified, parent, role);
      if (!rule) {
        return;
      }
      const afterKey = source.slice(key.range[1], cursor);
      const openMap = !isMap(parameters) && /^:[ \t]*$/.test(afterKey) && !trailingText;
      const parameter = openMap ? "" :
        compactAttributeFragment(document, position, source, cursor, line, indent, key, parameters);
      if (parameter !== undefined) {
        const properties = authoring.components[qualified]?.properties;
        attributeContext = { rule, fragment: parameter, parameters, openMap, properties, qualified };
      }
      const keyPosition = document.positionAt(key.range[0]);
      if (position.line > keyPosition.line && indent === keyPosition.character && /^[\w]*$/.test(fragment) &&
          cursor >= map.range[2] && !source.slice(map.range[2], cursor - fragment.length).trim()) {
        metadataContext = { rule, map, qualified };
      }
    },
  });

  if (values) {
    return values.items.map(value => completionItem(value, vscode.CompletionItemKind.EnumMember, position, values.prefix, values.detail));
  }
  if (resourcePrefix !== undefined) {
    return dataWeaveItems(document, yaml, position, resourcePrefix);
  }
  if (routeContext) {
    return compactComponentItems(model, routeContext, position, line);
  }
  if (handlerStart) {
    const item = completionItem("strategy", vscode.CompletionItemKind.Property, position, handlerStart.prefix,
      authoring.handler.strategy.type, authoring.handler.strategy.description);
    const prefix = handlerStart.dash ? "- " : line.endsWith("-") ? " " : "";
    item.insertText = new vscode.SnippetString().appendText(`${prefix}strategy: `)
      .appendChoice(authoring.handler.strategy.choices).appendText("\n  error_type: ")
      .appendPlaceholder("ANY").appendText("\n  steps:\n    - ").appendTabstop(0);
    return [item];
  }
  if (branchStart) {
    const item = completionItem("expression", vscode.CompletionItemKind.Property, position, branchStart.prefix,
      authoring.branch.expression.type, authoring.branch.expression.description);
    const prefix = branchStart.dash ? "- " : line.endsWith("-") ? " " : "";
    item.insertText = new vscode.SnippetString().appendText(`${prefix}expression: "`)
      .appendPlaceholder("#[true]").appendText('"\n  steps:\n    - ').appendTabstop(0);
    return [item];
  }
  if (attributeContext) {
    const { rule, fragment, parameters, openMap, properties, qualified } = attributeContext;
    if (openMap && properties && !rule.required.length && !rule.optional.length) {
      return schemaItems(properties, position, "").map(item => {
        const indentation = /^\s*-/.test(line) ? "    " : "  ";
        item.insertText = `\n${indentation}${item.insertText}`;
        return item;
      });
    }
    if (openMap) {
      if (!rule.required.length && !rule.optional.length && rule.children?.length) {
        const item = completionItem("children", vscode.CompletionItemKind.Property, position, "");
        const indentation = /^\s*-/.test(line) ? "  " : "";
        item.insertText = `${line.endsWith(":") ? " " : ""}{}\n${indentation}children:\n${indentation}  `;
        item.command = { command: "editor.action.triggerSuggest", title: "Show child components" };
        return [item];
      }
      return parameterItems(rule, position, "", new Set()).map(item => {
        const snippet = new vscode.SnippetString().appendText(`${line.endsWith(":") ? " " : ""}{ ${item.label}: `);
        appendParameterValue(snippet, rule, item.label);
        item.insertText = snippet.appendText(" }");
        return item;
      });
    }
    const field = fragment.match(/^([\w.-]+):\s*(.*)$/);
    if (field) {
      if (field[1] === "config-ref") {
        return configReferences(yaml, model, qualified, rule, position, field[2]);
      }
      if (properties?.[field[1]]?.format === "flow-name") {
        return flowNames(yaml).map(name => completionItem(name, vscode.CompletionItemKind.Reference, position, field[2], "Flow"));
      }
      if (properties?.[field[1]]?.format === "dataweave" || field[1] === "resource" && qualified.startsWith("ee:")) {
        return dataWeaveItems(document, yaml, position, field[2]);
      }
      if (field[1] === "tlsContext" && rule.children?.includes("tls:context")) {
        return configNodes(yaml)
          .filter(({ component }) => component?.value === "tls:context")
          .map(({ parameters }) => parameters?.get?.("name"))
          .filter(name => typeof name === "string" && name.length)
          .map(name => completionItem(name, vscode.CompletionItemKind.EnumMember, position, field[2], "Named TLS context"));
      }
      return parameterValues(rule, position, field[1], field[2]);
    }
    if (/^[\w.-]*$/.test(fragment)) {
      const present = new Set(parameters?.items?.map(pair => pair.key?.value));
      if (fragment) {
        present.delete(fragment);
      }
      const structural = Object.fromEntries(Object.entries(properties ?? {})
        .filter(([field]) => !rule.required.includes(field) && !rule.optional.includes(field)));
      return [...schemaItems(structural, position, fragment, present), ...parameterItems(rule, position, fragment, present)];
    }
  }
  if (schemaContext) {
    const { fields, existing } = schemaContext;
    const present = new Set(isMap(existing) ? existing.items.map(pair => pair.key?.value) : []);
    present.delete(fragment);
    return schemaItems(fields, position, fragment, present);
  }
  if (componentContext) {
    return compactComponentItems(model, componentContext, position, line);
  }
  if (metadataContext) {
    const { rule, map, qualified } = metadataContext;
    const fields = [["description", "description: "], ["display", "display: "]];
    if ((rule.children?.length || rule.processorScope) && !authoring.components[qualified]?.properties) {
      fields.unshift(["children", "children:\n  "]);
    }
    if (rule.allows_text) {
      fields.unshift(["text", "text: |\n  "]);
    }
    return fields.filter(([key]) => !map.has(key)).map(([key, insertText]) => {
      const item = completionItem(key, vscode.CompletionItemKind.Property, position, fragment, authoring.metadata?.[key]?.type, authoring.metadata?.[key]?.description);
      item.insertText = insertText;
      if (key === "children") {
        item.command = { command: "editor.action.triggerSuggest", title: "Show child components" };
      }
      return item;
    });
  }
  return [];
}

function editorDiagnostic(document, yaml, item) {
  let range;
  const needsExactRange = item.code === "config-nested-attribute" || typeof item.replacement === "string" || typeof item.dependency_reference === "string";
  if (!needsExactRange && Number.isInteger(item.line) && Number.isInteger(item.column)) {
    const start = document.validatePosition(new vscode.Position(Math.max(0, item.line - 1), Math.max(0, item.column - 1)));
    range = new vscode.Range(start, document.positionAt(document.offsetAt(start) + 1));
  } else if (yaml && Array.isArray(item.path) && item.path.length) {
    const traversed = [];
    let closest = yaml.contents;
    for (const [index, segment] of item.path.entries()) {
      const key = segment === "parameters" &&
        !yaml.hasIn([...traversed, segment]) && yaml.hasIn([...traversed, "attrs"]) ? "attrs" : segment;
      if (item.highlight_key && index === item.path.length - 1 && isMap(closest)) {
        const pair = closest.items.find(entry => entry.key?.value === key);
        if (pair?.key?.range) {
          closest = pair.key;
          break;
        }
      }
      const next = yaml.getIn([...traversed, key], true);
      if (!next?.range) {
        if (isMap(closest) && closest.items.length) {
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
