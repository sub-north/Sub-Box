//! Save checkpoints, backups and profile archives (brief section 09).
//!
//! The runtime's save directory is `<data_dir>/7952987A/saves`
//! (`larp-game` title id `7952987A`; launcher exists save import in
//! `pcsetup.rs` uses the same path). `data_dir` comes from the launcher's
//! configured Data Directory (`paths.dataDir`), never a hard-coded user path.
//!
//! All launcher-managed checkpoints live in the launcher profile folder:
//! - `<base>/save-checkpoints/<id>/checkpoint.json` + `saves/` (copied tree)
//! - `<base>/save-profiles/*.zip` exported save-profile archives
//!
//! Originals are never deleted by a backup. Restore copies the checkpoint to a
//! staging folder, records a pre-restore checkpoint of the current saves, moves
//! the current saves aside to `saves-backup-<stamp>` and installs the restored
//! tree; any failure restores the previous tree. Exported archives use the
//! documented `subbox-save-profile` manifest and are validated on import
//! (relative paths only, no symlinks, size/entry limits).

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{Launcher, Reply, config::Config, reply};

pub const TITLE: &str = "7952987A";
pub const SANDBOX_SLOT: &str = "SARC0014";
const CHECKPOINTS_DIR: &str = "save-checkpoints";
const EXPORTS_DIR: &str = "save-profiles";
const META_FILE: &str = "checkpoint.json";
const PROFILE_FORMAT: &str = "subbox-save-profile";
const PROFILE_VERSION: u32 = 1;
const MAX_SAVE_FILES: usize = 20_000;
const MAX_PROFILE_ZIP: u64 = 2 * 1024 * 1024 * 1024;
const MAX_PROFILE_TOTAL: u64 = 4 * 1024 * 1024 * 1024;
const MAX_PROFILE_ENTRIES: usize = 20_000;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn modified_secs(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

pub fn saves_dir_for(data_dir: &Path) -> PathBuf {
    data_dir.join(TITLE).join("saves")
}

fn checkpoints_root(base: &Path) -> PathBuf {
    base.join(CHECKPOINTS_DIR)
}

fn exports_root(base: &Path) -> PathBuf {
    base.join(EXPORTS_DIR)
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_' || ch == '.') && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() { "saves".to_owned() } else { trimmed }
}

fn clean_text(candidate: &str, fallback: &str, max: usize) -> String {
    let cleaned: String = candidate
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect();
    if cleaned.is_empty() { fallback.to_owned() } else { cleaned }
}

fn clean_kind(kind: &str) -> String {
    let cleaned: String = kind
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .take(32)
        .collect();
    if cleaned.is_empty() { "manual".to_owned() } else { cleaned }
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

fn collect_files(root: &Path, rel_prefix: &str, out: &mut Vec<(String, PathBuf, fs::Metadata)>) -> Result<()> {
    ensure!(out.len() < MAX_SAVE_FILES, "Too many files in {}", root.display());
    for entry in fs::read_dir(root).with_context(|| format!("Reading {}", root.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let rel = if rel_prefix.is_empty() { name } else { format!("{rel_prefix}/{name}") };
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            bail!("Symbolic link or junction found in saves tree: {}", path.display());
        }
        if meta.is_dir() {
            collect_files(&path, &rel, out)?;
        } else if meta.is_file() {
            out.push((rel, path, meta));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TreeMeasure {
    files: u64,
    bytes: u64,
    slots: u64,
}

fn measure_tree(root: &Path) -> Result<TreeMeasure> {
    if !root.is_dir() {
        return Ok(TreeMeasure::default());
    }
    let mut out = Vec::new();
    collect_files(root, "", &mut out)?;
    let files = out.len() as u64;
    let bytes = out.iter().map(|(_, _, meta)| meta.len()).sum();
    let mut slot_dirs = 0u64;
    let mut slot_files = 0u64;
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if name.starts_with("SARC") {
                    slot_dirs += 1;
                }
                stack.push(entry.path());
            } else if name.starts_with("SARC") {
                slot_files += 1;
            }
        }
    }
    let slots = if slot_dirs > 0 { slot_dirs } else { slot_files };
    Ok(TreeMeasure { files, bytes, slots })
}

fn tree_signature(root: &Path) -> Result<Option<String>> {
    if !root.is_dir() {
        return Ok(None);
    }
    let mut out = Vec::new();
    collect_files(root, "", &mut out)?;
    if out.is_empty() {
        return Ok(None);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    hasher.update(b"subbox-saves-signature-v1\0");
    for (rel, _, meta) in &out {
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        hasher.update(meta.len().to_le_bytes());
        hasher.update(modified_secs(meta).unwrap_or(0).to_le_bytes());
        hasher.update([b'\n']);
    }
    Ok(Some(format!("{:x}", hasher.finalize())))
}

fn copy_tree(from: &Path, to: &Path) -> Result<TreeMeasure> {
    fs::create_dir_all(to).with_context(|| format!("Creating {}", to.display()))?;
    let mut out = Vec::new();
    collect_files(from, "", &mut out)?;
    ensure!(out.len() <= MAX_SAVE_FILES, "Too many files to copy from {}", from.display());
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let mut files = 0u64;
    let mut bytes = 0u64;
    for (rel, source, meta) in &out {
        let destination = to.join(rel);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
        }
        fs::copy(source, &destination)
            .with_context(|| format!("Copying {}", source.display()))?;
        if let Ok(modified) = meta.modified()
            && let Ok(file) = File::options().write(true).open(&destination)
        {
            let _ = file.set_modified(modified);
        }
        files += 1;
        bytes += meta.len();
    }
    Ok(TreeMeasure { files, bytes, slots: 0 })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveCheckpoint {
    pub id: String,
    pub label: String,
    /// "manual", "auto-play", "auto-build-switch", "pre-restore" or "imported".
    pub kind: String,
    pub created_at: u64,
    pub files: u64,
    pub bytes: u64,
    pub slots: u64,
    pub data_dir: PathBuf,
    pub saves_dir: PathBuf,
    pub signature: Option<String>,
    pub archive_sha256: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExportFile {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveState {
    pub data_dir: PathBuf,
    pub saves_dir: PathBuf,
    pub saves_exists: bool,
    pub current_files: u64,
    pub current_bytes: u64,
    pub current_slots: u64,
    pub checkpoints: Vec<SaveCheckpoint>,
    pub exports: Vec<ExportFile>,
    pub checkpoints_dir: PathBuf,
    pub exports_dir: PathBuf,
    pub warnings: Vec<String>,
}

fn load_checkpoints(base: &Path) -> (Vec<SaveCheckpoint>, Vec<String>) {
    let root = checkpoints_root(base);
    let mut checkpoints = Vec::new();
    let mut warnings = Vec::new();
    let Ok(entries) = fs::read_dir(&root) else {
        return (checkpoints, warnings);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let meta_path = entry.path().join(META_FILE);
        match fs::read(&meta_path)
            .context("Reading checkpoint.json")
            .and_then(|bytes| serde_json::from_slice::<SaveCheckpoint>(&bytes).context("Parsing checkpoint.json"))
        {
            Ok(checkpoint) => {
                if checkpoint.id != name {
                    warnings.push(format!("Checkpoint folder {name} has mismatched metadata id; ignored."));
                } else {
                    checkpoints.push(checkpoint);
                }
            }
            Err(error) => warnings.push(format!("Checkpoint {name} is unreadable ({error:#}); ignored.")),
        }
    }
    checkpoints.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    (checkpoints, warnings)
}

fn list_exports(base: &Path) -> Vec<ExportFile> {
    let root = exports_root(base);
    let mut exports = Vec::new();
    let Ok(entries) = fs::read_dir(&root) else {
        return exports;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type().is_ok_and(|t| t.is_file()) || !name.to_ascii_lowercase().ends_with(".zip") {
            continue;
        }
        let meta = entry.metadata().ok();
        exports.push(ExportFile {
            name,
            path,
            size_bytes: meta.as_ref().map_or(0, |m| m.len()),
            modified: meta.as_ref().and_then(modified_secs),
        });
    }
    exports.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    exports
}

/// Complete save state for the configured data directory.
pub fn saves_state(base: &Path, data_dir: &Path) -> SaveState {
    let saves_dir = if data_dir.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        saves_dir_for(data_dir)
    };
    let saves_exists = !saves_dir.as_os_str().is_empty() && saves_dir.is_dir();
    let current = if saves_exists {
        measure_tree(&saves_dir).unwrap_or_default()
    } else {
        TreeMeasure::default()
    };
    let (checkpoints, mut warnings) = load_checkpoints(base);
    if data_dir.as_os_str().is_empty() {
        warnings.push("Data Directory is not set; configure it in Settings -> Game & Paths to back up or restore saves.".into());
    } else if !saves_exists {
        warnings.push(format!(
            "No saves directory found at {}. It is created when the game first saves (or use PC Setup -> Import saves).",
            saves_dir.display()
        ));
    }
    SaveState {
        data_dir: data_dir.to_owned(),
        saves_dir,
        saves_exists,
        current_files: current.files,
        current_bytes: current.bytes,
        current_slots: current.slots,
        checkpoints,
        exports: list_exports(base),
        checkpoints_dir: checkpoints_root(base),
        exports_dir: exports_root(base),
        warnings,
    }
}

fn unique_checkpoint_id(root: &Path, created: u64, label: &str) -> String {
    let base = format!("{created}-{}", slug(label));
    let mut candidate = base.clone();
    let mut n = 2u32;
    while root.join(&candidate).exists() {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

fn create_checkpoint(
    base: &Path,
    data_dir: &Path,
    kind: &str,
    label: &str,
    archive_sha256: Option<String>,
    note: Option<String>,
) -> Result<SaveCheckpoint> {
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let data = crate::config::writable_dir(data_dir)?;
    let saves = saves_dir_for(&data);
    ensure!(
        saves.is_dir(),
        "No saves directory found at {}. Set the data directory in Settings -> Game & Paths.",
        saves.display()
    );
    let original = measure_tree(&saves)?;
    ensure!(original.files > 0, "No save files found in {}.", saves.display());
    let signature = tree_signature(&saves)?;
    let clean_label = clean_text(label, "Save checkpoint", 80);
    let kind = clean_kind(kind);
    let root = checkpoints_root(base);
    fs::create_dir_all(&root).context("Creating save-checkpoints folder")?;
    let created_at = now_secs();
    let id = unique_checkpoint_id(&root, created_at, &clean_label);
    let staging = root.join(format!(".creating-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).context("Creating checkpoint staging folder")?;
    let cleanup = |path: &Path| {
        let _ = fs::remove_dir_all(path);
    };
    let copied = match copy_tree(&saves, &staging.join("saves")) {
        Ok(copied) => copied,
        Err(error) => {
            cleanup(&staging);
            return Err(error).context("Copying saves into checkpoint");
        }
    };
    if copied.files != original.files || copied.bytes != original.bytes {
        cleanup(&staging);
        bail!(
            "Save files changed while backing up ({} -> {} files, {} -> {} bytes). Close the game and try again.",
            original.files, copied.files, original.bytes, copied.bytes
        );
    }
    let checkpoint = SaveCheckpoint {
        id: id.clone(),
        label: clean_label,
        kind,
        created_at,
        files: original.files,
        bytes: original.bytes,
        slots: original.slots,
        data_dir: data.clone(),
        saves_dir: saves.clone(),
        signature,
        archive_sha256,
        note,
    };
    let mut meta = serde_json::to_vec_pretty(&checkpoint)?;
    meta.push(b'\n');
    if let Err(error) = crate::settings::atomic_write(&staging.join(META_FILE), &meta) {
        cleanup(&staging);
        return Err(error).context("Writing checkpoint metadata");
    }
    let final_dir = root.join(&id);
    if let Err(error) = fs::rename(&staging, &final_dir) {
        cleanup(&staging);
        return Err(error).context("Publishing checkpoint");
    }
    Ok(checkpoint)
}

/// Creates an automatic checkpoint unless the save tree is unchanged since the
/// most recent automatic checkpoint of the same kind. Missing saves or an
/// unset data directory are skipped (returns `Ok(None)`).
pub fn auto_checkpoint(base: &Path, data_dir: &Path, kind: &str, label: &str) -> Result<Option<SaveCheckpoint>> {
    if data_dir.as_os_str().is_empty() {
        return Ok(None);
    }
    let saves = saves_dir_for(data_dir);
    if !saves.is_dir() {
        return Ok(None);
    }
    let measured = measure_tree(&saves)?;
    if measured.files == 0 {
        return Ok(None);
    }
    let signature = tree_signature(&saves)?;
    let (checkpoints, _) = load_checkpoints(base);
    if let Some(last) = checkpoints.iter().find(|c| c.kind == kind)
        && last.signature.is_some()
        && last.signature == signature
    {
        return Ok(None);
    }
    create_checkpoint(base, data_dir, kind, label, None, None).map(Some)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub checkpoint_id: String,
    pub label: String,
    pub files: u64,
    pub bytes: u64,
    pub pre_restore_checkpoint_id: Option<String>,
    pub previous_saves_backup: Option<PathBuf>,
    pub state: SaveState,
}

/// Restores `id` into the configured data directory after backing up the
/// current saves (pre-restore checkpoint plus `saves-backup-<stamp>` beside
/// the live saves folder). Reversible in both directions.
pub fn restore_checkpoint_core(base: &Path, data_dir: &Path, id: &str) -> Result<RestoreOutcome> {
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let data = crate::config::writable_dir(data_dir)?;
    let (checkpoints, _) = load_checkpoints(base);
    let checkpoint = checkpoints
        .into_iter()
        .find(|checkpoint| checkpoint.id == id)
        .with_context(|| format!("Unknown save checkpoint {id}"))?;
    ensure!(
        !id.contains(['/', '\\', ':']),
        "Invalid checkpoint id"
    );
    let checkpoint_saves = checkpoints_root(base).join(&checkpoint.id).join("saves");
    ensure!(
        checkpoint_saves.is_dir(),
        "Checkpoint {} has no saves folder at {}",
        checkpoint.label,
        checkpoint_saves.display()
    );
    let restored = measure_tree(&checkpoint_saves)?;
    ensure!(restored.files > 0, "Checkpoint {} contains no save files", checkpoint.label);

    let saves = saves_dir_for(&data);
    let title_dir = data.join(TITLE);
    fs::create_dir_all(&title_dir).with_context(|| format!("Creating {}", title_dir.display()))?;
    let stamp = now_secs();
    let staging = title_dir.join(format!(".saves-restore-{stamp}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = copy_tree(&checkpoint_saves, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).context("Staging restored saves");
    }
    let staged = match measure_tree(&staging) {
        Ok(staged) => staged,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    if staged.files != restored.files || staged.bytes != restored.bytes {
        let _ = fs::remove_dir_all(&staging);
        bail!("Checkpoint contents changed while staging the restore; nothing was modified.");
    }

    let mut pre_restore_checkpoint_id = None;
    let mut previous_saves_backup = None;
    let current_files = if saves.is_dir() {
        measure_tree(&saves).map(|m| m.files).unwrap_or(0)
    } else {
        0
    };
    if current_files > 0 {
        let label = format!("Before restoring {}", checkpoint.label.chars().take(50).collect::<String>());
        match create_checkpoint(base, &data, "pre-restore", &label, None, Some(format!("Automatic safety checkpoint before restoring {}", checkpoint.id))) {
            Ok(pre) => pre_restore_checkpoint_id = Some(pre.id),
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(error).context("Backing up current saves before restore (nothing was replaced)");
            }
        }
    }

    if saves.is_dir() {
        if current_files > 0 {
            let mut backup = title_dir.join(format!("saves-backup-{stamp}"));
            let mut n = 2u32;
            while backup.exists() {
                backup = title_dir.join(format!("saves-backup-{stamp}-{n}"));
                n += 1;
            }
            if let Err(error) = fs::rename(&saves, &backup) {
                let _ = fs::remove_dir_all(&staging);
                return Err(error).context("Moving current saves aside (nothing was replaced)");
            }
            if let Err(error) = fs::rename(&staging, &saves) {
                let _ = fs::rename(&backup, &saves);
                let _ = fs::remove_dir_all(&staging);
                return Err(error).context("Installing restored saves");
            }
            previous_saves_backup = Some(backup);
        } else {
            // Empty saves directory: move it aside (no user data) and install.
            let empty = title_dir.join(format!("saves-empty-{stamp}"));
            let moved = fs::rename(&saves, &empty).is_ok();
            if let Err(error) = fs::rename(&staging, &saves) {
                if moved {
                    let _ = fs::rename(&empty, &saves);
                }
                let _ = fs::remove_dir_all(&staging);
                return Err(error).context("Installing restored saves");
            }
            if moved {
                let _ = fs::remove_dir_all(&empty);
            }
        }
    } else if let Err(error) = fs::rename(&staging, &saves) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).context("Installing restored saves");
    }

    Ok(RestoreOutcome {
        checkpoint_id: checkpoint.id,
        label: checkpoint.label,
        files: restored.files,
        bytes: restored.bytes,
        pre_restore_checkpoint_id,
        previous_saves_backup,
        state: saves_state(base, &data),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveProfileManifest {
    format: String,
    version: u32,
    created_at: u64,
    label: String,
    title: String,
    files: u64,
    bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOutcome {
    pub path: PathBuf,
    pub files: u64,
    pub bytes: u64,
    pub sha256: String,
    pub label: String,
    pub state: SaveState,
}

fn sha256_file(path: &Path) -> Result<String> {
    crate::util::sha256_file(path)
}

/// Exports the current saves to `<base>/save-profiles/<slug>-<stamp>.zip`
/// containing `manifest.json` + `7952987A/saves/<relative files>`.
pub fn export_profile_core(base: &Path, data_dir: &Path, label: Option<&str>) -> Result<ExportOutcome> {
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let data = crate::config::writable_dir(data_dir)?;
    let saves = saves_dir_for(&data);
    ensure!(saves.is_dir(), "No saves directory found at {}.", saves.display());
    let measured = measure_tree(&saves)?;
    ensure!(measured.files > 0, "No save files found in {}.", saves.display());
    let mut files = Vec::new();
    collect_files(&saves, "", &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let label = clean_text(label.unwrap_or("Save profile"), "Save profile", 80);
    let root = exports_root(base);
    fs::create_dir_all(&root).context("Creating save-profiles folder")?;
    let stamp = now_secs();
    let base_name = format!("{}-{stamp}", slug(&label));
    let mut path = root.join(format!("{base_name}.zip"));
    let mut n = 2u32;
    while path.exists() {
        path = root.join(format!("{base_name}-{n}.zip"));
        n += 1;
    }
    let manifest = SaveProfileManifest {
        format: PROFILE_FORMAT.to_owned(),
        version: PROFILE_VERSION,
        created_at: stamp,
        label: label.clone(),
        title: TITLE.to_owned(),
        files: measured.files,
        bytes: measured.bytes,
    };
    let result = (|| -> Result<()> {
        let file = File::create(&path).with_context(|| format!("Creating {}", path.display()))?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("manifest.json", options)?;
        zip.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
        zip.write_all(b"\n")?;
        for (rel, source, _) in &files {
            zip.start_file(format!("{TITLE}/saves/{rel}"), options)?;
            let mut input = File::open(source).with_context(|| format!("Opening {}", source.display()))?;
            io::copy(&mut input, &mut zip).with_context(|| format!("Writing {rel} to profile archive"))?;
        }
        zip.finish().context("Finishing save profile archive")?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    let sha256 = sha256_file(&path)?;
    Ok(ExportOutcome {
        path,
        files: measured.files,
        bytes: measured.bytes,
        sha256,
        label,
        state: saves_state(base, &data),
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub checkpoint: SaveCheckpoint,
    pub archive_sha256: String,
    pub state: SaveState,
}

/// Validates and imports a `.zip` save-profile archive as a new imported
/// checkpoint (nothing in the live saves folder is touched until Restore).
pub fn import_profile_core(base: &Path, data_dir: &Path, source_zip: &Path) -> Result<ImportOutcome> {
    let zip_meta = fs::metadata(source_zip).with_context(|| format!("Opening {}", source_zip.display()))?;
    ensure!(zip_meta.is_file(), "Choose a .zip save profile archive");
    ensure!(
        zip_meta.len() <= MAX_PROFILE_ZIP,
        "Save profile archive is larger than {} GiB",
        MAX_PROFILE_ZIP / (1024 * 1024 * 1024)
    );
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let data = crate::config::writable_dir(data_dir)?;
    let archive_sha256 = sha256_file(source_zip)?;
    let root = checkpoints_root(base);
    fs::create_dir_all(&root).context("Creating save-checkpoints folder")?;
    let stamp = now_secs();
    let staging = root.join(format!(".import-{}-{stamp}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).context("Creating import staging folder")?;

    let result = (|| -> Result<(SaveProfileManifest, PathBuf)> {
        let file = File::open(source_zip).with_context(|| format!("Opening {}", source_zip.display()))?;
        let mut archive = ZipArchive::new(file).context("Opening save profile archive as ZIP")?;
        ensure!(archive.len() <= MAX_PROFILE_ENTRIES, "Save profile archive contains too many entries");
        let saves_stage = staging.join("saves");
        let mut manifest: Option<SaveProfileManifest> = None;
        let mut extracted_files = 0u64;
        let mut extracted_bytes = 0u64;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).with_context(|| format!("Reading archive entry {index}"))?;
            let raw_name = entry.name().to_owned();
            let is_dir = entry.is_dir() || raw_name.ends_with('/');
            let Some(relative) = safe_relative_path(&raw_name) else {
                bail!("Save profile archive contains an unsafe path: {raw_name}");
            };
            if entry.unix_mode().is_some_and(|mode| mode & 0o170_000 == 0o120_000) {
                bail!("Save profile archive contains a symbolic link entry: {raw_name}");
            }
            if is_dir {
                continue;
            }
            let key = relative.to_string_lossy().replace('\\', "/");
            if key == "manifest.json" {
                ensure!(entry.size() <= 1024 * 1024, "manifest.json is too large");
                let mut text = Vec::new();
                (&mut entry).take(1024 * 1024 + 1).read_to_end(&mut text)?;
                ensure!(text.len() <= 1024 * 1024, "manifest.json is too large");
                manifest = Some(serde_json::from_slice(&text).context("Parsing manifest.json")?);
                continue;
            }
            let prefix = format!("{TITLE}/saves/");
            let Some(rest) = key.strip_prefix(&prefix) else {
                bail!("Unexpected file in save profile archive: {raw_name}");
            };
            let Some(save_rel) = safe_relative_path(rest) else {
                bail!("Unsafe save path in archive: {raw_name}");
            };
            let declared = entry.size();
            ensure!(
                extracted_bytes.saturating_add(declared) <= MAX_PROFILE_TOTAL,
                "Save profile expands beyond {} GiB",
                MAX_PROFILE_TOTAL / (1024 * 1024 * 1024)
            );
            ensure!(extracted_files < MAX_SAVE_FILES as u64, "Save profile contains too many files");
            let destination = saves_stage.join(&save_rel);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = File::create(&destination)
                .with_context(|| format!("Creating {}", destination.display()))?;
            let mut limited = (&mut entry).take(MAX_PROFILE_TOTAL - extracted_bytes + 1);
            let copied = io::copy(&mut limited, &mut output)?;
            ensure!(copied == declared, "Archive entry {raw_name} size does not match its header");
            extracted_bytes += copied;
            extracted_files += 1;
        }
        let manifest = manifest.context("Save profile archive is missing manifest.json")?;
        ensure!(manifest.format == PROFILE_FORMAT, "Not a Sub-Box save profile archive (format {})", manifest.format);
        ensure!(manifest.version == PROFILE_VERSION, "Unsupported save profile version {}", manifest.version);
        ensure!(extracted_files > 0, "Save profile archive contains no save files");
        ensure!(
            extracted_files == manifest.files && extracted_bytes == manifest.bytes,
            "Save profile contents do not match its manifest ({} / {} files, {} / {} bytes)",
            extracted_files,
            manifest.files,
            extracted_bytes,
            manifest.bytes
        );
        Ok((manifest, saves_stage))
    })();

    let (manifest, saves_stage) = match result {
        Ok(value) => value,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    let measured = match measure_tree(&saves_stage) {
        Ok(measured) => measured,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    let signature = tree_signature(&saves_stage).unwrap_or(None);
    let label = clean_text(&manifest.label, "Imported save profile", 80);
    let created_at = now_secs();
    let id = unique_checkpoint_id(&root, created_at, &label);
    let checkpoint = SaveCheckpoint {
        id: id.clone(),
        label,
        kind: "imported".into(),
        created_at,
        files: measured.files,
        bytes: measured.bytes,
        slots: measured.slots,
        data_dir: data.clone(),
        saves_dir: saves_dir_for(&data),
        signature,
        archive_sha256: Some(archive_sha256.clone()),
        note: Some(format!("Imported from {}", source_zip.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
    };
    let mut meta = match serde_json::to_vec_pretty(&checkpoint) {
        Ok(meta) => meta,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error.into());
        }
    };
    meta.push(b'\n');
    if let Err(error) = crate::settings::atomic_write(&staging.join(META_FILE), &meta) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).context("Writing imported checkpoint metadata");
    }
    let final_dir = root.join(&id);
    if let Err(error) = fs::rename(&staging, &final_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).context("Publishing imported checkpoint");
    }
    let state = saves_state(base, &data);
    Ok(ImportOutcome {
        checkpoint,
        archive_sha256,
        state,
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointOutcome {
    pub checkpoint: SaveCheckpoint,
    pub state: SaveState,
}

#[tauri::command]
pub async fn save_checkpoints_state(state: State<'_, Launcher>, config: Config) -> Reply<SaveState> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply(Ok::<_, anyhow::Error>(saves_state(&base, &config.paths.data_dir)))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn create_save_checkpoint(
    state: State<'_, Launcher>,
    config: Config,
    label: Option<String>,
) -> Reply<CheckpointOutcome> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply((|| {
            let checkpoint = create_checkpoint(
                &base,
                &config.paths.data_dir,
                "manual",
                label.as_deref().unwrap_or("Manual backup"),
                None,
                None,
            )?;
            let state = saves_state(&base, &config.paths.data_dir);
            Ok(CheckpointOutcome { checkpoint, state })
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn restore_save_checkpoint(state: State<'_, Launcher>, config: Config, id: String) -> Reply<RestoreOutcome> {
    if state.runner.busy() || state.save_editor_detached.load(Ordering::Acquire) {
        return Err("Stop the game or reconnect save writes before restoring saves".into());
    }
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply(restore_checkpoint_core(&base, &config.paths.data_dir, &id))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn export_save_profile(
    state: State<'_, Launcher>,
    config: Config,
    label: Option<String>,
) -> Reply<ExportOutcome> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply(export_profile_core(&base, &config.paths.data_dir, label.as_deref()))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn import_save_profile(
    state: State<'_, Launcher>,
    config: Config,
    source: PathBuf,
) -> Reply<ImportOutcome> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply(import_profile_core(&base, &config.paths.data_dir, &source))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// A known foreign launcher/emulator save or achievement directory detected
/// outside Sub-Box's configured `data_dir` (read-only observation).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignSaveLocation {
    pub id: &'static str,
    pub label: &'static str,
    pub path: PathBuf,
    pub exists: bool,
    pub file_count: u64,
    pub overlaps_data_dir: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveIsolationAudit {
    pub data_dir: PathBuf,
    pub isolated: bool,
    pub summary: String,
    pub findings: Vec<ForeignSaveLocation>,
}

fn norm_for_compare(p: &Path) -> String {
    crate::util::normalize_path(p)
}

pub fn audit_save_isolation_core(data_dir: &Path) -> SaveIsolationAudit {
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming_app = std::env::var_os("APPDATA").map(PathBuf::from);
    let data_norm = norm_for_compare(data_dir);

    let mut candidates: Vec<(&'static str, &'static str, PathBuf)> = Vec::new();
    if let Some(ref local) = local_app {
        candidates.push((
            "darner-achievements",
            "Darner Achievements (foreign)",
            local.join("darner").join("Achievements"),
        ));
        candidates.push((
            "nemesis-launcher",
            "Nemesis Launcher data (foreign)",
            local.join("dev.nemesis.launcher"),
        ));
    }
    if let Some(ref roaming) = roaming_app {
        candidates.push((
            "vodka-roaming",
            "VODKA Launcher data (foreign)",
            roaming.join("app.skuza.vodka"),
        ));
    }

    let mut findings = Vec::new();
    for (id, label, path) in candidates {
        let exists = path.is_dir();
        let file_count = if exists {
            measure_tree(&path).map(|m| m.files).unwrap_or(0)
        } else {
            0
        };
        let cand_norm = norm_for_compare(&path);
        let overlaps_data_dir = !data_norm.is_empty()
            && (data_norm == cand_norm || data_norm.starts_with(&format!("{cand_norm}\\")));
        findings.push(ForeignSaveLocation {
            id,
            label,
            path,
            exists,
            file_count,
            overlaps_data_dir,
        });
    }

    let overlapping = findings.iter().filter(|f| f.overlaps_data_dir).count();
    let present_foreign = findings
        .iter()
        .filter(|f| f.exists && !f.overlaps_data_dir && f.file_count > 0)
        .count();

    let isolated = overlapping == 0;
    let summary = if !isolated {
        format!(
            "Configured Data Directory overlaps {overlapping} foreign launcher location(s). Read-only check; no files were modified."
        )
    } else if present_foreign > 0 {
        format!(
            "Isolated Data Directory. Detected {present_foreign} separate foreign folder(s) with files outside Sub-Box (left untouched)."
        )
    } else {
        "Data Directory is isolated; no overlapping foreign save or achievement folders detected.".to_owned()
    };

    SaveIsolationAudit {
        data_dir: data_dir.to_owned(),
        isolated,
        summary,
        findings,
    }
}

/// Storage layout classification for version-aware save discovery (XSEmu v0.7.9-inspired).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveStorageKind {
    SharedAppData,
    LegacyPackageLocal,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDiscoveryLocation {
    pub kind: SaveStorageKind,
    pub path: PathBuf,
    pub exists: bool,
    pub file_count: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDiscoveryReport {
    pub primary: Option<SaveDiscoveryLocation>,
    pub locations: Vec<SaveDiscoveryLocation>,
    pub note: String,
}

/// Read-only discovery across shared app-data storage (`<data_dir>/7952987A/saves`)
/// and legacy package-local storage (`<runtime_dir>/data/7952987A/saves` or `<runtime_dir>/saves`).
/// Never overwrites, copies, or moves user saves.
pub fn discover_save_locations(data_dir: &Path, runtime_dir: Option<&Path>) -> SaveDiscoveryReport {
    let mut locations = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push_candidate = |kind: SaveStorageKind, path: PathBuf| {
        if path.as_os_str().is_empty() {
            return;
        }
        let norm = norm_for_compare(&path);
        if !seen.insert(norm) {
            return;
        }
        let exists = path.is_dir();
        let file_count = if exists {
            measure_tree(&path).map(|m| m.files).unwrap_or(0)
        } else {
            0
        };
        locations.push(SaveDiscoveryLocation {
            kind,
            path,
            exists,
            file_count,
        });
    };

    if !data_dir.as_os_str().is_empty() {
        push_candidate(SaveStorageKind::SharedAppData, saves_dir_for(data_dir));
    }
    if let Some(root) = runtime_dir {
        push_candidate(
            SaveStorageKind::LegacyPackageLocal,
            root.join("data").join(TITLE).join("saves"),
        );
        push_candidate(SaveStorageKind::LegacyPackageLocal, root.join("saves"));
    }

    let primary = locations
        .iter()
        .find(|loc| loc.kind == SaveStorageKind::SharedAppData && loc.exists && loc.file_count > 0)
        .or_else(|| locations.iter().find(|loc| loc.exists && loc.file_count > 0))
        .or_else(|| locations.iter().find(|loc| loc.kind == SaveStorageKind::SharedAppData))
        .cloned();

    let legacy_with_files = locations
        .iter()
        .filter(|loc| loc.kind == SaveStorageKind::LegacyPackageLocal && loc.exists && loc.file_count > 0)
        .count();
    let shared_exists = locations
        .iter()
        .any(|loc| loc.kind == SaveStorageKind::SharedAppData && loc.exists);

    let note = if legacy_with_files > 0 && shared_exists {
        format!(
            "Shared app-data saves are active; {legacy_with_files} legacy package-local save folder(s) were also detected and left untouched."
        )
    } else if legacy_with_files > 0 {
        format!(
            "Detected {legacy_with_files} legacy package-local save folder(s). Read-only check; no saves were moved or overwritten."
        )
    } else if shared_exists {
        "Using shared app-data save storage; no legacy package-local save folders detected.".to_owned()
    } else {
        "No existing saves found in shared app-data or legacy package-local storage.".to_owned()
    };

    SaveDiscoveryReport {
        primary,
        locations,
        note,
    }
}

/// Read-only save-path isolation audit. Never deletes, moves, or modifies files.
#[tauri::command]
pub fn audit_save_isolation(config: Config) -> Reply<SaveIsolationAudit> {
    reply(Ok(audit_save_isolation_core(&config.paths.data_dir)))
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SandboxSlotStatus {
    pub slot: String,
    pub path: PathBuf,
    pub exists: bool,
    pub file_count: u64,
    pub size_bytes: u64,
    pub last_modified: Option<u64>,
    pub save_editor_available: bool,
    pub save_editor_path: Option<PathBuf>,
    pub detached: bool,
    pub game_running: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxSlotOutcome {
    pub checkpoint: Option<SaveCheckpoint>,
    pub sandbox: SandboxSlotStatus,
    pub state: SaveState,
}

/// Checks whether the save editor is detached manually or automatically because the game is running.
pub fn is_save_editor_detached(detached_flag: &AtomicBool, game_running: bool) -> bool {
    detached_flag.load(Ordering::Acquire) || game_running
}

/// Sets the manual detach flag for the save editor.
pub fn detach_save_editor(detached_flag: &AtomicBool, detached: bool) -> bool {
    detached_flag.store(detached, Ordering::Release);
    detached
}

fn find_save_garage_path() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_owned());
    }
    for root in roots {
        for ancestor in root.ancestors().take(6) {
            for rel in ["workspaces/mod-vault/save-garage", "mod-vault/save-garage", "save-garage"] {
                let candidate = ancestor.join(rel);
                if candidate.is_dir() {
                    return Some(candidate);
                }
            }
        }
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        let known_dir = PathBuf::from(user_profile)
            .join("Documents")
            .join("..sub-box")
            .join("workspaces")
            .join("mod-vault")
            .join("save-garage");
        if known_dir.is_dir() {
            return Some(known_dir);
        }
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let exe = PathBuf::from(local_app_data)
            .join("Programs")
            .join("Save Garage")
            .join("Save Garage.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

#[cfg(windows)]
pub fn is_subzki_running() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq subzki.exe", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .is_some_and(|out| String::from_utf8_lossy(&out.stdout).to_ascii_lowercase().contains("subzki.exe"))
}

#[cfg(not(windows))]
pub fn is_subzki_running() -> bool {
    false
}

fn latest_modified_in_tree(root: &Path) -> Option<u64> {
    if !root.is_dir() {
        return None;
    }
    let mut out = Vec::new();
    collect_files(root, "", &mut out).ok()?;
    out.iter().filter_map(|(_, _, meta)| modified_secs(meta)).max()
}

pub fn sandbox_slot_status_with_flags(
    data_dir: &Path,
    detached: bool,
    game_running: bool,
) -> SandboxSlotStatus {
    let path = if data_dir.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        saves_dir_for(data_dir).join(SANDBOX_SLOT)
    };
    let exists = !path.as_os_str().is_empty() && path.exists();
    let (file_count, size_bytes, last_modified) = if path.is_dir() {
        let measured = measure_tree(&path).unwrap_or_default();
        (measured.files, measured.bytes, latest_modified_in_tree(&path))
    } else if path.is_file() {
        let meta = fs::metadata(&path).ok();
        (
            1,
            meta.as_ref().map_or(0, |m| m.len()),
            meta.as_ref().and_then(modified_secs),
        )
    } else {
        (0, 0, None)
    };
    let save_editor_path = find_save_garage_path();
    SandboxSlotStatus {
        slot: SANDBOX_SLOT.to_owned(),
        path,
        exists,
        file_count,
        size_bytes,
        last_modified,
        save_editor_available: save_editor_path.is_some(),
        save_editor_path,
        detached,
        game_running,
    }
}

/// Reports whether `SARC0014` exists, its file count/size, and last modified timestamp.
pub fn sandbox_slot_status(data_dir: &Path) -> SandboxSlotStatus {
    sandbox_slot_status_with_flags(data_dir, false, is_subzki_running())
}

/// Creates a safe backup checkpoint first and initializes/isolates `SARC0014`
/// without ever touching `SARC0000`–`SARC0013` or `SARC0015`.
pub fn create_sandbox_slot_checkpoint(
    base: &Path,
    data_dir: &Path,
) -> Result<(Option<SaveCheckpoint>, SandboxSlotStatus)> {
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let data = crate::config::writable_dir(data_dir)?;
    let checkpoint = auto_checkpoint(
        base,
        &data,
        "sandbox-pre-create",
        "Before SARC0014 sandbox",
    )?;
    let saves = saves_dir_for(&data);
    fs::create_dir_all(&saves).with_context(|| format!("Creating {}", saves.display()))?;
    let slot_dir = saves.join(SANDBOX_SLOT);
    fs::create_dir_all(&slot_dir).with_context(|| format!("Creating {}", slot_dir.display()))?;
    let marker = slot_dir.join("sandbox.json");
    if !marker.exists() {
        let body = serde_json::json!({
            "slot": SANDBOX_SLOT,
            "isolated": true,
            "createdAt": now_secs(),
            "note": "Sub-Box sandbox slot. SARC0000-SARC0013 and SARC0015 are never modified by sandbox setup."
        });
        let mut bytes = serde_json::to_vec_pretty(&body)?;
        bytes.push(b'\n');
        crate::settings::atomic_write(&marker, &bytes)
            .with_context(|| format!("Writing {}", marker.display()))?;
    }
    Ok((checkpoint, sandbox_slot_status(&data)))
}

fn create_sandbox_slot_checkpoint_guarded(
    base: &Path,
    data_dir: &Path,
    detached_flag: &AtomicBool,
    game_running: bool,
) -> Result<(Option<SaveCheckpoint>, SandboxSlotStatus)> {
    if is_save_editor_detached(detached_flag, game_running) {
        bail!("Save editor is disconnected while playing; save writes are disabled.");
    }
    create_sandbox_slot_checkpoint(base, data_dir)
}

#[tauri::command]
pub async fn sandbox_slot_state(state: State<'_, Launcher>, config: Config) -> Reply<SandboxSlotStatus> {
    let manual_detached = state.save_editor_detached.load(Ordering::Acquire);
    let runner_busy = state.runner.busy();
    tauri::async_runtime::spawn_blocking(move || {
        let game_running = runner_busy || is_subzki_running();
        let detached = manual_detached || game_running;
        reply(Ok::<_, anyhow::Error>(sandbox_slot_status_with_flags(
            &config.paths.data_dir,
            detached,
            game_running,
        )))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn create_sandbox_slot(state: State<'_, Launcher>, config: Config) -> Reply<SandboxSlotOutcome> {
    let base = state.base.clone();
    let detached_flag = state.save_editor_detached.clone();
    let runner_busy = state.runner.busy();
    tauri::async_runtime::spawn_blocking(move || {
        let game_running = runner_busy || is_subzki_running();
        reply((|| {
            let (checkpoint, sandbox) = create_sandbox_slot_checkpoint_guarded(
                &base,
                &config.paths.data_dir,
                &detached_flag,
                game_running,
            )?;
            let state = saves_state(&base, &config.paths.data_dir);
            Ok(SandboxSlotOutcome { checkpoint, sandbox, state })
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn set_save_editor_detached(state: State<'_, Launcher>, detached: bool) -> Reply<bool> {
    let next = detach_save_editor(&state.save_editor_detached, detached);
    reply(Ok(next))
}

#[tauri::command]
pub fn open_save_editor() -> Reply<PathBuf> {
    let Some(path) = find_save_garage_path() else {
        return Err("save-garage not found locally (expected workspaces/mod-vault/save-garage).".into());
    };
    #[cfg(windows)]
    {
        if path.is_file() {
            let _ = std::process::Command::new(&path).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(&path).spawn();
        }
    }
    reply(Ok(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        let data = temp.path().join("data");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(saves_dir_for(&data)).unwrap();
        (temp, base, data)
    }

    fn write_save(data: &Path, slot: &str, body: &[u8]) {
        let path = saves_dir_for(data).join(slot).join("v1").join("save.dat");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn read_save(data: &Path, slot: &str) -> Vec<u8> {
        fs::read(saves_dir_for(data).join(slot).join("v1").join("save.dat")).unwrap()
    }

    #[test]
    fn manual_checkpoint_copies_saves_and_never_touches_originals() {
        let (_temp, base, data) = setup();
        write_save(&data, "SARC0001~slot", b"progress-1");
        let before = read_save(&data, "SARC0001~slot");
        let checkpoint = create_checkpoint(&base, &data, "manual", "  My backup  ", None, None).unwrap();
        assert_eq!(checkpoint.label, "My backup");
        assert_eq!(checkpoint.kind, "manual");
        assert_eq!(checkpoint.files, 1);
        assert_eq!(checkpoint.bytes, before.len() as u64);
        assert_eq!(checkpoint.slots, 1);
        assert!(checkpoint.id.ends_with("-my-backup"));
        assert!(base.join(CHECKPOINTS_DIR).join(&checkpoint.id).join(&META_FILE).is_file());
        assert_eq!(
            fs::read(base.join(CHECKPOINTS_DIR).join(&checkpoint.id).join("saves").join("SARC0001~slot").join("v1").join("save.dat")).unwrap(),
            before
        );
        assert_eq!(read_save(&data, "SARC0001~slot"), before, "originals stay in place");

        // State lists current saves, checkpoints and paths.
        let state = saves_state(&base, &data);
        assert!(state.saves_exists);
        assert_eq!(state.current_files, 1);
        assert_eq!(state.current_bytes, before.len() as u64);
        assert_eq!(state.current_slots, 1);
        assert_eq!(state.checkpoints.len(), 1);
        assert_eq!(state.checkpoints[0].id, checkpoint.id);
        assert!(state.warnings.is_empty(), "{:?}", state.warnings);

        // Empty saves folder refuses manual checkpoint.
        let empty_temp = tempfile::tempdir().unwrap();
        let empty_data = empty_temp.path().join("data");
        fs::create_dir_all(saves_dir_for(&empty_data)).unwrap();
        let error = create_checkpoint(empty_temp.path(), &empty_data, "manual", "x", None, None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("No save files"), "{error}");
    }

    #[test]
    fn auto_checkpoint_skips_when_save_tree_unchanged_and_repeats_after_change() {
        let (_temp, base, data) = setup();
        write_save(&data, "SARC0001~a", b"one");
        let first = auto_checkpoint(&base, &data, "auto-play", "Before Play").unwrap().unwrap();
        assert_eq!(first.kind, "auto-play");
        // Unchanged saves -> skipped (same signature as latest auto-play).
        assert!(auto_checkpoint(&base, &data, "auto-play", "Before Play").unwrap().is_none());
        // A different auto kind still records.
        let build = auto_checkpoint(&base, &data, "auto-build-switch", "Before activating X").unwrap().unwrap();
        assert_eq!(build.kind, "auto-build-switch");
        // Manual checkpoint does not suppress auto dedupe.
        // Changing saves invalidates the signature.
        write_save(&data, "SARC0001~a", b"two-changed");
        let second = auto_checkpoint(&base, &data, "auto-play", "Before Play").unwrap().unwrap();
        assert_ne!(second.id, first.id);
        // Missing saves/data dir are skipped without error.
        let other_data = base.join("unused-data");
        assert!(auto_checkpoint(&base, &other_data, "auto-play", "Before Play").unwrap().is_none());
        assert!(auto_checkpoint(&base, Path::new(""), "auto-play", "Before Play").unwrap().is_none());
        let state = saves_state(&base, &data);
        assert_eq!(state.checkpoints.len(), 3);
    }

    #[test]
    fn restore_backs_up_current_saves_and_is_reversible() {
        let (_temp, base, data) = setup();
        write_save(&data, "SARC0001~slot", b"version-1");
        let cp1 = create_checkpoint(&base, &data, "manual", "V1", None, None).unwrap();
        fs::write(saves_dir_for(&data).join("SARC0001~slot").join("v1").join("save.dat"), b"version-2").unwrap();

        // Restore V1: current V2 is pre-restore checkpointed and moved aside.
        let outcome = restore_checkpoint_core(&base, &data, &cp1.id).unwrap();
        assert_eq!(read_save(&data, "SARC0001~slot"), b"version-1");
        let pre_id = outcome.pre_restore_checkpoint_id.expect("pre-restore checkpoint");
        let backup_dir = outcome.previous_saves_backup.expect("moved-aside backup dir");
        assert!(backup_dir.is_dir());
        assert_eq!(fs::read(backup_dir.join("SARC0001~slot").join("v1").join("save.dat")).unwrap(), b"version-2");
        assert_eq!(outcome.state.checkpoints.len(), 2);

        // Restoring the pre-restore checkpoint brings V2 back (reversible).
        let back = restore_checkpoint_core(&base, &data, &pre_id).unwrap();
        assert_eq!(read_save(&data, "SARC0001~slot"), b"version-2");
        assert!(back.pre_restore_checkpoint_id.is_some());
        // Unknown and traversal ids are refused.
        assert!(restore_checkpoint_core(&base, &data, "nope").is_err());
        assert!(restore_checkpoint_core(&base, &data, r"..\profile").is_err());

        // Restoring into a fresh data dir without saves works without a pre-restore checkpoint.
        let new_data = base.join("new-data");
        fs::create_dir_all(&new_data).unwrap();
        let fresh = restore_checkpoint_core(&base, &new_data, &cp1.id).unwrap();
        assert!(fresh.pre_restore_checkpoint_id.is_none());
        assert_eq!(read_save(&new_data, "SARC0001~slot"), b"version-1");
    }

    #[test]
    fn export_and_import_save_profile_round_trip() {
        let (temp, base, data) = setup();
        write_save(&data, "SARC0001~slot", b"exported-progress");
        fs::write(saves_dir_for(&data).join("meta.txt"), b"note").unwrap();
        let exported = export_profile_core(&base, &data, Some("Nightly profile")).unwrap();
        assert!(exported.path.is_file());
        assert_eq!(exported.files, 2);
        assert_eq!(exported.sha256.len(), 64);
        assert_eq!(exported.state.exports.len(), 1);
        assert_eq!(exported.state.exports[0].name, exported.path.file_name().unwrap().to_string_lossy());

        // Verify archive layout: manifest.json + 7952987A/saves/...
        let file = File::open(&exported.path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_owned()).collect();
        assert!(names.contains(&"manifest.json".to_owned()));
        assert!(names.contains(&"7952987A/saves/SARC0001~slot/v1/save.dat".to_owned()));
        assert!(names.contains(&"7952987A/saves/meta.txt".to_owned()));

        // Import into another launcher base/data dir; live saves untouched until restore.
        let other_base = temp.path().join("other-profile");
        let other_data = temp.path().join("other-data");
        fs::create_dir_all(&other_base).unwrap();
        fs::create_dir_all(saves_dir_for(&other_data)).unwrap();
        fs::write(saves_dir_for(&other_data).join("existing.txt"), b"current").unwrap();
        let imported = import_profile_core(&other_base, &other_data, &exported.path).unwrap();
        assert_eq!(imported.checkpoint.kind, "imported");
        assert_eq!(imported.checkpoint.label, "Nightly profile");
        assert_eq!(imported.checkpoint.files, 2);
        assert_eq!(imported.archive_sha256, exported.sha256);
        assert!(imported.checkpoint.id.ends_with("-nightly-profile"));
        assert!(saves_dir_for(&other_data).join("existing.txt").is_file(), "import must not touch live saves");
        let restore = restore_checkpoint_core(&other_base, &other_data, &imported.checkpoint.id).unwrap();
        assert_eq!(restore.files, 2);
        assert_eq!(
            fs::read(saves_dir_for(&other_data).join("SARC0001~slot").join("v1").join("save.dat")).unwrap(),
            b"exported-progress"
        );
        assert!(restore.pre_restore_checkpoint_id.is_some());
    }

    #[test]
    fn import_rejects_traversal_symlinks_and_bad_manifest() {
        let (temp, base, data) = setup();
        let make_zip = |name: &str, entries: &[(&str, &[u8])]| {
            let path = temp.path().join(name);
            let file = File::create(&path).unwrap();
            let mut zip = ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            for (entry_name, body) in entries {
                zip.start_file(*entry_name, options).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
            path
        };
        let manifest = serde_json::to_vec(&SaveProfileManifest {
            format: PROFILE_FORMAT.into(),
            version: 1,
            created_at: 1,
            label: "evil".into(),
            title: TITLE.into(),
            files: 1,
            bytes: 1,
        })
        .unwrap();
        let traversal = make_zip(
            "traversal.zip",
            &[("manifest.json", &manifest), ("../escape.txt", b"x")],
        );
        let error = import_profile_core(&base, &data, &traversal).unwrap_err().to_string();
        assert!(error.contains("unsafe path"), "{error}");
        assert!(!temp.path().join("escape.txt").exists());

        let unexpected = make_zip("unexpected.zip", &[("manifest.json", &manifest), ("7952987A/other.txt", b"x")]);
        assert!(import_profile_core(&base, &data, &unexpected).unwrap_err().to_string().contains("Unexpected file"));

        let wrong_format = make_zip(
            "wrong-format.zip",
            &[("manifest.json", br#"{"format":"other","version":1,"createdAt":1,"label":"x","title":"7952987A","files":1,"bytes":1}"#), ("7952987A/saves/a", b"x")],
        );
        assert!(import_profile_core(&base, &data, &wrong_format).unwrap_err().to_string().contains("Not a Sub-Box save profile"));

        let mismatch = make_zip(
            "mismatch.zip",
            &[("manifest.json", &manifest), ("7952987A/saves/a", b"longer-than-one")],
        );
        let error = import_profile_core(&base, &data, &mismatch).unwrap_err().to_string();
        assert!(error.contains("do not match its manifest"), "{error}");

        // No checkpoint leftovers from failed imports.
        let state = saves_state(&base, &data);
        assert!(state.checkpoints.is_empty());
        assert!(!base.join(CHECKPOINTS_DIR).exists() || fs::read_dir(base.join(CHECKPOINTS_DIR)).unwrap().count() == 0);
    }

    #[test]
    fn checkpoint_symlink_refused_and_corrupt_metadata_reported() {
        let (_temp, base, data) = setup();
        write_save(&data, "SARC0001~slot", b"ok");
        // Corrupt metadata dir is reported, not fatal.
        let broken = checkpoints_root(&base).join("broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join(META_FILE), b"not json").unwrap();
        let state = saves_state(&base, &data);
        assert_eq!(state.checkpoints.len(), 0);
        assert!(state.warnings.iter().any(|w| w.contains("unreadable")), "{:?}", state.warnings);
        // Missing data dir warning.
        let state = saves_state(&base, Path::new(""));
        assert!(state.warnings.iter().any(|w| w.contains("Data Directory is not set")));
    }

    #[test]
    fn discover_save_locations_reports_shared_and_legacy_read_only() {
        let (temp, _base, data) = setup();
        let runtime = temp.path().join("runtime");
        let legacy = runtime.join("data").join(TITLE).join("saves");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("legacy.dat"), b"old").unwrap();

        let report = discover_save_locations(&data, Some(&runtime));
        assert_eq!(report.locations.len(), 3);
        assert!(report.note.contains("legacy package-local"), "{}", report.note);
        assert_eq!(
            report.primary.as_ref().map(|p| p.kind),
            Some(SaveStorageKind::LegacyPackageLocal)
        );
        assert!(legacy.join("legacy.dat").is_file(), "discovery must not move legacy saves");

        write_save(&data, "SARC0001~slot", b"shared");
        let report_both = discover_save_locations(&data, Some(&runtime));
        assert_eq!(
            report_both.primary.as_ref().map(|p| p.kind),
            Some(SaveStorageKind::SharedAppData)
        );
        assert!(legacy.join("legacy.dat").is_file(), "discovery must not overwrite or remove legacy saves");
    }

    #[test]
    fn sandbox_slot_status_reports_missing_and_present() {
        let (_temp, _base, data) = setup();
        let missing = sandbox_slot_status_with_flags(&data, false, false);
        assert_eq!(missing.slot, SANDBOX_SLOT);
        assert!(!missing.exists);
        assert_eq!(missing.file_count, 0);
        assert_eq!(missing.size_bytes, 0);
        assert!(missing.last_modified.is_none());

        write_save(&data, SANDBOX_SLOT, b"sandbox-bytes");
        let present = sandbox_slot_status_with_flags(&data, false, false);
        assert!(present.exists);
        assert_eq!(present.file_count, 1);
        assert_eq!(present.size_bytes, 13);
        assert!(present.last_modified.is_some());
    }

    #[test]
    fn create_sandbox_slot_never_modifies_other_slots() {
        let (_temp, base, data) = setup();
        let mut protected: Vec<(String, Vec<u8>)> = Vec::new();
        for idx in 0..=15 {
            if idx == 14 {
                continue;
            }
            let slot = format!("SARC{idx:04}");
            let body = format!("protected-data-{idx}").into_bytes();
            write_save(&data, &slot, &body);
            protected.push((slot, body));
        }

        let (checkpoint, sandbox) = create_sandbox_slot_checkpoint(&base, &data).unwrap();
        assert!(checkpoint.is_some(), "expected a pre-create safety checkpoint");
        assert!(sandbox.exists);
        assert_eq!(sandbox.slot, "SARC0014");
        assert!(saves_dir_for(&data).join("SARC0014").join("sandbox.json").is_file());

        for (slot, expected) in &protected {
            assert_eq!(
                &read_save(&data, slot),
                expected,
                "protected slot {slot} must never be modified"
            );
        }
    }

    #[test]
    fn detach_blocks_save_editor_writes_while_active() {
        let (_temp, base, data) = setup();
        let flag = AtomicBool::new(false);
        assert!(!is_save_editor_detached(&flag, false));

        detach_save_editor(&flag, true);
        assert!(is_save_editor_detached(&flag, false));
        let err = create_sandbox_slot_checkpoint_guarded(&base, &data, &flag, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("disconnected"), "{err}");
        assert!(!saves_dir_for(&data).join(SANDBOX_SLOT).exists());

        detach_save_editor(&flag, false);
        assert!(is_save_editor_detached(&flag, true), "running game must auto-detach");
        let err_running = create_sandbox_slot_checkpoint_guarded(&base, &data, &flag, true)
            .unwrap_err()
            .to_string();
        assert!(err_running.contains("disconnected"), "{err_running}");
    }
}
