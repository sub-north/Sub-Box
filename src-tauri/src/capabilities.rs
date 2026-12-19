//! Version-aware runtime capability manifest and upgrade drift check.
//!
//! Inspired by XSEmu PR #743, VI-Launcher v2.0.1.17, and Jaxe PR #120.
//! Strictly read-only: never guesses unsupported CLI flags and never executes
//! external runtime binaries or community scripts.

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::{
    Launcher, Reply,
    builds::load_registry,
    config::Config,
    hardware,
    reply,
    settings,
};

/// Canonical `LARP_*` environment variables managed by `process.rs`.
pub const MANAGED_ENV_VARS: &[&str] = &[
    "LARP_GAME_DIR",
    "LARP_CACHE_DIR",
    "LARP_DATA_DIR",
    "LARP_SHADER_REPLACE",
    "LARP_MNK_BINDINGS",
    "LARP_DLSS_PRESET",
    "LARP_DLSS_INT8",
    "LARP_FSR_PATH",
    "LARP_XESS_PATH",
    "LARP_XESS_FG",
    "LARP_STREAMLINE_DIR",
    "LARP_MFG_UNLOCKER",
    "LARP_RT",
    "LARP_ULTRAWIDE",
    "LARP_MIP_BIAS",
    "LARP_OWNED",
    "LARP_NO_TEARING",
    "LARP_VSYNC",
    "LARP_ASYNC_COMPUTE",
    "LARP_HEAP_DIRECT",
    "LARP_OBJECT_DIRECT",
    "LARP_WEATHER_FIX",
    "LARP_RAIN_FIX",
    "LARP_DS_TRIGGERS",
    "LARP_DS_TRIGGER_STRENGTH",
    "LARP_DS_LIGHTBAR",
    "LARP_DS_HAPTICS",
    "LARP_KEPT_MIPS_MB",
    "LARP_TEXTURE_POLICY",
    "LARP_RAIN_BARRIERS",
    "LARP_DSTORAGE_CACHE_GB",
    "LARP_OVERLAY_THEME",
];

