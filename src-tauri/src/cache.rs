//! Shader and cache management (brief section 07).
//!
//! Layout is taken from the Subzki runtime source (read-only inspection of
//! `staging/team/worker-subzki/subzki/`):
//! - `<cache>/shaders/` — content-addressed shader translations
//!   (`crates/larp-pipeline/src/cache.rs`, `larp-core/src/config.rs`,
//!   `apps/larp/src/run.rs:48`).
//! - `<cache>/pipelines/` — compiled host pipeline blobs under `blobs/`
//!   (or `blobs-<host>` / `blobs-pix`), the warm manifest
//!   `warm-manifest-v2-<identity>.bin` (legacy `warm-manifest-v1*.bin` kept
//!   untouched by the runtime), and pipeline lists `created-pipelines.bin`,
//!   `created-shaders.bin`, `quad-pipelines.txt`, `drawn-pipelines.txt`
//!   (`crates/larp-gpu/src/pipeline/{blobs,manifest,created}.rs`).
//! - `<cache>/dstorage/` and `<cache>/images/` derived caches
//!   (`apps/larp/src/run.rs:47,52`).
//!
//! Manifest validation follows the format documented in
//! `crates/larp-gpu/src/pipeline/manifest.rs`: 8-byte magic `VICMAN02`,
//! 32-byte identity (its hex is the file suffix), 32-byte records with
//! strictly increasing 16-byte keys, and a trailing 32-byte BLAKE3 digest of
//! everything before it. Pipeline blob payload hashes are not scanned (only
//! counted/sized), which is stated in the UI. Nothing is ever deleted
//! automatically; clearing requires an explicit confirmed request and only
//! touches selected categories.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;

use crate::{Launcher, Reply, config::Config, reply};

const CACHE_STATE_FILE: &str = "cache-state.json";
const SHADERS_DIR: &str = "shaders";
const PIPELINES_DIR: &str = "pipelines";
const DSTORAGE_DIR: &str = "dstorage";
const IMAGES_DIR: &str = "images";

const MANIFEST_V2_PREFIX: &str = "warm-manifest-v2-";
const MANIFEST_V2_MAGIC: &[u8; 8] = b"VICMAN02";
const MANIFEST_IDENTITY: usize = 32;
const MANIFEST_HEADER: usize = MANIFEST_V2_MAGIC.len() + MANIFEST_IDENTITY;
const MANIFEST_RECORD: usize = 32;
const MANIFEST_DIGEST: usize = 32;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

const PIPELINE_INDEX_FILES: &[(&str, Option<&[u8; 8]>)] = &[
    ("created-pipelines.bin", Some(b"VICPSOS1")),
    ("created-shaders.bin", Some(b"VICPSHD1")),
    ("quad-pipelines.txt", None),
    ("drawn-pipelines.txt", None),
];

const CLEARABLE_CATEGORIES: &[&str] = &[
    "shader-translations",
    "pipeline-blobs",
    "warm-manifests",
    "pipeline-index",
    "dstorage",
    "images",
];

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

fn normalize_path(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let text = absolute.to_string_lossy().replace('/', "\\");
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_ascii_lowercase()
}

fn same_path(a: &Path, b: &Path) -> bool {
    !a.as_os_str().is_empty() && normalize_path(a) == normalize_path(b)
}

fn sha256_file(path: &Path, limit: u64) -> Result<String> {
    crate::util::sha256_file_limited(path, limit)
}

#[derive(Clone, Debug, Default)]
struct TreeStats {
    files: u64,
    dirs: u64,
    bytes: u64,
    newest: Option<u64>,
    oldest: Option<u64>,
    temps: Vec<PathBuf>,
}

impl TreeStats {
    fn add(&mut self, other: &TreeStats) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.bytes += other.bytes;
        self.newest = self.newest.max(other.newest);
        self.oldest = match (self.oldest, other.oldest) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        for temp in &other.temps {
            if self.temps.len() < 50 {
                self.temps.push(temp.clone());
            }
        }
    }

    fn note_time(&mut self, stamp: Option<u64>) {
        if let Some(stamp) = stamp {
            self.newest = Some(self.newest.map_or(stamp, |v| v.max(stamp)));
            self.oldest = Some(self.oldest.map_or(stamp, |v| v.min(stamp)));
        }
    }
}

fn is_temp_name(name: &str) -> bool {
    name.ends_with(".tmp") || name.starts_with(".tmp-")
}

/// Recursively measures `path` without following symbolic links or junctions.
fn scan_tree(path: &Path) -> TreeStats {
    let mut stats = TreeStats::default();
    let Ok(meta) = fs::symlink_metadata(path) else {
        return stats;
    };
    if meta.file_type().is_symlink() {
        stats.files = 1;
        stats.bytes = meta.len();
        stats.note_time(modified_secs(&meta));
        return stats;
    }
    if meta.is_file() {
        stats.files = 1;
        stats.bytes = meta.len();
        stats.note_time(modified_secs(&meta));
        if path.file_name().and_then(|n| n.to_str()).is_some_and(is_temp_name) && stats.temps.len() < 50 {
            stats.temps.push(path.to_owned());
        }
        return stats;
    }
    if meta.is_dir() {
        stats.dirs = 1;
        let Ok(entries) = fs::read_dir(path) else {
            return stats;
        };
        for entry in entries.flatten() {
            stats.add(&scan_tree(&entry.path()));
        }
    }
    stats
}

fn scan_files(paths: &[PathBuf]) -> TreeStats {
    let mut stats = TreeStats::default();
    for path in paths {
        if let Ok(meta) = fs::symlink_metadata(path)
            && meta.is_file()
        {
            stats.files += 1;
            stats.bytes += meta.len();
            stats.note_time(modified_secs(&meta));
            if path.file_name().and_then(|n| n.to_str()).is_some_and(is_temp_name) && stats.temps.len() < 50 {
                stats.temps.push(path.clone());
            }
        }
    }
    stats
}

fn dir_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

pub fn cache_dir(config: &Config) -> PathBuf {
    config.paths.cache_dir.clone()
}

fn pipeline_dirs(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut blobs = Vec::new();
    let mut loose = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return (blobs, loose);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && (name == "blobs" || name.starts_with("blobs-")) {
            blobs.push(path);
        } else if is_dir {
            loose.push(path);
        }
    }
    (blobs, loose)
}

fn pipeline_files(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let mut manifests = Vec::new();
    let mut legacy = Vec::new();
    let mut index = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return (manifests, legacy, index);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        if name.starts_with(MANIFEST_V2_PREFIX) {
            manifests.push(path);
        } else if name.starts_with("warm-manifest-v1") {
            legacy.push(path);
        } else if PIPELINE_INDEX_FILES.iter().any(|(file, _)| *file == name) {
            index.push(path);
        }
    }
    manifests.sort();
    legacy.sort();
    index.sort();
    (manifests, legacy, index)
}

