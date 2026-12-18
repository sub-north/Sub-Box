//! Saves tab backend: read-only ASAV slot inventory and the bundled
//! Save Garage editor sidecar.
//!
//! Saves live under `<data_dir>/7952987A/saves/<xuid>/<scid>/<Container>~<hash>/v<N>/`.
//! Each container's `0` blob starts with a little-endian 0x170-byte ASAV
//! header. Listing never creates or writes anything.
//!
//! The editor is the locally installed Save Garage app under
//! `%LOCALAPPDATA%\Programs\Save Garage\app` (overridable with
//! `SUBBOX_SAVE_GARAGE_APP` for tests). It runs as a loopback-only child
//! process with a per-session token; Sub-Box stops it with the Saves tab.

use std::{
    env,
    fs::{self, File},
    io::Read,
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::{Reply, config::Config, reply, saves};

const HEADER_SIZE: usize = 0x170;
const ASAV_MAGIC: &[u8; 4] = b"ASAV";
const CHECKSUM_SEED: u32 = 0x4BF6_72ED;
const FLAG_ENCRYPTED: u32 = 0x80;
const AUTOSAVE_WORD_FLAG: u32 = 0x0001_0000;
const AUTOSAVE_SLOT: u32 = 15;
const EDITOR_START_TIMEOUT: Duration = Duration::from_secs(8);
const EDITOR_POLL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveSlotRow {
    pub container: String,
    pub slot: String,
    pub kind: String,
    pub title: String,
    pub saved_at: u64,
    pub completion: f32,
    pub version: u32,
    pub header_checksum_ok: bool,
    pub encrypted: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveSlotsState {
    pub slots: Vec<SaveSlotRow>,
    pub saves_dir: String,
    pub saves_exists: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveEditorSession {
    pub url: String,
    pub port: u16,
    pub running: bool,
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn le_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn le_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Jenkins one-at-a-time over the 0x170-byte ASAV header with the stored
/// checksum field (0x160..0x164) zeroed. Bytes are treated as signed `i8`
/// values widened to `i32`, which matches the game's stored checksums.
fn header_checksum(header: &[u8]) -> u32 {
    let mut hash = CHECKSUM_SEED;
    for (index, &raw) in header.iter().take(HEADER_SIZE).enumerate() {
        let byte = if (0x160..0x164).contains(&index) { 0 } else { raw };
        hash = hash.wrapping_add((byte as i8 as i32) as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

#[derive(Debug)]
struct AsavHeader {
    version: u32,
    kind_code: u32,
    flags: u32,
    saved_at: u64,
    title: String,
    slot: String,
    autosave_word: u32,
    completion: f32,
    slot_number: u32,
    checksum_ok: bool,
}

fn parse_header(header: &[u8; HEADER_SIZE]) -> Option<AsavHeader> {
    if &header[0..4] != ASAV_MAGIC {
        return None;
    }
    let title_units: Vec<u16> = header[0x28..0x128]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    let title = String::from_utf16_lossy(&title_units);
    let raw_slot = &header[0x128..0x150];
    let slot_end = raw_slot.iter().position(|&b| b == 0).unwrap_or(raw_slot.len());
    let slot = String::from_utf8_lossy(&raw_slot[..slot_end]).trim().to_owned();
    let mut completion = le_f32(header, 0x158);
    if !completion.is_finite() {
        completion = 0.0;
    }
    let stored_checksum = le_u32(header, 0x160);
    let checksum_ok = header_checksum(header) == stored_checksum;
    Some(AsavHeader {
        version: le_u32(header, 0x004),
        kind_code: le_u32(header, 0x008),
        flags: le_u32(header, 0x010),
        saved_at: le_u64(header, 0x020),
        title,
        slot,
        autosave_word: le_u32(header, 0x150),
        completion,
        slot_number: le_u32(header, 0x15C),
        checksum_ok,
    })
}

fn classify_kind(header: &AsavHeader) -> &'static str {
    match header.kind_code {
        1 => {
            if header.slot.starts_with("SARC0015")
                || header.autosave_word & AUTOSAVE_WORD_FLAG != 0
                || header.slot_number == AUTOSAVE_SLOT
            {
                "autosave"
            } else {
                "manual"
            }
        }
        2 => "settings",
        3 => "player",
        _ => "other",
    }
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "manual" => 0,
        "autosave" => 1,
        "player" => 2,
        "settings" => 3,
        _ => 4,
    }
}

/// Parses a `v<N>` container version directory name.
fn version_dir_number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix('v')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

/// Finds directories that directly contain `v<N>` child folders.
fn find_container_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, warnings: &mut Vec<String>) {
    if depth > 8 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            warnings.push(format!("Could not read {}: {error}", dir.display()));
            return;
        }
    };
    let mut child_dirs = Vec::new();
    let mut has_version_dir = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden_name(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        if version_dir_number(&name).is_some() {
            has_version_dir = true;
        } else {
            child_dirs.push(path);
        }
    }
    if has_version_dir {
        out.push(dir.to_owned());
        return;
    }
    for child in child_dirs {
        find_container_dirs(&child, depth + 1, out, warnings);
    }
}

/// Reads the newest readable `v<N>/0` blob of one container folder.
/// Returns the row together with the header's slot number for ordering.
fn read_container(container_dir: &Path, warnings: &mut Vec<String>) -> Option<(u32, SaveSlotRow)> {
    let container_name = container_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| container_dir.display().to_string());
    let entries = fs::read_dir(container_dir).ok()?;
    let mut versions: Vec<(u32, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden_name(&name) {
            continue;
        }
        let Some(number) = version_dir_number(&name) else { continue };
        let path = entry.path();
        let is_dir = fs::symlink_metadata(&path).is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_dir());
        if is_dir {
            versions.push((number, path));
        }
    }
    versions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let mut saw_blob = false;
    for (version_dir, dir) in versions {
        let blob = dir.join("0");
        let Ok(meta) = fs::symlink_metadata(&blob) else { continue };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        saw_blob = true;
        let mut file = match File::open(&blob) {
            Ok(file) => file,
            Err(error) => {
                warnings.push(format!(
                    "Save {container_name}: could not open v{version_dir} blob 0 ({error}); skipped."
                ));
                continue;
            }
        };
        let size = file.metadata().map(|m| m.len()).unwrap_or(meta.len());
        let mut header = [0u8; HEADER_SIZE];
        if let Err(error) = file.read_exact(&mut header) {
            warnings.push(format!(
                "Save {container_name}: v{version_dir} blob 0 is shorter than the ASAV header or unreadable ({error}); skipped."
            ));
            continue;
        }
        let Some(parsed) = parse_header(&header) else {
            warnings.push(format!(
                "Save {container_name}: v{version_dir} blob 0 has an invalid ASAV header; skipped."
            ));
            continue;
        };
        let kind = classify_kind(&parsed).to_owned();
        let slot_number = parsed.slot_number;
        let row = SaveSlotRow {
            container: container_name,
            slot: parsed.slot,
            kind,
            title: parsed.title,
            saved_at: parsed.saved_at,
            completion: parsed.completion,
            version: parsed.version,
            header_checksum_ok: parsed.checksum_ok,
            encrypted: parsed.flags & FLAG_ENCRYPTED != 0,
            size,
        };
        return Some((slot_number, row));
    }
    if !saw_blob {
        warnings.push(format!(
            "Save {container_name}: no readable blob 0 in any version folder; skipped."
        ));
    }
    None
}

