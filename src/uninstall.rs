use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BINARY_SIZE: u64 = 128 * 1024 * 1024;

pub(super) fn run(binary: Option<PathBuf>) -> Result<()> {
    let path = match binary {
        Some(path) => path,
        None => env::current_exe().context("Pass the path to the Mewl binary")?,
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("Expected a binary path")?;
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let marker: &[u8] = match name {
        "mewl" => b"target/mewl-models.json",
        "rusty" => b"target/rusty-models.json",
        "mulec" => b"target/mulec-prepared.json",
        _ => bail!("Expected a mewl, rusty, or mulec binary filename"),
    };
    let metadata =
        fs::symlink_metadata(&path).with_context(|| format!("Cannot access {}", path.display()))?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_BINARY_SIZE,
        "Expected a regular binary file at {}",
        path.display()
    );
    let path = path.canonicalize()?;
    let mut bytes = Vec::new();
    fs::File::open(&path)?
        .take(MAX_BINARY_SIZE + 1)
        .read_to_end(&mut bytes)?;
    let has_marker = |marker: &[u8]| bytes.windows(marker.len()).any(|window| window == marker);
    ensure!(
        bytes.len() as u64 <= MAX_BINARY_SIZE
            && is_executable(&bytes)
            && has_marker(marker)
            && has_marker(b"mulec-roundtrip-v1"),
        "Cannot identify {} as a binary from this project",
        path.display()
    );

    if let Some((package, root)) = cargo_installation(&path, name)? {
        bail!(
            "Use cargo uninstall {package} with Cargo installation root {}",
            root.display()
        );
    }

    fs::remove_file(&path).with_context(|| format!(
        "Cannot remove {}. If it is running on Windows, close it and delete that file from PowerShell",
        path.display()
    ))?;
    println!("Removed {}", path.display());
    Ok(())
}

fn is_executable(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"MZ")
        || matches!(
            bytes.get(..4),
            Some(
                [0xfe, 0xed, 0xfa, 0xce | 0xcf]
                    | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
                    | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
                    | [0xbe | 0xbf, 0xba, 0xfe, 0xca]
            )
        )
}

pub(super) fn cargo_installation(path: &Path, name: &str) -> Result<Option<(String, PathBuf)>> {
    let Some(root) = path
        .parent()
        .filter(|dir| dir.ends_with("bin"))
        .and_then(Path::parent)
    else {
        return Ok(None);
    };
    let contents = match fs::read(root.join(".crates2.json")) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let manifest: Value =
        serde_json::from_slice(&contents).context("Cannot read the Cargo installation record")?;
    let Some(installs) = manifest["installs"].as_object() else {
        return Ok(None);
    };
    for (package, record) in installs {
        if record["bins"].as_array().is_some_and(|bins| {
            bins.iter()
                .filter_map(Value::as_str)
                .any(|bin| bin.strip_suffix(".exe").unwrap_or(bin) == name)
        }) {
            if let Some(package) = package.split_whitespace().next() {
                return Ok(Some((package.into(), root.to_owned())));
            }
        }
    }
    Ok(None)
}