fn list_manifest_candidates(pipelines_root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(pipelines_root) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("warm-manifest-") && entry.file_type().is_ok_and(|t| t.is_file()) {
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub entries: Option<u64>,
    /// "ok", "empty", "truncated", "bad-size", "bad-magic", "identity-mismatch",
    /// "digest-mismatch", "unsorted-keys", "unreadable" or "legacy-v1".
    pub state: String,
    pub modified: Option<u64>,
}

/// Validates a `warm-manifest-v2-<identity>.bin` against the format in
/// `crates/larp-gpu/src/pipeline/manifest.rs` (`decode`).
pub fn validate_manifest_bytes(file_name: &str, bytes: &[u8]) -> (Option<u64>, String) {
    if !file_name.starts_with(MANIFEST_V2_PREFIX) || !file_name.ends_with(".bin") {
        return (None, "truncated".into());
    }
    let hex = &file_name[MANIFEST_V2_PREFIX.len()..file_name.len() - 4];
    if hex.len() != MANIFEST_IDENTITY * 2 || !hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return (None, "identity-mismatch".into());
    }
    if bytes.len() < MANIFEST_HEADER + MANIFEST_DIGEST || (bytes.len() - MANIFEST_HEADER - MANIFEST_DIGEST) % MANIFEST_RECORD != 0 {
        return (None, "truncated".into());
    }
    if &bytes[..MANIFEST_V2_MAGIC.len()] != MANIFEST_V2_MAGIC {
        return (None, "bad-magic".into());
    }
    let identity = &bytes[MANIFEST_V2_MAGIC.len()..MANIFEST_HEADER];
    let identity_hex: String = identity.iter().map(|b| format!("{b:02x}")).collect();
    if identity_hex != hex {
        return (None, "identity-mismatch".into());
    }
    let body = &bytes[..bytes.len() - MANIFEST_DIGEST];
    let digest = &bytes[bytes.len() - MANIFEST_DIGEST..];
    if blake3::hash(body).as_bytes() != digest {
        return (None, "digest-mismatch".into());
    }
    let records = &body[MANIFEST_HEADER..];
    let mut previous: Option<&[u8]> = None;
    for record in records.chunks_exact(MANIFEST_RECORD) {
        let key = &record[..16];
        if previous.is_some_and(|last| last >= key) {
            return (None, "unsorted-keys".into());
        }
        previous = Some(key);
    }
    let entries = (records.len() / MANIFEST_RECORD) as u64;
    if entries == 0 { (Some(0), "empty".into()) } else { (Some(entries), "ok".into()) }
}

fn inspect_manifest(path: &Path) -> ManifestInfo {
    let meta = fs::symlink_metadata(path).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta.as_ref().and_then(modified_secs);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    let (entries, state) = if size > MAX_MANIFEST_BYTES {
        (None, "bad-size".into())
    } else if file_name.starts_with("warm-manifest-v1") {
        (None, "legacy-v1".into())
    } else {
        match fs::read(path) {
            Ok(bytes) => validate_manifest_bytes(&file_name, &bytes),
            Err(_) => (None, "unreadable".into()),
        }
    };
    ManifestInfo {
        path: path.to_owned(),
        file_name,
        size_bytes: size,
        entries,
        state,
        modified,
    }
}