fn collect_slots(saves_dir: &Path, warnings: &mut Vec<String>) -> Vec<SaveSlotRow> {
    let mut containers = Vec::new();
    find_container_dirs(saves_dir, 0, &mut containers, warnings);
    let mut found: Vec<((u8, u32, String), SaveSlotRow)> = Vec::new();
    for dir in containers {
        if let Some((slot_number, row)) = read_container(&dir, warnings) {
            let key = (kind_rank(&row.kind), slot_number, row.container.clone());
            found.push((key, row));
        }
    }
    found.sort_by(|a, b| {
        let (a_rank, a_slot, a_container) = &a.0;
        let (b_rank, b_slot, b_container) = &b.0;
        a_rank
            .cmp(b_rank)
            .then_with(|| a_slot.cmp(b_slot))
            .then_with(|| a_container.cmp(b_container))
    });
    found.into_iter().map(|(_, row)| row).collect()
}

/// Lists every save slot under `data_dir` without creating or modifying files.
pub fn slots_state(data_dir: &Path) -> SaveSlotsState {
    if data_dir.as_os_str().is_empty() {
        return SaveSlotsState {
            slots: Vec::new(),
            saves_dir: String::new(),
            saves_exists: false,
            warnings: vec![
                "Data Directory is not set; configure it in Settings -> Game & Paths to view saves.".into(),
            ],
        };
    }
    let saves_dir = saves::saves_dir_for(data_dir);
    let saves_dir_text = saves_dir.to_string_lossy().into_owned();
    let mut warnings = Vec::new();
    if !saves_dir.is_dir() {
        warnings.push(format!(
            "No saves directory found at {}. It is created when the game first saves.",
            saves_dir.display()
        ));
        return SaveSlotsState {
            slots: Vec::new(),
            saves_dir: saves_dir_text,
            saves_exists: false,
            warnings,
        };
    }
    let slots = collect_slots(&saves_dir, &mut warnings);
    SaveSlotsState {
        slots,
        saves_dir: saves_dir_text,
        saves_exists: true,
        warnings,
    }
}

