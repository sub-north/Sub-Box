//! Local build manager: register Subzki runtime builds (folder or ZIP), identify
//! them by executable SHA-256 (ZIP identity too), switch the active runtime
//! without moving game data, and roll back to the previous build.
//!
//! Design references (release-note claims, independently implemented here):
//! VILauncher v2.0.0 ZIP SHA-256 build identification, v2.3.0 previous-build
//! rollback, v2.5.1 improved ZIP installation handling and runtime executable
//! detection. See PROVENANCE.md in the staging folder.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;
use zip::ZipArchive;

use crate::{
    Launcher, Reply,
    config::{Config, GAME_EXE, validate_path},
    reply,
    settings::atomic_write,
};

const REGISTRY_FILE: &str = "builds.json";
const BUILDS_DIR: &str = "builds";
/// Runtime executable names, in preference order (Subzki first, legacy names kept).
const RUNTIME_EXE_NAMES: &[&str] = &["subzki.exe", "tequila.exe", "vodka.exe", "larp.exe"];
const MAX_ZIP_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_EXTRACT_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;
const MAX_SCAN_DEPTH: usize = 3;
const HISTORY_LIMIT: usize = 50;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildRecord {
    /// First 16 hex characters of the runtime executable's SHA-256.
    pub id: String,
    pub name: String,
    pub exe_path: PathBuf,
    pub root_dir: PathBuf,
    pub exe_sha256: String,
    /// SHA-256 of the source ZIP this build was imported from, when applicable.
    pub archive_sha256: Option<String>,
    /// "zip" or "folder".
    pub source: String,
    /// True when Sub-Box extracted the build into its own `builds/` folder.
    pub managed: bool,
    pub imported_at: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildHistoryEntry {
    pub at: u64,
    pub action: String,
    pub build_id: Option<String>,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Registry {
    pub active_id: Option<String>,
    pub previous_id: Option<String>,
    pub builds: Vec<BuildRecord>,
    pub history: Vec<BuildHistoryEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildView {
    #[serde(flatten)]
    pub record: BuildRecord,
    /// "verified", "changed" or "missing".
    pub integrity: String,
    pub active: bool,
    pub previous: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildState {
    pub builds: Vec<BuildView>,
    pub active_id: Option<String>,
    pub previous_id: Option<String>,
    pub configured_exe: PathBuf,
    /// True when the configured runtime executable matches a registered build.
    pub configured_registered: bool,
    pub builds_dir: PathBuf,
    pub history: Vec<BuildHistoryEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivateOutcome {
    pub state: BuildState,
    pub config: Config,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn normalize_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_ascii_lowercase()
}

fn same_path(a: &Path, b: &Path) -> bool {
    !a.as_os_str().is_empty() && normalize_path(a) == normalize_path(b)
}

fn sha256_reader(mut reader: impl Read, limit: u64) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= limit, "File exceeds the configured size limit");
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn sha256_file(path: &Path, limit: u64) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    sha256_reader(file, limit).with_context(|| format!("Reading {}", path.display()))
}

fn is_pe_file(path: &Path) -> bool {
    let mut magic = [0u8; 2];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|_| &magic == b"MZ")
}

/// Finds the runtime executable inside `root`, preferring `subzki.exe` and
/// shallower paths over legacy names. Only PE files are accepted.
fn find_runtime_exe(root: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > MAX_SCAN_DEPTH {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                walk(&path, depth + 1, out);
            } else if file_type.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && RUNTIME_EXE_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
            {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(root, 0, &mut found);
    found
        .into_iter()
        .filter(|path| is_pe_file(path))
        .min_by_key(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let rank = RUNTIME_EXE_NAMES
                .iter()
                .position(|candidate| *candidate == name)
                .unwrap_or(99);
            let depth = path
                .strip_prefix(root)
                .map(|rel| rel.components().count())
                .unwrap_or(99);
            (rank, depth, path.as_os_str().len())
        })
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_' || ch == '.') && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() { "build".to_owned() } else { trimmed }
}

fn clean_name(candidate: Option<String>, fallback: &str) -> String {
    let raw = candidate.unwrap_or_default();
    let cleaned: String = raw
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect();
    if !cleaned.is_empty() {
        return cleaned;
    }
    let fallback: String = fallback
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect();
    if fallback.is_empty() { "Runtime build".to_owned() } else { fallback }
}

fn registry_path(base: &Path) -> PathBuf {
    base.join(REGISTRY_FILE)
}

pub fn builds_dir(base: &Path) -> PathBuf {
    base.join(BUILDS_DIR)
}

pub(crate) fn load_registry(base: &Path) -> Result<Registry> {
    let path = registry_path(base);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).with_context(|| format!("Reading {}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Registry::default()),
        Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
    }
}

fn save_registry(base: &Path, registry: &Registry) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(registry)?;
    bytes.push(b'\n');
    atomic_write(&registry_path(base), &bytes)
}

fn push_history(registry: &mut Registry, action: &str, build: Option<&BuildRecord>, name: &str, detail: String) {
    registry.history.push(BuildHistoryEntry {
        at: now_secs(),
        action: action.to_owned(),
        build_id: build.map(|b| b.id.clone()),
        name: name.to_owned(),
        detail,
    });
    if registry.history.len() > HISTORY_LIMIT {
        let excess = registry.history.len() - HISTORY_LIMIT;
        registry.history.drain(0..excess);
    }
}

fn integrity_of(record: &BuildRecord) -> String {
    if !record.exe_path.is_file() {
        return "missing".into();
    }
    match sha256_file(&record.exe_path, MAX_ZIP_BYTES) {
        Ok(hash) if hash.eq_ignore_ascii_case(&record.exe_sha256) => "verified".into(),
        Ok(_) => "changed".into(),
        Err(_) => "missing".into(),
    }
}

fn effective_active_id(registry: &Registry, config: &Config) -> Option<String> {
    let configured = &config.paths.larp_exe;
    registry
        .builds
        .iter()
        .find(|record| same_path(&record.exe_path, configured))
        .map(|record| record.id.clone())
}

fn build_state(base: &Path, registry: &Registry, config: &Config) -> BuildState {
    let active_id = effective_active_id(registry, config);
    let previous_id = registry
        .previous_id
        .clone()
        .filter(|id| Some(id) != active_id.as_ref())
        .filter(|id| registry.builds.iter().any(|record| &record.id == id));
    let builds = registry
        .builds
        .iter()
        .map(|record| {
            let active = active_id.as_deref() == Some(record.id.as_str());
            let previous = previous_id.as_deref() == Some(record.id.as_str());
            BuildView {
                integrity: integrity_of(record),
                active,
                previous,
                record: record.clone(),
            }
        })
        .collect();
    BuildState {
        builds,
        configured_registered: active_id.is_some(),
        active_id,
        previous_id,
        configured_exe: config.paths.larp_exe.clone(),
        builds_dir: builds_dir(base),
        history: registry.history.clone(),
    }
}

fn register_build(
    base: &Path,
    registry: &mut Registry,
    record: BuildRecord,
    action: &str,
    detail: String,
) -> Result<()> {
    ensure!(
        !registry.builds.iter().any(|existing| existing.id == record.id),
        "This runtime executable is already registered as \"{}\".",
        registry
            .builds
            .iter()
            .find(|existing| existing.id == record.id)
            .map(|existing| existing.name.as_str())
            .unwrap_or("a build")
    );
    push_history(registry, action, Some(&record), &record.name, detail);
    registry.builds.push(record);
    save_registry(base, registry)
}

fn safe_relative_path(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    if trimmed.is_empty() {
        return None;
    }
    let mut clean = PathBuf::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!clean.as_os_str().is_empty()).then_some(clean)
}

