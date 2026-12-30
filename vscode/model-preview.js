const { randomBytes } = require("node:crypto");
const authoring = require("./mewl-schema.json");

const htmlEntities = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const escape = value => String(value).replace(/[&<>"']/g, char => htmlEntities[char]);
const code = value => `<code>${escape(value)}</code>`;
const roles = { config: "Configuration", source: "Source", processor: "Processor", child: "Nested component" };

function parameterTable(component, rule) {
  const required = new Set(rule.required);
  const fields = authoring.components[component]?.properties ?? {};
  const names = [...new Set([...required, ...(rule.optional ?? []), ...Object.keys(fields)])];
  if (!names.length) {
    return "";
  }
  const rows = names.map(name => {
    const parameter = rule.parameters?.[name];
    const field = fields[name];
    const details = [
      parameter?.description ?? field?.description,
      parameter?.default != null && `Default: ${parameter.default}`,
    ].filter(Boolean).map(value => `<div>${escape(value)}</div>`);
    const choices = parameter?.choices ?? field?.choices;
    if (choices?.length) {
      details.push(`<div>Values: ${choices.map(code).join(", ")}</div>`);
    }
    if (parameter?.literal_only) {
      details.push("<div>Literal values only</div>");
    }
    return `<tr><th scope="row">${code(name)}${required.has(name) ? '<span class="required">Required</span>' : ""}</th>
      <td>${escape(parameter?.type ?? field?.type ?? "—")}</td><td>${details.join("") || "—"}</td></tr>`;
  }).join("");
  return `<table aria-label="Parameters"><thead><tr><th>Parameter</th><th>Type</th><th>Details</th></tr></thead>
    <tbody>${rows}</tbody></table>`;
}

function componentDetails(component, rule) {
  const required = new Set(rule.required_children);
  const children = [...new Set([...required, ...(rule.children ?? [])])];
  const childList = children.length
    ? `<p><strong>Child components</strong> ${children.map(child => code(child) + (required.has(child) ? ' <span class="required">Required</span>' : "")).join(", ")}</p>`
    : "";
  const configTypes = rule.allowed_config_types?.length
    ? `<p><strong>Compatible configurations</strong> ${rule.allowed_config_types.map(code).join(", ")}</p>`
    : "";
  const nested = Object.entries(rule.children_by_element ?? {}).map(([name, child]) => {
    const parameters = parameterTable(name, child);
    return parameters ? `<details><summary>Parameters for ${code(name)}</summary>${parameters}</details>` : "";
  }).join("");
  const parameters = parameterTable(component, rule);
  return `<div class="component">
    ${parameters || "<p>No parameters.</p>"}
    ${configTypes}${childList}${rule.allows_text ? "<p>Accepts inline text.</p>" : ""}${nested}
  </div>`;
}

function modelPanelScript() {
  const vscode = acquireVsCodeApi();
  const search = document.getElementById("model-search");
  const refresh = document.getElementById("model-refresh");
  const status = document.getElementById("model-status");
  const entries = Array.from(document.querySelectorAll("[data-model-entry]"), element => ({
    element,
    text: (element.dataset.modelEntry + " " + element.textContent).toLowerCase(),
  }));
  const sections = Array.from(document.querySelectorAll("[data-model-section]"));
  const navigation = Array.from(document.querySelectorAll("nav a"));
  const connectorButtons = Array.from(document.querySelectorAll("[data-fetch-model], [data-add-connector]"));
  const expanded = new Map();

  function filter() {
    const terms = search.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
    let matches = 0;
    for (const { element, text } of entries) {
      element.hidden = !terms.every(term => text.includes(term));
      if (!element.hidden) { matches++; }
      for (const detail of [element, ...element.querySelectorAll("details")]) {
        if (!terms.length && expanded.has(detail)) {
          detail.open = expanded.get(detail);
          expanded.delete(detail);
        } else if (terms.length && !element.hidden) {
          if (!expanded.has(detail)) { expanded.set(detail, detail.open); }
          detail.open = true;
        }
      }
    }
    for (const section of sections) {
      section.hidden = !section.querySelector("[data-model-entry]:not([hidden])");
    }
    for (const link of navigation) {
      const target = document.getElementById(link.hash.slice(1));
      link.hidden = target?.hidden ?? false;
    }
    status.textContent = terms.length
      ? matches ? `${matches} matching component${matches === 1 ? "" : "s"}` : "No matching documentation."
      : "";
    vscode.setState({ search: search.value, scope: search.dataset.scope });
  }

  const savedSearch = vscode.getState();
  search.value = savedSearch?.scope === search.dataset.scope ? savedSearch.search : "";
  search.addEventListener("input", filter);
  refresh.addEventListener("click", () => {
    refresh.disabled = true;
    status.textContent = "Refreshing model…";
    vscode.postMessage({ type: "refresh" });
  });
  document.getElementById("model-home")?.addEventListener("click", () => {
    search.value = "";
    filter();
    vscode.postMessage({ type: "home" });
  });
  document.getElementById("model-nicknames").addEventListener("click", () => {
    vscode.postMessage({ type: "nicknames" });
  });
  for (const button of document.querySelectorAll("[data-view-cached-model]")) {
    button.addEventListener("click", () => {
      vscode.postMessage({ type: "viewCachedModel", coordinate: button.dataset.viewCachedModel });
    });
  }
  const exchangeForm = document.getElementById("exchange-form");
  const exchangeStatus = document.getElementById("exchange-status");
  exchangeForm.addEventListener("submit", event => {
    event.preventDefault();
    const query = document.getElementById("exchange-query").value.trim();
    if (!query) { return; }
    exchangeStatus.textContent = "Searching Anypoint Exchange…";
    document.getElementById("exchange-results").hidden = true;
    vscode.postMessage({ type: "searchExchange", query });
  });
  for (const button of connectorButtons) {
    button.addEventListener("click", () => {
      const adding = Boolean(button.dataset.addConnector);
      const coordinate = button.dataset.addConnector ?? button.dataset.fetchModel;
      for (const related of connectorButtons) {
        if ((related.dataset.addConnector ?? related.dataset.fetchModel) === coordinate) {
          related.disabled = true;
        }
      }
      const targetStatus = button.closest("#exchange-results") ? exchangeStatus : status;
      targetStatus.textContent = adding ? `Adding ${coordinate}…` : `Fetching model for ${coordinate}…`;
      vscode.postMessage({ type: adding ? "addConnector" : "fetchModel", coordinate });
    });
  }
  window.addEventListener("message", ({ data }) => {
    if (data?.type === "refreshError") {
      refresh.disabled = false;
      status.textContent = data.message;
    }
    if (data?.type === "fetchModelError") {
      for (const button of connectorButtons) {
        if ((button.dataset.addConnector ?? button.dataset.fetchModel) === data.coordinate) {
          button.disabled = false;
          const targetStatus = button.closest("#exchange-results") ? exchangeStatus : status;
          targetStatus.textContent = data.message;
        }
      }
    }
  });
  filter();
}

function document(title, content, showHome, exchange) {
  const nonce = randomBytes(18).toString("base64");
  return `<!DOCTYPE html>
<html lang="en"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-${nonce}'">
<title>${escape(title)}</title>
<style>
  body { padding: 24px clamp(16px, 4vw, 44px) 36px; color: var(--vscode-editor-foreground); background: var(--vscode-editor-background); font-family: var(--vscode-font-family, system-ui); line-height: 1.5; overflow-wrap: anywhere; }
  main { max-width: 960px; margin: auto; }
  h1 { margin: 0 0 .2em; font-size: 1.9em; font-weight: 650; }
  h2 { margin: 0; font-size: 1.35em; }
  .toolbar { display: flex; flex-wrap: wrap; gap: .5em; align-items: center; margin: 1em 0 .4em; }
  .toolbar label { flex: 1 1 230px; }
  input, button { box-sizing: border-box; padding: .5em .7em; font: inherit; }
  input { width: 100%; border: 1px solid var(--vscode-input-border, transparent); background: var(--vscode-input-background); color: var(--vscode-input-foreground); }
  button { border: 1px solid var(--vscode-button-border, transparent); background: var(--vscode-button-secondaryBackground); color: var(--vscode-button-secondaryForeground); cursor: pointer; }
  button:hover { background: var(--vscode-button-secondaryHoverBackground); }
  input:focus-visible, button:focus-visible { outline: 1px solid var(--vscode-focusBorder); outline-offset: 2px; }
  #model-status { min-height: 1.5em; color: var(--vscode-descriptionForeground); }
  [hidden] { display: none !important; }
  p { margin: .6em 0; }
  nav { display: flex; flex-wrap: wrap; gap: .4em 1em; margin: 1.25em 0; }
  section { margin-top: 1.7em; }
  a { color: var(--vscode-textLink-foreground); }
  summary { padding: .55em .4em; cursor: pointer; }
  summary:hover { background: var(--vscode-list-hoverBackground); }
  summary:focus-visible, a:focus-visible { outline: 1px solid var(--vscode-focusBorder); outline-offset: 2px; }
  details { border-bottom: 1px solid var(--vscode-widget-border, var(--vscode-panel-border)); }
  .role, .coordinate { color: var(--vscode-descriptionForeground); }
  .coordinate button { margin-left: .65em; }
  .exchange-result { padding: .65em .4em; border-bottom: 1px solid var(--vscode-panel-border); }
  .exchange-result h3 { margin: 0; }
  .exchange-actions { display: flex; flex-wrap: wrap; gap: .5em; align-items: center; }
  .cached-models .coordinate { display: flex; flex-wrap: wrap; gap: .4em .65em; align-items: center; }
  .cached-models button { margin-left: 0; }
  .role, .required { margin-left: .65em; font-size: .85em; }
  .required { color: var(--vscode-editorInfo-foreground); }
  .component { padding: .25em 0 1em .6em; }
  code { font-family: var(--vscode-editor-font-family, monospace); }
  table { width: 100%; border-collapse: collapse; margin: .6em 0 .9em; font-size: .95em; }
  th, td { border-bottom: 1px solid var(--vscode-widget-border, var(--vscode-panel-border)); text-align: left; padding: .45em .6em; vertical-align: top; }
  thead { background: var(--vscode-editor-inactiveSelectionBackground); }
  tbody th { font-weight: normal; }
  dl { margin: 1em 0; }
  dt { font-weight: 600; margin-top: .5em; }
  dd { margin-left: 0; }
</style></head><body><main>
<div class="toolbar">
  ${showHome ? '<button type="button" id="model-home">Home</button>' : ""}
  <label><input type="search" id="model-search" data-scope="${escape(exchange.cachedView ?? "project")}"
    aria-label="Search model docs" placeholder="Search components or parameters"></label>
  <button type="button" id="model-refresh">Refresh model</button>
  <button type="button" id="model-nicknames">Connector nicknames</button>
</div>
<p id="model-status" role="status"></p>
${exchangeSearch(exchange, showHome)}
${content}</main>
<script nonce="${nonce}">(${modelPanelScript.toString()})();</script></body></html>`;
}

function modelCoordinate(module) {
  const dependency = module?.dependency;
  return dependency ? [dependency.group, dependency.artifact, dependency.version].join(":") : "";
}

function connectorAction(coordinate) {
  return coordinate ? `<p class="coordinate">${code(coordinate)}
    <button type="button" data-fetch-model="${escape(coordinate)}" aria-label="Fetch model for ${escape(coordinate)}">Fetch model</button></p>` : "";
}

function viewCachedModel(coordinate) {
  return `<button type="button" data-view-cached-model="${escape(coordinate)}" aria-label="View model for ${escape(coordinate)}">View model</button>`;
}

function exchangeSearch({ query = "", results = [], declared = [], cachedModels = [], loading, error }, showHome) {
  const installed = new Set(declared);
  const cached = new Set(cachedModels.map(({ coordinate }) => coordinate));
  const artifact = coordinate => coordinate.slice(0, coordinate.lastIndexOf(":"));
  const pinned = new Set(declared.map(artifact));
  const entries = results.map(result => {
    const coordinate = result.coordinate;
    const description = String(result.description ?? "");
    const metadata = [
      result.minimum_mule_version && `Mule ${result.minimum_mule_version}+`,
      result.status === "deprecated" && "Deprecated",
    ].filter(Boolean).join(" · ");
    return `<article class="exchange-result"><h3>${escape(result.name || coordinate)}</h3>
      <p>${code(coordinate)}${metadata ? ` · ${escape(metadata)}` : ""}</p>
      ${description ? `<p>${escape(description.length > 240 ? description.slice(0, 237) + "…" : description)}</p>` : ""}
      <div class="exchange-actions">
        ${cached.has(coordinate) ? viewCachedModel(coordinate) :
          `<button type="button" data-fetch-model="${escape(coordinate)}">Download model</button>`}
        ${installed.has(coordinate) ? "<span>In project</span>" :
          `<button type="button" data-add-connector="${escape(coordinate)}">${pinned.has(artifact(coordinate)) ? "Update project pin" : "Add to project"}</button>`}
      </div></article>`;
  }).join("");
  const status = loading ? "Searching Anypoint Exchange…" : error ||
    (query && !results.length ? "No matching connectors on Anypoint Exchange." : "");
  return `<details${query || !showHome ? " open" : ""}><summary>Find connectors in Anypoint Exchange</summary>
    <form id="exchange-form" class="toolbar">
      <label><input type="search" id="exchange-query" aria-label="Search Anypoint Exchange"
        placeholder="Salesforce or composite" required maxlength="100" value="${escape(query)}"></label>
      <button type="submit">Search Exchange</button>
    </form>
    <p id="exchange-status" role="status">${escape(status)}</p>
    <div id="exchange-results">${entries}</div>
  </details>`;
}

function renderModel(project, model, selected, nicknames = [], missing = [], exchange = {}) {
  if (selected) {
    const { component, rule } = selected;
    const module = model.modules[component.split(":")[0]];
    const origin = connectorAction(modelCoordinate(module));
    const metadata = [
      ["Namespace", module?.namespace],
      ["XML schema", module?.schema],
    ].filter(([, value]) => value).map(([label, value]) => `<dt>${label}</dt><dd>${code(value)}</dd>`).join("");
    return document(component, `<h1>${code(component)}</h1><p>${escape(roles[rule.role] ?? rule.role)}</p>
      ${origin}
      <article data-model-entry="${escape(component)}">
        ${componentDetails(component, rule)}
        ${metadata ? `<details><summary>XML reference</summary><dl>${metadata}</dl></details>` : ""}
      </article>`, true, exchange);
  }
  const modules = Object.entries(model.modules);
  const navigation = modules.map(([prefix], index) => `<a href="#connector-${index}">${escape(prefix)}</a>`).join("");
  const sections = modules.map(([prefix, module], index) => {
    const origin = connectorAction(modelCoordinate(module));
    const components = Object.entries(module.components).map(([name, rule]) => {
      const component = `${prefix}:${name}`;
      return `<details data-model-entry="${escape(component)}"><summary>${code(name)}<span class="role">${escape(roles[rule.role] ?? rule.role)}</span></summary>
        ${componentDetails(component, rule)}</details>`;
    }).join("");
    return `<section id="connector-${index}" data-model-section><h2>${escape(prefix)}</h2>
      ${origin}${components}</section>`;
  }).join("");
  const uncached = missing.length
    ? `<section><h2>Uncached connector models</h2>${missing.map(connectorAction).join("")}</section>`
    : "";
  if (exchange.cachedView) {
    return document("Cached connector model", `<h1>Cached connector model</h1>${sections}`, true, exchange);
  }
  const projectModels = new Set(modules.map(([, module]) => modelCoordinate(module)));
  const library = (exchange.cachedModels ?? []).filter(({ coordinate }) => !projectModels.has(coordinate));
  const cached = library.length ? `<details class="cached-models"><summary>Cached connector models (${library.length})</summary>
    ${library.map(({ coordinate }) => `<p class="coordinate">${code(coordinate)}${viewCachedModel(coordinate)}</p>`).join("")}
  </details>` : "";
  return document(`${project} connector model`, `<h1>Connector model</h1><p>${escape(project)}</p>
    <nav aria-label="Connectors">${navigation}</nav>
    ${uncached}${cached}<section><h2>Connector nicknames</h2>${nicknameList(nicknames)}</section>${sections}`, false, exchange);
}

function nicknameList(nicknames) {
  if (!nicknames?.length) {
    return `<p>${nicknames ? "No saved nicknames." : "Couldn’t load nicknames."}</p>`;
  }
  const rows = nicknames.map(({ label, description }) =>
    `<tr><th scope="row">${code(label)}</th><td>${code(description)}</td></tr>`).join("");
  return `<table aria-label="Connector nicknames"><thead><tr><th>Nickname</th><th>Maven coordinate</th></tr></thead><tbody>${rows}</tbody></table>`;
}

module.exports = { modelCoordinate, renderModel };
