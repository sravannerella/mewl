const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { createRuntime } = require("../cli-runtime");

const binary = process.platform === "win32" ? "mewl.exe" : "mewl";

async function fixture(t) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "mewl-vscode-"));
  const pathBefore = process.env.PATH;
  t.after(async () => {
    process.env.PATH = pathBefore;
    await fs.rm(root, { recursive: true, force: true });
  });
  const system = path.join(root, "bin");
  await fs.mkdir(system);
  process.env.PATH = system;

  const storage = path.join(root, "storage");
  const bundle = path.join(root, "extension", "cli");
  await fs.mkdir(bundle, { recursive: true });
  const writeTool = async target => {
    if (process.platform === "win32") {
      await fs.copyFile(path.join(__dirname, "..", "cli", binary), target);
    } else {
      await fs.writeFile(target, "#!/bin/sh\nprintf 'mewl 0.22.1\\n'\n", { mode: 0o755 });
    }
  };
  await writeTool(path.join(bundle, binary));
  const state = new Map();
  const context = {
    globalStorageUri: { fsPath: storage },
    globalState: { get: key => state.get(key), update: async (key, value) => state.set(key, value) },
    extension: { packageJSON: { version: "0.22.1" } },
    asAbsolutePath: relative => path.join(root, "extension", relative),
  };
  return { context, storage, system, writeTool };
}

test("installs the bundled CLI once and removes only the managed copy", async t => {
  const { context, storage } = await fixture(t);
  await fs.mkdir(storage);
  const preference = path.join(storage, "other-data");
  await fs.writeFile(preference, "keep");
  const runtime = createRuntime(context);
  await Promise.all([runtime.ensure(), runtime.ensure()]);
  assert.equal(runtime.executable, path.join(storage, "managed-cli", "0.22.1", binary));
  assert.ok(await runtime.hasManaged());
  await runtime.remove();
  assert.equal(await runtime.hasManaged(), false);
  assert.equal(await fs.readFile(preference, "utf8"), "keep");
  const restarted = createRuntime(context);
  await restarted.ensure();
  assert.equal(await restarted.hasManaged(), false);
  await restarted.reinstall();
  assert.equal(await restarted.hasManaged(), true);
});

test("reuses a working existing CLI from PATH or an explicit setting", async t => {
  const { context, storage, system, writeTool } = await fixture(t);
  const override = path.join(storage, binary);
  await fs.mkdir(storage);
  await writeTool(override);
  const runtime = createRuntime(context);
  await runtime.ensure(override);
  assert.equal(await runtime.hasManaged(), false);
  if (process.platform !== "win32") {
    await writeTool(path.join(system, binary));
    await runtime.ensure("mewl");
    assert.equal(await runtime.hasManaged(), false);
  }
  assert.ok((await fs.stat(override)).isFile());
});
