const { execFile } = require("node:child_process");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");

const binary = process.platform === "win32" ? "mewl.exe" : "mewl";

function cliEnvironment(env = process.env, platform = process.platform) {
  if (platform !== "darwin" && platform !== "linux") { return env; }
  const paths = (env.PATH ?? "").split(path.delimiter).filter(Boolean);
  if (env.HOMEBREW_PREFIX && path.isAbsolute(env.HOMEBREW_PREFIX)) {
    paths.push(path.join(env.HOMEBREW_PREFIX, "bin"));
  }
  paths.push(...(platform === "darwin"
    ? ["/opt/homebrew/bin", "/usr/local/bin"]
    : ["/home/linuxbrew/.linuxbrew/bin"]));
  return { ...env, PATH: [...new Set(paths)].join(path.delimiter) };
}

function executableSetting(value) {
  return value?.startsWith("~/") ? path.join(os.homedir(), value.slice(2)) : value;
}

function works(executable, version) {
  return new Promise(resolve => {
    execFile(executable, ["--version"], { env: cliEnvironment(), timeout: 5000, windowsHide: true }, (error, stdout) => {
      resolve(!error && (version ? stdout.trim() === `mewl ${version}` : /^mewl\s+\d/.test(stdout)));
    });
  });
}

function createRuntime(context, downloadRelease = (...args) => require("./cli-download").stageRelease(...args)) {
  const directory = path.join(context.globalStorageUri.fsPath, "managed-cli");
  const version = context.extension.packageJSON.version;
  const versionDirectory = path.join(directory, version);
  const managed = path.join(versionDirectory, binary);
  const bundled = context.asAbsolutePath(path.join("cli", binary));
  let current = binary;
  let setup;
  let override;
  let automatic;

  async function install(preferred, { autoSetup = true, download = false, getAccessToken } = {}) {
    current = binary;
    if (preferred && preferred !== "mewl") {
      if (download && !await works(executableSetting(preferred))) {
        throw new Error(`mewl.executable does not point to a working Mewl CLI: ${preferred}`);
      }
      return;
    }
    if (await works(binary) || context.globalState.get("mewl.cliRemoved")) { return; }
    if (!await works(managed, version)) {
      if (!autoSetup) { return; }
      const bundleExists = await fs.stat(bundled).then(stat => stat.isFile(), error => {
        if (error.code === "ENOENT") { return false; }
        throw error;
      });
      if (!bundleExists && !download) { return; }
      await fs.mkdir(versionDirectory, { recursive: true });
      const staging = await fs.mkdtemp(path.join(versionDirectory, ".install-"));
      try {
        const staged = path.join(staging, binary);
        let verified = false;
        if (bundleExists) {
          await fs.copyFile(bundled, staged);
          await fs.chmod(staged, 0o755);
          verified = await works(staged, version);
        }
        if (!verified && download) {
          await fs.rm(staged, { force: true });
          await downloadRelease(staging, version, binary, getAccessToken);
          await fs.chmod(staged, 0o755);
          verified = await works(staged, version);
        }
        if (!verified) {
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
    ensure(preferred, autoSetup = true) {
      if (!setup || override !== preferred || automatic !== autoSetup) {
        override = preferred;
        automatic = autoSetup;
        setup = (setup?.catch(() => {}) ?? Promise.resolve()).then(() => install(preferred, { autoSetup }));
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
        await install(preferred, { download: true, getAccessToken });
      });
      return setup;
    },
  };
}

module.exports = { cliEnvironment, createRuntime, executableSetting };
