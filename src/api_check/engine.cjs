const fs = require("node:fs");
const path = require("node:path");
const { fileURLToPath, pathToFileURL } = require("node:url");
const amf = require("amf-client-js");
const engine = require("@aml-org/amf-custom-validator");

async function main() {
  const [spec, root, ...profiles] = process.argv.slice(2);
  let blockedReference = false;
  const loader = {
    accepts: () => true,
    async fetch(resource) {
      const url = new URL(resource);
      if (url.protocol !== "file:") {
        blockedReference = true;
        throw new Error("External reference must be vendored locally.");
      }
      const file = await fs.promises.realpath(fileURLToPath(url));
      const relative = path.relative(root, file);
      if (relative === ".." || relative.startsWith(".." + path.sep) || path.isAbsolute(relative)) {
        blockedReference = true;
        throw new Error("Reference is outside the API project directory.");
      }
      return new amf.Content(await fs.promises.readFile(file, "utf8"), resource);
    },
  };
  const url = pathToFileURL(spec).href;
  const localLoader = amf.ResourceLoaderFactory.create(loader);
  const parsed = await amf.WebAPIConfiguration.WebAPI().withResourceLoader(localLoader).baseUnitClient().parse(url);
  if (blockedReference) {
    throw new Error("Use local references within the API project directory.");
  }
  const dialect = parsed.baseUnit.sourceSpec.toString();
  if (!/^(OAS (2\.0|3\.[012])|RAML (0\.8|1\.0))$/.test(dialect)) {
    throw new Error("Provide a supported RAML or OpenAPI document.");
  }
  const client = amf.WebAPIConfiguration.fromSpec(parsed.baseUnit.sourceSpec).withResourceLoader(localLoader).baseUnitClient();
  const fileProblem = parsed.results.find(result => !result.validationId || /parse|reference|link|resolution/i.test(result.validationId));
  if (fileProblem) {
    throw new Error("Cannot parse the API or resolve a reference. Check the specification and its local dependencies.");
  }
  const graph = client.render(client.transform(parsed.baseUnit, amf.PipelineId.Editing).baseUnit, "application/ld+json");
  await new Promise((resolve, reject) => engine.initialize(error => error ? reject(error) : resolve()));
  const results = {};
  try {
    for (const profile of profiles) {
      const ruleset = path.basename(profile, ".yaml");
      if (ruleset === "openapi-best-practices" && !dialect.startsWith("OAS")) {
        continue;
      }
      const report = await new Promise((resolve, reject) => {
        engine.validate(fs.readFileSync(profile, "utf8"), graph, false,
          (value, error) => error ? reject(error) : resolve(JSON.parse(value)));
      });
      const encoded = report?.[0]?.["doc:encodes"]?.[0];
      if (typeof encoded?.conforms !== "boolean" || (!encoded.conforms && !encoded.result?.length)) {
        throw new Error(`Invalid validation report for ${ruleset}.`);
      }
      results[ruleset] = (encoded.result ?? []).map(result => {
        if (typeof result.sourceShapeName !== "string") {
          throw new Error(`Missing rule ID in ${ruleset}.`);
        }
        return result.sourceShapeName;
      });
    }
    process.stdout.write(JSON.stringify({ dialect, results }));
  } finally {
    engine.exit();
  }
}

main().catch(error => {
  process.stderr.write(`${error.message ?? error}\n`);
  process.exitCode = 2;
});
