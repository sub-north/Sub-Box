#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod builds;
mod cache;
mod capabilities;
mod config;
mod hardware;
mod migrate;
mod mods;
mod pcsetup;
mod presets;
mod process;
mod profiles;
mod runtimes;
mod save_studio;
mod saves;
mod session;
mod settings;
mod snapshots;
mod updater;
mod util;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, ensure};
use config::{Config, LaunchOptions, validate_path};
use serde::Serialize;
use settings::Values;
use tauri::{AppHandle, Manager, State, WindowEvent, async_runtime};

#[derive(Clone)]
struct Launcher {
    pub(crate) base: PathBuf,
    operations: Arc<Mutex<()>>,
    settings_io: Arc<Mutex<()>>,
    pub(crate) runner: process::Runner,
    pub(crate) save_editor_detached: Arc<std::sync::atomic::AtomicBool>,
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    app_version: String,
    config: Config,
    config_path: PathBuf,
    default_launch: LaunchOptions,
    definitions: Vec<settings::Definition>,
    notice: Option<String>,
    last_session: Option<session::LastSession>,
    /// Effective performance presets (built-ins merged with user overrides).
    presets: Vec<presets::PerformancePreset>,
}

#[tauri::command]
fn bootstrap(state: State<'_, Launcher>) -> Bootstrap {
    let (config, notice) = match Config::load(&state.base) {
        Ok(config) => (config, None),
        Err(error) => (Config::initial(&state.base), Some(format!("{error:#}"))),
    };
    let presets = presets::effective_presets(&config);
    Bootstrap {
        app_version: updater::CURRENT_VERSION.to_owned(),
        config,
        config_path: state.base.join("launcher-config.json"),
        default_launch: LaunchOptions::default(),
        definitions: settings::definitions(),
        notice,
        last_session: session::read(&state.base),
        presets,
    }
}

#[tauri::command]
fn hardware_info() -> hardware::Hardware {
    hardware::detect()
}

#[tauri::command]
fn check_path(key: String, path: PathBuf) -> Reply<()> {
    reply(validate_path(&key, &path))
}

#[tauri::command]
fn save_config(state: State<'_, Launcher>, config: Config) -> Reply<()> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config.save(&state.base))
}

#[tauri::command]
fn load_settings(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load(&dir)))
}

#[tauri::command]
fn save_settings(state: State<'_, Launcher>, data_dir: PathBuf, changes: Values) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save(&dir, &changes)))
}

#[tauri::command]
fn has_settings_backup(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<bool> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::has_settings_backup(&dir)))
}

#[tauri::command]
fn apply_ps5_pro_preset(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::apply_ps5_pro_preset(&dir)))
}

#[tauri::command]
fn restore_settings_backup(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::restore_settings_backup(&dir)))
}

#[tauri::command]
fn load_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::load(&target))
}

#[tauri::command]
fn save_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    bindings: bindings::Bindings,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings))
}

#[tauri::command]
fn reset_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings::Bindings::default()))
}

#[tauri::command]
fn start_process(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    kind: process::Kind,
    changes: Values,
) -> Reply<()> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| "Runtime installation is in progress".to_owned())?;
    let _settings = state.settings_io.lock().unwrap();
    reply(state.runner.start(app, &state.base, config, kind, changes))
}

#[tauri::command]
fn stop_process(state: State<'_, Launcher>) -> Reply<()> {
    reply(state.runner.stop())
}