/// Extracts `archive_path` into a fresh temporary folder under `builds/`.
/// Rejects absolute paths, `..`, symlinks, oversized archives and too many entries.
fn extract_zip(archive_path: &Path, staging_root: &Path) -> Result<PathBuf> {
    let meta = fs::metadata(archive_path).with_context(|| format!("Opening {}", archive_path.display()))?;
    ensure!(meta.is_file(), "Choose a .zip file or a build folder");
    ensure!(
        meta.len() <= MAX_ZIP_BYTES,
        "Build archive is larger than {} GiB",
        MAX_ZIP_BYTES / (1024 * 1024 * 1024)
    );
    fs::create_dir_all(staging_root).context("Creating the builds folder")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp = staging_root.join(format!(".import-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&temp).context("Creating a staging folder for the build archive")?;

    let result = (|| -> Result<()> {
        let file = File::open(archive_path).with_context(|| format!("Opening {}", archive_path.display()))?;
        let mut archive = ZipArchive::new(file).context("Opening the build archive as ZIP")?;
        ensure!(
            archive.len() <= MAX_ENTRIES,
            "Build archive contains too many entries ({})",
            archive.len()
        );
        let mut total_written = 0u64;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).with_context(|| format!("Reading archive entry {index}"))?;
            let raw_name = entry.name().to_owned();
            let is_dir = entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
            let Some(relative) = safe_relative_path(&raw_name) else {
                bail!("Build archive contains an unsafe path: {raw_name}");
            };
            let destination = temp.join(&relative);
            if is_dir {
                fs::create_dir_all(&destination)
                    .with_context(|| format!("Creating {}", destination.display()))?;
                continue;
            }
            if entry.unix_mode().is_some_and(|mode| mode & 0o170_000 == 0o120_000) {
                bail!("Build archive contains a symbolic link entry: {raw_name}");
            }
            let declared = entry.size();
            ensure!(
                total_written.saturating_add(declared) <= MAX_EXTRACT_BYTES,
                "Build archive expands beyond {} GiB",
                MAX_EXTRACT_BYTES / (1024 * 1024 * 1024)
            );
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
            }
            let mut output = File::create(&destination)
                .with_context(|| format!("Creating {}", destination.display()))?;
            let mut limited = (&mut entry).take(declared.saturating_add(1).min(MAX_EXTRACT_BYTES - total_written + 1));
            let copied = io::copy(&mut limited, &mut output)
                .with_context(|| format!("Extracting {raw_name}"))?;
            ensure!(
                copied == declared,
                "Archive entry {raw_name} size does not match its header"
            );
            total_written += copied;
        }
        Ok(())
    })();

    if let Err(error) = result {
        let _ = fs::remove_dir_all(&temp);
        return Err(error);
    }
    Ok(temp)
}

