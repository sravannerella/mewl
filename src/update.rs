use anyhow::{bail, ensure, Context, Result};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{env, fs, io, path::Path, process::Command, time::Duration};
use ureq::{
    tls::{RootCerts, TlsConfig},
    Agent,
};

const REPOSITORY: &str = "sravannerella/mewl";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_ARCHIVE_SIZE: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: usize,
}

pub(super) fn run(check: bool) -> Result<()> {
    let agent = Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(60)))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();
    let release: Release = agent
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .header("User-Agent", concat!("mewl/", env!("CARGO_PKG_VERSION")))
        .call()
        .context("Could not check for a Mewl release on GitHub")?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .context("Could not read Mewl release metadata")?;
    let version = release
        .tag_name
        .strip_prefix('v')
        .context("Expected a Mewl release tag such as v0.23.1")?;
    ensure!(
        !release.draft && !release.prerelease,
        "Expected a published stable Mewl release"
    );
    if version_number(version)? <= version_number(CURRENT)? {
        println!("Mewl {CURRENT} is up to date (latest stable release: {version}).");
        return Ok(());
    }

    println!("Mewl {version} is available (installed: {CURRENT}).");
    if check {
        return Ok(());
    }
    let executable = dunce::canonicalize(env::current_exe()?)?;
    if let Some(command) = managed_upgrade(&executable)? {
        bail!("Update this managed installation with {command}");
    }
    let platform = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("macos", "x86_64") => "darwin-x64",
        ("macos", "aarch64") => "darwin-arm64",
        ("windows", "x86_64") => "win32-x64",
        (os, arch) => bail!("No prebuilt Mewl CLI is published for {os}-{arch}"),
    };
    let name = format!("mewl-{version}-{platform}.tar.gz");
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .with_context(|| format!("Release {} has no archive named {name}", release.tag_name))?;
    let checksum = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .with_context(|| format!("GitHub did not publish a SHA-256 checksum for {name}"))?;
    ensure!(
        (1..=MAX_ARCHIVE_SIZE).contains(&asset.size),
        "Invalid release archive size for {name}"
    );
    let bytes = agent
        .get(format!(
            "https://github.com/{REPOSITORY}/releases/download/{}/{name}",
            release.tag_name
        ))
        .call()
        .with_context(|| format!("Could not download {name}"))?
        .body_mut()
        .with_config()
        .limit(asset.size as u64 + 1)
        .read_to_vec()?;
    verify_archive(&bytes, asset.size, checksum)?;

    let parent = executable
        .parent()
        .context("Expected an installation directory")?;
    let staging = tempfile::Builder::new()
        .prefix(".mewl-update-")
        .tempdir_in(parent)
        .with_context(|| format!("Cannot write an update in {}", parent.display()))?;
    let binary_name = if cfg!(windows) { "mewl.exe" } else { "mewl" };
    let staged = staging.path().join(binary_name);
    extract_binary(&bytes, binary_name, &staged)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = executable.metadata()?.permissions().mode() & 0o777;
        fs::set_permissions(&staged, fs::Permissions::from_mode(mode))?;
    }
    let verified = Command::new(&staged)
        .arg("--version")
        .output()
        .context("Could not run the downloaded CLI to verify its version")?;
    ensure!(
        verified.status.success()
            && String::from_utf8_lossy(&verified.stdout).trim() == format!("mewl {version}"),
        "The downloaded CLI did not report mewl {version}"
    );

    replace_binary(&executable, &staged)?;
    println!(
        "Updated Mewl from {CURRENT} to {version} at {}",
        executable.display()
    );
    Ok(())
}

fn version_number(version: &str) -> Result<[u64; 3]> {
    let parts: Vec<_> = version.split('.').collect();
    ensure!(
        parts.len() == 3
            && parts.iter().all(|part| {
                !part.is_empty()
                    && part.bytes().all(|byte| byte.is_ascii_digit())
                    && (part.len() == 1 || !part.starts_with('0'))
            }),
        "Invalid stable Mewl version {version:?}"
    );
    Ok([parts[0].parse()?, parts[1].parse()?, parts[2].parse()?])
}