#[tauri::command]
async fn runtime_status(
    larp_exe: PathBuf,
    shader_replace: Option<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    async_runtime::spawn_blocking(move || {
        let root = process::runtime_dir(&larp_exe).ok();
        runtimes::list(root.as_deref(), shader_replace.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

fn runtime_operation(
    state: &Launcher,
    exe: &Path,
    shader_replace: Option<&Path>,
    action: impl FnOnce(&Path) -> Result<()>,
) -> Result<Vec<runtimes::Status>> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| anyhow::anyhow!("An installation is already in progress"))?;
    ensure!(
        !state.runner.busy(),
        "Stop the current LARP operation before installing runtimes"
    );
    let root = process::runtime_dir(exe)?;
    action(&root)?;
    Ok(runtimes::list(Some(&root), shader_replace))
}

#[tauri::command]
async fn install_runtimes(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    shader_replace: Option<PathBuf>,
    id: Option<String>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(
            &state,
            &larp_exe,
            shader_replace.as_deref(),
            |root| runtimes::install(&app, root, id.as_deref()),
        ))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_runtime(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    shader_replace: Option<PathBuf>,
    id: String,
    files: Vec<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(
            &state,
            &larp_exe,
            shader_replace.as_deref(),
            |root| runtimes::import(&app, root, &id, &files),
        ))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn scan_runtime_sources(extra_paths: Option<Vec<PathBuf>>) -> Reply<runtimes::ScanReport> {
    async_runtime::spawn_blocking(move || {
        runtimes::scan_sources(&extra_paths.unwrap_or_default())
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn import_shader_pack(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    shader_replace: Option<PathBuf>,
    source_dir: PathBuf,
) -> Reply<runtimes::ShaderPackImport> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply((|| {
            let _operation = state
                .operations
                .try_lock()
                .map_err(|_| anyhow::anyhow!("An installation is already in progress"))?;
            ensure!(
                !state.runner.busy(),
                "Stop the current Subzki operation before importing shaders"
            );
            let root = process::runtime_dir(&larp_exe)?;
            let dir = runtimes::shader_pack_dir(&root, shader_replace.as_deref());
            runtimes::import_shader_pack(&source_dir, &dir)
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn check_update() -> Reply<updater::UpdateInfo> {
    async_runtime::spawn_blocking(|| reply(updater::check()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
) -> Reply<updater::UpdateInfo> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply((|| {
            let _operation = state
                .operations
                .try_lock()
                .map_err(|_| anyhow::anyhow!("Another installation or update is already in progress"))?;
            ensure!(
                !state.runner.busy(),
                "Stop Sub-Box before installing an update"
            );
            updater::install_and_restart(&app, &state.base, &larp_exe)
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Launcher-only community links. Package/runtime links (PushFPS, Latewarp,
/// Agility, DLSS, FSR, XeSS, Streamline, MFG, NR, SDL, DepotDownloader) live
/// exclusively in `runtimes.rs` and are resolved via `runtimes::link_url`.
const COMMUNITY_LINKS: &[(&str, &str)] = &[
    // Legal attribution links (GPL-3.0 upstream projects) and vendor pages.
    ("upstream-vodka", "https://github.com/skuza-oss/vodka"),
    ("upstream-tequila", "https://github.com/recompdev/tequila"),
    ("nvidia-driver", "https://www.nvidia.com/en-us/geforce/drivers/"),
    ("vcredist-x64", "https://aka.ms/vs/17/release/vc_redist.x64.exe"),
    (
        "vcredist-info",
        "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist",
    ),
];

/// The folder `tequila.exe` runs from (its runtimes, the MFG ini), or the
/// launcher's own folder when tequila.exe is not chosen yet.
fn runtime_root(state: &Launcher, config: &Config) -> PathBuf {
    process::runtime_dir(&config.paths.larp_exe).unwrap_or_else(|_| state.base.clone())
}

#[tauri::command]
async fn pc_checks(state: State<'_, Launcher>, config: Config, console: String, texture: String) -> Reply<Vec<pcsetup::Check>> {
    let root = runtime_root(&state, &config);
    async_runtime::spawn_blocking(move || pcsetup::run_checks(&config, &root, &console, &texture))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn pc_fix(state: State<'_, Launcher>, config: Config, id: String) -> Reply<String> {
    let root = runtime_root(&state, &config);
    let result = async_runtime::spawn_blocking(move || pcsetup::apply(&id, &config, &root))
        .await
        .map_err(|error| error.to_string())?;
    reply(result)
}

#[tauri::command]
fn find_saves(data_dir: PathBuf, extra: Option<PathBuf>) -> Vec<pcsetup::SaveSource> {
    pcsetup::find_saves(&data_dir, extra.as_deref())
}

#[tauri::command]
fn import_saves(state: State<'_, Launcher>, source: PathBuf, data_dir: PathBuf) -> Reply<String> {
    let _settings = state.settings_io.lock().unwrap();
    reply(pcsetup::import_saves(&source, &data_dir))
}

#[tauri::command]
fn inspect_vodka_profile(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
    custom_dir: Option<PathBuf>,
) -> migrate::VodkaProfilePreview {
    migrate::inspect_vodka_profile(&state.base, &data_dir, custom_dir.as_deref())
}

#[tauri::command]
fn import_from_vodka(
    state: State<'_, Launcher>,
    config: Config,
    source_dir: PathBuf,
    options: migrate::VodkaImportOptions,
) -> Reply<migrate::VodkaImportReport> {
    let _settings = state.settings_io.lock().unwrap();
    reply(migrate::import_from_vodka(
        &state.base,
        config,
        &source_dir,
        &options,
    ))
}

#[tauri::command]
fn open_link(name: String) -> Reply<()> {
    reply((|| {
        let url = runtimes::link_url(&name)
            .or_else(|| {
                COMMUNITY_LINKS
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, url)| *url)
            })
            .context("Unknown link")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(url)
            .spawn()
            .context("Opening the link in your browser")?;
        Ok(())
    })())
}

#[tauri::command]
fn open_logs(state: State<'_, Launcher>) -> Reply<()> {
    reply((|| {
        let logs = state.base.join("logs");
        fs::create_dir_all(&logs).context("Creating the logs folder")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(logs)
            .spawn()
            .context("Opening the logs folder")?;
        Ok(())
    })())
}

/// The build's identity (`build.rs`), kept in the executable as
/// `SUB-BOX-BUILD-ID:<id>;`.
#[used]
static BUILD_ID: &str = concat!("SUB-BOX-BUILD-ID:", env!("SUB_BOX_BUILD_ID"), ";");

/// Restrict implicit DLL resolution to `%SystemRoot%\System32` so proxy or
/// stale DLLs beside `sub-box.exe` cannot crash launcher startup.
/// Provenance: VODKA `v0.8.1` (`b6eba2c`/`1b58668`).
#[cfg(windows)]
fn restrict_dll_search_path() {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetDefaultDllDirectories(directory_flags: u32) -> i32;
    }

    // SAFETY: SetDefaultDllDirectories takes only a bitmask flag and is called
    // at startup before any dynamic libraries are loaded by Tauri/WebView2.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

fn main() {
    #[cfg(windows)]
    restrict_dll_search_path();
    std::hint::black_box(BUILD_ID);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            updater::recover_installation()?;
            updater::cleanup_old_launcher();
            let user_data = Path::new("F:/UserData");
            let portable = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_owned))
                .filter(|dir| dir.join("launcher-config.json").is_file());
            let base = if let Some(dir) = portable {
                dir
            } else if user_data.is_dir() {
                user_data.join("sub-box")
            } else {
                app.path().app_config_dir()?
            };
            let webview_data = base.join("webview");
            fs::create_dir_all(&webview_data)?;
            app.manage(Launcher {
                base,
                operations: Arc::default(),
                settings_io: Arc::default(),
                runner: process::Runner::default(),
                save_editor_detached: Arc::default(),
            });
            let window = &app.config().app.windows[0];
            let win = tauri::WebviewWindowBuilder::from_config(app, window)?
                .data_directory(webview_data)
                .center()
                .build()?;
            let _ = win.center();
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                let _ = window.state::<Launcher>().runner.stop();
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            hardware_info,
            check_path,
            save_config,
            load_settings,
            save_settings,
            has_settings_backup,
            apply_ps5_pro_preset,
            restore_settings_backup,
            load_bindings,
            save_bindings,
            reset_bindings,
            start_process,
            stop_process,
            runtime_status,
            install_runtimes,
            import_runtime,
            scan_runtime_sources,
            import_shader_pack,
            check_update,
            install_update,
            open_logs,
            open_link,
            pc_checks,
            pc_fix,
            find_saves,
            import_saves,
            inspect_vodka_profile,
            import_from_vodka,
            mods::list_mods,
            mods::set_mod_enabled,
            mods::add_mod,
            mods::remove_mod,
            mods::move_mod,
            mods::set_mods_off,
            mods::open_mods_folder,
            builds::list_builds,
            builds::import_build,
            builds::activate_build,
            builds::rollback_build,
            builds::forget_build,
            presets::apply_preset,
            presets::save_preset,
            presets::reset_preset,
            presets::capture_custom_preset,
            profiles::list_profiles,
            profiles::create_profile,
            profiles::rename_profile,
            profiles::select_profile,
            profiles::delete_profile,
            profiles::export_profile,
            profiles::import_profile,
            cache::cache_status,
            cache::clear_cache,
            cache::open_cache_folder,
            cache::verify_cache_integrity,
            capabilities::runtime_capabilities,
            saves::save_checkpoints_state,
            saves::create_save_checkpoint,
            saves::restore_save_checkpoint,
            saves::export_save_profile,
            saves::import_save_profile,
            saves::audit_save_isolation,
            saves::sandbox_slot_state,
            saves::create_sandbox_slot,
            saves::set_save_editor_detached,
            saves::open_save_editor,
            save_studio::save_slots_state,
            save_studio::save_editor_key_status,
            save_studio::save_editor_import_keys,
            save_studio::save_slot_detail,
            save_studio::save_slot_apply,
            snapshots::list_build_snapshots,
            snapshots::capture_build_snapshot,
            snapshots::restore_build_snapshot,
        ])
        .run(tauri::generate_context!())
        .expect("Sub-Box launcher failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_keys_are_allowlisted_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (key, url) in COMMUNITY_LINKS {
            assert!(seen.insert(*key), "duplicate link key {key}");
            assert!(url.starts_with("https://"), "{key} must use HTTPS");
        }
        for key in runtimes::link_keys() {
            let url = runtimes::link_url(key).expect("runtimes link key must resolve");
            assert!(url.starts_with("https://"), "{key} must use HTTPS");
            assert!(
                !COMMUNITY_LINKS.iter().any(|(name, _)| *name == key),
                "runtimes link {key} is duplicated in COMMUNITY_LINKS"
            );
        }
        assert!(COMMUNITY_LINKS.iter().any(|(key, _)| *key == "vcredist-x64"));
    }
}
