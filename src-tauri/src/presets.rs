//! Editable Subzki performance presets (brief section 06).
//!
//! Built-in presets are compiled in; user edits are persisted as overrides in
//! `launcher-config.json` under `presets.overrides`. Applying a preset writes
//! only the real launcher fields and `settings.ini` keys that exist in this
//! codebase. No performance claim is attached to any preset: descriptions say
//! which fields change and what is experimental or unsupported.

use std::{
    collections::BTreeMap,
    path::Path,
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

pub const DEFAULT_PROFILE_ID: &str = "subzki-quality";
pub const CUSTOM_PRESET_ID: &str = "custom";

/// Launcher-side fields a preset controls. `None` means the field's default
/// (Auto) value; fields outside this struct (paths, resolution, ultrawide,
/// controller, entitlements, custom DLL paths) are never changed by a preset.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PresetLaunch {
    pub console: Option<String>,
    pub dlss_preset: Option<String>,
    /// Only `"hardware"` is a supported ray-tracing path in Sub-Box.
    pub rt: Option<String>,
    pub perf_overlay: Option<bool>,
    pub vsync: Option<bool>,
    pub allow_tearing: Option<bool>,
    pub subrender_workers: Option<u8>,
    pub async_compute: Option<bool>,
    pub lazy_pipelines: Option<bool>,
    pub kept_mips_mb: Option<u64>,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    pub texture_policy: Option<String>,
    pub quad_prewarm: Option<bool>,
    pub weather_fix: Option<bool>,
    pub rain_fix: Option<bool>,
    pub dlss_int8: Option<String>,
    pub use_mfg_unlocker: Option<bool>,
}

impl PresetLaunch {
    pub fn apply_to(&self, launch: &mut LaunchOptions) {
        let defaults = LaunchOptions::default();
        launch.console = self.console.clone().unwrap_or(defaults.console);
        if let Some(dlss_preset) = &self.dlss_preset {
            launch.dlss_preset = dlss_preset.clone();
        }
        launch.rt = self.rt.clone().unwrap_or(defaults.rt);
        launch.perf_overlay = self.perf_overlay.unwrap_or(defaults.perf_overlay);
        launch.vsync = self.vsync.unwrap_or(defaults.vsync);
        launch.allow_tearing = self.allow_tearing.unwrap_or(defaults.allow_tearing);
        launch.subrender_workers = self.subrender_workers.unwrap_or(defaults.subrender_workers);
        launch.async_compute = self.async_compute.unwrap_or(defaults.async_compute);
        launch.lazy_pipelines = self.lazy_pipelines.unwrap_or(defaults.lazy_pipelines);
        launch.kept_mips_mb = self.kept_mips_mb;
        launch.stream_budget = self.stream_budget;
        launch.card_budget = self.card_budget;
        launch.texture_policy = self.texture_policy.clone();
        launch.quad_prewarm = self.quad_prewarm.unwrap_or(defaults.quad_prewarm);
        launch.weather_fix = self.weather_fix.unwrap_or(defaults.weather_fix);
        launch.rain_fix = self.rain_fix.unwrap_or(defaults.rain_fix);
        launch.dlss_int8 = self.dlss_int8.clone().unwrap_or(defaults.dlss_int8);
        launch.use_mfg_unlocker = self.use_mfg_unlocker.unwrap_or(defaults.use_mfg_unlocker);
    }

