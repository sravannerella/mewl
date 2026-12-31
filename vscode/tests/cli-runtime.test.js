const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { createHash } = require("node:crypto");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const tar = require("tar");
const { stageRelease } = require("../cli-download");
const { cliEnvironment, createRuntime } = require("../cli-runtime");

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
      await fs.writeFile(target, "#!/bin/sh\nprintf 'mewl 0.22.2\\n'\n", { mode: 0o755 });
    }
  };
  await writeTool(path.join(bundle, binary));
  const version = execFileSync(path.join(bundle, binary), ["--version"], { encoding: "utf8" }).trim().split(" ")[1];
  const state = new Map();
  const context = {
    globalStorageUri: { fsPath: storage },
    globalState: { get: key => state.get(key), update: async (key, value) => state.set(key, value) },
    extension: { packageJSON: { version } },
    asAbsolutePath: relative => path.join(root, "extension", relative),
  };
  return { context, storage, system, writeTool, bundle, root, version };
}

test("installs the bundled CLI once and removes only the managed copy", async t => {
  const { context, storage, version } = await fixture(t);
  await fs.mkdir(storage);
  const preference = path.join(storage, "other-data");
  await fs.writeFile(preference, "keep");
  const runtime = createRuntime(context);
  await Promise.all([runtime.ensure(), runtime.ensure()]);
  assert.equal(runtime.executable, path.join(storage, "managed-cli", version, binary));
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

test("applies auto-setup setting changes and reuses a managed CLI in manual mode", async t => {
  const { context, storage, version } = await fixture(t);
  const runtime = createRuntime(context);
  await runtime.ensure("mewl", false);
  assert.equal(runtime.executable, binary);
  assert.equal(await runtime.hasManaged(), false);

  await runtime.ensure("mewl", true);
  const installed = path.join(storage, "managed-cli", version, binary);
  assert.equal(runtime.executable, installed);
  await runtime.ensure("mewl", false);
  assert.equal(runtime.executable, installed);
});

test("an invalid custom path leaves setup to the user's choice", async t => {
  const { context, root } = await fixture(t);
  const runtime = createRuntime(context);
  const missing = path.join(root, "missing", binary);
  await runtime.ensure(missing);
  assert.equal(await runtime.hasManaged(), false);
  await assert.rejects(runtime.reinstall(missing), /does not point to a working Mewl CLI/);
  assert.equal(await runtime.hasManaged(), false);
  await runtime.ensure("mewl");
  assert.equal(await runtime.hasManaged(), true);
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

test("uses a Homebrew CLI even when the extension host PATH omits Homebrew", async t => {
  if (process.platform === "win32") { return t.skip("Homebrew is unavailable on Windows"); }
  const { context, root, writeTool } = await fixture(t);
  const previous = process.env.HOMEBREW_PREFIX;
  t.after(() => {
    if (previous === undefined) { delete process.env.HOMEBREW_PREFIX; }
    else { process.env.HOMEBREW_PREFIX = previous; }
  });
  const prefix = path.join(root, "brew");
  await fs.mkdir(path.join(prefix, "bin"), { recursive: true });
  const executable = path.join(prefix, "bin", binary);
  await writeTool(executable);
  process.env.HOMEBREW_PREFIX = prefix;

  const runtime = createRuntime(context);
  await runtime.ensure("mewl");
  assert.equal(await runtime.hasManaged(), false);
  assert.match(execFileSync(runtime.executable, ["--version"], { env: cliEnvironment(), encoding: "utf8" }), /^mewl /);
  const mac = cliEnvironment({ PATH: "/usr/bin" }, "darwin").PATH.split(path.delimiter);
  assert.deepEqual(mac, ["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]);
});

async function mockRelease(t, { bundle, root, version }, { badChecksum, privateRelease } = {}) {
  const platform = `${process.platform}-${process.arch}`;
  const name = `mewl-${version}-${platform}.tar.gz`;
  const archive = path.join(root, name);
  await tar.c({ cwd: bundle, file: archive, gzip: true }, [binary]);
  const bytes = await fs.readFile(archive);
  await fs.unlink(path.join(bundle, binary));
  const digest = badChecksum ? "0".repeat(64) : createHash("sha256").update(bytes).digest("hex");
  return t.mock.fn(async (url, { headers }) => {
    if (privateRelease && headers?.Authorization !== "Bearer test-token") {
      return new Response(null, { status: 404 });
    }
    if (url === `https://api.github.com/repos/sravannerella/mewl/releases/tags/v${version}`) {
      return new Response(JSON.stringify({ assets: [{ id: 123, name, digest: `sha256:${digest}`, size: bytes.length }] }));
    }
    if (privateRelease) {
      assert.equal(url, "https://api.github.com/repos/sravannerella/mewl/releases/assets/123");
      assert.equal(headers.Accept, "application/octet-stream");
    } else {
      assert.equal(url, `https://github.com/sravannerella/mewl/releases/download/v${version}/${name}`);
    }
    return new Response(bytes);
  });
}

test("explicit setup downloads and reuses the matching release even with automatic setup disabled", async t => {
  const files = await fixture(t);
  const fetch = await mockRelease(t, files);
  const runtime = createRuntime(files.context, (...args) => stageRelease(...args, fetch));
  await runtime.ensure("mewl", false);
  assert.equal(fetch.mock.callCount(), 0);
  await runtime.reinstall();
  assert.equal(runtime.executable, path.join(files.storage, "managed-cli", files.version, binary));
  assert.equal(fetch.mock.callCount(), 2);
  await runtime.reinstall();
  assert.equal(fetch.mock.callCount(), 2);
});

test("a mismatched archive checksum leaves no installed binary", async t => {
  const files = await fixture(t);
  const fetch = await mockRelease(t, files, { badChecksum: true });
  const runtime = createRuntime(files.context, (...args) => stageRelease(...args, fetch));
  await assert.rejects(runtime.reinstall(), /SHA-256 verification failed/);
  assert.equal(runtime.executable, binary);
  assert.deepEqual(await fs.readdir(path.join(files.storage, "managed-cli", files.version)), []);
});

test("explicit setup downloads a verified release when the bundled executable is unusable", async t => {
  const files = await fixture(t);
  const fetch = await mockRelease(t, files);
  await fs.writeFile(path.join(files.bundle, binary), "invalid executable");
  const runtime = createRuntime(files.context, (...args) => stageRelease(...args, fetch));

  await assert.rejects(runtime.ensure(), /failed the .* version check/);
  assert.equal(fetch.mock.callCount(), 0);
  await runtime.reinstall();
  assert.equal(runtime.executable, path.join(files.storage, "managed-cli", files.version, binary));
  assert.equal(fetch.mock.callCount(), 2);
});

test("private release setup requests GitHub access and installs the verified asset", async t => {
  const files = await fixture(t);
  const fetch = await mockRelease(t, files, { privateRelease: true });
  const runtime = createRuntime(files.context, (...args) => stageRelease(...args, fetch));
  const signIn = t.mock.fn(async () => "test-token");
  await runtime.reinstall("mewl", signIn);
  assert.equal(signIn.mock.callCount(), 1);
  assert.equal(runtime.executable, path.join(files.storage, "managed-cli", files.version, binary));
});
