const { randomBytes } = require("node:crypto");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { stringify } = require("yaml");
const authoring = require("./mewl-schema.json");
const styles = readFileSync(path.join(__dirname, "connector-explorer.css"), "utf8");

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
  return `<button type="button" class="icon-button" title="${escape(label)}" aria-label="${escape(label)}" ${attributes}>${icon(glyph)}</button>`;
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
  const navigation = Array.from(document.querySelectorAll("[data-namespace-link]"));
  const cacheFilter = document.getElementById("cache-filter");
  const cacheGroups = Array.from(document.querySelectorAll("[data-cache-group]"));
  const nicknames = Array.from(document.querySelectorAll("[data-nickname]"));
  const connectorButtons = Array.from(document.querySelectorAll("[data-fetch-model], [data-add-connector]"));
  const details = Array.from(document.querySelectorAll("details[data-expansion]"), element => ({
    element, key: element.dataset.expansion, defaultOpen: element.open,
  }));
  const saved = vscode.getState();
  const expanded = saved?.expanded ?? {};
  search.value = saved?.scope === search.dataset.scope ? saved.search ?? "" : "";
  if (cacheFilter) { cacheFilter.value = saved?.cacheSearch ?? ""; }

  const words = value => (value ?? "").toLowerCase().trim().split(/\s+/).filter(Boolean);
  const matches = (text, terms) => terms.every(term => text.includes(term));
  function saveState() {
    vscode.setState({ search: search.value, scope: search.dataset.scope, cacheSearch: cacheFilter?.value ?? saved?.cacheSearch, expanded });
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
    for (const link of navigation) {
      const target = document.getElementById(link.hash.slice(1));
      link.hidden = target?.hidden ?? false;
    }
    for (const { element, key, defaultOpen } of details) {
      const searching = element.hasAttribute("data-cache-group") ? cacheTerms.length : terms.length;
      element.open = (key !== "exchange" && searching > 0 && !element.closest("[hidden]")) ||
        (expanded[key] ?? defaultOpen);
    }
    status.textContent = terms.length
      ? found ? `${found} matching ${found === 1 ? "entry" : "entries"}` : "No matching documentation."
      : "";
    saveState();
  }

  search.addEventListener("input", filter);
  cacheFilter?.addEventListener("input", filter);
  for (const { element, key } of details) {
    element.querySelector(":scope > summary")?.addEventListener("click", event => {
      event.preventDefault();
      element.open = !element.open;
      expanded[key] = element.open;
      saveState();
    });
  }
  for (const link of navigation) {
    link.addEventListener("click", () => {
      const target = document.getElementById(link.hash.slice(1));
      if (target) {
        target.open = true;
        expanded[target.dataset.expansion] = true;
        saveState();
      }
    });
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

function document(title, content, showHome, exchange) {
  const nonce = randomBytes(18).toString("base64");
  const { codicon = "", source = "" } = exchange.assets ?? {};
  return `<!DOCTYPE html>
<html lang="en"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}' ${escape(source)}; font-src ${escape(source || "'none'")}; script-src 'nonce-${nonce}'">
<title>${escape(title)}</title>
${codicon ? `<link rel="stylesheet" href="${escape(codicon)}">` : ""}
<style nonce="${nonce}">${styles}</style></head><body><main>
<header class="explorer-toolbar">
  <div class="explorer-title">
    <h1>${icon("book")} Connector Explorer</h1>
    <div class="toolbar-actions">
      ${showHome ? iconButton("home", "Explorer home", 'id="model-home"') : ""}
      ${iconButton("refresh", "Refresh model", 'id="model-refresh"')}
      ${iconButton("settings-gear", "Mewl settings", 'id="model-settings"')}
    </div>
  </div>
  <p class="subtitle">${escape(title)}</p>
  <label class="search-input">${icon("search")}<input type="search" id="model-search" data-scope="${escape(exchange.cachedView ?? "project")}"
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
  return `<details class="exchange" data-expansion="exchange"${query ? " open" : ""}>
    <summary class="section-summary">${icon("search")} Anypoint Exchange</summary>
    <form id="exchange-form" class="toolbar">
      <label class="search-input">${icon("search")}<input type="search" id="exchange-query" aria-label="Search Anypoint Exchange"
        placeholder="Salesforce or composite" required maxlength="100" value="${escape(query)}"></label>
      <button type="submit">Search Exchange</button>
    </form>
    <p id="exchange-status" role="status">${escape(status)}</p>
    <div id="exchange-results">${entries}</div>
  </details>`;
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

function namespaceSection(prefix, module, index, cachedView) {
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
  return `<details class="namespace-doc" id="connector-${index}" data-model-section
    data-expansion="${escape(`${scope}:namespace:${prefix}`)}"${cachedView ? " open" : ""}>
    <summary class="section-summary">${namespaceIcon(prefix)} ${escape(namespaceLabel(prefix))}
      <span class="count">${components.length}</span></summary>
    <div class="namespace-body"><p class="small">Namespace ${code(prefix)}</p>
      ${connectorAction(modelCoordinate(module))}${groups}</div>
  </details>`;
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
          const [, artifact, version] = coordinate.split(":");
          return `<div class="row" data-cache-entry="${escape(coordinate)}">${icon("package")}
            <span class="row-label"><span class="row-title">${escape(version)}</span><span class="row-description">${escape(artifact)}</span></span>
            <span class="row-actions">${copyButton(coordinate, "Copy Maven coordinate")}${viewCachedModel(coordinate)}</span></div>`;
        }).join("");
      return `<details data-cache-group="${escape(label + " " + family)}" data-expansion="${escape("cache:" + family)}">
        <summary class="section-summary">${namespaceIcon(prefix)} ${escape(label)}
          <span class="count">${versions.length} ${versions.length === 1 ? "version" : "versions"}</span></summary>
        <div class="cache-versions">${rows}</div></details>`;
    }).join("")}</section>`;
}

function renderModel(project, model, selected, nicknames = [], missing = [], exchange = {}) {
  const title = exchange.cachedView ? "Cached connector model" : `${project}.mewl · Connector model`;
  const discovery = exchangeSearch(exchange);
  if (selected) {
    const { component, rule } = selected;
    const module = model.modules[component.split(":")[0]];
    const origin = connectorAction(modelCoordinate(module));
    const metadata = [
      ["Namespace", module?.namespace],
      ["XML schema", module?.schema],
    ].filter(([, value]) => value).map(([label, value]) => `<dt>${label}</dt><dd>${code(value)}</dd>`).join("");
    return document(title, `${discovery}<section class="explorer-section"><div class="section-title">
      <h2>${namespaceIcon(component.split(":")[0])}${code(component)}</h2>
      ${copyButton(componentSyntax(component, rule), "Copy Mewl syntax")}</div>
      <p class="muted">${escape(roles[rule.role] ?? rule.role)}</p>
      ${origin}
      <article data-model-entry="${escape(component)}">
        ${componentDetails(component, rule)}
        ${metadata ? `<details><summary>XML reference</summary><dl>${metadata}</dl></details>` : ""}
      </article></section>`, true, exchange);
  }
  const modules = Object.entries(model.modules);
  const navigation = modules.map(([prefix], index) => `<a data-namespace-link href="#connector-${index}">
    ${namespaceIcon(prefix)}${escape(namespaceLabel(prefix))}</a>`).join("");
  const sections = modules.map(([prefix, module], index) => namespaceSection(prefix, module, index, exchange.cachedView)).join("");
  const uncached = missing.length
    ? `<section class="explorer-section"><h2>Uncached connector models</h2>${missing.map(coordinate =>
      `<div class="row coordinate"><span class="row-label">${code(coordinate)}</span>
        <button type="button" data-fetch-model="${escape(coordinate)}">Fetch model</button></div>`).join("")}</section>`
    : "";
  if (exchange.cachedView) {
    return document(title, `${discovery}<section class="explorer-section">${sections}</section>`, true, exchange);
  }
  const library = exchange.cachedModels ?? [];
  const counts = [["package", modules.length, "Namespaces"], ["database", library.length, "Cached models"],
    ["tag", nicknames?.length ?? 0, "Nicknames"]];
  const stats = `<div class="stats">${counts.map(([glyph, count, label]) =>
    `<span class="stat">${icon(glyph)}<strong>${count}</strong> ${label}</span>`).join("")}</div>`;
  const namespaces = navigation ? `<section class="explorer-section">
    <h2>${icon("package")} Connector namespaces</h2>
    <nav class="namespace-links" aria-label="Connector namespaces">${navigation}</nav></section>` : "";
  return document(title, `${stats}${discovery}${namespaces}${nicknameList(nicknames)}${uncached}
    ${cacheLibrary(library)}${sections ? `<section class="explorer-section">${sections}</section>` : ""}`, false, exchange);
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