    /// Captures the managed launch fields of `launch` (used to seed Custom or
    /// to preview the current configuration as a preset).
    pub fn from_launch(launch: &LaunchOptions) -> Self {
        Self {
            console: Some(launch.console.clone()),
            dlss_preset: Some(launch.dlss_preset.clone()),
            rt: Some(launch.rt.clone()),
            perf_overlay: Some(launch.perf_overlay),
            vsync: Some(launch.vsync),
            allow_tearing: Some(launch.allow_tearing),
            subrender_workers: Some(launch.subrender_workers),
            async_compute: Some(launch.async_compute),
            lazy_pipelines: Some(launch.lazy_pipelines),
            kept_mips_mb: launch.kept_mips_mb,
            stream_budget: launch.stream_budget,
            card_budget: launch.card_budget,
            texture_policy: launch.texture_policy.clone(),
            quad_prewarm: Some(launch.quad_prewarm),
            weather_fix: Some(launch.weather_fix),
            rain_fix: Some(launch.rain_fix),
            dlss_int8: Some(launch.dlss_int8.clone()),
            use_mfg_unlocker: Some(launch.use_mfg_unlocker),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformancePreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub launch: PresetLaunch,
    /// `settings.ini` keys this preset sets (lower-case schema keys; `"default"`
    /// clears an override).
    pub settings: BTreeMap<String, String>,
}

impl PerformancePreset {
    pub fn validate(&self) -> Result<()> {
        ensure!(is_builtin_id(&self.id), "Unknown preset id {}", self.id);
        let name = self.name.trim();
        ensure!(!name.is_empty() && name.chars().count() <= 60, "Preset name must be 1 to 60 characters");
        ensure!(self.description.chars().count() <= 500, "Preset description is too long (maximum 500 characters)");
        ensure!(
            self.launch.rt.as_deref().is_none_or(|v| v == "hardware"),
            "Only hardware ray tracing is supported"
        );
        ensure!(
            self.launch.texture_policy.as_deref().is_none_or(|v| matches!(v, "vram" | "full")),
            "Choose Auto, vram or full for the texture streaming policy"
        );
        let mut sample = LaunchOptions::default();
        self.launch.apply_to(&mut sample);
        validate_launch(&sample).context("Invalid preset launch options")?;
        validate_preset_settings(&self.settings)
    }
}

fn validate_preset_settings(changes: &BTreeMap<String, String>) -> Result<()> {
    for (key, value) in changes {
        let Some(def) = SETTINGS.iter().find(|def| def.key == key && !def.ini_only()) else {
            bail!("Unknown runtime setting {key}");
        };
        ensure!(!def.at_launch(), "{key} is a launch-only setting and is not stored by presets");
        ensure!(
            value == DEFAULT || def.choices.iter().any(|choice| choice.text == value),
            "Invalid value for {}: {value}",
            def.label
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PresetsConfig {
    /// User edits, keyed by built-in preset id. Missing entries use built-ins.
    pub overrides: BTreeMap<String, PerformancePreset>,
    /// Last preset applied through Sub-Box; `None` means no preset applied yet
    /// (fresh configs use the recorded default profile values).
    pub active_id: Option<String>,
}

impl Default for PresetsConfig {
    fn default() -> Self {
        Self {
            overrides: BTreeMap::new(),
            active_id: None,
        }
    }
}

/// `settings.ini` keys the preset system manages (all exist in the synced
/// runtime schema `crates/larp-game/src/settings.rs`).
pub const MANAGED_SETTING_KEYS: &[&str] = &[
    "upscaler",
    "upscaler_mode",
    "upscaler_sharpening",
    "frame_generation",
    "frame_generator",
    "ray_reconstruction",
    "reflex",
    "texture_detail",
    "rain_fix",
    "draw_scale",
    "crowd_density",
    "traffic_density",
];

pub const BUILTIN_PRESET_IDS: &[&str] = &[
    "subzki-balanced",
    "subzki-quality",
    "subzki-performance",
    "subzki-low-memory",
    "subzki-stability",
    "subzki-experimental",
    "series-s",
    "series-x",
    "custom",
];

pub fn is_builtin_id(id: &str) -> bool {
    BUILTIN_PRESET_IDS.contains(&id)
}

fn setting_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn launch(
    console: &str,
    kept_mips_mb: Option<u64>,
    texture_policy: Option<&str>,
    quad_prewarm: bool,
    rain_fix: bool,
    use_mfg_unlocker: bool,
) -> PresetLaunch {
    PresetLaunch {
        console: Some(console.to_owned()),
        // Leave the player's explicit DLSS model preset (e.g. K) intact on preset apply.
        dlss_preset: None,
        rt: Some("hardware".to_owned()),
        perf_overlay: Some(true),
        vsync: Some(false),
        allow_tearing: Some(true),
        subrender_workers: Some(0),
        async_compute: Some(true),
        lazy_pipelines: Some(false),
        kept_mips_mb,
        stream_budget: None,
        card_budget: None,
        texture_policy: texture_policy.map(str::to_owned),
        quad_prewarm: Some(quad_prewarm),
        weather_fix: Some(false),
        rain_fix: Some(rain_fix),
        dlss_int8: Some("off".to_owned()),
        use_mfg_unlocker: Some(use_mfg_unlocker),
    }
}

fn base_settings(upscaler_mode: &str, frame_generation: &str, frame_generator: &str, reflex: &str) -> BTreeMap<String, String> {
    setting_map(&[
        ("upscaler", "dlss"),
        ("upscaler_mode", upscaler_mode),
        ("upscaler_sharpening", DEFAULT),
        ("frame_generation", frame_generation),
        ("frame_generator", frame_generator),
        ("ray_reconstruction", "off"),
        ("reflex", reflex),
        ("texture_detail", "full"),
        ("rain_fix", DEFAULT),
        ("draw_scale", DEFAULT),
        ("crowd_density", DEFAULT),
        ("traffic_density", DEFAULT),
    ])
}

/// The built-in preset catalog. Values map onto existing launcher fields and
/// `settings.ini` schema keys only; see `AUDIT.md` for the field-to-brief map.
pub fn builtin_presets() -> Vec<PerformancePreset> {
    let quality_settings = base_settings("quality", "2x", "dlss", "on");
    let quality_launch = launch("series-x", Some(2048), None, false, false, true);
    let quality = PerformancePreset {
        id: DEFAULT_PROFILE_ID.to_owned(),
        name: "Subzki Quality".to_owned(),
        description: "Default target profile: Series X, DLSS Quality, DLSS Frame Generation 2x, hardware RT, Reflex on, 2048 MB VRAM mip cache, FPS overlay on. Requires the Streamline and MFG-Unlocker runtimes for DLSS Frame Generation.".to_owned(),
        launch: quality_launch.clone(),
        settings: quality_settings.clone(),
    };

    let balanced = PerformancePreset {
        id: "subzki-balanced".to_owned(),
        name: "Subzki Balanced".to_owned(),
        description: "Series X with DLSS Balanced, DLSS Frame Generation 2x, hardware RT and Reflex; VRAM mip cache left on Auto.".to_owned(),
        launch: launch("series-x", None, None, false, false, true),
        settings: base_settings("balanced", "2x", "dlss", "on"),
    };

    let performance = PerformancePreset {
        id: "subzki-performance".to_owned(),
        name: "Subzki Performance".to_owned(),
        description: "Series X with DLSS Performance, Reflex Boost, DLSS Frame Generation 2x and 2048 MB VRAM mip cache.".to_owned(),
        launch: launch("series-x", Some(2048), None, false, false, true),
        settings: base_settings("performance", "2x", "dlss", "boost"),
    };

    let low_memory = PerformancePreset {
        id: "subzki-low-memory".to_owned(),
        name: "Subzki Low Memory".to_owned(),
        description: "Series S console profile, Texture Detail -2 levels, frame generation off, 512 MB VRAM mip cache, 100% draw distance and 65% crowd/traffic density. Runtime pipeline retention (LARP_KEEP_GRAPHICS_PIPELINES) is not changed by this preset.".to_owned(),
        launch: launch("series-s", Some(512), Some("vram"), false, false, true),
        settings: setting_map(&[
            ("upscaler", "dlss"),
            ("upscaler_mode", "balanced"),
            ("upscaler_sharpening", DEFAULT),
            ("frame_generation", "off"),
            ("frame_generator", "dlss"),
            ("ray_reconstruction", "off"),
            ("reflex", "on"),
            ("texture_detail", "2 levels down"),
            ("rain_fix", DEFAULT),
            ("draw_scale", "100%"),
            ("crowd_density", "65%"),
            ("traffic_density", "65%"),
        ]),
    };

    let stability = PerformancePreset {
        id: "subzki-stability".to_owned(),
        name: "Subzki Stability".to_owned(),
        description: "Conservative profile: Series X, DLSS Quality, frame generation off, MFG-Unlocker off, Ray Reconstruction and Frame Warp off, Auto workers and Auto VRAM budgets. Hardware RT stays on (Sub-Box has no supported RT-off path).".to_owned(),
        launch: launch("series-x", None, None, false, false, false),
        settings: base_settings("quality", "off", "dlss", "on"),
    };

    let experimental = PerformancePreset {
        id: "subzki-experimental".to_owned(),
        name: "Subzki Experimental".to_owned(),
        description: "Opt-in and experimental fields: Texture streaming policy full, LOD quad prewarm, Rain Fix (LARP_RAIN_FIX), DLSS Ray Reconstruction (needs nvngx_dlssd.dll) and 2048 MB VRAM mip cache. Frame Warp stays off (nvngx_latewarp.dll is not shipped). Unverified on target hardware.".to_owned(),
        launch: launch("series-x", Some(2048), Some("full"), true, true, true),
        settings: {
            let mut map = base_settings("quality", "2x", "dlss", "on");
            map.insert("ray_reconstruction".into(), "on".into());
            map
        },
    };

    let series_s = PerformancePreset {
        id: "series-s".to_owned(),
        name: "Series S".to_owned(),
        description: "Series S console profile with DLSS Balanced (Native/DLAA is Series X only and is gated), DLSS Frame Generation 2x and runtime-default VRAM budgets.".to_owned(),
        launch: launch("series-s", None, None, false, false, true),
        settings: base_settings("balanced", "2x", "dlss", "on"),
    };

    let series_x = PerformancePreset {
        id: "series-x".to_owned(),
        name: "Series X".to_owned(),
        description: "Series X console profile with DLSS Quality, DLSS Frame Generation 2x, hardware RT and Reflex; VRAM budgets left on Auto.".to_owned(),
        launch: launch("series-x", None, None, false, false, true),
        settings: base_settings("quality", "2x", "dlss", "on"),
    };

    let custom = PerformancePreset {
        id: CUSTOM_PRESET_ID.to_owned(),
        name: "Custom".to_owned(),
        description: "Your editable profile. Starts as a copy of Subzki Quality; edit any field and save, or capture the current launcher configuration into it.".to_owned(),
        launch: quality_launch,
        settings: quality_settings,
    };

    vec![balanced, quality, performance, low_memory, stability, experimental, series_s, series_x, custom]
}

/// Built-in presets with user overrides applied, in the fixed display order.
pub fn effective_presets(config: &Config) -> Vec<PerformancePreset> {
    builtin_presets()
        .into_iter()
        .map(|preset| {
            config
                .presets
                .overrides
                .get(&preset.id)
                .cloned()
                .unwrap_or(preset)
        })
        .collect()
}

pub fn validate_presets(config: &Config) -> Result<()> {
    if let Some(active) = &config.presets.active_id {
        ensure!(is_builtin_id(active), "Unknown active preset {active}");
    }
    for (id, preset) in &config.presets.overrides {
        ensure!(is_builtin_id(id), "Unknown preset override {id}");
        ensure!(&preset.id == id, "Preset override id mismatch for {id}");
        preset.validate().with_context(|| format!("Preset {id}"))?;
    }
    Ok(())
}

/// Capability-aware adaptation applied when a preset is run on this PC.
/// Mirrors the frontend gates: non-NVIDIA GPUs fall back to FSR, Series S never
/// gets Native/DLAA, and small-VRAM cards get an advisory warning (no silent
/// quality downgrade). The stored preset definition is never modified.
pub fn adapt_preset_for_gpu(
    mut preset: PerformancePreset,
    gpu: Option<&str>,
    vram_bytes: Option<usize>,
) -> (PerformancePreset, Vec<String>) {
    let mut warnings = Vec::new();
    let gpu_label = gpu.unwrap_or("not detected");
    let nvidia = gpu.is_some_and(|name| name.to_ascii_lowercase().contains("nvidia"));
    if !nvidia {
        let mut changed: Vec<&str> = Vec::new();
        if preset.settings.get("upscaler").map(String::as_str) == Some("dlss") {
            preset.settings.insert("upscaler".into(), "fsr".into());
            changed.push("upscaler dlss -> fsr");
        }
        if preset.settings.get("upscaler_mode").map(String::as_str) == Some("native") {
            preset.settings.insert("upscaler_mode".into(), "quality".into());
            changed.push("upscaler_mode native -> quality");
        }
        if preset.settings.get("frame_generator").map(String::as_str) == Some("dlss") {
            preset.settings.insert("frame_generator".into(), "fsr".into());
            changed.push("frame_generator dlss -> fsr");
        }
        if preset.settings.get("ray_reconstruction").map(String::as_str) == Some("on") {
            preset.settings.insert("ray_reconstruction".into(), "off".into());
            changed.push("ray_reconstruction on -> off");
        }
        preset.launch.dlss_preset = Some("default".into());
        preset.launch.dlss_int8 = Some("off".into());
        preset.launch.use_mfg_unlocker = Some(false);
        if changed.is_empty() {
            warnings.push(format!(
                "GPU is not detected as NVIDIA ({gpu_label}): DLSS-only options were disabled and the Subzki runtime's NVIDIA-targeted path is unsupported on this GPU."
            ));
        } else {
            warnings.push(format!(
                "GPU is not detected as NVIDIA ({gpu_label}): switched {} and disabled DLSS-only options. The Subzki runtime's NVIDIA-targeted path is unsupported on this GPU.",
                changed.join(", ")
            ));
        }
    }
    if preset.launch.console.as_deref() == Some("series-s")
        && preset.settings.get("upscaler_mode").map(String::as_str) == Some("native")
    {
        preset.settings.insert("upscaler_mode".into(), "quality".into());
        warnings.push("Series S does not support Native/DLAA: upscaler_mode switched to quality.".into());
    }
    if let Some(bytes) = vram_bytes {
        let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        if gb > 0.0 && gb < 11.0 && preset.launch.console.as_deref() == Some("series-x") {
            warnings.push(format!(
                "Detected GPU memory is {gb:.0} GB: Subzki Low Memory or Series S may fit better on this card."
            ));
        }
    }
    (preset, warnings)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPresetOutcome {
    pub presets: Vec<PerformancePreset>,
    pub config: Config,
    pub applied_id: String,
    /// Resulting `settings.ini` values after applying (empty when not written).
    pub settings: Values,
    pub warnings: Vec<String>,
    pub settings_written: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdate {
    pub presets: Vec<PerformancePreset>,
    pub config: Config,
}

/// Applies preset `id` to `config` (and `settings.ini` when the data directory
/// is configured), saves the config and returns the outcome. Pure of Tauri so
/// unit tests can exercise it with temporary directories.
pub fn apply_preset_core(
    base: &Path,
    config: &Config,
    id: &str,
    gpu: Option<&str>,
    vram_bytes: Option<usize>,
) -> Result<ApplyPresetOutcome> {
    let effective = effective_presets(config);
    let Some(preset) = effective.into_iter().find(|preset| preset.id == id) else {
        bail!("Unknown preset");
    };
    let (adapted, mut warnings) = adapt_preset_for_gpu(preset, gpu, vram_bytes);
    let mut next = config.clone();
    adapted.launch.apply_to(&mut next.launch);
    let (settings, settings_written) = if next.paths.data_dir.as_os_str().is_empty() {
        warnings.push(
            "Data directory is not set: runtime settings.ini was not written. Choose it in Settings -> Game & Paths and apply the preset again."
                .into(),
        );
        (Values::new(), false)
    } else {
        let dir = crate::config::data_dir(&next.paths.data_dir)?;
        let values = crate::settings::save(&dir, &adapted.settings)?;
        (values, true)
    };
    next.presets.active_id = Some(adapted.id.clone());
    next.save(base)?;
    let presets = effective_presets(&next);
    Ok(ApplyPresetOutcome {
        presets,
        config: next,
        applied_id: adapted.id,
        settings,
        warnings,
        settings_written,
    })
}

fn save_preset_core(base: &Path, config: &Config, mut preset: PerformancePreset) -> Result<PresetUpdate> {
    preset.name = preset.name.trim().to_owned();
    preset.description = preset.description.trim().to_owned();
    preset.validate()?;
    let mut next = config.clone();
    next.presets.overrides.insert(preset.id.clone(), preset);
    next.save(base)?;
    Ok(PresetUpdate {
        presets: effective_presets(&next),
        config: next,
    })
}

fn capture_custom_core(base: &Path, config: &Config) -> Result<PresetUpdate> {
    let mut custom = effective_presets(config)
        .into_iter()
        .find(|preset| preset.id == CUSTOM_PRESET_ID)
        .context("Custom preset missing")?;
    custom.launch = PresetLaunch::from_launch(&config.launch);
    let mut settings = BTreeMap::new();
    if config.paths.data_dir.as_os_str().is_empty() {
        for key in MANAGED_SETTING_KEYS {
            settings.insert((*key).to_owned(), DEFAULT.to_owned());
        }
    } else {
        let dir = crate::config::data_dir(&config.paths.data_dir)?;
        let values = crate::settings::load(&dir)?;
        for key in MANAGED_SETTING_KEYS {
            settings.insert(
                (*key).to_owned(),
                values.get(*key).cloned().unwrap_or_else(|| DEFAULT.to_owned()),
            );
        }
    }
    custom.settings = settings;
    save_preset_core(base, config, custom)
}

fn reset_preset_core(base: &Path, config: &Config, id: &str) -> Result<PresetUpdate> {
    ensure!(is_builtin_id(id), "Unknown preset");
    let mut next = config.clone();
    next.presets.overrides.remove(id);
    next.save(base)?;
    Ok(PresetUpdate {
        presets: effective_presets(&next),
        config: next,
    })
}

#[tauri::command]
pub fn apply_preset(state: State<'_, Launcher>, config: Config, id: String) -> Reply<ApplyPresetOutcome> {
    reply((|| {
        let hardware = crate::hardware::detect();
        apply_preset_core(
            &state.base,
            &config,
            &id,
            hardware.gpu.as_deref(),
            hardware.vram_bytes,
        )
    })())
}

#[tauri::command]
pub fn save_preset(state: State<'_, Launcher>, config: Config, preset: PerformancePreset) -> Reply<PresetUpdate> {
    reply(save_preset_core(&state.base, &config, preset))
}

#[tauri::command]
pub fn reset_preset(state: State<'_, Launcher>, config: Config, id: String) -> Reply<PresetUpdate> {
    reply(reset_preset_core(&state.base, &config, &id))
}

/// Snapshots the current launcher launch fields and managed `settings.ini`
/// values into the Custom preset (saved immediately).
#[tauri::command]
pub fn capture_custom_preset(state: State<'_, Launcher>, config: Config) -> Reply<PresetUpdate> {
    reply(capture_custom_core(&state.base, &config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Paths, Theme};

    fn test_config(base: &Path) -> Config {
        let mut config = Config::initial(base);
        config.paths = Paths {
            data_dir: base.join("data"),
            ..Paths::default()
        };
        config.theme = Theme::default();
        config
    }

    #[test]
    fn builtin_catalog_has_all_spec_presets_in_order_and_valid_fields() {
        let presets = builtin_presets();
        let names: Vec<&str> = presets.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Subzki Balanced",
                "Subzki Quality",
                "Subzki Performance",
                "Subzki Low Memory",
                "Subzki Stability",
                "Subzki Experimental",
                "Series S",
                "Series X",
                "Custom"
            ]
        );
        assert_eq!(presets.len(), BUILTIN_PRESET_IDS.len());
        for preset in &presets {
            preset.validate().unwrap_or_else(|e| panic!("{} invalid: {e:#}", preset.id));
        }
        // Frame Warp is F10/ini-only in the runtime schema (not writable by presets);
        // presets never enable it.
        for preset in &presets {
            assert!(!preset.settings.contains_key("frame_warp"), "{}", preset.id);
        }
        // Target profile carries the brief's real launcher/settings fields.
        let quality = presets.iter().find(|p| p.id == DEFAULT_PROFILE_ID).unwrap();
        assert_eq!(quality.launch.console.as_deref(), Some("series-x"));
        assert_eq!(quality.launch.kept_mips_mb, Some(2048));
        assert_eq!(quality.settings.get("upscaler").map(String::as_str), Some("dlss"));
        assert_eq!(quality.settings.get("upscaler_mode").map(String::as_str), Some("quality"));
        assert_eq!(quality.settings.get("frame_generation").map(String::as_str), Some("2x"));
        assert_eq!(quality.settings.get("frame_generator").map(String::as_str), Some("dlss"));
        assert_eq!(quality.settings.get("reflex").map(String::as_str), Some("on"));
        assert_eq!(quality.settings.get("ray_reconstruction").map(String::as_str), Some("off"));
        // Series S never carries Native/DLAA.
        let series_s = presets.iter().find(|p| p.id == "series-s").unwrap();
        assert_eq!(series_s.launch.console.as_deref(), Some("series-s"));
        assert_ne!(series_s.settings.get("upscaler_mode").map(String::as_str), Some("native"));
        // Experimental opts into the honest experimental fields only.
        let experimental = presets.iter().find(|p| p.id == "subzki-experimental").unwrap();
        assert_eq!(experimental.launch.rain_fix, Some(true));
        assert_eq!(experimental.launch.quad_prewarm, Some(true));
        assert_eq!(experimental.launch.texture_policy.as_deref(), Some("full"));
        assert_eq!(experimental.settings.get("ray_reconstruction").map(String::as_str), Some("on"));
        assert!(!experimental.settings.contains_key("frame_warp"));
    }

    #[test]
    fn fresh_defaults_are_the_target_profile_and_existing_configs_keep_values() {
        let defaults = LaunchOptions::default();
        assert_eq!(defaults.console, "series-x");
        assert_eq!(defaults.resolution, "3440x1440");
        assert!(defaults.ultrawide);
        assert!(defaults.perf_overlay);
        assert_eq!(defaults.kept_mips_mb, Some(2048));
        assert_eq!(defaults.rt, "hardware");
        assert_eq!(defaults.dlss_preset, "default");
        assert!(defaults.use_mfg_unlocker);
        assert!(defaults.allow_tearing && !defaults.vsync);
        assert!(!defaults.rain_fix);
        defaults_check_valid(&defaults);

        // A saved older profile (series-s, overlay off, Auto resolution) keeps its values on load.
        let temp = tempfile::tempdir().unwrap();
        let legacy = r#"{
            "paths": {},
            "launch": { "console": "series-s", "resolution": "default", "perfOverlay": false, "ultrawide": false, "keptMipsMb": null, "workersReviewed": true },
            "theme": { "preset": "subbox", "colors": {} }
        }"#;
        std::fs::write(temp.path().join("launcher-config.json"), legacy).unwrap();
        let loaded = Config::load(temp.path()).unwrap();
        assert_eq!(loaded.launch.console, "series-s");
        assert_eq!(loaded.launch.resolution, "default");
        assert!(!loaded.launch.perf_overlay);
        assert!(!loaded.launch.ultrawide);
        assert_eq!(loaded.launch.kept_mips_mb, None);
        // New fields absent from the old file fall back to the new defaults without rewriting the file.
        assert!(!loaded.launch.rain_fix);
        assert!(loaded.presets.active_id.is_none());
        assert!(loaded.presets.overrides.is_empty());
        assert_eq!(std::fs::read_to_string(temp.path().join("launcher-config.json")).unwrap(), legacy);
    }

    fn defaults_check_valid(launch: &LaunchOptions) {
        let mut config = Config::default();
        config.launch = launch.clone();
        config.validate().expect("default launch options must validate");
    }

    #[test]
    fn presets_are_editable_overrides_and_survive_config_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let config = test_config(base);
        let presets = effective_presets(&config);
        let mut custom = presets.iter().find(|p| p.id == "custom").unwrap().clone();
        custom.name = "My Balanced".into();
        custom.description = "Custom test profile".into();
        custom.launch.console = Some("series-s".into());
        custom.launch.kept_mips_mb = Some(768);
        custom.launch.stream_budget = Some(6144);
        custom.launch.subrender_workers = Some(5);
        custom.settings.insert("upscaler_mode".into(), "balanced".into());
        custom.settings.insert("frame_generation".into(), "off".into());
        let update = save_preset_core(base, &config, custom.clone()).unwrap();
        let stored_custom = update.presets.iter().find(|p| p.id == "custom").unwrap();
        assert_eq!(stored_custom.name, "My Balanced");
        assert_eq!(stored_custom.settings.get("upscaler_mode").map(String::as_str), Some("balanced"));
        assert_eq!(stored_custom.launch.kept_mips_mb, Some(768));

        // Edit a built-in too; the built-in id keeps its place in the catalog.
        let mut balanced = update.presets.iter().find(|p| p.id == "subzki-balanced").unwrap().clone();
        balanced.description = "Edited by user".into();
        balanced.settings.insert("upscaler_mode".into(), "performance".into());
        let update = save_preset_core(base, &update.config, balanced).unwrap();
        assert_eq!(update.presets[0].id, "subzki-balanced");
        assert_eq!(update.presets[0].description, "Edited by user");

        // Persisted in launcher-config.json with camelCase keys and reloadable.
        let reloaded = Config::load(base).unwrap();
        assert_eq!(reloaded.presets.overrides.len(), 2);
        let reloaded_presets = effective_presets(&reloaded);
        assert_eq!(reloaded_presets[0].settings.get("upscaler_mode").map(String::as_str), Some("performance"));
        assert_eq!(reloaded_presets.iter().find(|p| p.id == "custom").unwrap().name, "My Balanced");

        // Reset removes the override and restores the built-in definition.
        let reset = reset_preset_core(base, &reloaded, "subzki-balanced").unwrap();
        assert_eq!(reset.presets[0].description, builtin_presets()[0].description);
        assert_eq!(reset.config.presets.overrides.len(), 1);
    }

    #[test]
    fn validation_rejects_unknown_ids_bad_values_and_launch_only_settings() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let config = test_config(base);

        let mut bad = builtin_presets()[0].clone();
        bad.id = "not-a-preset".into();
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.launch.console = Some("series-z".into());
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.launch.rt = Some("off".into());
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.launch.texture_policy = Some("turbo".into());
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.settings.insert("upscaler_mode".into(), "ultra-mega".into());
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.settings.insert("resolution".into(), "1920x1080".into());
        assert!(save_preset_core(base, &config, bad).unwrap_err().to_string().contains("launch-only"));

        let mut bad = builtin_presets()[0].clone();
        bad.settings.insert("not_a_setting".into(), "on".into());
        assert!(save_preset_core(base, &config, bad).is_err());

        let mut bad = builtin_presets()[0].clone();
        bad.name = "   ".into();
        assert!(save_preset_core(base, &config, bad).is_err());

        // Failed saves leave config untouched on disk.
        assert!(!base.join("launcher-config.json").exists());
    }

    #[test]
    fn apply_preset_writes_real_config_and_settings_ini_for_nvidia_target() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let config = test_config(base);
        let outcome = apply_preset_core(
            base,
            &config,
            DEFAULT_PROFILE_ID,
            Some("NVIDIA GeForce RTX 4070 Ti SUPER"),
            Some(16 * 1024 * 1024 * 1024),
        )
        .unwrap();
        assert!(outcome.settings_written);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        assert_eq!(outcome.config.presets.active_id.as_deref(), Some(DEFAULT_PROFILE_ID));

        // Launch fields written to launcher-config.json.
        let reloaded = Config::load(base).unwrap();
        assert_eq!(reloaded.launch.console, "series-x");
        assert_eq!(reloaded.launch.kept_mips_mb, Some(2048));
        assert!(reloaded.launch.perf_overlay);
        assert_eq!(reloaded.presets.active_id.as_deref(), Some(DEFAULT_PROFILE_ID));

        // Runtime settings written to settings.ini in the configured data folder.
        let values = crate::settings::load(&base.join("data")).unwrap();
        assert_eq!(values.get("upscaler").map(String::as_str), Some("dlss"));
        assert_eq!(values.get("upscaler_mode").map(String::as_str), Some("quality"));
        assert_eq!(values.get("frame_generation").map(String::as_str), Some("2x"));
        assert_eq!(values.get("frame_generator").map(String::as_str), Some("dlss"));
        assert_eq!(values.get("ray_reconstruction").map(String::as_str), Some("off"));
        assert_eq!(values.get("reflex").map(String::as_str), Some("on"));
        assert!(!values.contains_key("frame_warp"), "frame_warp is ini-only and must not be written by presets");
        assert_eq!(values.get("texture_detail").map(String::as_str), Some("full"));
        assert_eq!(outcome.settings, values);
    }

    #[test]
    fn apply_preset_adapts_to_non_nvidia_and_small_vram_with_warnings() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let config = test_config(base);
        let outcome = apply_preset_core(
            base,
            &config,
            "subzki-experimental",
            Some("AMD Radeon RX 9070 XT"),
            Some(8 * 1024 * 1024 * 1024),
        )
        .unwrap();
        assert!(outcome.settings_written);
        assert_eq!(outcome.settings.get("upscaler").map(String::as_str), Some("fsr"));
        assert_eq!(outcome.settings.get("frame_generator").map(String::as_str), Some("fsr"));
        assert_eq!(outcome.settings.get("ray_reconstruction").map(String::as_str), Some("off"));
        // Rain Fix is not NVIDIA-specific and stays opted in when the user chose Experimental.
        assert_eq!(outcome.config.launch.rain_fix, true);
        assert_eq!(outcome.config.launch.use_mfg_unlocker, false);
        assert!(outcome.warnings.iter().any(|w| w.contains("not detected as NVIDIA")), "{:?}", outcome.warnings);
        assert!(outcome.warnings.iter().any(|w| w.contains("8 GB")), "{:?}", outcome.warnings);

        // Unknown GPU is treated as non-NVIDIA, never assumed.
        let outcome = apply_preset_core(base, &config, "subzki-quality", None, None).unwrap();
        assert_eq!(outcome.settings.get("upscaler").map(String::as_str), Some("fsr"));
        assert_eq!(outcome.config.launch.dlss_int8, "off");
        assert!(outcome.warnings[0].contains("not detected"));
    }

    #[test]
    fn apply_preset_series_s_gate_and_missing_data_dir_warning() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let mut config = test_config(base);
        // Custom override asking for native on Series S is adapted on apply.
        let mut custom = builtin_presets().iter().find(|p| p.id == "custom").unwrap().clone();
        custom.launch.console = Some("series-s".into());
        custom.settings.insert("upscaler_mode".into(), "native".into());
        let update = save_preset_core(base, &config, custom).unwrap();
        let outcome = apply_preset_core(
            base,
            &update.config,
            "custom",
            Some("NVIDIA GeForce RTX 4070 Ti SUPER"),
            Some(16 * 1024 * 1024 * 1024),
        )
        .unwrap();
        assert_eq!(outcome.settings.get("upscaler_mode").map(String::as_str), Some("quality"));
        assert!(outcome.warnings.iter().any(|w| w.contains("Series S does not support Native")));

        // No data directory: launch fields still apply, settings.ini is not written and a warning is returned.
        config.paths.data_dir = Default::default();
        let outcome = apply_preset_core(base, &config, "subzki-low-memory", Some("NVIDIA"), None).unwrap();
        assert!(!outcome.settings_written);
        assert!(outcome.settings.is_empty());
        assert!(outcome.warnings.iter().any(|w| w.contains("Data directory is not set")));
        let low = outcome.config.launch;
        assert_eq!(low.console, "series-s");
        assert_eq!(low.kept_mips_mb, Some(512));
        assert_eq!(low.texture_policy.as_deref(), Some("vram"));
    }

