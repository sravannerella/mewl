const { createHash } = require("node:crypto");
const fs = require("node:fs/promises");
const path = require("node:path");
// Use Node's HTTP stack so VS Code can apply the extension host's proxy settings.
const fetch = require("node-fetch");
const tar = require("tar");

const repository = "sravannerella/mewl";
const platforms = new Set(["linux-x64", "darwin-arm64", "darwin-x64", "win32-x64"]);
const maxArchiveSize = 32 * 1024 * 1024;

async function request(fetchRelease, url, headers) {
  let response;
  try {
    response = await fetchRelease(url, { headers, signal: AbortSignal.timeout(60_000) });
  } catch (error) {
    throw new Error(`Could not reach GitHub to download the Mewl CLI. ${error.message}`, { cause: error });
  }
  if (!response.ok) {
    const error = new Error(`Could not download from GitHub (HTTP ${response.status}): ${url}`);
    error.status = response.status;
    throw error;
  }
  return response;
}

async function stageRelease(staging, version, binary, getAccessToken, fetchRelease = fetch) {
  const platform = `${process.platform}-${process.arch}`;
  if (!platforms.has(platform)) {
    throw new Error(`Mewl has no CLI release for ${platform}. Set mewl.executable to a compatible CLI.`);
  }
  const tag = `v${encodeURIComponent(version)}`;
  const name = `mewl-${version}-${platform}.tar.gz`;
  const releases = `https://api.github.com/repos/${repository}/releases`;

  async function openArchive(token) {
    const authorization = token ? { Authorization: `Bearer ${token}` } : {};
    const metadata = await request(fetchRelease, `${releases}/tags/${tag}`, authorization);
    const release = await metadata.json();
    const asset = release.assets?.find(item => item.name === name);
    if (!asset || !/^sha256:[a-f0-9]{64}$/.test(asset.digest) ||
        !Number.isSafeInteger(asset.size) || asset.size <= 0 || asset.size > maxArchiveSize) {
      throw new Error(`GitHub release v${version} has no verifiable archive named ${name}.`);
    }
    if (token && !Number.isSafeInteger(asset.id)) {
      throw new Error(`GitHub release v${version} has no asset ID for ${name}.`);
    }
    const response = token
      ? await request(fetchRelease, `${releases}/assets/${asset.id}`, {
        ...authorization, Accept: "application/octet-stream",
      })
      : await request(fetchRelease, `https://github.com/${repository}/releases/download/${tag}/${name}`);
    return { asset, response };
  }

  const { asset, response } = await openArchive().catch(async error => {
    if (!getAccessToken || ![401, 403, 404].includes(error.status)) { throw error; }
    const token = await getAccessToken();
    if (!token) { throw error; }
    return openArchive(token);
  });
  const chunks = [];
  const hash = createHash("sha256");
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    if (size > asset.size) {
      throw new Error(`Downloaded ${name} exceeds the published archive size.`);
    }
    hash.update(chunk);
    chunks.push(chunk);
  }
  if (size !== asset.size || `sha256:${hash.digest("hex")}` !== asset.digest) {
    throw new Error(`SHA-256 verification failed for ${name}.`);
  }

  const archive = path.join(staging, name);
  await fs.writeFile(archive, Buffer.concat(chunks, size));
  await tar.x({
    file: archive,
    cwd: staging,
    strict: true,
    filter: (entryPath, entry) => entryPath === binary && entry.type === "File",
  });
}

module.exports = { stageRelease };