fn import_zip(
    base: &Path,
    registry: &mut Registry,
    source: &Path,
    name: Option<String>,
) -> Result<BuildRecord> {
    let archive_sha = sha256_file(source, MAX_ZIP_BYTES).context("Hashing the build archive")?;
    let staging_root = builds_dir(base);
    let temp = extract_zip(source, &staging_root)?;
    let cleanup = |path: &Path| {
        let _ = fs::remove_dir_all(path);
    };
    let Some(exe) = find_runtime_exe(&temp) else {
        cleanup(&temp);
        bail!("No runtime executable (subzki.exe, tequila.exe, vodka.exe or larp.exe) was found in the archive");
    };
    let exe_sha = match sha256_file(&exe, MAX_ZIP_BYTES) {
        Ok(hash) => hash,
        Err(error) => {
            cleanup(&temp);
            return Err(error);
        }
    };
    let id = exe_sha[..16].to_owned();
    if registry.builds.iter().any(|existing| existing.id == id) {
        cleanup(&temp);
        let existing = registry.builds.iter().find(|existing| existing.id == id).unwrap();
        bail!("This runtime executable is already registered as \"{}\".", existing.name);
    }
    let fallback_name = source
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Runtime build");
    let display_name = clean_name(name, fallback_name);
    let root_rel = exe.parent().and_then(|parent| parent.strip_prefix(&temp).ok()).unwrap_or(Path::new(""));
    let final_dir = unique_build_dir(&staging_root, &slug(&display_name), &id);
    if let Err(error) = fs::rename(&temp, &final_dir) {
        cleanup(&temp);
        return Err(error).context("Moving the extracted build into the builds folder");
    }
    let exe_path = final_dir.join(root_rel).join(exe.file_name().unwrap());
    let record = BuildRecord {
        id,
        name: display_name,
        root_dir: exe_path.parent().unwrap_or(&final_dir).to_owned(),
        exe_path,
        exe_sha256: exe_sha,
        archive_sha256: Some(archive_sha),
        source: "zip".into(),
        managed: true,
        imported_at: now_secs(),
    };
    if let Err(error) = register_build(
        base,
        registry,
        record.clone(),
        "import",
        format!("ZIP archive SHA-256 {}â€¦", record.archive_sha256.as_deref().unwrap_or("").chars().take(12).collect::<String>()),
    ) {
        // The freshly extracted folder is ours; do not leave an orphan behind.
        let _ = fs::remove_dir_all(&final_dir);
        return Err(error);
    }
    Ok(record)
}

