//! Shared filesystem, hashing, and path-resolution helpers for Sub-Box.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::config::Config;

/// Dependency and release safety metadata aligned with XSEmu v0.7.8 policy.
///
/// Security invariant: Sub-Box never downloads or executes remote/community
/// repair scripts (PowerShell, batch, or unsigned installers/binaries). All
/// package downloads and launcher updates are strictly SHA-256 verified.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSafetyMeta {
    pub terms_key: &'static str,
    pub broken_versions: &'static [&'static str],
    pub superseded_versions: &'static [&'static str],
    pub clear_on_version_change: bool,
}

/// Computes a lowercase hex SHA-256 digest from `reader`, optionally enforcing
/// a maximum byte count (`limit`).
pub fn sha256_reader(mut reader: impl Read, limit: Option<u64>) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if let Some(max_bytes) = limit {
            ensure!(total <= max_bytes, "File exceeds the configured size limit");
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Computes a lowercase hex SHA-256 digest for `path` without a size cap.
pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    sha256_reader(file, None).with_context(|| format!("Reading {}", path.display()))
}

/// Computes a lowercase hex SHA-256 digest for `path`, failing if the file
/// exceeds `limit` bytes.
pub fn sha256_file_limited(path: &Path, limit: u64) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    sha256_reader(file, Some(limit)).with_context(|| format!("Reading {}", path.display()))
}

/// Resolves the active `shader-replace` directory if it exists on disk.
///
/// Respects an explicit `config.paths.shader_replace` override first, then
/// falls back to `<runtime_root>/shader-replace`.
pub fn resolve_shader_replace_dir(config: &Config, runtime_root: &Path) -> Option<PathBuf> {
    if !config.paths.shader_replace.as_os_str().is_empty() {
        return config
            .paths
            .shader_replace
            .is_dir()
            .then(|| config.paths.shader_replace.clone());
    }
    let candidate = runtime_root.join("shader-replace");
    candidate.is_dir().then_some(candidate)
}

/// Normalises a Windows path for case-insensitive comparison.
pub fn normalize_path(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let text = absolute.to_string_lossy().replace('/', "\\");
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_ascii_lowercase()
}

/// Returns `true` when both paths are non-empty and refer to the same
/// normalised Windows path.
pub fn same_path(a: &Path, b: &Path) -> bool {
    !a.as_os_str().is_empty() && normalize_path(a) == normalize_path(b)
}

/// Returns the target `shader-replace` directory path even when it does not
/// yet exist on disk.
pub fn shader_replace_dir_or_default(runtime_root: &Path, override_dir: Option<&Path>) -> PathBuf {
    match override_dir.filter(|path| !path.as_os_str().is_empty()) {
        Some(dir) => dir.to_path_buf(),
        None => runtime_root.join("shader-replace"),
    }
}
