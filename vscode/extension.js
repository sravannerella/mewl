const { execFile } = require("node:child_process");
const path = require("node:path");
const vscode = require("vscode");
const { parseDocument } = require("yaml");

function activate(context) {
  const diagnostics = vscode.languages.createDiagnosticCollection("rusty-mule");
  const pending = new Map();
  const output = vscode.window.createOutputChannel("Rusty Mule");

  function cancel(uri) {
    const key = uri.toString();
    const job = pending.get(key);
    if (job) {
      pending.delete(key);
      clearTimeout(job.timer);
      job.child?.kill();
    }
  }

  function schedule(document) {
    if (document.uri.scheme !== "file" || document.languageId !== "yaml" ||
        !/^application\.ya?ml$/.test(path.basename(document.fileName))) {
      return;
    }
    cancel(document.uri);
    const job = {};
    pending.set(document.uri.toString(), job);
    job.timer = setTimeout(() => lint(document, job), 250);
  }

  function lint(document, job) {
    const config = vscode.workspace.getConfiguration("rustyMule", document.uri);
    const base = path.dirname(document.fileName);
    const workspace = vscode.workspace.getWorkspaceFolder(document.uri)?.uri.fsPath ?? base;
    const configuredRegistry = config.get("registry", "");
    const registry = configuredRegistry ? path.resolve(workspace, configuredRegistry) : path.join(base, "registry.yml");
    const executable = config.get("executable", "mulec");
    const source = document.getText();
    const key = document.uri.toString();

    job.child = execFile(executable, ["validate", document.fileName, "--registry", registry, "--json", "--stdin"],
      { cwd: workspace, timeout: 10000, maxBuffer: 1024 * 1024, windowsHide: true },
      (error, stdout, stderr) => {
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
            throw new Error("Unsupported mulec diagnostic protocol.");
          }
        } catch (protocolError) {
          output.appendLine(stderr.trim() || error?.message || protocolError.message);
          const message = error?.code === "ENOENT"
            ? "mulec was not found. Install it or set rustyMule.executable."
            : "mulec validation could not run. See the Rusty Mule output channel.";
          diagnostics.set(document.uri, [editorDiagnostic(document, null, { message, code: "cli" })]);
          return;
        }
        const syntax = parseDocument(source);
        diagnostics.set(document.uri, report.diagnostics.map(item => editorDiagnostic(document, syntax, item)));
      });
    job.child.stdin.on("error", () => {
      // The process callback reports failures, including an executable that could not start.
    });
    job.child.stdin.end(source);
  }

  function refresh() {
    vscode.workspace.textDocuments.forEach(schedule);
  }

  const watcher = vscode.workspace.createFileSystemWatcher("**/*.{yml,yaml}");
  context.subscriptions.push(diagnostics, output, watcher,
    vscode.workspace.onDidOpenTextDocument(schedule),
    vscode.workspace.onDidChangeTextDocument(event => schedule(event.document)),
    vscode.workspace.onDidSaveTextDocument(document => {
      if (/\.ya?ml$/.test(document.fileName)) {
        refresh();
      }
    }),
    vscode.workspace.onDidCloseTextDocument(document => {
      cancel(document.uri);
      diagnostics.delete(document.uri);
    }),
    vscode.workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration("rustyMule")) {
        refresh();
      }
    }),
    watcher.onDidCreate(refresh), watcher.onDidChange(refresh), watcher.onDidDelete(refresh),
    { dispose() { for (const document of vscode.workspace.textDocuments) cancel(document.uri); } });
  refresh();
}

function editorDiagnostic(document, syntax, item) {
  let range;
  if (Number.isInteger(item.line) && Number.isInteger(item.column)) {
    const start = document.validatePosition(new vscode.Position(
      Math.max(0, item.line - 1), Math.max(0, item.column - 1)));
    range = new vscode.Range(start, document.positionAt(document.offsetAt(start) + 1));
  } else if (syntax && Array.isArray(item.path) && item.path.length) {
    const traversed = [];
    let closest = syntax.contents;
    for (const segment of item.path) {
      const key = segment === "parameters" &&
        !syntax.hasIn([...traversed, segment]) && syntax.hasIn([...traversed, "attrs"])
        ? "attrs" : segment;
      const next = syntax.getIn([...traversed, key], true);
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
  diagnostic.source = "Rusty Mule";
  diagnostic.code = item.code;
  return diagnostic;
}

module.exports = { activate };