struct EditorProcess {
    child: Child,
    port: u16,
    url: String,
}

static EDITOR: OnceLock<Mutex<Option<EditorProcess>>> = OnceLock::new();

fn editor_slot() -> &'static Mutex<Option<EditorProcess>> {
    EDITOR.get_or_init(|| Mutex::new(None))
}

fn lock_editor() -> std::sync::MutexGuard<'static, Option<EditorProcess>> {
    editor_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn save_garage_app_dir() -> Result<PathBuf> {
    if let Some(overridden) = env::var_os("SUBBOX_SAVE_GARAGE_APP").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(overridden));
    }
    let local = env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .context("The LOCALAPPDATA folder could not be located")?;
    Ok(local.join("Programs").join("Save Garage").join("app"))
}

fn generate_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let state = std::collections::hash_map::RandomState::new();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut material = Vec::with_capacity(96);
    material.extend_from_slice(&now.as_nanos().to_le_bytes());
    material.extend_from_slice(&std::process::id().to_le_bytes());
    for index in 0..8u64 {
        let mut hasher = state.build_hasher();
        hasher.write_u64(index);
        material.extend_from_slice(&hasher.finish().to_le_bytes());
    }
    let digest = blake3::hash(&material);
    digest.to_hex().chars().take(48).collect()
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("Reserving a local port for Save Garage")?;
    let port = listener.local_addr().context("Reading the reserved local port")?.port();
    drop(listener);
    Ok(port)
}

fn stop_editor() -> Result<bool> {
    let mut guard = lock_editor();
    let Some(mut running) = guard.take() else {
        return Ok(false);
    };
    let already_exited = matches!(running.child.try_wait(), Ok(Some(_)));
    if !already_exited {
        let _ = running.child.kill();
    }
    let _ = running.child.wait();
    Ok(true)
}

fn start_editor() -> Result<SaveEditorSession> {
    let mut guard = lock_editor();
    if let Some(running) = guard.as_mut() {
        if matches!(running.child.try_wait(), Ok(None)) {
            return Ok(SaveEditorSession {
                url: running.url.clone(),
                port: running.port,
                running: true,
            });
        }
        *guard = None;
    }

    let app = save_garage_app_dir()?;
    let python = app.join("python").join("python.exe");
    let engine_main = app.join("engine").join("main.py");
    ensure!(
        python.is_file() && engine_main.is_file(),
        "Save Garage app not found at {} (expected python\\python.exe and engine\\main.py)",
        app.display()
    );
    let local = env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .context("The LOCALAPPDATA folder could not be located")?;
    let save_data = local.join("SUB Save");

    let port = pick_free_port()?;
    let token = generate_token();
    let mut command = Command::new(&python);
    command
        .arg("-B")
        .arg(&engine_main)
        .args([
            "--no-browser",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .env("SAVEGARAGE_DESKTOP", "1")
        .env("SAVEGARAGE_NO_BROWSER", "1")
        .env("SAVEGARAGE_HOST", "127.0.0.1")
        .env("SAVEGARAGE_PORT", port.to_string())
        .env("SAVEGARAGE_TOKEN", &token)
        .env("SUB_SAVE_DATA", &save_data)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("Starting Save Garage ({})", python.display()))?;

    let address = SocketAddr::from(([127u8, 0, 0, 1], port));
    let deadline = Instant::now() + EDITOR_START_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Save Garage exited before opening its UI ({status})");
        }
        if TcpStream::connect_timeout(&address, Duration::from_millis(250)).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "Save Garage did not open its UI on 127.0.0.1:{port} within {} seconds",
                EDITOR_START_TIMEOUT.as_secs()
            );
        }
        thread::sleep(EDITOR_POLL_INTERVAL);
    }

    let url = format!("http://127.0.0.1:{port}/?sg_token={token}");
    *guard = Some(EditorProcess {
        child,
        port,
        url: url.clone(),
    });
    Ok(SaveEditorSession {
        url,
        port,
        running: true,
    })
}

