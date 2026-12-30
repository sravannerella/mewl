const { randomBytes } = require("node:crypto");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { stringify } = require("yaml");
const authoring = require("./mewl-schema.json");
const styles = readFileSync(path.join(__dirname, "connector-explorer.css"), "utf8");
let codiconStyles;

function loadCodicons() {
  if (codiconStyles !== undefined) { return codiconStyles; }
  try {
    const stylesheet = require.resolve("@vscode/codicons/dist/codicon.css");
    const font = readFileSync(path.join(path.dirname(stylesheet), "codicon.ttf")).toString("base64");
    // Embed the font so VS Code's webview does not have to resolve a resource URL.
    codiconStyles = readFileSync(stylesheet, "utf8").replace(
      /url\(["']?\.\/codicon\.ttf[^)]*\)/,
      `url("data:font/ttf;base64,${font}")`,
    );
  } catch (error) {
    // Development checkouts can be missing the icons even when the CLI and editor work.
    if (error.code !== "MODULE_NOT_FOUND" && error.code !== "ENOENT") { throw error; }
    codiconStyles = "";
  }
  return codiconStyles;
}

const htmlEntities = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const escape = value => String(value).replace(/[&<>"']/g, char => htmlEntities[char]);
const code = value => `<code>${escape(value)}</code>`;
const roles = { config: "Configuration", source: "Source", processor: "Processor", child: "Nested component" };
const roleGroups = [
  ["config", "Configurations", "settings-gear"],
  ["source", "Sources", "broadcast"],
  ["processor", "Processors", "zap"],
  ["child", "Nested components", "symbol-object"],
];
const namespaceLabels = {
  "api-gateway": ["API Gateway", "shield"], apikit: ["APIKit", "type-hierarchy-sub"],
  batch: ["Batch", "layers"], core: ["Core", "symbol-object"], db: ["Database", "database"],
  ee: ["Enterprise", "organization"], email: ["Email", "mail"], http: ["HTTP", "globe"],
  "object-store": ["Object Store", "archive"], salesforce: ["Salesforce", "cloud"],
  "salesforce-composite": ["Salesforce Composite", "cloud"],
  "secure-properties": ["Secure Properties", "shield"], sockets: ["Sockets", "plug"], tls: ["TLS", "lock"],
};
const icon = name => `<span class="codicon codicon-${name}" aria-hidden="true"></span>`;
const namespaceLabel = namespace => namespaceLabels[namespace]?.[0] ??
  namespace.replace(/[-_]/g, " ").replace(/\b\w/g, char => char.toUpperCase());
const namespaceIcon = namespace => icon(namespaceLabels[namespace]?.[1] ?? "package");
const versionOrder = new Intl.Collator("en", { numeric: true });

function iconButton(glyph, label, attributes) {
  const shortLabel = glyph === "copy" ? "Copy" : label;
  return `<button type="button" class="icon-button" title="${escape(label)}" aria-label="${escape(label)}" ${attributes}>
    ${icon(glyph)}<span class="icon-label" aria-hidden="true">${escape(shortLabel)}</span></button>`;
}

function copyButton(text, label) {
  return iconButton("copy", label, `data-copy="${escape(text)}"`);
}

function componentSyntax(component, rule) {
  const attributes = Object.fromEntries((rule.required ?? []).map(name => [name, `<${name}>`]));
  const entry = { [component]: attributes };
  if (rule.required_children?.length) {
    entry.children = rule.required_children.map(child => ({ [child]: {} }));
  }
  return stringify([entry]).trimEnd();
}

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
  return `<div class="parameter-table"><table aria-label="Parameters"><thead><tr><th>Parameter</th><th>Type</th><th>Details</th></tr></thead>
    <tbody>${rows}</tbody></table></div>`;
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
    text: (element.dataset.modelEntry + " " + (element.dataset.namespaceName ?? "") + " " + element.textContent).toLowerCase(),
  }));
  const sections = Array.from(document.querySelectorAll("[data-model-section]"));
  const groups = Array.from(document.querySelectorAll("[data-role-group]"));
  const detailPane = document.getElementById("explorer-detail");
  const panes = new Map(Array.from(detailPane.querySelectorAll("[data-pane]"), pane => [pane.dataset.pane, pane]));
  const navigation = Array.from(document.querySelectorAll("[data-pane-link]"));
  const cachedVersions = Array.from(document.querySelectorAll("#cached-models [data-view-cached-model]"));
  const cacheFilter = document.getElementById("cache-filter");
  const cacheGroups = Array.from(document.querySelectorAll("[data-cache-group]"));
  const nicknames = Array.from(document.querySelectorAll("[data-nickname]"));
  const connectorButtons = Array.from(document.querySelectorAll("[data-fetch-model], [data-add-connector]"));
  const details = Array.from(document.querySelectorAll("details[data-expansion]"), element => ({
    element, key: element.dataset.expansion, defaultOpen: element.open,
  }));
  const saved = vscode.getState();
  const expanded = saved?.expanded ?? {};
  const sameScope = saved?.scope === search.dataset.scope;
  let preferredPane = sameScope && panes.has(saved.pane) ? saved.pane : detailPane.dataset.initialPane;
  search.value = saved?.scope === search.dataset.scope ? saved.search ?? "" : "";
  if (cacheFilter) { cacheFilter.value = saved?.cacheSearch ?? ""; }

  const words = value => (value ?? "").toLowerCase().trim().split(/\s+/).filter(Boolean);
  const matches = (text, terms) => terms.every(term => text.includes(term));
  function saveState() {
    vscode.setState({ search: search.value, scope: search.dataset.scope, pane: preferredPane,
      cacheSearch: cacheFilter?.value ?? saved?.cacheSearch, expanded });
  }

  function showPane(name) {
    for (const [key, pane] of panes) { pane.hidden = key !== name; }
    for (const link of navigation) {
      if (link.dataset.paneLink === name) { link.setAttribute("aria-current", "true"); }
      else { link.removeAttribute("aria-current"); }
    }
    for (const button of cachedVersions) {
      if (name === "cached" && button.dataset.viewCachedModel === search.dataset.scope) {
        button.setAttribute("aria-current", "true");
      } else {
        button.removeAttribute("aria-current");
      }
    }
  }

  function filter() {
    const terms = words(search.value);
    const cacheTerms = [...terms, ...words(cacheFilter?.value)];
    let found = 0;
    for (const { element, text } of entries) {
      element.hidden = !matches(text, terms);
      if (!element.hidden) { found++; }
    }
    for (const section of [...sections, ...groups]) {
      section.hidden = terms.length > 0 && !section.querySelector("[data-model-entry]:not([hidden])");
    }
    for (const group of cacheGroups) {
      for (const row of group.querySelectorAll("[data-cache-entry]")) {
        row.hidden = !matches((group.dataset.cacheGroup + " " + row.dataset.cacheEntry + " " + row.textContent).toLowerCase(), cacheTerms);
        if (!row.hidden) { found++; }
      }
      group.hidden = !group.querySelector("[data-cache-entry]:not([hidden])");
    }
    if (cacheFilter) {
      document.getElementById("cache-empty").hidden = cacheGroups.some(group => !group.hidden);
    }
    for (const nickname of nicknames) {
      nickname.hidden = !matches((nickname.dataset.nickname + " " + nickname.textContent).toLowerCase(), terms);
      if (!nickname.hidden) { found++; }
    }
    const docsMatch = pane => pane.querySelector("[data-model-entry]:not([hidden])");
    for (const link of navigation) {
      link.hidden = terms.length > 0 && link.dataset.paneLink.startsWith("namespace:") &&
        !docsMatch(panes.get(link.dataset.paneLink));
    }
    const preferred = panes.get(preferredPane);
    const matchingPane = terms.length && preferred.hasAttribute("data-docs-pane") && !docsMatch(preferred)
      ? [...panes].find(([, pane]) => pane.hasAttribute("data-docs-pane") && docsMatch(pane))?.[0]
      : preferredPane;
    showPane(matchingPane ?? "no-results");
    for (const { element, key, defaultOpen } of details) {
      const searching = element.hasAttribute("data-cache-group") ? cacheTerms.length : terms.length;
      element.open = (searching > 0 && !element.closest("[hidden]")) ||
        (expanded[key] ?? defaultOpen);
    }
    status.textContent = terms.length
      ? found ? `${found} matching ${found === 1 ? "entry" : "entries"}` : "No matching documentation."
      : "";
    saveState();
  }

  search.addEventListener("input", filter);
  cacheFilter?.addEventListener("input", filter);
  function selectPane(name) {
    preferredPane = name;
    filter();
    detailPane.scrollTop = 0;
    if (window.matchMedia("(max-width: 560px)").matches) {
      detailPane.focus({ preventScroll: true });
      detailPane.scrollIntoView({ block: "start" });
    }
  }
  for (const { element, key } of details) {
    element.querySelector(":scope > summary")?.addEventListener("click", event => {
      event.preventDefault();
      element.open = !element.open;
      expanded[key] = element.open;
      saveState();
    });
  }
  for (const link of navigation) {
    link.addEventListener("click", () => selectPane(link.dataset.paneLink));
  }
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
  document.getElementById("model-nicknames")?.addEventListener("click", () => {
    vscode.postMessage({ type: "nicknames" });
  });
  document.getElementById("model-settings").addEventListener("click", () => {
    vscode.postMessage({ type: "settings" });
  });
  for (const button of document.querySelectorAll("[data-copy]")) {
    button.addEventListener("click", () => {
      vscode.postMessage({ type: "copy", text: button.dataset.copy });
    });
  }
  for (const button of document.querySelectorAll("[data-view-cached-model]")) {
    button.addEventListener("click", () => {
      const coordinate = button.dataset.viewCachedModel;
      if (coordinate === search.dataset.scope && panes.has("cached")) {
        search.value = "";
        selectPane("cached");
      } else {
        vscode.postMessage({ type: "viewCachedModel", coordinate });
      }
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
    if (data?.type === "copyResult") {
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

function document(title, content, scope) {
  const nonce = randomBytes(18).toString("base64");
  const icons = loadCodicons();
  return `<!DOCTYPE html>
<html lang="en"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}'; font-src data:; script-src 'nonce-${nonce}'">
<title>${escape(title)}</title>
<style nonce="${nonce}">${icons}\n${styles}</style></head><body${icons ? "" : ' class="without-codicons"'}><main>
<header class="explorer-toolbar">
  <div class="explorer-title">
    <h1>${icon("book")} Connector Explorer</h1>
    <div class="toolbar-actions">
      ${scope !== "project" ? iconButton("home", "Explorer home", 'id="model-home"') : ""}
      ${iconButton("refresh", "Refresh model", 'id="model-refresh"')}
      ${iconButton("settings-gear", "Mewl settings", 'id="model-settings"')}
    </div>
  </div>
  <p class="subtitle">${escape(title)}</p>
  <label class="search-input">${icon("search")}<input type="search" id="model-search" data-scope="${escape(scope)}"
    aria-label="Search model docs" placeholder="Search components, connectors, parameters…"></label>
  <p id="model-status" role="status"></p>
</header>
${content}</main>
<script nonce="${nonce}">(${modelPanelScript.toString()})();</script></body></html>`;
}

function modelCoordinate(module) {
  const dependency = module?.dependency;
  return dependency ? [dependency.group, dependency.artifact, dependency.version].join(":") : "";
}

function connectorAction(coordinate) {
  return coordinate ? `<details class="package-meta"><summary>Maven coordinate</summary>
    <div class="row coordinate">
      <span class="row-label">${code(coordinate)}</span>
      <span class="row-actions">${copyButton(coordinate, "Copy Maven coordinate")}
        <button type="button" data-fetch-model="${escape(coordinate)}">Fetch model</button></span>
    </div></details>` : "";
}

function viewCachedModel(coordinate) {
  return `<button type="button" data-view-cached-model="${escape(coordinate)}" aria-label="View model for ${escape(coordinate)}">View model</button>`;
}

function exchangeSearch({ query = "", results = [], declared = [], cachedModels = [], loading, error }) {
  const installed = new Set(declared);
  const cached = new Set(cachedModels.map(({ coordinate }) => coordinate));
  const artifactKey = coordinate => coordinate.slice(0, coordinate.lastIndexOf(":"));
  const pinned = new Set(declared.map(artifactKey));
  const entries = results.map(result => {
    const coordinate = result.coordinate;
    const [, artifact, version] = coordinate.split(":");
    const description = String(result.description ?? "");
    const metadata = [
      result.minimum_mule_version && `Mule ${result.minimum_mule_version}+`,
      result.status === "deprecated" && "Deprecated",
    ].filter(Boolean).join(" · ");
    return `<article class="exchange-result"><h3>${escape(result.name || coordinate)}</h3>
      <p class="coordinate">${code(artifact)} · ${escape(version)}${metadata ? ` · ${escape(metadata)}` : ""}</p>
      ${description ? `<p>${escape(description.length > 240 ? description.slice(0, 237) + "…" : description)}</p>` : ""}
      <div class="exchange-actions">
        ${cached.has(coordinate) ? viewCachedModel(coordinate) :
          `<button type="button" data-fetch-model="${escape(coordinate)}">Download model</button>`}
        ${installed.has(coordinate) ? "<span>In project</span>" :
          `<button type="button" data-add-connector="${escape(coordinate)}">${pinned.has(artifactKey(coordinate)) ? "Update project pin" : "Add to project"}</button>`}
        ${copyButton(coordinate, "Copy Maven coordinate")}
      </div></article>`;
  }).join("");
  const status = loading ? "Searching Anypoint Exchange…" : error ||
    (query && !results.length ? "No matching connectors on Anypoint Exchange." : "");
  return `<section class="exchange">
    <div class="section-title"><h2>${icon("search")} Anypoint Exchange</h2></div>
    <form id="exchange-form" class="toolbar">
      <label class="search-input">${icon("search")}<input type="search" id="exchange-query" aria-label="Search Anypoint Exchange"
        placeholder="Salesforce or composite" required maxlength="100" value="${escape(query)}"></label>
      <button type="submit">Search Exchange</button>
    </form>
    <p id="exchange-status" role="status">${escape(status)}</p>
    <div id="exchange-results">${entries}</div>
  </section>`;
}

function componentRow(prefix, name, rule, scope) {
  const component = `${prefix}:${name}`;
  const description = authoring.components[component]?.description;
  return `<div class="component-row" data-model-entry="${escape(component)}" data-namespace-name="${escape(namespaceLabel(prefix))}">
    <details data-expansion="${escape(`${scope}:component:${component}`)}">
      <summary><span>${code(name)}${description ? `<span class="row-description">${escape(description)}</span>` : ""}</span></summary>
      ${componentDetails(component, rule)}
    </details>
    ${copyButton(componentSyntax(component, rule), `Copy Mewl syntax for ${component}`)}
  </div>`;
}

function namespaceSection(prefix, module, cachedView) {
  const components = Object.entries(module.components);
  const scope = cachedView ?? "project";
  const groups = roleGroups.map(([role, label, glyph]) => {
    const entries = components.filter(([, rule]) => rule.role === role);
    if (!entries.length) { return ""; }
    return `<section class="role-group role-${role}" data-role-group>
      <h3>${icon(glyph)} ${label}<span class="count">${entries.length}</span></h3>
      ${entries.map(([name, rule]) => componentRow(prefix, name, rule, scope)).join("")}
    </section>`;
  }).join("");
  return `<section class="namespace-doc" data-model-section>
    <div class="section-title"><h2>${namespaceIcon(prefix)} ${escape(namespaceLabel(prefix))}</h2>
      <span class="count">${components.length} components</span></div>
    <div class="namespace-body"><p class="small">Namespace ${code(prefix)}${cachedView ? ` · ${escape(cachedView.split(":").at(-1))}` : ""}</p>
      ${connectorAction(modelCoordinate(module))}${groups}</div>
  </section>`;
}

function cacheLibrary(entries) {
  if (!entries.length) { return ""; }
  const families = new Map();
  for (const entry of entries) {
    const [group, artifact] = entry.coordinate.split(":");
    const key = `${group}:${artifact}`;
    if (!families.has(key)) { families.set(key, []); }
    families.get(key).push(entry);
  }
  const groups = [...families].sort(([, left], [, right]) =>
    namespaceLabel(left[0].prefix).localeCompare(namespaceLabel(right[0].prefix)));
  return `<section class="explorer-section cached-models" id="cached-models">
    <div class="section-title"><h2>${icon("database")} Cached connector models</h2>
      <span class="count">${entries.length} cached</span></div>
    <label class="search-input">${icon("search")}<input id="cache-filter" type="search" aria-label="Filter cached connectors"
      placeholder="Filter cached connectors…"></label>
    <p id="cache-empty" class="muted" hidden>No matching cached connectors.</p>
    ${groups.map(([family, versions]) => {
      const { prefix } = versions[0];
      const label = namespaceLabel(prefix);
      const rows = versions.sort((a, b) => versionOrder.compare(b.coordinate.split(":")[2], a.coordinate.split(":")[2]))
        .map(({ coordinate }) => {
          const version = coordinate.split(":").at(-1);
          return `<div class="row" data-cache-entry="${escape(coordinate)}">
            <button type="button" class="connector-link" data-view-cached-model="${escape(coordinate)}"
              aria-label="View model for ${escape(coordinate)}">${icon("package")} ${escape(version)}</button>
            ${copyButton(coordinate, "Copy Maven coordinate")}</div>`;
        }).join("");
      return `<details data-cache-group="${escape(label + " " + family)}" data-expansion="${escape("cache:" + family)}">
        <summary class="section-summary">${namespaceIcon(prefix)} ${escape(label)}
          <span class="count">${versions.length} ${versions.length === 1 ? "version" : "versions"}</span></summary>
        <div class="cache-versions">${rows}</div></details>`;
    }).join("")}</section>`;
}

function renderModel(project, model, selected, nicknames = [], missing = [], exchange = {}) {
  const title = `${project}.mewl · Connector model`;
  const scope = exchange.cachedView ?? (selected ? `component:${selected.component}` : "project");
  const modules = Object.entries(model.modules);
  const primaryModule = modules.find(([, module]) => modelCoordinate(module)) ?? modules[0];
  const initial = exchange.cachedModule ? "cached" : selected ? "component" :
    primaryModule ? `namespace:${primaryModule[0]}` : "exchange";
  const pane = (key, content, docs = false) => `<section data-pane="${escape(key)}"${docs ? " data-docs-pane" : ""}
    ${key === initial ? "" : " hidden"}>${content}</section>`;
  const link = (key, glyph, label, count) => `<button type="button" class="connector-link" data-pane-link="${escape(key)}"
    ${key === initial ? ' aria-current="true"' : ""}>${glyph}<span>${escape(label)}</span>
    ${count == null ? "" : `<span class="count">${count}</span>`}</button>`;
  const navigation = modules.map(([prefix]) =>
    link(`namespace:${prefix}`, namespaceIcon(prefix), namespaceLabel(prefix))).join("");
  const sections = modules.map(([prefix, module]) =>
    pane(`namespace:${prefix}`, namespaceSection(prefix, module), true)).join("");
  let focused = "";
  if (selected) {
    const { component, rule } = selected;
    const module = model.modules[component.split(":")[0]];
    const origin = connectorAction(modelCoordinate(module));
    const metadata = [
      ["Namespace", module?.namespace],
      ["XML schema", module?.schema],
    ].filter(([, value]) => value).map(([label, value]) => `<dt>${label}</dt><dd>${code(value)}</dd>`).join("");
    focused = pane("component", `<div class="section-title">
      <h2>${namespaceIcon(component.split(":")[0])}${code(component)}</h2>
      ${copyButton(componentSyntax(component, rule), "Copy Mewl syntax")}</div>
      <p class="muted">${escape(roles[rule.role] ?? rule.role)}</p>
      ${origin}
      <article data-model-entry="${escape(component)}">
        ${componentDetails(component, rule)}
        ${metadata ? `<details><summary>XML reference</summary><dl>${metadata}</dl></details>` : ""}
      </article>`, true);
  }
  const uncached = missing.length
    ? pane("uncached", `<h2>Uncached connector models</h2>${missing.map(coordinate =>
      `<div class="row coordinate"><span class="row-label">${code(coordinate)}</span>
        <button type="button" data-fetch-model="${escape(coordinate)}">Fetch model</button></div>`).join("")}`)
    : "";
  const cached = exchange.cachedModule
    ? pane("cached", namespaceSection(...exchange.cachedModule, exchange.cachedView), true)
    : "";
  return document(title, `<div class="explorer-layout">
    <aside class="explorer-sidebar" aria-label="Connectors">
      <nav aria-label="Connector tools">
        ${link("exchange", icon("search"), "Anypoint Exchange")}
        ${link("nicknames", icon("tag"), "Connector nicknames", nicknames?.length)}
        ${missing.length ? link("uncached", icon("cloud-download"), "Uncached models", missing.length) : ""}
        ${selected ? link("component", icon("book"), selected.component) : ""}
      </nav>
      ${navigation ? `<nav class="explorer-section" aria-label="Project connectors">
        <h2>${icon("package")} Project connectors</h2>${navigation}</nav>` : ""}
      ${cacheLibrary(exchange.cachedModels ?? [])}
    </aside>
    <div class="explorer-detail" id="explorer-detail" role="region" aria-label="Connector details"
      tabindex="-1" data-initial-pane="${escape(initial)}">
      ${sections}${cached}${focused}${pane("exchange", exchangeSearch(exchange))}
      ${pane("nicknames", nicknameList(nicknames))}${uncached}
      ${pane("no-results", '<p class="muted">No matching components. Check the connector list for cached versions.</p>')}
    </div>
  </div>`, scope);
}

function nicknameList(nicknames) {
  const heading = `<div class="section-title"><h2>${icon("tag")} Connector nicknames</h2>
    ${iconButton("edit", "Edit connector nicknames", 'id="model-nicknames"')}</div>`;
  if (!nicknames?.length) {
    return `<section class="explorer-section">${heading}<p class="muted">${nicknames ? "No saved nicknames." : "Couldn’t load nicknames."}</p></section>`;
  }
  const rows = nicknames.map(({ label, description }) => {
    const [, artifact, version] = description.split(":");
    const name = artifact?.replace(/^(?:mule4?|mulesoft)-/, "").replace(/-(?:connector|module)$/, "");
    return `<div class="row" data-nickname="${escape(description)}">${icon("tag")}
      <span class="row-label"><span class="row-title">${escape(label)}</span>
        ${name ? `<span class="row-description">${escape(namespaceLabel(name))}</span>` : ""}</span>
      <span class="count">${version ? `v${escape(version)}` : ""}</span>
      ${copyButton(description, `Copy Maven coordinate for ${label}`)}</div>`;
  }).join("");
  return `<section class="explorer-section">${heading}${rows}</section>`;
}

module.exports = { modelCoordinate, renderModel };
