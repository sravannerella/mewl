const { execFile } = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");

const binary = process.platform === "win32" ? "mewl.exe" : "mewl";

function works(executable) {
  return new Promise(resolve => {
    execFile(executable, ["--version"], { timeout: 5000, windowsHide: true }, (error, stdout) => {
      resolve(!error && /^mewl\s+\d/.test(stdout));
    });
  });
}

function createRuntime(context) {
  const directory = path.join(context.globalStorageUri.fsPath, "managed-cli");
  const version = context.extension.packageJSON.version;
  const versionDirectory = path.join(directory, version);
  const managed = path.join(versionDirectory, binary);
  const bundled = context.asAbsolutePath(path.join("cli", binary));
  let current = binary;
  let setup;
  let override;

  async function install(preferred) {
    current = binary;
    if ((preferred && preferred !== "mewl" && await works(preferred)) ||
        await works(binary) || context.globalState.get("mewl.cliRemoved")) {
      return;
    }
    if (!await works(managed)) {
      let stats;
      try {
        stats = await fs.stat(bundled);
      } catch (error) {
        if (error.code === "ENOENT") { return; }
        throw error;
      }
      if (!stats.isFile()) { return; }
      await fs.mkdir(versionDirectory, { recursive: true });
      const staging = await fs.mkdtemp(path.join(versionDirectory, ".install-"));
      try {
        const staged = path.join(staging, binary);
        await fs.copyFile(bundled, staged);
        await fs.chmod(staged, 0o755);
        try {
          await fs.rename(staged, managed);
        } catch (error) {
          if (!await works(managed)) { throw error; }
        }
      } finally {
        await fs.rm(staging, { recursive: true, force: true });
      }
    }
    current = managed;
  }

  return {
    get executable() { return current; },
    ensure(preferred) {
      if (!setup || override !== preferred) {
        override = preferred;
        setup = (setup?.catch(() => {}) ?? Promise.resolve()).then(() => install(preferred));
      }
      return setup;
    },
    async hasManaged() {
      await setup?.catch(() => {});
      return fs.stat(directory).then(stat => stat.isDirectory(), error => {
        if (error.code === "ENOENT") { return false; }
        throw error;
      });
    },
    async remove() {
      await setup?.catch(() => {});
      // Withhold future automatic installs until the user explicitly re-enables them.
      await context.globalState.update("mewl.cliRemoved", true);
      current = binary;
      await fs.rm(directory, { recursive: true, force: true });
    },
    async reinstall() {
      await context.globalState.update("mewl.cliRemoved", undefined);
      setup = install(override);
      return setup;
    },
  };
}

module.exports = { createRuntime };