fn inspect_index_file(path: &Path, expected_tag: Option<&[u8; 8]>) -> PipelineIndexInfo {
    let meta = fs::symlink_metadata(path).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    let tag_ok = expected_tag.map(|tag| {
        let Ok(mut file) = File::open(path) else {
            return false;
        };
        let mut head = [0u8; 8];
        file.read_exact(&mut head).is_ok_and(|_| &head == tag)
    });
    PipelineIndexInfo {
        path: path.to_owned(),
        file_name,
        size_bytes: size,
        tag_ok,
        modified: meta.as_ref().and_then(modified_secs),
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineIndexInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    /// Header tag match for the binary lists (`created-*`); `None` for text lists.
    pub tag_ok: Option<bool>,
    pub modified: Option<u64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub paths: Vec<PathBuf>,
    pub exists: bool,
    pub clearable: bool,
    pub size_bytes: u64,
    pub files: u64,
    pub newest: Option<u64>,
    pub oldest: Option<u64>,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CacheAssociation {
    pub exe_sha256: String,
    pub launcher_fingerprint: String,
    pub runtime_exe: PathBuf,
    pub build_id: Option<String>,
    pub build_name: Option<String>,
    pub shader_replace_fingerprint: Option<String>,
    pub d3d12core_sha256: Option<String>,
    pub stamped_at: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct CacheState {
    associations: BTreeMap<String, CacheAssociation>,
}

fn state_path(base: &Path) -> PathBuf {
    base.join(CACHE_STATE_FILE)
}

fn load_state(base: &Path) -> Result<Option<CacheState>> {
    match fs::read(state_path(base)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes).context("Reading cache-state.json")?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("Opening cache-state.json"),
    }
}

fn save_state(base: &Path, state: &CacheState) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(state)?;
    bytes.push(b'\n');
    crate::settings::atomic_write(&state_path(base), &bytes)
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CacheIdentity {
    pub runtime_exe: PathBuf,
    pub runtime_present: bool,
    pub exe_sha256: Option<String>,
    pub build_id: Option<String>,
    pub build_name: Option<String>,
    pub shader_replace_dir: Option<PathBuf>,
    pub shader_replace_fingerprint: Option<String>,
    pub d3d12core_sha256: Option<String>,
    pub launcher_fingerprint: Option<String>,
    pub fingerprint_note: String,
}

fn hash_file_into(hasher: &mut Sha256, path: &Path, rel: &str) -> Result<()> {
    let mut file = File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    let mut buffer = [0u8; 64 * 1024];
    hasher.update(rel.as_bytes());
    hasher.update([0u8]);
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    hasher.update([b'\n']);
    Ok(())
}

fn collect_files(dir: &Path, rel_prefix: &str, out: &mut Vec<(String, PathBuf)>, limit: usize) -> Result<()> {
    ensure!(out.len() < limit, "Too many files to fingerprint in {}", dir.display());
    for entry in fs::read_dir(dir).with_context(|| format!("Reading {}", dir.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let rel = if rel_prefix.is_empty() { name } else { format!("{rel_prefix}/{name}") };
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(&path, &rel, out, limit)?;
        } else if meta.is_file() {
            out.push((rel, path));
        }
    }
    Ok(())
}

/// Content fingerprint of a `shader-replace` folder (launcher-side; the runtime
/// also hashes replacements into its own internal manifest identity).
pub fn fingerprint_dir(dir: &Path) -> Result<String> {
    let mut files = Vec::new();
    collect_files(dir, "", &mut files, 20_000)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    hasher.update(b"subbox-dir-fingerprint-v1\0");
    for (rel, path) in files {
        hash_file_into(&mut hasher, &path, &rel)?;
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn resolve_shader_replace_dir(config: &Config, runtime_root: &Path) -> Option<PathBuf> {
    crate::util::resolve_shader_replace_dir(config, runtime_root)
}

pub fn compute_cache_identity(base: &Path, config: &Config) -> CacheIdentity {
    let exe = config.paths.larp_exe.clone();
    let runtime_present = exe.is_file();
    let root = exe.parent().map(Path::to_owned).unwrap_or_default();
    let exe_sha = if runtime_present {
        sha256_file(&exe, 2 * 1024 * 1024 * 1024).ok()
    } else {
        None
    };
    let registry = crate::builds::load_registry(base).ok();
    let build = registry.as_ref().and_then(|registry| {
        registry
            .builds
            .iter()
            .find(|build| same_path(&build.exe_path, &exe))
            .map(|build| (build.id.clone(), build.name.clone()))
    });
    let shader_replace_dir = runtime_present
        .then(|| resolve_shader_replace_dir(config, &root))
        .flatten();
    let shader_replace_fingerprint = shader_replace_dir.as_deref().and_then(|dir| fingerprint_dir(dir).ok());
    let d3d12core_sha256 = if runtime_present {
        let core = root.join("D3D12Core.dll");
        core.is_file().then(|| sha256_file(&core, 2 * 1024 * 1024 * 1024).ok()).flatten()
    } else {
        None
    };
    let launcher_fingerprint = exe_sha.as_ref().map(|exe_sha| {
        let mut hasher = Sha256::new();
        hasher.update(b"subbox-launcher-cache-v1\0");
        hasher.update(exe_sha.as_bytes());
        hasher.update([0u8]);
        hasher.update(shader_replace_fingerprint.as_deref().unwrap_or("-").as_bytes());
        hasher.update([0u8]);
        hasher.update(d3d12core_sha256.as_deref().unwrap_or("-").as_bytes());
        format!("{:x}", hasher.finalize())
    });
    CacheIdentity {
        runtime_exe: exe,
        runtime_present,
        exe_sha256: exe_sha,
        build_id: build.as_ref().map(|(id, _)| id.clone()).or_else(|| {
            // Unregistered runtime still gets the same id convention as builds.
            None
        }),
        build_name: build.map(|(_, name)| name),
        shader_replace_dir,
        shader_replace_fingerprint,
        d3d12core_sha256,
        launcher_fingerprint,
        fingerprint_note: "Launcher-side identity: runtime executable SHA-256 + shader-replace folder content fingerprint + D3D12Core.dll SHA-256 when present. It is not the runtime's internal BLAKE3 warm-manifest identity, which Sub-Box cannot derive.".into(),
    }
}

/// Stamps the configured cache directory with the active runtime identity.
/// Called when Play or Prepare Shaders starts; best-effort.
pub fn stamp_runtime_association(base: &Path, config: &Config) -> Result<Option<CacheAssociation>> {
    if config.paths.cache_dir.as_os_str().is_empty() {
        return Ok(None);
    }
    let identity = compute_cache_identity(base, config);
    let (Some(exe_sha), Some(launcher_fingerprint)) = (identity.exe_sha256.clone(), identity.launcher_fingerprint.clone()) else {
        return Ok(None);
    };
    let association = CacheAssociation {
        exe_sha256: exe_sha,
        launcher_fingerprint,
        runtime_exe: identity.runtime_exe.clone(),
        build_id: identity.build_id.clone(),
        build_name: identity.build_name.clone(),
        shader_replace_fingerprint: identity.shader_replace_fingerprint.clone(),
        d3d12core_sha256: identity.d3d12core_sha256.clone(),
        stamped_at: now_secs(),
    };
    let mut state = load_state(base).ok().flatten().unwrap_or_default();
    state
        .associations
        .insert(normalize_path(&config.paths.cache_dir), association.clone());
    save_state(base, &state)?;
    Ok(Some(association))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheInventory {
    pub cache_dir: PathBuf,
    pub cache_dir_exists: bool,
    pub total_size_bytes: u64,
    pub total_files: u64,
    pub newest: Option<u64>,
    pub oldest: Option<u64>,
    pub categories: Vec<CategoryInfo>,
    pub manifests: Vec<ManifestInfo>,
    pub legacy_manifests: Vec<ManifestInfo>,
    pub pipeline_index: Vec<PipelineIndexInfo>,
    pub temp_files: Vec<PathBuf>,
    /// "ready", "partial", "interrupted" or "missing".
    pub readiness: String,
    pub readiness_detail: String,
    pub identity: CacheIdentity,
    pub association: Option<CacheAssociation>,
    /// "match", "mismatch", "none" or "identity-unavailable".
    pub association_status: String,
    pub warnings: Vec<String>,
}

fn category_from_stats(
    id: &str,
    label: &str,
    description: &str,
    paths: Vec<PathBuf>,
    exists: bool,
    clearable: bool,
    stats: &TreeStats,
    detail: String,
) -> CategoryInfo {
    CategoryInfo {
        id: id.to_owned(),
        label: label.to_owned(),
        description: description.to_owned(),
        paths,
        exists,
        clearable,
        size_bytes: stats.bytes,
        files: stats.files,
        newest: stats.newest,
        oldest: stats.oldest,
        detail,
    }
}

/// Builds the cache inventory for the configured cache directory. Read-only.
pub fn cache_inventory(base: &Path, config: &Config) -> Result<CacheInventory> {
    let cache_dir = cache_dir(config);
    let cache_dir_exists = !cache_dir.as_os_str().is_empty() && dir_exists(&cache_dir);
    let identity = compute_cache_identity(base, config);
    let mut warnings: Vec<String> = Vec::new();
    let mut categories: Vec<CategoryInfo> = Vec::new();
    let mut total = TreeStats::default();
    let mut manifests: Vec<ManifestInfo> = Vec::new();
    let mut legacy_manifests: Vec<ManifestInfo> = Vec::new();
    let mut pipeline_index: Vec<PipelineIndexInfo> = Vec::new();

    if cache_dir_exists {
        // shader-translations
        let shaders = cache_dir.join(SHADERS_DIR);
        let stats = if dir_exists(&shaders) { scan_tree(&shaders) } else { TreeStats::default() };
        total.add(&stats);
        categories.push(category_from_stats(
            "shader-translations",
            "Shader translations",
            "Content-addressed translated shaders (shaders/<2-hex>/<rest>). The runtime keys entries by container content and translator identity, so entries from another build are ignored rather than served.",
            vec![shaders.join("")],
            stats.files > 0 || stats.dirs > 0,
            true,
            &stats,
            if stats.files > 0 { "Derived cache; safe to clear. Recompiled/translated on next Play or Prepare Shaders.".into() } else { "No shader translation entries found.".into() },
        ));

        // pipelines
        let pipelines = cache_dir.join(PIPELINES_DIR);
        let (blob_dirs, loose_dirs) = pipeline_dirs(&pipelines);
        let (_, _, index_files) = pipeline_files(&pipelines);
        let mut blob_stats = TreeStats::default();
        for dir in &blob_dirs {
            blob_stats.add(&scan_tree(dir));
        }
        total.add(&blob_stats);
        categories.push(category_from_stats(
            "pipeline-blobs",
            "Compiled pipeline blobs",
            "Compiled host pipeline entries under pipelines/blobs*/ (VICBLOB1 files; blob payload hashes are not verified during scan).",
            blob_dirs.clone(),
            !blob_dirs.is_empty(),
            true,
            &blob_stats,
            if blob_stats.files > 0 { "Derived compiled pipelines; clearing removes blobs but keeps warm manifests and pipeline lists.".into() } else { "No compiled pipeline blobs found.".into() },
        ));

        let manifest_candidates = list_manifest_candidates(&pipelines);
        for path in manifest_candidates {
            let info = inspect_manifest(&path);
            if info.state == "legacy-v1" {
                legacy_manifests.push(info);
            } else {
                manifests.push(info);
            }
        }
        let mut manifest_paths: Vec<PathBuf> = manifests.iter().map(|m| m.path.clone()).collect();
        manifest_paths.extend(legacy_manifests.iter().map(|m| m.path.clone()));
        let manifest_stats = scan_files(&manifest_paths);
        let manifest_temp_count = manifest_paths
            .iter()
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_temp_name))
            .count();
        total.add(&manifest_stats);
        categories.push(category_from_stats(
            "warm-manifests",
            "Warm manifests",
            "pipeline/warm-manifest-v2-<identity>.bin (BLAKE3-verified header, records and digest), legacy v1 files and leftover manifest temp files. Missing or damaged manifests are rebuilt by the runtime from pipeline descriptions.",
            vec![pipelines.join("warm-manifest-*")],
            !manifest_paths.is_empty(),
            true,
            &manifest_stats,
            if manifest_paths.is_empty() {
                "No warm manifest files found.".into()
            } else {
                format!("{} v2 manifest file(s), {} legacy v1 file(s), {} temp file(s).", manifests.len(), legacy_manifests.len(), manifest_temp_count)
            },
        ));

        let index_infos: Vec<PipelineIndexInfo> = index_files
            .iter()
            .map(|path| {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let tag = PIPELINE_INDEX_FILES.iter().find(|(file, _)| *file == name).and_then(|(_, tag)| *tag);
                inspect_index_file(path, tag)
            })
            .collect();
        let index_paths: Vec<PathBuf> = index_infos.iter().map(|f| f.path.clone()).collect();
        let index_stats = scan_files(&index_paths);
        total.add(&index_stats);
        pipeline_index = index_infos;
        categories.push(category_from_stats(
            "pipeline-index",
            "Pipeline lists",
            "created-pipelines.bin (VICPSOS1), created-shaders.bin (VICPSHD1), quad-pipelines.txt and drawn-pipelines.txt; only header tags are checked here.",
            vec![pipelines.join("created-pipelines.bin")],
            !pipeline_index.is_empty(),
            true,
            &index_stats,
            if pipeline_index.is_empty() { "No pipeline list files found.".into() } else { format!("{} list file(s).", pipeline_index.len()) },
        ));

        // dstorage, images
        for (id, label, dir_name, desc) in [
            ("dstorage", "DirectStorage cache", DSTORAGE_DIR, "Decoded DirectStorage/inflate cache; derived, rebuilt on demand."),
            ("images", "Prepared images", IMAGES_DIR, "Prepared title images cache; derived, rebuilt on demand."),
        ] {
            let path = cache_dir.join(dir_name);
            let stats = if dir_exists(&path) { scan_tree(&path) } else { TreeStats::default() };
            total.add(&stats);
            categories.push(category_from_stats(
                id,
                label,
                desc,
                vec![path.clone()],
                stats.files > 0 || stats.dirs > 0,
                true,
                &stats,
                if stats.files > 0 { "Derived cache; safe to clear.".into() } else { "No cache files found.".into() },
            ));
        }

        // other entries under cache root or pipelines root
        let known_top: BTreeSet<&str> = [SHADERS_DIR, PIPELINES_DIR, DSTORAGE_DIR, IMAGES_DIR].into_iter().collect();
        let mut other_stats = TreeStats::default();
        let mut other_paths = Vec::new();
        if let Ok(entries) = fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                if !known_top.contains(name.as_str()) {
                    other_paths.push(path.clone());
                    other_stats.add(&scan_tree(&path));
                }
            }
        }
        if dir_exists(&pipelines) {
            if let Ok(entries) = fs::read_dir(&pipelines) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let path = entry.path();
                    let is_known_blob = entry.file_type().is_ok_and(|t| t.is_dir()) && (name == "blobs" || name.starts_with("blobs-"));
                    let is_known_file = entry.file_type().is_ok_and(|t| t.is_file())
                        && (name.starts_with("warm-manifest-") || PIPELINE_INDEX_FILES.iter().any(|(file, _)| *file == name));
                    if !is_known_blob && !is_known_file {
                        other_paths.push(path.clone());
                        other_stats.add(&scan_tree(&path));
                    }
                }
            }
        }
        let _ = loose_dirs;
        total.add(&other_stats);
        categories.push(category_from_stats(
            "other",
            "Other files",
            "Unrecognised files or folders under the cache directory. Reported for transparency and never cleared by Sub-Box.",
            other_paths,
            other_stats.files > 0 || other_stats.dirs > 0,
            false,
            &other_stats,
            "Not managed here; left untouched.".into(),
        ));
    }

    // Association check.
    let mut association = None;
    let mut association_status = "identity-unavailable".to_owned();
    let state_result = load_state(base);
    match state_result {
        Err(error) => warnings.push(format!("Launcher cache-state.json could not be read ({error:#}); cache association unknown. It will be rewritten on the next Play/Prepare Shaders.")),
        Ok(state) => {
            if !identity.runtime_present || identity.launcher_fingerprint.is_none() {
                warnings.push("Active runtime executable is missing or unreadable; cache identity cannot be established.".into());
            } else {
                let stored = state
                    .and_then(|state| state.associations.get(&normalize_path(&cache_dir)).cloned());
                match stored {
                    None => {
                        association_status = "none".into();
                        warnings.push("No launcher cache association recorded yet for this cache directory; it is stamped on the next Play or Prepare Shaders.".into());
                    }
                    Some(assoc) => {
                        let current_exe = identity.exe_sha256.as_deref().unwrap_or("");
                        let current_fp = identity.launcher_fingerprint.as_deref().unwrap_or("");
                        let exe_match = assoc.exe_sha256.eq_ignore_ascii_case(current_exe);
                        let fp_match = assoc.launcher_fingerprint.eq_ignore_ascii_case(current_fp);
                        if exe_match && fp_match {
                            association_status = "match".into();
                        } else {
                            association_status = "mismatch".into();
                            let old_name = assoc.build_name.clone().unwrap_or_else(|| {
                                assoc.runtime_exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "previous runtime".into())
                            });
                            let new_name = identity.build_name.clone().unwrap_or_else(|| {
                                identity.runtime_exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "active runtime".into())
                            });
                            let reason = if !exe_match {
                                format!(
                                    "runtime executable changed (was {} SHA-256 {}…, now {} SHA-256 {}…)",
                                    old_name,
                                    &assoc.exe_sha256[..assoc.exe_sha256.len().min(12)],
                                    new_name,
                                    &current_exe[..current_exe.len().min(12)],
                                )
                            } else {
                                "runtime executable is the same but shader-replace files or D3D12Core.dll changed".to_owned()
                            };
                            warnings.push(format!(
                                "Cache directory was last stamped with another runtime configuration: {reason}. Existing entries are preserved; the runtime keys caches by its own translator/identity but Sub-Box cannot verify cross-build compatibility. Keep the cache only if you accept mixing, or clear selected categories / point Cache Directory at a separate folder for this build."
                            ));
                        }
                        association = Some(assoc);
                    }
                }
            }
        }
    }

    // Readiness.
    let valid_manifests: Vec<&ManifestInfo> = manifests.iter().filter(|m| m.state == "ok" || m.state == "empty").collect();
    let damaged_manifests: Vec<&ManifestInfo> = manifests.iter().filter(|m| m.state != "ok" && m.state != "empty").collect();
    let valid_entries: u64 = valid_manifests.iter().filter_map(|m| m.entries).sum();
    let blob_files = categories.iter().find(|c| c.id == "pipeline-blobs").map_or(0, |c| c.files);
    let shader_files = categories.iter().find(|c| c.id == "shader-translations").map_or(0, |c| c.files);
    let temp_files: Vec<PathBuf> = total.temps.iter().take(50).cloned().collect();

    let (readiness, readiness_detail) = if !cache_dir_exists || total.files == 0 {
        (
            "missing".to_owned(),
            if cache_dir.as_os_str().is_empty() {
                "Shader Cache Directory is not set. Choose it in Settings -> Game & Paths.".to_owned()
            } else {
                format!("No shader or pipeline cache found at {}. Run Prepare Shaders before play.", cache_dir.display())
            },
        )
    } else if !temp_files.is_empty() {
        (
            "interrupted".to_owned(),
            format!(
                "Found {} leftover temporary file(s) from an interrupted preparation or cache write (for example {}). Complete entries were preserved; re-run Prepare Shaders to rebuild anything missing. Stale temp files are only removed when their category is explicitly cleared.",
                total.temps.len(),
                temp_files[0].display()
            ),
        )
    } else if !valid_manifests.is_empty() && valid_entries > 0 && damaged_manifests.is_empty() {
        (
            "ready".to_owned(),
            format!(
                "Warm manifest ready: {} valid manifest file(s), {} record(s) total; header identity, sorted records and BLAKE3 digest verified. Blob payloads are not individually re-hashed by this scan.",
                valid_manifests.len(),
                valid_entries
            ),
        )
    } else if !valid_manifests.is_empty() && valid_entries > 0 {
        (
            "partial".to_owned(),
            format!(
                "{} valid warm manifest(s) with {} entries, but {} damaged manifest file(s) ({}) will be discarded and rebuilt by the runtime. Re-run Prepare Shaders; blobs are preserved.",
                valid_manifests.len(),
                valid_entries,
                damaged_manifests.len(),
                damaged_manifests.iter().map(|m| m.file_name.as_str()).collect::<Vec<_>>().join(", ")
            ),
        )
    } else if valid_manifests.iter().any(|m| m.state == "empty") {
        (
            "partial".to_owned(),
            "Warm manifest file(s) are structurally valid but contain zero records; run Prepare Shaders to populate them.".to_owned(),
        )
    } else if !damaged_manifests.is_empty() {
        (
            "partial".to_owned(),
            format!(
                "Found {} damaged warm manifest file(s) ({}); the runtime discards damaged manifests in full and re-describes pipelines. Re-run Prepare Shaders; blobs are preserved.",
                damaged_manifests.len(),
                damaged_manifests.iter().map(|m| format!("{}: {}", m.file_name, m.state)).collect::<Vec<_>>().join(", ")
            ),
        )
    } else if blob_files > 0 {
        (
            "partial".to_owned(),
            "Compiled pipeline blobs exist but no warm manifest was found (expected after an interrupted first preparation or with LARP_WARM_MANIFEST off). The runtime rebuilds manifests from pipeline descriptions; re-run Prepare Shaders.".to_owned(),
        )
    } else if shader_files > 0 {
        (
            "partial".to_owned(),
            "Shader translations exist but no pipeline blobs or warm manifest were found; run Prepare Shaders (the compatibility translate-only fallback may not write pipelines).".to_owned(),
        )
    } else {
        (
            "partial".to_owned(),
            "Cache files exist but no warm manifest or compiled pipeline blobs were recognised; run Prepare Shaders and recheck.".to_owned(),
        )
    };

    Ok(CacheInventory {
        cache_dir,
        cache_dir_exists,
        total_size_bytes: total.bytes,
        total_files: total.files,
        newest: total.newest,
        oldest: total.oldest,
        categories,
        manifests,
        legacy_manifests,
        pipeline_index,
        temp_files,
        readiness,
        readiness_detail,
        identity,
        association,
        association_status,
        warnings,
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearCacheRequest {
    pub categories: Vec<String>,
    /// Must be `true`; the UI asks the user to confirm before sending this.
    pub confirm: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearedCategory {
    pub id: String,
    pub label: String,
    pub freed_bytes: u64,
    pub files_removed: u64,
    pub paths: Vec<PathBuf>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearCacheOutcome {
    pub cleared: Vec<ClearedCategory>,
    pub freed_bytes: u64,
    pub files_removed: u64,
    pub inventory: CacheInventory,
}

fn validate_cache_root(config: &Config) -> Result<PathBuf> {
    let raw = &config.paths.cache_dir;
    ensure!(!raw.as_os_str().is_empty(), "Set the Shader Cache Directory in Settings -> Game & Paths first");
    ensure!(raw.is_absolute(), "Shader Cache Directory must be an absolute path");
    let cache_abs = std::path::absolute(raw).unwrap_or_else(|_| raw.to_owned());
    ensure!(cache_abs.is_dir(), "Cache directory does not exist: {}", cache_abs.display());
    ensure!(cache_abs.parent().is_some(), "Refusing to operate on a drive root");
    if cache_abs
        .ancestors()
        .any(|dir| dir.join(".larp-root").is_file())
    {
        bail!("Refusing to clear a cache directory inside a source tree");
    }
    let cache_key = normalize_path(&cache_abs);
    for (label, other) in [
        ("game folder", &config.paths.game_dir),
        ("data directory", &config.paths.data_dir),
    ] {
        if other.as_os_str().is_empty() {
            continue;
        }
        let other_key = normalize_path(other);
        let overlaps = cache_key == other_key
            || cache_key.starts_with(&format!("{other_key}\\"))
            || other_key.starts_with(&format!("{cache_key}\\"));
        ensure!(
            !overlaps,
            "Refusing cache operation: Shader Cache Directory overlaps the configured {label} ({}).",
            other.display()
        );
    }
    Ok(cache_abs)
}

fn remove_tree(path: &Path, stats: &mut TreeStats, errors: &mut Vec<String>) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        // Remove the link itself, never its target's contents.
        let result = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
        match result {
            Ok(()) => {
                stats.files += 1;
                stats.bytes += meta.len();
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
        return;
    }
    if meta.is_dir() {
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    remove_tree(&entry.path(), stats, errors);
                }
            }
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
        if let Err(error) = fs::remove_dir(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            errors.push(format!("{}: {error}", path.display()));
        }
        return;
    }
    match fs::remove_file(path) {
        Ok(()) => {
            stats.files += 1;
            stats.bytes += meta.len();
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => errors.push(format!("{}: {error}", path.display())),
    }
}

fn remove_dir_contents(path: &Path, stats: &mut TreeStats, errors: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        remove_tree(&entry.path(), stats, errors);
    }
}

fn clear_category(cache_root: &Path, id: &str) -> ClearedCategory {
    let pipelines = cache_root.join(PIPELINES_DIR);
    let mut stats = TreeStats::default();
    let mut errors = Vec::new();
    let mut paths = Vec::new();
    let label;
    match id {
        "shader-translations" => {
            label = "Shader translations".to_owned();
            let dir = cache_root.join(SHADERS_DIR);
            if dir_exists(&dir) {
                paths.push(dir.clone());
                remove_dir_contents(&dir, &mut stats, &mut errors);
            }
        }
        "pipeline-blobs" => {
            label = "Compiled pipeline blobs".to_owned();
            let (blob_dirs, _) = pipeline_dirs(&pipelines);
            for dir in blob_dirs {
                paths.push(dir.clone());
                remove_tree(&dir, &mut stats, &mut errors);
            }
        }
        "warm-manifests" => {
            label = "Warm manifests".to_owned();
            for path in list_manifest_candidates(&pipelines) {
                paths.push(path.clone());
                remove_tree(&path, &mut stats, &mut errors);
            }
        }
        "pipeline-index" => {
            label = "Pipeline lists".to_owned();
            for (name, _) in PIPELINE_INDEX_FILES {
                let path = pipelines.join(name);
                if path.is_file() {
                    paths.push(path.clone());
                    remove_tree(&path, &mut stats, &mut errors);
                }
            }
        }
        "dstorage" => {
            label = "DirectStorage cache".to_owned();
            let dir = cache_root.join(DSTORAGE_DIR);
            if dir_exists(&dir) {
                paths.push(dir.clone());
                remove_dir_contents(&dir, &mut stats, &mut errors);
            }
        }
        "images" => {
            label = "Prepared images".to_owned();
            let dir = cache_root.join(IMAGES_DIR);
            if dir_exists(&dir) {
                paths.push(dir.clone());
                remove_dir_contents(&dir, &mut stats, &mut errors);
            }
        }
        _ => {
            label = id.to_owned();
            errors.push("Unsupported cache category".into());
        }
    }
    ClearedCategory {
        id: id.to_owned(),
        label,
        freed_bytes: stats.bytes,
        files_removed: stats.files,
        paths,
        errors,
    }
}

/// Clears only the selected, clearable categories under the configured cache
/// directory. Requires `confirm == true`. Never touches `other` files.
pub fn clear_cache_core(config: &Config, request: &ClearCacheRequest) -> Result<Vec<ClearedCategory>> {
    ensure!(request.confirm, "Clearing cache requires explicit confirmation");
    ensure!(!request.categories.is_empty(), "Select at least one cache category to clear");
    let cache_root = validate_cache_root(config)?;
    let mut seen = BTreeSet::new();
    let mut cleared = Vec::new();
    for id in &request.categories {
        ensure!(CLEARABLE_CATEGORIES.contains(&id.as_str()), "Cache category {id} cannot be cleared");
        ensure!(seen.insert(id.clone()), "Duplicate cache category {id}");
        cleared.push(clear_category(&cache_root, id));
    }
    Ok(cleared)
}

/// Compatibility classification between the active runtime/shader-replace
/// fingerprint and the last launcher-stamped cache manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CacheCompatStatus {
    Compatible,
    RebuildRecommended,
    Unknown,
}

/// Content-addressed shader-cache compatibility manifest (launcher-side SHA-256).
///
/// Distinct from the runtime's internal BLAKE3 `VICMAN02` / `VSH5` manifests.
/// Never executes external or community repair scripts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheCompatManifest {
    pub status: CacheCompatStatus,
    pub runtime_exe_sha256: Option<String>,
    pub d3d12core_sha256: Option<String>,
    pub shader_replace_fingerprint: Option<String>,
    pub launcher_fingerprint: Option<String>,
    pub stamped_fingerprint: Option<String>,
    pub translator_pso_note: String,
    pub cache_present: bool,
    pub temp_files_found: u64,
    pub recommendation: String,
}