fn unique_build_dir(builds_root: &Path, slug: &str, id: &str) -> PathBuf {
    let short = &id[..id.len().min(8)];
    let mut candidate = builds_root.join(format!("{slug}-{short}"));
    let mut counter = 2u32;
    while candidate.exists() {
        candidate = builds_root.join(format!("{slug}-{short}-{counter}"));
        counter += 1;
    }
    candidate
}

fn import_folder(
    base: &Path,
    registry: &mut Registry,
    source: &Path,
    name: Option<String>,
) -> Result<BuildRecord> {
    let absolute = std::path::absolute(source).unwrap_or_else(|_| source.to_owned());
    ensure!(absolute.is_dir(), "Choose a build folder or a .zip archive");
    ensure!(
        !absolute.join(GAME_EXE).is_file(),
        "That is the game folder. Choose the folder that contains the runtime executable (subzki.exe)."
    );
    let Some(exe) = find_runtime_exe(&absolute) else {
        bail!("No runtime executable (subzki.exe, tequila.exe, vodka.exe or larp.exe) was found in that folder");
    };
    ensure!(
        larp_modman::game_folder_of(&exe).is_none(),
        "Builds must live outside the game folder, where Sub-Box never writes."
    );
    let exe_sha = sha256_file(&exe, MAX_ZIP_BYTES)?;
    let id = exe_sha[..16].to_owned();
    if let Some(existing) = registry.builds.iter().find(|existing| existing.id == id) {
        bail!("This runtime executable is already registered as \"{}\".", existing.name);
    }
    let fallback_name = absolute
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Runtime build");
    let display_name = clean_name(name, fallback_name);
    let root_dir = exe.parent().unwrap_or(&absolute).to_owned();
    let record = BuildRecord {
        id,
        name: display_name,
        exe_path: exe,
        root_dir,
        exe_sha256: exe_sha,
        archive_sha256: None,
        source: "folder".into(),
        managed: false,
        imported_at: now_secs(),
    };
    register_build(
        base,
        registry,
        record.clone(),
        "import",
        "Registered folder in place".into(),
    )?;
    Ok(record)
}