pub const SUPPORTED_PREPARE_MODES: &[&str] = &["fast", "balanced", "full"];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriftFinding {
    pub severity: &'static str, // "info" | "warn"
    pub code: &'static str,
    pub message: String,
    pub remediation: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCapabilityManifest {
    pub runtime_present: bool,
    pub exe_name: Option<String>,
    pub runtime_family: &'static str,
    pub build_id: Option<String>,
    pub build_name: Option<String>,
    pub supported_prepare_modes: Vec<&'static str>,
    pub managed_env_vars: Vec<&'static str>,
    pub supported_settings_keys: Vec<&'static str>,
    pub gpu_upload_heap_capable: Option<bool>,
    pub rebar_note: String,
    pub status: &'static str, // "aligned" | "drift" | "missing"
    pub drift_findings: Vec<DriftFinding>,
}

fn classify_family(exe_name: Option<&str>) -> &'static str {
    match exe_name.map(|n| n.to_ascii_lowercase()).as_deref() {
        Some("subzki.exe") => "subzki",
        Some("tequila.exe") => "tequila",
        Some("vodka.exe") => "vodka",
        Some("larp.exe") => "larp",
        Some(_) => "custom",
        None => "missing",
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    crate::util::same_path(a, b)
}

const EXPECTED_BUILD_META_SCHEMA: u64 = 1;

fn check_build_metadata(
    root: &Path,
    registered: Option<&crate::builds::BuildRecord>,
    drift_findings: &mut Vec<DriftFinding>,
) {
    let meta_path = root.join("candidate.json");
    if !meta_path.is_file() {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(&meta_path) else {
        return;
    };
    let Ok(meta) = serde_json::from_str::<serde_json::Value>(&raw) else {
        drift_findings.push(DriftFinding {
            severity: "warn",
            code: "build-metadata-invalid",
            message: "Runtime build metadata (candidate.json) could not be parsed as valid JSON."
                .into(),
            remediation:
                "Re-import the runtime build or check candidate.json next to the executable.",
        });
        return;
    };
    let schema = meta
        .get("schema")
        .or_else(|| meta.get("schemaVersion"))
        .and_then(|v| v.as_u64());
    if let Some(found) = schema
        && found != EXPECTED_BUILD_META_SCHEMA
    {
        drift_findings.push(DriftFinding {
            severity: "warn",
            code: "build-metadata-schema-mismatch",
            message: format!(
                "Runtime build metadata schema ({found}) does not match expected schema ({EXPECTED_BUILD_META_SCHEMA})."
            ),
            remediation:
                "Update Sub-Box or re-import a compatible runtime build so launcher and core metadata stay aligned.",
        });
    }
    if let Some(record) = registered
        && let Some(meta_hash) = meta
            .get("sha256")
            .or_else(|| meta.get("exe_sha256"))
            .and_then(|v| v.as_str())
        && !meta_hash.trim().is_empty()
        && !meta_hash.eq_ignore_ascii_case(&record.exe_sha256)
    {
        drift_findings.push(DriftFinding {
            severity: "warn",
            code: "build-metadata-hash-mismatch",
            message: "Runtime candidate.json SHA-256 differs from the hash recorded in builds.json."
                .into(),
            remediation:
                "Re-import or verify the active build in Builds before launching.",
        });
    }
}

pub fn inspect_capabilities(base: &Path, config: &Config) -> RuntimeCapabilityManifest {
    let exe = &config.paths.larp_exe;
    let runtime_present = exe.is_file();
    let exe_name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|_| runtime_present)
        .map(ToOwned::to_owned);
    let runtime_family = classify_family(exe_name.as_deref());

    let registry = load_registry(base).ok();
    let registered = registry.as_ref().and_then(|reg| {
        reg.builds.iter().find(|b| same_path(&b.exe_path, exe))
    });

    let mut drift_findings = Vec::new();

    if !runtime_present {
        let parent_exists = exe.parent().is_some_and(Path::is_dir);
        drift_findings.push(DriftFinding {
            severity: "warn",
            code: "runtime-missing",
            message: if parent_exists {
                format!(
                    "Configured runtime executable ({}) is missing from its folder. If it was present before, Windows Security or antivirus quarantine may have removed it.",
                    exe.display()
                )
            } else {
                "Configured runtime executable was not found on disk.".into()
            },
            remediation: if parent_exists {
                "Check Windows Security Protection history (or your antivirus quarantine), or re-select/re-import the build in Builds."
            } else {
                "Select or import a valid runtime build in Builds or Settings -> Game & Paths."
            },
        });
    } else if let Some(reg) = registry.as_ref() {
        if let Some(active_id) = reg.active_id.as_deref() {
            if registered.map(|b| b.id.as_str()) != Some(active_id) {
                drift_findings.push(DriftFinding {
                    severity: "warn",
                    code: "active-build-drift",
                    message: "Configured runtime path differs from the active build recorded in builds.json.".into(),
                    remediation: "Re-activate the desired build in Builds so launcher metadata stays aligned.",
                });
            }
        }
    }

    if runtime_present {
        let root = exe.parent().unwrap_or_else(|| Path::new("."));
        check_build_metadata(root, registered, &mut drift_findings);
        let pushfps_dxgi = root.join("dxgi.dll").is_file();
        if pushfps_dxgi && config.launch.use_mfg_unlocker {
            drift_findings.push(DriftFinding {
                severity: "warn",
                code: "fg-stack-conflict",
                message: "PushFPS Native (dxgi.dll) is present alongside MFG-Unlocker enabled.".into(),
                remediation: "Disable MFG-Unlocker or remove dxgi.dll to avoid double-stacking frame generators.",
            });
        }
    }

    if !SUPPORTED_PREPARE_MODES.contains(&config.launch.prepare_mode.as_str()) {
        drift_findings.push(DriftFinding {
            severity: "warn",
            code: "unknown-prepare-mode",
            message: format!(
                "Saved prepareMode \"{}\" is not in the supported capability list.",
                config.launch.prepare_mode
            ),
            remediation: "Set Prepare Mode to fast, balanced, or full in Settings.",
        });
    }

    if runtime_family == "vodka" && (config.launch.heap_direct || config.launch.object_direct) {
        drift_findings.push(DriftFinding {
            severity: "info",
            code: "legacy-runtime-family",
            message: "Legacy runtime filename detected; verify LARP_HEAP_DIRECT / LARP_OBJECT_DIRECT support.".into(),
            remediation: "Prefer a current Subzki build for full capability alignment.",
        });
    }

    let hw = hardware::detect();
    let gpu_upload_heap_capable = hw
        .vram_bytes
        .map(|bytes| bytes >= 8 * 1024 * 1024 * 1024);
    let rebar_note = match hw.gpu.as_deref() {
        Some(name) => format!(
            "Detected primary GPU: {name}. ReBAR / GPU-upload heap capability is verified live by D3D12 OPTIONS16 in PC Setup."
        ),
        None => "Primary GPU adapter could not be queried for ReBAR / GPU-upload heap capability.".into(),
    };

    let status = if !runtime_present {
        "missing"
    } else if drift_findings.iter().any(|f| f.severity == "warn") {
        "drift"
    } else {
        "aligned"
    };

    RuntimeCapabilityManifest {
        runtime_present,
        exe_name,
        runtime_family,
        build_id: registered.map(|b| b.id.clone()),
        build_name: registered.map(|b| b.name.clone()),
        supported_prepare_modes: SUPPORTED_PREPARE_MODES.to_vec(),
        managed_env_vars: MANAGED_ENV_VARS.to_vec(),
        supported_settings_keys: settings::SETTINGS.iter().map(|s| s.key).collect(),
        gpu_upload_heap_capable,
        rebar_note,
        status,
        drift_findings,
    }
}

/// Installation health of a runner executable on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallHealth {
    Installed,
    Missing,
    Corrupt,
}

