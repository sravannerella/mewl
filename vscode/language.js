const { isDeepStrictEqual } = require("node:util");
const { parseDocument } = require("yaml");

function documentKind(source) {
  const text = source.replace(/^\uFEFF/, "");
  if (/^format\s*:\s*['"]?(?:mewl|rusty|mulec)-roundtrip-v1['"]?\s*(?:#.*)?$/m.test(text)) {
    return "snapshot";
  }
  return "application";
}

function formatYaml(source, eol) {
  try {
    const document = parseDocument(source);
    if (document.errors.length || document.warnings.length || document.contents === null) {
      return undefined;
    }
    let formatted = document.toString({ indent: 2, indentSeq: true, lineWidth: 0 });
    const formattedDocument = parseDocument(formatted);
    const options = { mapAsMap: true };
    if (formattedDocument.errors.length || formattedDocument.warnings.length ||
        !isDeepStrictEqual(document.toJS(options), formattedDocument.toJS(options))) {
      return undefined;
    }
    if (source.startsWith("\uFEFF")) {
      formatted = "\uFEFF" + formatted;
    }
    return formatted.replace(/\r?\n/g, eol);
  } catch {
    return undefined;
  }
}

module.exports = { documentKind, formatYaml };
