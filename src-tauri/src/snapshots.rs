//! Per-build configuration snapshots (brief section 06 build manager)):
//! capture the launcher launch options and current `settings.ini` overrides
//! for a registered build, and restore them later. Restoring resets every
//! runtime setting the launcher manages to the snapshot value (or its default
//! when absent), so the restored configuration is deterministic. Snapshots
//! are stored in the launcher profile folder under `build-snapshots/`.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{
    Launcher, Reply,
    config::{Config, LaunchOptions, validate_launch},
    reply,
    settings::{DEFAULT, SETTINGS, Values},
};

const SNAPSHOTS_DIR: &str = "build-snapshots";
const SNAPSHOT_VERSION: u32 = 1;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildSnapshot {
    pub version: u32,
    pub build_id: String,
    pub build_name: String,
    pub exe_sha256: String,
    pub captured_at: u64,
    pub launch: LaunchOptions,
    /// Only non-default `settings.ini` overrides captured at snapshot time.
    pub settings: Values,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildSnapshotInfo {
    pub build_id: String,
    pub build_name: String,
    pub captured_at: u64,
    pub settings_count: usize,
    pub path: PathBuf,
}

impl From<&BuildSnapshot> for BuildSnapshotInfo {
    fn from(snapshot: &BuildSnapshot) -> Self {
        Self {
            build_id: snapshot.build_id.clone(),
            build_name: snapshot.build_name.clone(),
            captured_at: snapshot.captured_at,
            settings_count: snapshot.settings.len(),
            path: PathBuf::new(),
        }
    }
}

fn snapshots_root(base: &Path) -> PathBuf {
    base.join(SNAPSHOTS_DIR)
}

fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn snapshot_path(base: &Path, build_id: &str) -> Result<PathBuf> {
    ensure!(valid_id(build_id), "Invalid build id");
    Ok(snapshots_root(base).join(format!("{build_id}.json")))
}

fn registered_build(base: &Path, build_id: &str) -> Result<crate::builds::BuildRecord> {
    let registry = crate::builds::load_registry(base)?;
    registry
        .builds
        .into_iter()
        .find(|build| build.id == build_id)
        .with_context(|| format!("Unknown or unregistered build {build_id}"))
}

pub fn load_snapshot(base: &Path, build_id: &str) -> Result<Option<BuildSnapshot>> {
    let path = snapshot_path(base, build_id)?;
    match fs::read(&path) {
        Ok(bytes) => {
            let snapshot: BuildSnapshot =
                serde_json::from_slice(&bytes).with_context(|| format!("Reading {}", path.display()))?;
            Ok(Some(snapshot))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
    }
}

pub fn list_snapshots(base: &Path) -> Result<Vec<BuildSnapshotInfo>> {
    let root = snapshots_root(base);
    let mut infos = Vec::new();
    let Ok(entries) = fs::read_dir(&root) else {
        return Ok(infos);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || path.extension().and_then(|e| e.to_str()) != Some("json")
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !valid_id(stem) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(snapshot) = serde_json::from_slice::<BuildSnapshot>(&bytes) else {
            continue;
        };
        if snapshot.version != SNAPSHOT_VERSION || snapshot.build_id != stem {
            continue;
        }
        let mut info = BuildSnapshotInfo::from(&snapshot);
        info.path = path;
        infos.push(info);
    }
    infos.sort_by(|a, b| b.captured_at.cmp(&a.captured_at).then_with(|| a.build_id.cmp(&b.build_id)));
    Ok(infos)
}

/// Captures the current launcher launch options and runtime settings
/// overrides for `build_id` (must be a registered build).
pub fn capture_snapshot_core(base: &Path, config: &Config, build_id: &str) -> Result<BuildSnapshotInfo> {
    let record = registered_build(base, build_id)?;
    validate_launch(&config.launch)?;
    let settings = if config.paths.data_dir.as_os_str().is_empty() {
        Values::new()
    } else {
        let dir = crate::config::data_dir(&config.paths.data_dir)?;
        crate::settings::load(&dir)?
    };
    let snapshot = BuildSnapshot {
        version: SNAPSHOT_VERSION,
        build_id: record.id.clone(),
        build_name: record.name.clone(),
        exe_sha256: record.exe_sha256.clone(),
        captured_at: now_secs(),
        launch: config.launch.clone(),
        settings,
    };
    let path = snapshot_path(base, build_id)?;
    fs::create_dir_all(snapshots_root(base)).context("Creating build-snapshots folder")?;
    let mut bytes = serde_json::to_vec_pretty(&snapshot)?;
    bytes.push(b'\n');
    crate::settings::atomic_write(&path, &bytes)?;
    let mut info = BuildSnapshotInfo::from(&snapshot);
    info.path = path;
    Ok(info)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSnapshotOutcome {
    pub config: Config,
    pub settings: Values,
    pub settings_written: bool,
    pub warnings: Vec<String>,
    pub build_name: String,
}

/// Restores the snapshot for `build_id` into the launcher config and (when a
/// data directory is configured) `settings.ini`. Every runtime setting the
/// launcher manages is set to the snapshot value or its runtime default, so
/// values changed after the snapshot do not leak into the restored profile.
pub fn restore_snapshot_core(base: &Path, config: &Config, build_id: &str) -> Result<RestoreSnapshotOutcome> {
    let Some(snapshot) = load_snapshot(base, build_id)? else {
        bail!("No configuration snapshot is saved for this build");
    };
    ensure!(
        snapshot.version == SNAPSHOT_VERSION,
        "Unsupported build snapshot version {}",
        snapshot.version
    );
    ensure!(snapshot.build_id == build_id, "Snapshot build id does not match");
    validate_launch(&snapshot.launch)?;
    let mut warnings = Vec::new();
    let mut next = config.clone();
    next.launch = snapshot.launch.clone();

    // Sanitize snapshot settings against the synced runtime schema.
    let managed: Vec<_> = SETTINGS
        .iter()
        .filter(|def| !def.at_launch() && !def.ini_only())
        .collect();
    let mut restored: Values = Values::new();
    for (key, value) in &snapshot.settings {
        let Some(def) = managed.iter().find(|def| def.key == key) else {
            warnings.push(format!("Snapshot setting \"{key}\" is not in the current runtime schema; skipped."));
            continue;
        };
        if value == DEFAULT || def.choices.iter().any(|choice| choice.text == value) {
            restored.insert(key.clone(), value.clone());
        } else {
            warnings.push(format!("Snapshot setting \"{key}\" has an invalid value for this runtime; reset to default."));
        }
    }
    next.validate()?;

    let (settings, settings_written) = if next.paths.data_dir.as_os_str().is_empty() {
        warnings.push(
            "Data directory is not set: runtime settings.ini was not restored. Choose it in Settings -> Game & Paths and restore again."
                .into(),
        );
        (Values::new(), false)
    } else {
        let dir = crate::config::data_dir(&next.paths.data_dir)?;
        let mut changes = Values::new();
        for def in &managed {
            changes.insert(
                def.key.to_owned(),
                restored.get(def.key).cloned().unwrap_or_else(|| DEFAULT.to_owned()),
            );
        }
        let values = crate::settings::save(&dir, &changes)?;
        (values, true)
    };
    next.save(base)?;
    Ok(RestoreSnapshotOutcome {
        config: next,
        settings,
        settings_written,
        warnings,
        build_name: snapshot.build_name,
    })
}

#[tauri::command]
pub fn list_build_snapshots(state: State<'_, Launcher>) -> Reply<Vec<BuildSnapshotInfo>> {
    reply(list_snapshots(&state.base))
}

#[tauri::command]
pub fn capture_build_snapshot(state: State<'_, Launcher>, config: Config, build_id: String) -> Reply<BuildSnapshotInfo> {
    reply(capture_snapshot_core(&state.base, &config, &build_id))
}

#[tauri::command]
pub fn restore_build_snapshot(state: State<'_, Launcher>, config: Config, build_id: String) -> Reply<RestoreSnapshotOutcome> {
    reply(restore_snapshot_core(&state.base, &config, &build_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builds::BuildRecord, config::Paths};

    fn setup() -> (tempfile::TempDir, PathBuf, Config) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let mut config = Config::initial(&base);
        config.paths = Paths {
            data_dir: data,
            ..Paths::default()
        };
        let record = BuildRecord {
            id: "0123456789abcdef".to_owned(),
            name: "Test Build".to_owned(),
            exe_path: temp.path().join("runtime").join("subzki.exe"),
            root_dir: temp.path().join("runtime"),
            exe_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            archive_sha256: None,
            source: "folder".to_owned(),
            managed: false,
            imported_at: 1,
        };
        let registry = crate::builds::Registry {
            builds: vec![record],
            ..Default::default()
        };
        fs::write(base.join("builds.json"), serde_json::to_vec_pretty(&registry).unwrap()).unwrap();
        (temp, base, config)
    }

    #[test]
    fn capture_and_restore_round_trips_launch_and_settings() {
        let (_temp, base, mut config) = setup();
        let data = config.paths.data_dir.clone();
        let dir = crate::config::data_dir(&data).unwrap();
        crate::settings::save(
            &dir,
            &Values::from([
                ("upscaler".into(), "dlss".into()),
                ("upscaler_mode".into(), "quality".into()),
                ("frame_generation".into(), "2x".into()),
            ]),
        )
        .unwrap();
        config.launch.console = "series-s".into();
        config.launch.kept_mips_mb = Some(777);
        config.launch.rain_fix = true;
        config.launch.prepare_shaders_before_play = false;
        config.save(&base).unwrap();

        let info = capture_snapshot_core(&base, &config, "0123456789abcdef").unwrap();
        assert_eq!(info.build_name, "Test Build");
        assert_eq!(info.settings_count, 3);
        assert!(info.path.is_file());
        assert_eq!(list_snapshots(&base).unwrap().len(), 1);

        // Change everything after the snapshot.
        config.launch.console = "series-x".into();
        config.launch.kept_mips_mb = Some(2048);
        config.launch.rain_fix = false;
        config.launch.resolution = "1920x1080".into();
        config.save(&base).unwrap();
        crate::settings::save(
            &dir,
            &Values::from([
                ("upscaler".into(), "fsr".into()),
                ("texture_detail".into(), "2 levels down".into()),
            ]),
        )
        .unwrap();

        let outcome = restore_snapshot_core(&base, &config, "0123456789abcdef").unwrap();
        assert!(outcome.settings_written);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        assert_eq!(outcome.config.launch.console, "series-s");
        assert_eq!(outcome.config.launch.kept_mips_mb, Some(777));
        assert!(outcome.config.launch.rain_fix);
        assert!(!outcome.config.launch.prepare_shaders_before_play);
        assert_eq!(outcome.config.launch.resolution, "3440x1440", "unchanged snapshot resolution preserved");

        // Settings restored exactly: snapshot values back, settings added after snapshot reset to default.
        let values = crate::settings::load(&dir).unwrap();
        assert_eq!(values.get("upscaler").map(String::as_str), Some("dlss"));
        assert_eq!(values.get("upscaler_mode").map(String::as_str), Some("quality"));
        assert_eq!(values.get("frame_generation").map(String::as_str), Some("2x"));
        assert!(!values.contains_key("texture_detail"), "post-snapshot override reset to default: {values:?}");

        // Reloaded config matches restored values.
        let reloaded = Config::load(&base).unwrap();
        assert_eq!(reloaded.launch.console, "series-s");
        assert_eq!(reloaded.launch.kept_mips_mb, Some(777));

        // Snapshot file persisted across reads.
        let loaded = load_snapshot(&base, "0123456789abcdef").unwrap().unwrap();
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.settings.get("upscaler").map(String::as_str), Some("dlss"));
    }

    #[test]
    fn snapshots_validate_build_ids_and_handle_unknown_or_invalid_settings() {
        let (_temp, base, mut config) = setup();
        // Unknown / unregistered / traversal-like ids are refused.
        for bad in ["ffffffffffffffff", "0123456789ABCDEF", "../escape", "short"] {
            assert!(capture_snapshot_core(&base, &config, bad).is_err(), "{bad}");
            assert!(restore_snapshot_core(&base, &config, bad).is_err(), "{bad}");
        }
        let info = capture_snapshot_core(&base, &config, "0123456789abcdef").unwrap();
        assert_eq!(info.settings_count, 0);

        // Craft a snapshot with one unknown key and one invalid value for a known key.
        let path = snapshot_path(&base, "0123456789abcdef").unwrap();
        let mut snapshot = load_snapshot(&base, "0123456789abcdef").unwrap().unwrap();
        snapshot.settings.insert("future_setting".into(), "on".into());
        snapshot.settings.insert("upscaler_mode".into(), "not-a-mode".into());
        snapshot.settings.insert("upscaler".into(), "dlss".into());
        fs::write(&path, serde_json::to_vec_pretty(&snapshot).unwrap()).unwrap();

        let outcome = restore_snapshot_core(&base, &config, "0123456789abcdef").unwrap();
        assert!(outcome.settings_written);
        assert!(outcome.warnings.iter().any(|w| w.contains("future_setting")), "{:?}", outcome.warnings);
        assert!(outcome.warnings.iter().any(|w| w.contains("invalid value")), "{:?}", outcome.warnings);
        let dir = crate::config::data_dir(&config.paths.data_dir).unwrap();
        let values = crate::settings::load(&dir).unwrap();
        assert_eq!(values.get("upscaler").map(String::as_str), Some("dlss"));
        assert!(!values.contains_key("upscaler_mode"));

        // Missing data directory still restores launch fields and reports it.
        config.paths.data_dir = Default::default();
        let outcome = restore_snapshot_core(&base, &config, "0123456789abcdef").unwrap();
        assert!(!outcome.settings_written);
        assert!(outcome.warnings.iter().any(|w| w.contains("Data directory is not set")));
        assert_eq!(outcome.config.launch.console, "series-x");
    }
}