fn activate_record(base: &Path, registry: &mut Registry, config: &mut Config, record_id: &str, action: &str) -> Result<()> {
    let Some(record) = registry.builds.iter().find(|record| record.id == record_id).cloned() else {
        bail!("Unknown build");
    };
    let integrity = integrity_of(&record);
    ensure!(
        integrity == "verified",
        "{} cannot be activated: {}",
        record.name,
        match integrity.as_str() {
            "missing" => "its executable is missing",
            _ => "its executable changed since it was imported (integrity mismatch)",
        }
    );
    validate_path("larpExe", &record.exe_path)?;
    // Automatic save checkpoint before a build switch (best-effort; the saves
    // folder itself is never modified by switching builds).
    if let Err(error) = crate::saves::auto_checkpoint(
        base,
        &config.paths.data_dir,
        "auto-build-switch",
        &format!("Before activating {}", record.name),
    ) {
        eprintln!("launcher: automatic save checkpoint before build switch failed: {error:#}");
    }
    let current_active = effective_active_id(registry, config);
    let mut next_config = config.clone();
    next_config.paths.larp_exe = record.exe_path.clone();
    next_config.save(base)?;

    if current_active.as_deref() != Some(record.id.as_str()) {
        registry.previous_id = current_active.or_else(|| registry.previous_id.clone().filter(|id| id != &record.id));
    }
    registry.active_id = Some(record.id.clone());
    let detail = format!("Active runtime executable: {}", record.exe_path.display());
    push_history(registry, action, Some(&record), &record.name, detail);
    save_registry(base, registry)?;
    *config = next_config;
    Ok(())
}

#[tauri::command]
pub fn list_builds(state: State<'_, Launcher>, config: Config) -> Reply<BuildState> {
    reply((|| {
        let registry = load_registry(&state.base)?;
        Ok(build_state(&state.base, &registry, &config))
    })())
}