/// Upstream catalog availability of a runner release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamAvailability {
    Available,
    Withdrawn,
    Unknown,
}

/// Separated 3-state runner lifecycle view (XSEmu v0.7.9-inspired).
/// Withdrawn runners keep saves/settings untouched while disabling unavailable actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerLifecycle {
    pub health: InstallHealth,
    pub availability: UpstreamAvailability,
    pub can_install: bool,
    pub can_repair: bool,
    pub can_update: bool,
    pub preserves_user_data: bool,
}

/// Classifies local installation health without consulting upstream availability.
pub fn classify_runner_health(
    runtime_present: bool,
    metadata_invalid: bool,
    hash_mismatch: bool,
) -> InstallHealth {
    if !runtime_present {
        InstallHealth::Missing
    } else if metadata_invalid || hash_mismatch {
        InstallHealth::Corrupt
    } else {
        InstallHealth::Installed
    }
}

/// Derives allowed lifecycle actions from separated health and upstream availability.
pub fn runner_lifecycle(
    health: InstallHealth,
    availability: UpstreamAvailability,
    update_available: bool,
) -> RunnerLifecycle {
    let upstream_ok = availability == UpstreamAvailability::Available;
    RunnerLifecycle {
        health,
        availability,
        can_install: upstream_ok && health == InstallHealth::Missing,
        can_repair: upstream_ok && health == InstallHealth::Corrupt,
        can_update: upstream_ok && health == InstallHealth::Installed && update_available,
        preserves_user_data: true,
    }
}

#[tauri::command]
pub fn runtime_capabilities(
    state: State<'_, Launcher>,
    config: Config,
) -> Reply<RuntimeCapabilityManifest> {
    reply(Ok(inspect_capabilities(&state.base, &config)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_separates_health_availability_and_actions() {
        assert_eq!(classify_runner_health(false, false, false), InstallHealth::Missing);
        assert_eq!(classify_runner_health(true, true, false), InstallHealth::Corrupt);
        assert_eq!(classify_runner_health(true, false, true), InstallHealth::Corrupt);
        assert_eq!(classify_runner_health(true, false, false), InstallHealth::Installed);

        let withdrawn = runner_lifecycle(
            InstallHealth::Installed,
            UpstreamAvailability::Withdrawn,
            true,
        );
        assert!(!withdrawn.can_install);
        assert!(!withdrawn.can_repair);
        assert!(!withdrawn.can_update);
        assert!(withdrawn.preserves_user_data);

        let missing_avail = runner_lifecycle(
            InstallHealth::Missing,
            UpstreamAvailability::Available,
            false,
        );
        assert!(missing_avail.can_install);
        assert!(!missing_avail.can_repair);
        assert!(!missing_avail.can_update);

        let corrupt_avail = runner_lifecycle(
            InstallHealth::Corrupt,
            UpstreamAvailability::Available,
            true,
        );
        assert!(!corrupt_avail.can_install);
        assert!(corrupt_avail.can_repair);
        assert!(!corrupt_avail.can_update);

        let installed_unknown = runner_lifecycle(
            InstallHealth::Installed,
            UpstreamAvailability::Unknown,
            true,
        );
        assert!(!installed_unknown.can_update);
        assert!(installed_unknown.preserves_user_data);
    }
}