#[tauri::command]
pub async fn save_slots_state(config: Config) -> Reply<SaveSlotsState> {
    let data_dir = config.paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || reply(Ok::<_, anyhow::Error>(slots_state(&data_dir))))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn save_editor_start(config: Config) -> Reply<SaveEditorSession> {
    let _ = config;
    tauri::async_runtime::spawn_blocking(|| reply(start_editor()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn save_editor_stop() -> Reply<bool> {
    reply(stop_editor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn make_header(
        version: u32,
        kind: u32,
        flags: u32,
        saved_at: u64,
        title: &str,
        slot: &str,
        autosave_word: u32,
        completion: f32,
        slot_number: u32,
    ) -> [u8; HEADER_SIZE] {
        let mut header = [0u8; HEADER_SIZE];
        header[0..4].copy_from_slice(b"ASAV");
        header[0x004..0x008].copy_from_slice(&version.to_le_bytes());
        header[0x008..0x00C].copy_from_slice(&kind.to_le_bytes());
        header[0x00C..0x010].copy_from_slice(&1u32.to_le_bytes());
        header[0x010..0x014].copy_from_slice(&flags.to_le_bytes());
        header[0x014..0x018].copy_from_slice(&0x170u32.to_le_bytes());
        header[0x020..0x028].copy_from_slice(&saved_at.to_le_bytes());
        for (index, unit) in title.encode_utf16().take(127).enumerate() {
            let offset = 0x028 + index * 2;
            header[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        let slot_bytes = slot.as_bytes();
        let slot_len = slot_bytes.len().min(0x150 - 0x128);
        header[0x128..0x128 + slot_len].copy_from_slice(&slot_bytes[..slot_len]);
        header[0x150..0x154].copy_from_slice(&autosave_word.to_le_bytes());
        header[0x158..0x15C].copy_from_slice(&completion.to_le_bytes());
        header[0x15C..0x160].copy_from_slice(&slot_number.to_le_bytes());
        let checksum = header_checksum(&header);
        header[0x160..0x164].copy_from_slice(&checksum.to_le_bytes());
        header
    }

    fn write_container(data: &Path, container: &str, version_dir: &str, body: &[u8]) {
        let dir = saves::saves_dir_for(data)
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join(container)
            .join(version_dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("0"), body).unwrap();
        fs::write(dir.join("manifest"), b"manifest").unwrap();
    }

    #[test]
    fn slots_state_parses_sorts_and_picks_newest_readable_version() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");

        let mut slot4 = make_header(2, 1, 0x180, 200, "Later", "SARC0004", 0, 25.5, 4).to_vec();
        slot4.extend_from_slice(&[0u8; 16]); // trailing payload counts toward size
        write_container(&data, "SARC0004~cccc", "v7", &slot4);
        write_container(
            &data,
            "SARC0001~aaaa",
            "v11",
            &make_header(2, 1, 0, 100, "Older", "SARC0001", 0, 5.0, 1),
        );
        let newest = make_header(2, 1, 0x180, 150, "First", "SARC0001", 0, 5.0, 1);
        write_container(&data, "SARC0001~aaaa", "v12", &newest);
        write_container(
            &data,
            "SARC0015~bbbb",
            "v3",
            &make_header(2, 1, 0x180, 300, "(Autosave) First", "SARC0015", 0x10000, 5.0, 15),
        );
        write_container(
            &data,
            "Player~dddd",
            "v1",
            &make_header(2, 3, 0, 50, "Player", "Player", 0, 0.0, 0),
        );
        write_container(
            &data,
            "SettingsProfileSettings~eeee",
            "v2",
            &make_header(2, 2, 0, 40, "Profile Settings", "SettingsProfileSettings", 0, 0.0, 0),
        );
        write_container(
            &data,
            "Mystery~ffff",
            "v1",
            &make_header(2, 9, 0, 30, "Mystery", "Mystery", 0, 0.0, 0),
        );
        // v5 is corrupt; the valid older v4 should be used with a warning.
        let mut bad = make_header(2, 1, 0, 1, "Bad", "SARC0002", 0, 0.0, 2);
        bad[0..4].copy_from_slice(b"NOPE");
        write_container(&data, "SARC0002~9999", "v5", &bad);
        write_container(
            &data,
            "SARC0002~9999",
            "v4",
            &make_header(2, 1, 0, 20, "Recovered", "SARC0002", 0, 1.0, 2),
        );
        // Short blob is reported and skipped.
        write_container(&data, "SARC0003~8888", "v1", b"ASAV");
        // Hidden container folder is ignored.
        write_container(&data, ".hidden~0000", "v1", &make_header(2, 1, 0, 0, "Hidden", "SARC0009", 0, 0.0, 9));

        let state = slots_state(&data);
        assert!(state.saves_exists);
        assert!(state.saves_dir.ends_with("7952987A\\saves") || state.saves_dir.ends_with("7952987A/saves"), "{}", state.saves_dir);
        assert!(state.warnings.iter().any(|w| w.contains("invalid ASAV header")), "{:?}", state.warnings);
        assert!(state.warnings.iter().any(|w| w.contains("shorter than the ASAV header")), "{:?}", state.warnings);

        let summary: Vec<(&str, &str)> = state.slots.iter().map(|s| (s.kind.as_str(), s.container.as_str())).collect();
        assert_eq!(
            summary,
            vec![
                ("manual", "SARC0001~aaaa"),
                ("manual", "SARC0002~9999"),
                ("manual", "SARC0004~cccc"),
                ("autosave", "SARC0015~bbbb"),
                ("player", "Player~dddd"),
                ("settings", "SettingsProfileSettings~eeee"),
                ("other", "Mystery~ffff"),
            ],
            "{:?}",
            state.warnings
        );
        let first = &state.slots[0];
        assert_eq!(first.slot, "SARC0001");
        assert_eq!(first.title, "First");
        assert_eq!(first.saved_at, 150);
        assert_eq!(first.completion, 5.0);
        assert_eq!(first.version, 2);
        assert_eq!(first.size, HEADER_SIZE as u64);
        assert!(first.header_checksum_ok);
        assert!(first.encrypted);

        let slot4 = &state.slots[2];
        assert_eq!(slot4.title, "Later");
        assert_eq!(slot4.saved_at, 200);
        assert_eq!(slot4.completion, 25.5);
        assert_eq!(slot4.size, HEADER_SIZE as u64 + 16);

        let autosave = state.slots.iter().find(|s| s.kind == "autosave").unwrap();
        assert_eq!(autosave.slot, "SARC0015");
        assert_eq!(autosave.title, "(Autosave) First");
        assert!(autosave.encrypted);
    }

    #[test]
    fn bad_checksum_is_flagged_and_corrupt_container_warns() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let mut header = make_header(2, 1, 0, 10, "Corrupt", "SARC0000", 0, 50.0, 0);
        header[0x160] ^= 0xFF;
        write_container(&data, "SARC0000~1234", "v1", &header);
        write_container(&data, "SARC0005~5555", "v1", b"ASAV");
        let state = slots_state(&data);
        assert_eq!(state.slots.len(), 1);
        assert!(!state.slots[0].header_checksum_ok);
        assert!(!state.slots[0].encrypted);
        assert!(state.warnings.iter().any(|w| w.contains("SARC0005")), "{:?}", state.warnings);
    }

    #[test]
    fn missing_or_unset_data_dir_is_reported_without_creating_anything() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("missing-data");
        let state = slots_state(&data);
        assert!(!state.saves_exists);
        assert!(state.slots.is_empty());
        assert!(!saves::saves_dir_for(&data).exists(), "listing must not create saves");
        assert!(state.warnings.iter().any(|w| w.contains("No saves directory")));

        let unset = slots_state(Path::new(""));
        assert!(!unset.saves_exists);
        assert!(unset.slots.is_empty());
        assert!(unset.saves_dir.is_empty());
        assert!(unset.warnings.iter().any(|w| w.contains("Data Directory is not set")));
    }

    #[test]
    fn generated_token_is_valid_for_save_garage() {
        let token = generate_token();
        assert_eq!(token.len(), 48);
        assert!(token.bytes().all(|b| b.is_ascii_alphanumeric()));
    }

    #[test]
    fn real_validation_saves_parse_with_valid_checksums_when_present() {
        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../validation/profile/data");
        let saves_dir = saves::saves_dir_for(&data_dir);
        if !saves_dir.is_dir() {
            return;
        }
        let state = slots_state(&data_dir);
        assert!(state.saves_exists);
        assert!(!state.slots.is_empty(), "no slots parsed from {}", saves_dir.display());
        for slot in &state.slots {
            assert!(
                slot.header_checksum_ok,
                "checksum mismatch for {} ({})",
                slot.container, slot.title
            );
            assert!(!slot.slot.is_empty(), "empty slot name for {}", slot.container);
            assert!(slot.size >= HEADER_SIZE as u64);
        }
    }
}