pub fn build_compat_manifest(base: &Path, config: &Config) -> CacheCompatManifest {
    let identity = compute_cache_identity(base, config);
    let cache_root = config.paths.cache_dir.clone();
    let cache_present = !cache_root.as_os_str().is_empty() && cache_root.is_dir();

    let mut temp_files_found = 0u64;
    let mut stamped_fingerprint = None;
    if cache_present {
        if let Ok(entries) = fs::read_dir(&cache_root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.ends_with(".tmp") || name.ends_with(".part") {
                    temp_files_found += 1;
                }
            }
        }
        let stamp_path = cache_root.join(".subbox-cache-stamp");
        if stamp_path.is_file() {
            if let Ok(text) = fs::read_to_string(&stamp_path) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    stamped_fingerprint = Some(trimmed.to_owned());
                }
            }
        }
    }

    let (status, recommendation) = match (&identity.launcher_fingerprint, &stamped_fingerprint) {
        (Some(current), Some(stamped)) if current == stamped && temp_files_found == 0 => (
            CacheCompatStatus::Compatible,
            "Shader cache fingerprint matches the active runtime and shader-replace pack.".to_owned(),
        ),
        (Some(current), Some(stamped)) if current != stamped => (
            CacheCompatStatus::RebuildRecommended,
            "Runtime executable, D3D12Core.dll, or shader-replace fingerprint changed since the last cache stamp; clear & rebuild cache recommended.".to_owned(),
        ),
        (Some(_), Some(_)) => (
            CacheCompatStatus::RebuildRecommended,
            format!("Found {temp_files_found} leftover temporary file(s) in the cache root; safe internal cleanup or rebuild is recommended."),
        ),
        (None, _) => (
            CacheCompatStatus::Unknown,
            "Runtime executable not found; cannot compute cache compatibility fingerprint.".to_owned(),
        ),
        (Some(_), None) => (
            CacheCompatStatus::Unknown,
            "No launcher cache stamp found yet. Play or run Prepare Shaders to establish a compatibility baseline.".to_owned(),
        ),
    };

    CacheCompatManifest {
        status,
        runtime_exe_sha256: identity.exe_sha256,
        d3d12core_sha256: identity.d3d12core_sha256,
        shader_replace_fingerprint: identity.shader_replace_fingerprint,
        launcher_fingerprint: identity.launcher_fingerprint,
        stamped_fingerprint,
        translator_pso_note: "Launcher tracks SHA-256 build/pack identity only; the runtime validates its own BLAKE3 VICMAN02/VSH5 translator & PSO cache internally. No external scripts are ever executed.".to_owned(),
        cache_present,
        temp_files_found,
        recommendation,
    }
}