#[tauri::command]
pub async fn import_build(
    state: State<'_, Launcher>,
    config: Config,
    source: PathBuf,
    name: Option<String>,
) -> Reply<BuildState> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply((|| {
            let mut registry = load_registry(&base)?;
            let is_zip = source
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
            if is_zip {
                import_zip(&base, &mut registry, &source, name)?;
            } else {
                import_folder(&base, &mut registry, &source, name)?;
            }
            Ok(build_state(&base, &registry, &config))
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn activate_build(
    state: State<'_, Launcher>,
    mut config: Config,
    id: String,
) -> Reply<ActivateOutcome> {
    reply((|| {
        let mut registry = load_registry(&state.base)?;
        activate_record(&state.base, &mut registry, &mut config, &id, "activate")?;
        Ok(ActivateOutcome {
            state: build_state(&state.base, &registry, &config),
            config,
        })
    })())
}

#[tauri::command]
pub fn rollback_build(state: State<'_, Launcher>, mut config: Config) -> Reply<ActivateOutcome> {
    reply((|| {
        let mut registry = load_registry(&state.base)?;
        let active = effective_active_id(&registry, &config);
        let Some(previous) = registry
            .previous_id
            .clone()
            .filter(|id| Some(id) != active.as_ref())
        else {
            bail!("No previous build is recorded for rollback");
        };
        activate_record(&state.base, &mut registry, &mut config, &previous, "rollback")?;
        Ok(ActivateOutcome {
            state: build_state(&state.base, &registry, &config),
            config,
        })
    })())
}

#[tauri::command]
pub fn forget_build(state: State<'_, Launcher>, config: Config, id: String) -> Reply<BuildState> {
    reply((|| {
        let mut registry = load_registry(&state.base)?;
        let active = effective_active_id(&registry, &config);
        ensure!(active.as_deref() != Some(id.as_str()), "Activate another build before removing this registration");
        ensure!(registry.previous_id.as_deref() != Some(id.as_str()), "Rollback still points at this build; activate another build first");
        let Some(index) = registry.builds.iter().position(|record| record.id == id) else {
            bail!("Unknown build");
        };
        let record = registry.builds.remove(index);
        push_history(
            &mut registry,
            "forget",
            Some(&record),
            &record.name,
            "Registration removed; files were not deleted".into(),
        );
        save_registry(&state.base, &registry)?;
        Ok(build_state(&state.base, &registry, &config))
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    fn write_exe(path: &Path, extra: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut bytes = b"MZ".to_vec();
        bytes.extend_from_slice(extra);
        fs::write(path, bytes).unwrap();
    }

    fn make_config(base: &Path) -> Config {
        let mut config = Config::initial(base);
        config.paths.game_dir = base.join("game");
        config.paths.data_dir = base.join("data");
        config.paths.cache_dir = base.join("cache");
        config.paths.larp_exe = PathBuf::new();
        config
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn folder_import_prefers_subzki_exe_and_blocks_duplicates() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let folder = temp.path().join("MyBuild");
        write_exe(&folder.join("tequila.exe"), b"old");
        write_exe(&folder.join("subzki.exe"), b"subzki-v1");
        fs::write(folder.join("readme.txt"), b"notes").unwrap();
        let config = make_config(&base);
        let mut registry = Registry::default();

        let record = import_folder(&base, &mut registry, &folder, Some("  Nightly  ".into())).unwrap();
        assert_eq!(record.name, "Nightly");
        assert_eq!(record.exe_path, std::path::absolute(folder.join("subzki.exe")).unwrap());
        assert_eq!(record.source, "folder");
        assert!(!record.managed);
        assert_eq!(record.id.len(), 16);
        assert_eq!(record.archive_sha256, None);

        let again = import_folder(&base, &mut registry, &folder, None);
        assert!(again.unwrap_err().to_string().contains("already registered"));

        let state = build_state(&base, &registry, &config);
        assert_eq!(state.builds.len(), 1);
        assert_eq!(state.builds[0].integrity, "verified");
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].action, "import");
    }

    #[test]
    fn folder_import_rejects_game_folder_and_non_pe_files() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let mut registry = Registry::default();
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(GAME_EXE), b"game").unwrap();
        write_exe(&game.join("subzki.exe"), b"x");
        let error = import_folder(&base, &mut registry, &game, None).unwrap_err().to_string();
        assert!(error.contains("game folder"), "{error}");

        let fake = temp.path().join("fake");
        fs::create_dir_all(&fake).unwrap();
        fs::write(fake.join("subzki.exe"), b"not a PE").unwrap();
        let error = import_folder(&base, &mut registry, &fake, None).unwrap_err().to_string();
        assert!(error.contains("No runtime executable"), "{error}");
        assert!(registry.builds.is_empty());
    }

    #[test]
    fn zip_import_extracts_nested_build_and_records_archive_hash() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let archive = temp.path().join("Subzki-Nightly.zip");
        write_zip(
            &archive,
            &[
                ("Subzki/subzki.exe", b"MZ-subzki-binary"),
                ("Subzki/shader-replace/readme.md", b"shaders"),
                ("Subzki/README.md", b"readme"),
            ],
        );
        let config = make_config(&base);
        let mut registry = Registry::default();
        let record = import_zip(&base, &mut registry, &archive, None).unwrap();
        assert_eq!(record.name, "Subzki-Nightly");
        assert_eq!(record.source, "zip");
        assert!(record.managed);
        assert!(record.exe_path.is_file());
        assert!(record.exe_path.ends_with("Subzki/subzki.exe") || record.exe_path.ends_with("Subzki\\subzki.exe"));
        assert!(record.archive_sha256.is_some());
        assert!(record.exe_path.starts_with(builds_dir(&base)));
        let state = build_state(&base, &registry, &config);
        assert_eq!(state.builds[0].integrity, "verified");
        assert!(state.history[0].detail.contains("ZIP archive SHA-256"));

        let duplicate = import_zip(&base, &mut registry, &archive, Some("Copy".into())).unwrap_err().to_string();
        assert!(duplicate.contains("already registered"), "{duplicate}");
        // Only the first extracted build folder remains.
        let dirs: Vec<_> = fs::read_dir(builds_dir(&base)).unwrap().flatten().collect();
        assert_eq!(dirs.len(), 1);
    }

    #[test]
    fn zip_import_rejects_path_traversal_and_missing_executable() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let mut registry = Registry::default();

        let evil = temp.path().join("evil.zip");
        write_zip(&evil, &[("../escape.txt", b"nope")]);
        let error = import_zip(&base, &mut registry, &evil, None).unwrap_err().to_string();
        assert!(error.contains("unsafe path"), "{error}");
        assert!(!temp.path().join("escape.txt").exists());
        assert_eq!(fs::read_dir(builds_dir(&base)).unwrap().count(), 0);

        let empty = temp.path().join("empty.zip");
        write_zip(&empty, &[("readme.txt", b"nothing here")]);
        let error = import_zip(&base, &mut registry, &empty, None).unwrap_err().to_string();
        assert!(error.contains("No runtime executable"), "{error}");
        assert_eq!(fs::read_dir(builds_dir(&base)).unwrap().count(), 0);
        assert!(registry.builds.is_empty());
    }

    #[test]
    fn activate_rollback_and_integrity_checks_follow_config() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let first = temp.path().join("First");
        let second = temp.path().join("Second");
        write_exe(&first.join("subzki.exe"), b"first-build");
        write_exe(&second.join("subzki.exe"), b"second-build");
        let mut config = make_config(&base);
        let mut registry = Registry::default();
        let a = import_folder(&base, &mut registry, &first, Some("Stable".into())).unwrap();
        let b = import_folder(&base, &mut registry, &second, Some("Experimental".into())).unwrap();

        activate_record(&base, &mut registry, &mut config, &a.id, "activate").unwrap();
        let state = build_state(&base, &registry, &config);
        assert_eq!(state.active_id.as_deref(), Some(a.id.as_str()));
        assert!(state.configured_registered);
        assert_eq!(state.previous_id, None);

        activate_record(&base, &mut registry, &mut config, &b.id, "activate").unwrap();
        let state = build_state(&base, &registry, &config);
        assert_eq!(state.active_id.as_deref(), Some(b.id.as_str()));
        assert_eq!(state.previous_id.as_deref(), Some(a.id.as_str()));
        assert!(state.builds.iter().find(|v| v.record.id == a.id).unwrap().previous);
        assert!(config.paths.larp_exe.ends_with("Second/subzki.exe") || config.paths.larp_exe.ends_with("Second\\subzki.exe"));
        // config.save wrote launcher-config.json with the activated runtime.
        let saved = Config::load(&base).unwrap();
        assert_eq!(saved.paths.larp_exe, config.paths.larp_exe);

        // Integrity mismatch blocks activation.
        fs::write(second.join("subzki.exe"), b"MZ-tampered").unwrap();
        let state = build_state(&base, &registry, &config);
        assert_eq!(state.builds.iter().find(|v| v.record.id == b.id).unwrap().integrity, "changed");
        // a is still verified, so activating it works; rolling back to tampered b must fail.
        activate_record(&base, &mut registry, &mut config, &a.id, "activate").unwrap();
        assert_eq!(build_state(&base, &registry, &config).active_id.as_deref(), Some(a.id.as_str()));
        let error = activate_record(&base, &mut registry, &mut config, &b.id, "activate").unwrap_err().to_string();
        assert!(error.contains("changed"), "{error}");
    }

    #[test]
    fn format_like_history_and_state_survive_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let folder = temp.path().join("Build One!");
        write_exe(&folder.join("subzki.exe"), b"one");
        let config = make_config(&base);
        let mut registry = Registry::default();
        let record = import_folder(&base, &mut registry, &folder, None).unwrap();
        assert_eq!(record.name, "Build One!");
        let reloaded = load_registry(&base).unwrap();
        assert_eq!(reloaded.builds, registry.builds);
        assert_eq!(reloaded.history, registry.history);
        let state = build_state(&base, &reloaded, &config);
        assert!(!state.configured_registered);
        assert_eq!(state.active_id, None);
    }
}