fn managed_upgrade(path: &Path) -> Result<Option<String>> {
    if let Some((_, root)) = super::uninstall::cargo_installation(path, "mewl")? {
        bail!("Update this Cargo installation with cargo install --locked --force --path . from an updated Mewl source checkout (Cargo root: {})", root.display());
    }
    let parts: Vec<_> = path.iter().filter_map(|part| part.to_str()).collect();
    if parts.windows(2).any(|pair| pair == ["Cellar", "mewl"]) {
        return Ok(Some("brew upgrade mewl".into()));
    }
    if parts
        .iter()
        .any(|part| part.to_ascii_lowercase().starts_with("sravannerella.mewl_"))
    {
        return Ok(Some(
            "winget upgrade --id SravanNerella.Mewl --exact".into(),
        ));
    }
    if parts.contains(&"sravannerella.mewl")
        || parts
            .iter()
            .any(|part| part.to_ascii_lowercase().starts_with("sravannerella.mewl-"))
    {
        return Ok(Some("the VS Code extension update".into()));
    }
    Ok(None)
}

fn verify_archive(bytes: &[u8], size: usize, checksum: &str) -> Result<()> {
    ensure!(
        bytes.len() == size && super::digest(bytes).eq_ignore_ascii_case(checksum),
        "The downloaded archive failed SHA-256 or size verification"
    );
    Ok(())
}

fn extract_binary(bytes: &[u8], name: &str, destination: &Path) -> Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(bytes));
    let mut entries = archive.entries()?;
    let mut entry = entries.next().context("The release archive is empty")??;
    ensure!(
        entry.header().entry_type().is_file()
            && entry.path()?.as_ref() == Path::new(name)
            && (1..=MAX_ARCHIVE_SIZE as u64 * 4).contains(&entry.size()),
        "Expected a single executable named {name} in the release archive"
    );
    io::copy(&mut entry, &mut fs::File::create_new(destination)?)?;
    ensure!(
        entries.next().is_none(),
        "Unexpected extra entry in the release archive"
    );
    Ok(())
}

#[cfg(not(windows))]
fn replace_binary(executable: &Path, staged: &Path) -> Result<()> {
    fs::rename(staged, executable)
        .with_context(|| format!("Could not replace {}", executable.display()))
}

#[cfg(windows)]
fn replace_binary(executable: &Path, staged: &Path) -> Result<()> {
    let parent = executable
        .parent()
        .context("Expected an installation directory")?;
    let backup = tempfile::Builder::new()
        .prefix(".mewl-previous-")
        .tempdir_in(parent)?;
    let previous = backup.path().join("mewl.exe");
    fs::rename(executable, &previous).with_context(|| {
        format!(
            "Could not move {} aside. Close other Mewl processes and retry",
            executable.display()
        )
    })?;
    // Windows allows a running executable to be renamed but holds it open until exit.
    if let Err(error) = fs::rename(staged, executable) {
        if fs::rename(&previous, executable).is_err() {
            let _ = backup.keep();
            bail!(
                "Could not replace or restore {} ({error}). The previous CLI is at {}",
                executable.display(),
                previous.display()
            );
        }
        return Err(error).with_context(|| {
            format!(
                "Could not replace {}. Restored the previous CLI",
                executable.display()
            )
        });
    }
    let _ = backup.keep();
    println!("Previous CLI kept at {}", previous.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    #[test]
    fn compares_stable_versions_numerically() {
        assert!(version_number("0.24.0").unwrap() > version_number("0.9.9").unwrap());
        for version in ["0.23", "0.23.1-rc.1", "0.23.01", "0.23.+1"] {
            assert!(version_number(version).is_err());
        }
    }

    #[test]
    fn verifies_the_archive_and_extracts_only_the_expected_executable() {
        let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(3);
        header.set_cksum();
        archive
            .append_data(&mut header, "mewl", &b"cli"[..])
            .unwrap();
        let bytes = archive.into_inner().unwrap().finish().unwrap();
        let checksum = super::super::digest(&bytes);
        assert!(verify_archive(&bytes, bytes.len(), &checksum).is_ok());
        assert!(verify_archive(&bytes, bytes.len() - 1, &checksum).is_err());
        assert!(verify_archive(&bytes, bytes.len(), &"0".repeat(64)).is_err());

        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("mewl");
        assert!(extract_binary(&bytes, "mewl.exe", &output).is_err());
        assert!(!output.exists());
        extract_binary(&bytes, "mewl", &output).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"cli");
    }
}