/// Read-only shader-cache integrity and compatibility verification command.
/// Strictly internal: never modifies user files and never runs external scripts.
#[tauri::command]
pub async fn verify_cache_integrity(
    state: State<'_, Launcher>,
    config: Config,
) -> Reply<CacheCompatManifest> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || reply(Ok(build_compat_manifest(&base, &config))))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn cache_status(state: State<'_, Launcher>, config: Config) -> Reply<CacheInventory> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || reply(cache_inventory(&base, &config)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn clear_cache(
    state: State<'_, Launcher>,
    config: Config,
    request: ClearCacheRequest,
) -> Reply<ClearCacheOutcome> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply((|| {
            let cleared = clear_cache_core(&config, &request)?;
            let freed_bytes = cleared.iter().map(|c| c.freed_bytes).sum();
            let files_removed = cleared.iter().map(|c| c.files_removed).sum();
            let inventory = cache_inventory(&base, &config)?;
            Ok(ClearCacheOutcome {
                cleared,
                freed_bytes,
                files_removed,
                inventory,
            })
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn open_cache_folder(config: Config) -> Reply<()> {
    reply((|| {
        let dir = validate_cache_root(&config)?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        crate::process::command(explorer)
            .arg(dir)
            .spawn()
            .context("Opening the shader cache folder")?;
        Ok(())
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Paths, Theme};

    fn test_config(root: &Path) -> Config {
        let cache = root.join("cache");
        let game = root.join("game");
        let data = root.join("data");
        let exe = root.join("runtime").join("tequila.exe");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"MZ runtime-exe-fixture").unwrap();
        let mut config = Config::initial(root);
        config.paths = Paths {
            game_dir: game,
            larp_exe: exe,
            data_dir: data,
            cache_dir: cache,
            bindings: Default::default(),
            shader_replace: Default::default(),
        };
        config.theme = Theme::default();
        config
    }

    fn manifest_bytes(identity: [u8; 32], entries: &[(u8, u8)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MANIFEST_V2_MAGIC);
        bytes.extend_from_slice(&identity);
        for (key, name) in entries {
            let mut k = [0u8; 16];
            let mut n = [0u8; 16];
            k[0] = *key;
            n[0] = *name;
            bytes.extend_from_slice(&k);
            bytes.extend_from_slice(&n);
        }
        let digest = blake3::hash(&bytes);
        bytes.extend_from_slice(digest.as_bytes());
        bytes
    }

    fn manifest_file_name(identity: [u8; 32]) -> String {
        let hex: String = identity.iter().map(|b| format!("{b:02x}")).collect();
        format!("warm-manifest-v2-{hex}.bin")
    }

    fn seed_full_cache(cache: &Path) -> (String, String) {
        // shader translations
        fs::create_dir_all(cache.join("shaders").join("ab")).unwrap();
        fs::write(cache.join("shaders").join("ab").join("cdef"), vec![1u8; 1000]).unwrap();
        // pipeline blobs
        fs::create_dir_all(cache.join("pipelines").join("blobs").join("cd")).unwrap();
        fs::write(cache.join("pipelines").join("blobs").join("cd").join("ef"), vec![2u8; 2000]).unwrap();
        // valid warm manifest with 2 records
        let identity = [7u8; 32];
        let manifest_name = manifest_file_name(identity);
        let bytes = manifest_bytes(identity, &[(1, 10), (2, 20)]);
        fs::write(cache.join("pipelines").join(&manifest_name), bytes).unwrap();
        // pipeline index
        let mut created = b"VICPSOS1".to_vec();
        created.extend_from_slice(&[0u8; 32]);
        fs::write(cache.join("pipelines").join("created-pipelines.bin"), created).unwrap();
        fs::write(cache.join("pipelines").join("drawn-pipelines.txt"), "pipelinekey\n").unwrap();
        fs::write(cache.join("pipelines").join("quad-pipelines.txt"), "quadkey\n").unwrap();
        // dstorage + images
        fs::create_dir_all(cache.join("dstorage")).unwrap();
        fs::write(cache.join("dstorage").join("entry.bin"), vec![3u8; 300]).unwrap();
        fs::create_dir_all(cache.join("images")).unwrap();
        fs::write(cache.join("images").join("image.bin"), vec![4u8; 400]).unwrap();
        (manifest_name, hex_identity(identity))
    }

    fn hex_identity(identity: [u8; 32]) -> String {
        identity.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn inventory_scans_real_categories_and_validates_warm_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let config = test_config(temp.path());
        let cache = config.paths.cache_dir.clone();
        let (manifest_name, _) = seed_full_cache(&cache);
        // stray file in cache root goes to "other"
        fs::write(cache.join("stray.dat"), b"stray").unwrap();

        let inventory = cache_inventory(&base, &config).unwrap();
        assert!(inventory.cache_dir_exists);
        assert_eq!(inventory.readiness, "ready", "{}", inventory.readiness_detail);
        assert!(inventory.readiness_detail.contains("2 record"));
        let by_id: BTreeMap<&str, &CategoryInfo> = inventory.categories.iter().map(|c| (c.id.as_str(), c)).collect();
        assert_eq!(by_id["shader-translations"].files, 1);
        assert_eq!(by_id["shader-translations"].size_bytes, 1000);
        assert_eq!(by_id["pipeline-blobs"].files, 1);
        assert_eq!(by_id["pipeline-blobs"].size_bytes, 2000);
        let manifest = inventory.manifests.iter().find(|m| m.file_name == manifest_name).unwrap();
        assert_eq!(manifest.state, "ok");
        assert_eq!(manifest.entries, Some(2));
        assert!(manifest.size_bytes > 72);
        assert_eq!(inventory.pipeline_index.len(), 3);
        assert_eq!(inventory.pipeline_index.iter().find(|f| f.file_name == "created-pipelines.bin").unwrap().tag_ok, Some(true));
        assert_eq!(by_id["dstorage"].size_bytes, 300);
        assert_eq!(by_id["images"].size_bytes, 400);
        assert_eq!(by_id["other"].files, 1);
        assert!(!by_id["other"].clearable);
        // total equals the sum of category bytes (including manifest files).
        let sum: u64 = inventory.categories.iter().map(|c| c.size_bytes).sum();
        assert_eq!(inventory.total_size_bytes, sum);
        assert!(inventory.newest.is_some() && inventory.oldest.is_some());
        // No association yet.
        assert_eq!(inventory.association_status, "none");
        assert!(inventory.warnings.iter().any(|w| w.contains("No launcher cache association")));
    }

    #[test]
    fn manifest_validation_detects_damage_and_temps_report_interrupted() {
        let identity = [9u8; 32];
        let name = manifest_file_name(identity);
        let good = manifest_bytes(identity, &[(1, 2), (3, 4)]);
        assert_eq!(validate_manifest_bytes(&name, &good), (Some(2), "ok".into()));

        let mut wrong_magic = good.clone();
        wrong_magic[0] = b'X';
        assert_eq!(validate_manifest_bytes(&name, &wrong_magic).1, "bad-magic");

        let mut wrong_digest = good.clone();
        let last = wrong_digest.len() - 1;
        wrong_digest[last] ^= 0xff;
        assert_eq!(validate_manifest_bytes(&name, &wrong_digest).1, "digest-mismatch");

        let wrong_name = manifest_file_name([8u8; 32]);
        assert_eq!(validate_manifest_bytes(&wrong_name, &good).1, "identity-mismatch");
        assert_eq!(validate_manifest_bytes(&name, &good[..good.len() - 1]).1, "truncated");

        // Unsorted records are rejected.
        let mut unsorted = Vec::new();
        unsorted.extend_from_slice(MANIFEST_V2_MAGIC);
        unsorted.extend_from_slice(&identity);
        let mut k2 = [0u8; 16];
        k2[0] = 2;
        let mut k1 = [0u8; 16];
        k1[0] = 1;
        let record_name = [0u8; 16];
        // Two records: (key 2, name), (key 1, name) -> unsorted keys.
        unsorted.extend_from_slice(&k2);
        unsorted.extend_from_slice(&record_name);
        unsorted.extend_from_slice(&k1);
        unsorted.extend_from_slice(&record_name);
        let digest = blake3::hash(&unsorted);
        unsorted.extend_from_slice(digest.as_bytes());
        assert_eq!(validate_manifest_bytes(&name, &unsorted).1, "unsorted-keys");

        let empty = manifest_bytes(identity, &[]);
        assert_eq!(validate_manifest_bytes(&name, &empty), (Some(0), "empty".into()));

        // Inventory on damaged manifest + leftover temp reports partial / interrupted.
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let config = test_config(temp.path());
        let cache = config.paths.cache_dir.clone();
        fs::create_dir_all(cache.join("pipelines").join("blobs")).unwrap();
        fs::write(cache.join("pipelines").join("blobs").join("entry"), b"blob").unwrap();
        let damaged = {
            let mut bytes = manifest_bytes(identity, &[(1, 2)]);
            let last = bytes.len() - 1;
            bytes[last] ^= 0xff;
            bytes
        };
        fs::write(cache.join("pipelines").join(&name), damaged).unwrap();
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.readiness, "partial");
        assert_eq!(inventory.manifests[0].state, "digest-mismatch");
        assert!(inventory.readiness_detail.contains("damaged manifest"));

        // Legacy v1 manifest is listed separately and not validated.
        fs::write(cache.join("pipelines").join("warm-manifest-v1.bin"), b"VICMAN01old").unwrap();
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.legacy_manifests.len(), 1);

        // Leftover temp file marks interrupted.
        fs::write(cache.join("pipelines").join("warm-manifest-v2-dead.123.tmp"), b"partial").unwrap();
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.readiness, "interrupted");
        assert!(inventory.readiness_detail.contains("interrupted"));
        assert!(!inventory.temp_files.is_empty());
    }

    #[test]
    fn runtime_identity_associates_cache_and_warns_on_build_mix() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let mut config = test_config(temp.path());
        let runtime_root = config.paths.larp_exe.parent().unwrap().to_path_buf();
        fs::create_dir_all(runtime_root.join("shader-replace")).unwrap();
        fs::write(runtime_root.join("shader-replace").join("a.dxil"), b"shader-a").unwrap();
        fs::write(runtime_root.join("D3D12Core.dll"), b"D3D12-core-v1").unwrap();
        config.paths.shader_replace = Default::default();

        let id1 = compute_cache_identity(&base, &config);
        assert!(id1.runtime_present);
        assert!(id1.exe_sha256.as_deref().is_some_and(|h| h.len() == 64));
        assert!(id1.shader_replace_fingerprint.as_deref().is_some_and(|h| h.len() == 64));
        assert!(id1.d3d12core_sha256.is_some());
        assert!(id1.launcher_fingerprint.is_some());
        let fp1 = id1.shader_replace_fingerprint.clone().unwrap();

        let stored = stamp_runtime_association(&base, &config).unwrap().unwrap();
        assert_eq!(stored.exe_sha256, id1.exe_sha256.clone().unwrap());
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.association_status, "match");
        assert!(inventory.warnings.is_empty(), "{:?}", inventory.warnings);

        // Changing shader-replace content changes the fingerprint and warns.
        fs::write(runtime_root.join("shader-replace").join("a.dxil"), b"shader-b").unwrap();
        let id2 = compute_cache_identity(&base, &config);
        assert_ne!(id2.shader_replace_fingerprint.clone().unwrap(), fp1);
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.association_status, "mismatch");
        assert!(inventory.warnings.iter().any(|w| w.contains("another runtime configuration")), "{:?}", inventory.warnings);

        // Replacing the runtime executable (simulating a different build) warns with build mix text.
        fs::write(&config.paths.larp_exe, b"MZ runtime-exe-v2").unwrap();
        stamp_runtime_association(&base, &config).unwrap();
        fs::write(&config.paths.larp_exe, b"MZ runtime-exe-v3").unwrap();
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.association_status, "mismatch");
        assert!(inventory.warnings.iter().any(|w| w.contains("runtime executable changed")), "{:?}", inventory.warnings);
    }

    #[test]
    fn clear_requires_confirmation_and_only_removes_selected_categories() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let config = test_config(temp.path());
        let cache = config.paths.cache_dir.clone();
        seed_full_cache(&cache);
        fs::write(cache.join("stray.dat"), b"keep me").unwrap();

        let mut request = ClearCacheRequest { categories: vec!["shader-translations".into()], confirm: false };
        assert!(clear_cache_core(&config, &request).unwrap_err().to_string().contains("confirmation"));
        assert!(cache.join("shaders").join("ab").join("cdef").is_file());

        request.confirm = true;
        let cleared = clear_cache_core(&config, &request).unwrap();
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].freed_bytes, 1000);
        assert_eq!(cleared[0].files_removed, 1);
        assert!(cleared[0].errors.is_empty());
        assert!(!cache.join("shaders").join("ab").join("cdef").exists());
        // Preserved categories.
        assert!(cache.join("pipelines").join("blobs").join("cd").join("ef").is_file());
        assert_eq!(cache_inventory(&base, &config).unwrap().manifests.len(), 1);
        assert!(cache.join("dstorage").join("entry.bin").is_file());
        assert!(cache.join("stray.dat").is_file());

        // Clearing pipeline blobs removes blobs but preserves manifests, index and others.
        let cleared = clear_cache_core(
            &config,
            &ClearCacheRequest { categories: vec!["pipeline-blobs".into()], confirm: true },
        )
        .unwrap();
        assert_eq!(cleared[0].freed_bytes, 2000);
        assert!(!cache.join("pipelines").join("blobs").exists());
        assert_eq!(cache_inventory(&base, &config).unwrap().manifests.len(), 1);
        assert!(cache.join("pipelines").join("created-pipelines.bin").is_file());

        // Clearing warm manifests removes manifest + legacy v1 + manifest temp, keeps index.
        fs::write(cache.join("pipelines").join("warm-manifest-v1.bin"), b"old").unwrap();
        fs::write(cache.join("pipelines").join("warm-manifest-v2-dead.1.tmp"), b"tmp").unwrap();
        let cleared = clear_cache_core(
            &config,
            &ClearCacheRequest { categories: vec!["warm-manifests".into()], confirm: true },
        )
        .unwrap();
        assert_eq!(cleared[0].files_removed, 3);
        assert!(!cache.join("pipelines").join("warm-manifest-v1.bin").exists());
        assert!(cache.join("pipelines").join("created-pipelines.bin").is_file());

        // Clearing pipeline-index, dstorage and images.
        clear_cache_core(
            &config,
            &ClearCacheRequest {
                categories: vec!["pipeline-index".into(), "dstorage".into(), "images".into()],
                confirm: true,
            },
        )
        .unwrap();
        assert!(!cache.join("pipelines").join("drawn-pipelines.txt").exists());
        assert!(!cache.join("dstorage").join("entry.bin").exists());
        assert!(!cache.join("images").join("image.bin").exists());
        assert!(cache.join("stray.dat").is_file(), "unmanaged root files are never cleared");

        // Unknown and non-clearable categories are refused.
        assert!(
            clear_cache_core(&config, &ClearCacheRequest { categories: vec!["other".into()], confirm: true })
                .unwrap_err()
                .to_string()
                .contains("cannot be cleared")
        );
        assert!(
            clear_cache_core(&config, &ClearCacheRequest { categories: vec!["nope".into()], confirm: true })
                .unwrap_err()
                .to_string()
                .contains("cannot be cleared")
        );
        assert!(
            clear_cache_core(&config, &ClearCacheRequest { categories: vec![], confirm: true })
                .unwrap_err()
                .to_string()
                .contains("at least one")
        );

        // After clearing everything clearable, inventory is missing/empty.
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.total_files, 1, "only the unmanaged root file remains");
        assert_eq!(inventory.readiness, "partial");
    }

    #[test]
    fn clear_refuses_overlapping_game_or_data_directories_and_source_tree() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let mut config = test_config(temp.path());
        // Cache dir inside game folder.
        let inside_game = config.paths.game_dir.join("cache");
        fs::create_dir_all(&inside_game).unwrap();
        config.paths.cache_dir = inside_game.clone();
        fs::write(inside_game.join("shader"), b"x").unwrap();
        let request = ClearCacheRequest { categories: vec!["shader-translations".into()], confirm: true };
        let error = clear_cache_core(&config, &request).unwrap_err().to_string();
        assert!(error.contains("overlaps the configured game folder"), "{error}");
        assert!(inside_game.join("shader").is_file());

        // Cache dir equal to data directory.
        let mut config2 = test_config(temp.path());
        config2.paths.cache_dir = config2.paths.data_dir.clone();
        let error = clear_cache_core(&config2, &request).unwrap_err().to_string();
        assert!(error.contains("overlaps the configured data directory"), "{error}");

        // Cache dir is an ancestor of the game folder.
        let mut config3 = test_config(temp.path());
        config3.paths.cache_dir = temp.path().to_path_buf();
        let error = clear_cache_core(&config3, &request).unwrap_err().to_string();
        assert!(error.contains("overlaps"), "{error}");

        // Cache dir inside a source tree with `.larp-root`.
        let source = temp.path().join("source");
        fs::create_dir_all(source.join("cache")).unwrap();
        fs::write(source.join(".larp-root"), b"").unwrap();
        let mut config4 = test_config(temp.path());
        config4.paths.cache_dir = source.join("cache");
        let error = clear_cache_core(&config4, &request).unwrap_err().to_string();
        assert!(error.contains("source tree"), "{error}");
    }

    #[test]
    fn empty_or_missing_cache_reports_missing_without_errors() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let mut config = test_config(temp.path());
        config.paths.cache_dir = temp.path().join("no-cache-yet");
        let inventory = cache_inventory(&base, &config).unwrap();
        assert!(!inventory.cache_dir_exists);
        assert_eq!(inventory.readiness, "missing");
        assert!(inventory.manifests.is_empty());
        assert_eq!(inventory.categories.len(), 0);

        // Cache dir set to empty string.
        config.paths.cache_dir = Default::default();
        let inventory = cache_inventory(&base, &config).unwrap();
        assert_eq!(inventory.readiness, "missing");
        assert!(inventory.readiness_detail.contains("not set"));
        assert!(clear_cache_core(&config, &ClearCacheRequest { categories: vec!["images".into()], confirm: true }).is_err());
    }
}
