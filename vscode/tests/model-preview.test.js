const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { createRequire } = require("node:module");
const path = require("node:path");
const test = require("node:test");
const { compileFunction } = require("node:vm");
const { renderModel } = require("../model-preview");

test("Connector Explorer embeds bundled Codicons under its webview policy", () => {
  const html = renderModel("demo", { modules: {} }, null);
  const nonce = html.match(/<style nonce="([^"]+)">/)[1];
  const font = html.match(/url\("data:font\/ttf;base64,([A-Za-z0-9+/=]+)"\)/)[1];
  const bundledFont = readFileSync(require.resolve("@vscode/codicons/dist/codicon.ttf"));

  assert.ok(html.includes(`style-src 'nonce-${nonce}'; font-src data:`));
  assert.doesNotMatch(html, /<link rel="stylesheet"|url\([^)]*codicon\.ttf/);
  assert.match(html, /\.codicon-refresh:before/);
  assert.deepEqual(Buffer.from(font, "base64"), bundledFont);
});

test("Connector Explorer still loads and shows labeled controls without Codicons", () => {
  const filename = require.resolve("../model-preview");
  const localRequire = createRequire(filename);
  localRequire.resolve = () => {
    throw Object.assign(new Error("Codicons unavailable"), { code: "MODULE_NOT_FOUND" });
  };
  const module = { exports: {} };
  const load = compileFunction(readFileSync(filename, "utf8"), ["require", "module", "__dirname"], { filename });
  load(localRequire, module, path.dirname(filename));
  const html = module.exports.renderModel("demo", { modules: {} }, null);

  assert.match(html, /<body class="without-codicons">/);
  assert.match(html, /class="icon-label" aria-hidden="true">Refresh model<\/span>/);
  assert.doesNotMatch(html, /data:font\/ttf;base64,/);
});

test("Connector Explorer keeps project navigation alongside an exact cached version", () => {
  const dependency = { group: "org.mule.connectors", artifact: "mule-http-connector", version: "1.12.3" };
  const model = { modules: {
    core: { components: { logger: { role: "processor" } } },
    http: { dependency, components: { listener: { role: "source" } } },
  } };
  const cached = { ...dependency, version: "1.10.3" };
  const coordinate = [cached.group, cached.artifact, cached.version].join(":");
  const html = renderModel("demo", model, null, [], [], {
    cachedView: coordinate,
    cachedModule: ["http", { dependency: cached, components: { request: { role: "processor" } } }],
    cachedModels: [{ prefix: "http", coordinate }],
  });

  assert.match(renderModel("demo", model, null), /data-initial-pane="namespace:http"/);
  assert.match(html, /<aside class="explorer-sidebar"[^]*data-pane-link="namespace:http"[^]*<\/aside>/);
  assert.match(html, /data-initial-pane="cached"/);
  assert.match(html, /data-pane="namespace:http" data-docs-pane\s+hidden/);
  assert.match(html, /data-pane="cached" data-docs-pane\s*>[^]*data-model-entry="http:request"/);
});
