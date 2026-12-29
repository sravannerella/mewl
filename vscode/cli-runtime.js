const { execFile } = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");
const { stageRelease } = require("./cli-download");

const binary = process.platform === "win32" ? "mewl.exe" : "mewl";

function works(executable, version) {
  return new Promise(resolve => {
    execFile(executable, ["--version"], { timeout: 5000, windowsHide: true }, (error, stdout) => {
      resolve(!error && (version ? stdout.trim() === `mewl ${version}` : /^mewl\s+\d/.test(stdout)));
    });
  });
}

function createRuntime(context, downloadRelease = stageRelease) {
  const directory = path.join(context.globalStorageUri.fsPath, "managed-cli");
  const version = context.extension.packageJSON.version;
  const versionDirectory = path.join(directory, version);
  const managed = path.join(versionDirectory, binary);
  const bundled = context.asAbsolutePath(path.join("cli", binary));
  let current = binary;
  let setup;
  let override;

  async function install(preferred, download = false, getAccessToken) {
    current = binary;
    if (preferred && preferred !== "mewl") {
      if (await works(preferred)) { return; }
      if (download) { throw new Error(`mewl.executable does not point to a working Mewl CLI: ${preferred}`); }
    }
    if (await works(binary) || context.globalState.get("mewl.cliRemoved")) { return; }
    if (!await works(managed, version)) {
      const bundleExists = await fs.stat(bundled).then(stat => stat.isFile(), error => {
        if (error.code === "ENOENT") { return false; }
        throw error;
      });
      if (!bundleExists && !download) { return; }
      await fs.mkdir(versionDirectory, { recursive: true });
      const staging = await fs.mkdtemp(path.join(versionDirectory, ".install-"));
      try {
        const staged = path.join(staging, binary);
        if (bundleExists) {
          await fs.copyFile(bundled, staged);
        } else {
          await downloadRelease(staging, version, binary, getAccessToken);
        }
        await fs.chmod(staged, 0o755);
        if (!await works(staged, version)) {
          throw new Error(`The Mewl CLI failed the v${version} version check.`);
        }
        try {
          await fs.rename(staged, managed);
        } catch (error) {
          if (!await works(managed, version)) { throw error; }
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
    reinstall(preferred = override, getAccessToken) {
      override = preferred;
      setup = (setup?.catch(() => {}) ?? Promise.resolve()).then(async () => {
        await context.globalState.update("mewl.cliRemoved", undefined);
        await install(preferred, true, getAccessToken);
      });
      return setup;
    },
  };
}

module.exports = { createRuntime };