    #[test]
    fn capture_custom_preset_snapshots_current_launch_and_managed_settings() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let mut config = test_config(base);
        config.launch.console = "series-s".into();
        config.launch.kept_mips_mb = Some(640);
        config.launch.rain_fix = true;
        config.launch.perf_overlay = false;
        let dir = crate::config::data_dir(&config.paths.data_dir).unwrap();
        crate::settings::save(
            &dir,
            &Values::from([
                ("upscaler_mode".into(), "balanced".into()),
                ("frame_generation".into(), "off".into()),
                ("rain_fix".into(), "on".into()),
            ]),
        )
        .unwrap();
        let update = capture_custom_core(base, &config).unwrap();
        let custom = update.presets.iter().find(|p| p.id == "custom").unwrap();
        assert_eq!(custom.launch.console.as_deref(), Some("series-s"));
        assert_eq!(custom.launch.kept_mips_mb, Some(640));
        assert_eq!(custom.launch.rain_fix, Some(true));
        assert_eq!(custom.launch.perf_overlay, Some(false));
        assert_eq!(custom.settings.get("upscaler_mode").map(String::as_str), Some("balanced"));
        assert_eq!(custom.settings.get("frame_generation").map(String::as_str), Some("off"));
        assert_eq!(custom.settings.get("rain_fix").map(String::as_str), Some("on"));
        assert_eq!(custom.settings.get("upscaler").map(String::as_str), Some(DEFAULT));
        assert_eq!(custom.settings.len(), MANAGED_SETTING_KEYS.len());
        // The snapshot is persisted as an override and reloads.
        let reloaded = Config::load(base).unwrap();
        let stored = reloaded.presets.overrides.get("custom").unwrap();
        assert_eq!(stored.launch.console.as_deref(), Some("series-s"));
        assert_eq!(stored.settings.len(), MANAGED_SETTING_KEYS.len());
    }

    #[test]
    fn builtin_preset_apply_preserves_explicit_dlss_preset_k_unless_overridden() {
        let preset = builtin_presets().into_iter().find(|p| p.id == "subzki-quality").unwrap();
        let mut launch = LaunchOptions::default();
        launch.dlss_preset = "K".into();
        preset.launch.apply_to(&mut launch);
        assert_eq!(launch.dlss_preset, "K");
        preset.validate().unwrap();

        let mut explicit = preset.launch.clone();
        explicit.dlss_preset = Some("default".to_owned());
        explicit.apply_to(&mut launch);
        assert_eq!(launch.dlss_preset, "default");
    }

    #[test]
    fn preset_launch_round_trips_managed_fields_without_touching_others() {
        let mut original = LaunchOptions::default();
        original.console = "series-s".into();
        original.kept_mips_mb = Some(333);
        original.texture_policy = Some("full".into());
        original.stream_budget = Some(4096);
        original.rain_fix = true;
        original.quad_prewarm = true;
        // Fields outside PresetLaunch must survive apply_to unchanged.
        original.mfg_unlocker = "D:/custom/MFGUnlocker.dll".into();
        original.ultimate_edition = true;
        original.ds_triggers = false;
        original.mip_bias = Some(-0.25);
        original.resolution = "1920x1080".into();
        original.ultrawide = false;
        let captured = PresetLaunch::from_launch(&original);
        // Start from a different launch config carrying its own non-managed fields.
        let mut target = LaunchOptions::default();
        target.mfg_unlocker = std::path::PathBuf::from("D:/custom/MFGUnlocker.dll");
        target.ultimate_edition = true;
        target.ds_triggers = false;
        target.mip_bias = Some(-0.25);
        target.resolution = "1920x1080".into();
        target.ultrawide = false;
        captured.apply_to(&mut target);
        assert_eq!(target.console, original.console);
        assert_eq!(target.kept_mips_mb, original.kept_mips_mb);
        assert_eq!(target.texture_policy, original.texture_policy);
        assert_eq!(target.stream_budget, original.stream_budget);
        assert!(target.rain_fix && target.quad_prewarm);
        assert_eq!(target.mfg_unlocker, std::path::PathBuf::from("D:/custom/MFGUnlocker.dll"));
        assert!(target.ultimate_edition);
        assert!(!target.ds_triggers);
        assert_eq!(target.mip_bias, Some(-0.25));
        assert_eq!(target.resolution, "1920x1080");
        assert!(!target.ultrawide);
    }

    #[test]
    fn subps_and_two_pass_nr_settings_validate_against_synced_schema() {
        let valid = setting_map(&[
            ("frame_generator", "subps"),
            ("neural_rendering_passes", "2"),
            ("neural_rendering_pass2_scale", "50%"),
            ("neural_rendering_borrow", "1/8"),
        ]);
        validate_preset_settings(&valid).expect("subps and 2-pass NR values should validate");

        let invalid = setting_map(&[("neural_rendering_passes", "3")]);
        assert!(validate_preset_settings(&invalid).is_err());
    }
}
