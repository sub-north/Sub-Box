//! Saves tab backend: read-only ASAV slot inventory and the native save editor.
//!
//! Saves live under `<data_dir>/7952987A/saves/<xuid>/<scid>/<Container>~<hash>/v<N>/`.
//! Each container's `0` blob starts with a little-endian 0x170-byte ASAV
//! header. Listing never creates or writes anything.
//!
//! Attribution / provenance (GPL-3.0 with additional §7 terms):
//! The native ASAV container reader/writer (header checksum, integrity
//! trailer, AES-256-CTR + PKCS#7 + raw LZ4 block, JSAV v3 rebuild, Xbox
//! "Save Game Header"), the in-place JSON text editing helpers and the
//! money / world / character edit rules in this file are adapted from
//! Save Garage (Copyright (C) 2026 NotHGM and contributors; GNU GPL v3 with
//! the additional terms in its NOTICE; see Save Garage's NOTICE and
//! CREDITS.md). Save Garage's ASAV container code is in turn ported from
//! gta6-ps5-to-victory by Noamb15 (MIT). Key-file constants are read at
//! runtime from a user-supplied `gta6_save_tool.py` (alfizari's
//! GTA-6-Save-decrypt key format) or keys JSON; no keys are stored in this
//! repository, source tree, logs or binary.

use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use aes::Aes256;
use anyhow::{Context, Result, anyhow, bail, ensure};
use ctr::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;

use crate::{Launcher, Reply, config::Config, reply, saves};

const HEADER_SIZE: usize = 0x170;
const ASAV_MAGIC: &[u8; 4] = b"ASAV";
const CHECKSUM_SEED: u32 = 0x4BF6_72ED;
const FLAG_ENCRYPTED: u32 = 0x80;
const FLAG_INTEGRITY: u32 = 0x100;
const STORY_FLAGS: u32 = FLAG_ENCRYPTED | FLAG_INTEGRITY;
const STORY_KIND: u32 = 1;
const STORY_MODE: u32 = 3;
const ASAV_PS5: u32 = 1;
const ASAV_XBOX: u32 = 2;
const AUTOSAVE_WORD_FLAG: u32 = 0x0001_0000;
const AUTOSAVE_SLOT: u32 = 15;
const MAX_ASAV_FILE: usize = 32 * 1024 * 1024;
const MAX_JSAV: usize = 64 * 1024 * 1024;
const TAG_SIZE: usize = 32;
const SGH_SIZE: usize = 0x128;
const SGH_VERSION: u32 = 6;
const OFF_CLEAR: usize = 0x18;
const OFF_DECODED: usize = 0x1C;
const OFF_TIME: usize = 0x20;
const OFF_SLOT: usize = 0x128;
const OFF_TITLE: usize = 0x28;
const OFF_LIST: usize = 0x154;
const OFF_CHECKSUM: usize = 0x160;
const OFF_END: usize = 0x168;
const BODY_MAGIC: &[u8] = b"{\"CodeSaveBlocks\":[";

const MISSING_KEY_ERROR: &str = "Save editor key file not imported";
const KEYS_FINGERPRINT: &str = "b988fa760a79070220eefecbf274a5fc549f49d4d983a1d54cb6ac878ec09ebb";
const MAX_KEY_FILE: usize = 256 * 1024;
const KEYS_FORMAT_VERSION: &str = "save-garage xbox keys v1";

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
pub struct SaveKeyStatus {
    pub present: bool,
    pub source: Option<String>,
    pub fingerprint: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditableField {
    pub id: String,
    pub label: String,
    pub group: String,
    pub kind: String,
    pub value: serde_json::Value,
    pub hint: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SummaryItem {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveSlotDetail {
    pub container: String,
    pub slot: String,
    pub title: String,
    pub saved_at: u64,
    pub completion: f32,
    pub decrypted: bool,
    pub error: Option<String>,
    pub fields: Vec<EditableField>,
    pub summary: Vec<SummaryItem>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SaveEdit {
    pub id: String,
    pub value: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    pub container: String,
    pub slot: String,
    pub saved_at: u64,
    pub written_version: u32,
    pub fields: Vec<EditableField>,
    pub changed: Vec<String>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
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

#[derive(Debug, Clone)]
struct AsavHeader {
    version: u32,
    kind_code: u32,
    mode: u32,
    flags: u32,
    clear: u32,
    decoded: u32,
    saved_at: u64,
    title: String,
    slot: String,
    autosave_word: u32,
    #[allow(dead_code)]
    list_param: u32,
    completion: f32,
    slot_number: u32,
    end: u32,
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
        mode: le_u32(header, 0x00C),
        flags: le_u32(header, 0x010),
        clear: le_u32(header, 0x018),
        decoded: le_u32(header, 0x01C),
        saved_at: le_u64(header, 0x020),
        title,
        slot,
        autosave_word: le_u32(header, 0x150),
        list_param: le_u32(header, 0x154),
        completion,
        slot_number: le_u32(header, 0x15C),
        end: le_u32(header, OFF_END),
        checksum_ok,
    })
}

fn parse_header_raw(raw: &[u8]) -> Option<AsavHeader> {
    if raw.len() < HEADER_SIZE {
        return None;
    }
    let mut header = [0u8; HEADER_SIZE];
    header.copy_from_slice(&raw[..HEADER_SIZE]);
    parse_header(&header)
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

// ---------------------------------------------------------------------------
// Save key import / status
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SaveKeys {
    key: [u8; 32],
    counter: [u8; 16],
    inner: [u32; 8],
    outer: [u32; 8],
}

impl SaveKeys {
    fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(KEYS_FORMAT_VERSION.as_bytes());
        hasher.update([0u8]);
        hasher.update(self.key);
        hasher.update(self.counter);
        for word in self.inner {
            hasher.update(word.to_be_bytes());
        }
        for word in self.outer {
            hasher.update(word.to_be_bytes());
        }
        format!("{:x}", hasher.finalize())
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.fingerprint() == KEYS_FINGERPRINT, "These are not the save keys this game uses");
        Ok(())
    }
}

fn default_keys_path() -> Result<PathBuf> {
    if let Some(overridden) = env::var_os("SUBBOX_SAVE_KEYS_FILE").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(overridden));
    }
    let appdata = env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(|profile| PathBuf::from(profile).join("AppData").join("Roaming"))
        })
        .context("The APPDATA folder could not be located")?;
    Ok(appdata.join("dev.subbox.launcher").join("save-keys.json"))
}

fn decode_hex(text: &str) -> Result<Vec<u8>> {
    let cleaned = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    ensure!(cleaned.len() % 2 == 0, "Key hex value has an odd length");
    ensure!(cleaned.bytes().all(|b| b.is_ascii_hexdigit()), "Key value is not valid hex");
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for pair in cleaned.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(pair)?;
        out.push(u8::from_str_radix(s, 16)?);
    }
    Ok(out)
}

fn array_from<const N: usize>(bytes: Vec<u8>, name: &str) -> Result<[u8; N]> {
    ensure!(bytes.len() == N, "{name} has the wrong length");
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes);
    Ok(out)
}

fn parse_hex_words(values: &[serde_json::Value], name: &str) -> Result<[u32; 8]> {
    ensure!(values.len() == 8, "{name} must contain 8 32-bit words");
    let mut out = [0u32; 8];
    for (index, value) in values.iter().enumerate() {
        let word = if let Some(text) = value.as_str() {
            let cleaned = text.trim().trim_start_matches("0x").trim_start_matches("0X");
            u32::from_str_radix(cleaned, 16).with_context(|| format!("Invalid {name} word"))?
        } else if let Some(number) = value.as_u64() {
            ensure!(number <= u32::MAX as u64, "Invalid {name} word");
            number as u32
        } else {
            bail!("Invalid {name} word");
        };
        out[index] = word;
    }
    Ok(out)
}

fn parse_keys_json(doc: &serde_json::Value) -> Result<SaveKeys> {
    let object = doc.as_object().context("Key JSON is not an object")?;
    let key_text = object.get("key").and_then(|v| v.as_str()).context("Key JSON is missing 'key'")?;
    let counter_text = object.get("counter").and_then(|v| v.as_str()).context("Key JSON is missing 'counter'")?;
    let inner_values = object.get("inner").and_then(|v| v.as_array()).context("Key JSON is missing 'inner'")?;
    let outer_values = object.get("outer").and_then(|v| v.as_array()).context("Key JSON is missing 'outer'")?;
    let keys = SaveKeys {
        key: array_from(decode_hex(key_text)?, "key")?,
        counter: array_from(decode_hex(counter_text)?, "counter")?,
        inner: parse_hex_words(inner_values, "inner")?,
        outer: parse_hex_words(outer_values, "outer")?,
    };
    keys.validate()?;
    Ok(keys)
}

fn line_starts_constant(line: &str, name: &str) -> bool {
    let Some(rest) = line.strip_prefix(name) else { return false };
    rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '=')
}

fn constant_rhs(text: &str, name: &str) -> Option<String> {
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line_starts_constant(line, name) {
            let mut buffer = line.to_owned();
            while !buffer.contains(')') {
                let Some(next) = lines.next() else { break };
                buffer.push('\n');
                buffer.push_str(next);
            }
            return Some(buffer);
        }
    }
    None
}

fn parse_python_hex_constant(text: &str, name: &str) -> Result<Vec<u8>> {
    let line = constant_rhs(text, name).with_context(|| format!("No {name} value found in the key file"))?;
    let after_eq = line.split_once('=').map(|(_, rhs)| rhs).context("Malformed key constant")?;
    let call = after_eq
        .split_once("bytes.fromhex(")
        .map(|(_, rhs)| rhs)
        .with_context(|| format!("{name} is not a bytes.fromhex value"))?;
    let first_quote = call.find('"').context("Malformed bytes.fromhex string")?;
    let rest = &call[first_quote + 1..];
    let end_quote = rest.find('"').context("Malformed bytes.fromhex string")?;
    decode_hex(&rest[..end_quote])
}

fn parse_python_tuple_constant(text: &str, name: &str) -> Result<[u32; 8]> {
    let line = constant_rhs(text, name).with_context(|| format!("No {name} value found in the key file"))?;
    let after_eq = line.split_once('=').map(|(_, rhs)| rhs).context("Malformed key constant")?;
    let open = after_eq.find('(').context("Malformed tuple constant")?;
    let close = after_eq[open..].find(')').map(|at| at + open).context("Malformed tuple constant")?;
    let inside = &after_eq[open + 1..close];
    let bytes = inside.as_bytes();
    let mut words = Vec::new();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b'0' && (bytes[index + 1] == b'x' || bytes[index + 1] == b'X') {
            let start = index + 2;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() && end - start < 8 {
                end += 1;
            }
            if end > start {
                let word = u32::from_str_radix(&inside[start..end], 16)?;
                words.push(word);
                index = end;
                continue;
            }
        }
        index += 1;
    }
    ensure!(words.len() == 8, "{name} must contain 8 32-bit words");
    let mut out = [0u32; 8];
    out.copy_from_slice(&words);
    Ok(out)
}

fn parse_keys_python(text: &str) -> Result<SaveKeys> {
    let keys = SaveKeys {
        key: array_from(parse_python_hex_constant(text, "SAVE_KEY")?, "SAVE_KEY")?,
        counter: array_from(parse_python_hex_constant(text, "INITIAL_COUNTER")?, "INITIAL_COUNTER")?,
        inner: parse_python_tuple_constant(text, "INNER_STATE")?,
        outer: parse_python_tuple_constant(text, "OUTER_STATE")?,
    };
    keys.validate()?;
    Ok(keys)
}

fn parse_keys_bytes(bytes: &[u8]) -> Result<SaveKeys> {
    ensure!(bytes.len() <= MAX_KEY_FILE, "Key file is larger than 256 KiB");
    if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(bytes) {
        if doc.is_object() {
            return parse_keys_json(&doc).context("No usable save key values found in the JSON file");
        }
        bail!("No usable save key values found in the file");
    }
    parse_keys_python(&String::from_utf8_lossy(bytes)).context("No usable save key values found in the file")
}

fn keys_json_bytes(keys: &SaveKeys, source: &str) -> Result<Vec<u8>> {
    let inner: Vec<String> = keys.inner.iter().map(|word| format!("{word:08x}")).collect();
    let outer: Vec<String> = keys.outer.iter().map(|word| format!("{word:08x}")).collect();
    let doc = serde_json::json!({
        "key": hex_bytes(&keys.key),
        "counter": hex_bytes(&keys.counter),
        "inner": inner,
        "outer": outer,
        "fingerprint": keys.fingerprint(),
        "source": source,
    });
    let mut out = serde_json::to_vec_pretty(&doc)?;
    out.push(b'\n');
    Ok(out)
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn json_source_name(bytes: &[u8], fallback_path: &Path) -> String {
    if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(bytes) {
        if let Some(source) = doc.get("source").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            return source.to_owned();
        }
    }
    fallback_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "save-keys.json".to_owned())
}

/// Reads the imported keys file. `Ok(None)` means the file is not present.
fn read_stored_keys(path: &Path) -> Result<Option<(SaveKeys, String)>> {
    match fs::read(path) {
        Ok(bytes) => {
            ensure!(bytes.len() <= MAX_KEY_FILE, "Key file is larger than 256 KiB");
            let keys = parse_keys_bytes(&bytes)?;
            let source = json_source_name(&bytes, path);
            Ok(Some((keys, source)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Reading key file {}", path.display())),
    }
}

fn status_from_path(path: &Path) -> SaveKeyStatus {
    match read_stored_keys(path) {
        Ok(Some((keys, source))) => SaveKeyStatus {
            present: true,
            source: Some(source),
            fingerprint: Some(keys.fingerprint()),
        },
        _ => SaveKeyStatus {
            present: false,
            source: None,
            fingerprint: None,
        },
    }
}

fn import_keys_core(source_path: &Path, dest_path: &Path) -> Result<SaveKeyStatus> {
    let meta = fs::metadata(source_path)
        .with_context(|| format!("Could not open key file {}", source_path.display()))?;
    ensure!(meta.is_file(), "Choose a gta6_save_tool.py or save keys JSON file");
    ensure!(meta.len() as usize <= MAX_KEY_FILE, "Key file is larger than 256 KiB");
    let bytes = fs::read(source_path).with_context(|| format!("Reading {}", source_path.display()))?;
    let keys = parse_keys_bytes(&bytes)?;
    let source = source_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "key file".to_owned());
    let stored = keys_json_bytes(&keys, &source)?;
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    }
    crate::settings::atomic_write(dest_path, &stored).context("Saving imported save keys")?;
    Ok(SaveKeyStatus {
        present: true,
        source: Some(source),
        fingerprint: Some(keys.fingerprint()),
    })
}

// ---------------------------------------------------------------------------
// ASAV / JSAV container crypto
// ---------------------------------------------------------------------------

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_compression(state: &mut [u32; 8], data: &[u8]) {
    let mut w = [0u32; 64];
    for block in data.chunks_exact(64) {
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let x = w[i - 15];
            let y = w[i - 2];
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = w[i - 16].wrapping_add(w[i - 7]).wrapping_add(s0).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = g ^ (e & (f ^ g));
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K256[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) | (c & (a | b));
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
}

fn sha256_resume(initial: &[u32; 8], message: &[u8]) -> [u8; 32] {
    let total = 64usize + message.len();
    let zero_count = (55i64 - (total as i64 % 64)).rem_euclid(64) as usize;
    let mut padded = Vec::with_capacity(message.len() + 1 + zero_count + 8);
    padded.extend_from_slice(message);
    padded.push(0x80);
    padded.resize(padded.len() + zero_count, 0);
    padded.extend_from_slice(&((total as u64).wrapping_mul(8)).to_be_bytes());
    let mut state = *initial;
    sha256_compression(&mut state, &padded);
    let mut out = [0u8; 32];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn save_tag(keys: &SaveKeys, covered: &[u8]) -> [u8; 32] {
    let inner = sha256_resume(&keys.inner, covered);
    sha256_resume(&keys.outer, &inner)
}

fn ctr_crypt(keys: &SaveKeys, data: &[u8]) -> Vec<u8> {
    let mut cipher = Ctr128BE::<Aes256>::new((&keys.key).into(), (&keys.counter).into());
    let mut out = data.to_vec();
    cipher.apply_keystream(&mut out);
    out
}

fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let pad = 16 - (data.len() % 16);
    let mut out = Vec::with_capacity(data.len() + pad);
    out.extend_from_slice(data);
    out.resize(out.len() + pad, pad as u8);
    out
}

fn pkcs7_unpad(data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let pad = *data.last()? as usize;
    if !(1..=16).contains(&pad) || data[data.len() - pad..].iter().any(|b| *b as usize != pad) {
        return None;
    }
    Some(data[..data.len() - pad].to_vec())
}

fn lz4_decompress(src: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = src.len();
    while i < n {
        let token = src[i];
        i += 1;
        let mut lit = (token >> 4) as usize;
        if lit == 15 {
            loop {
                let b = *src.get(i).context("xbox_bad_lz4: literal length ends early")? as usize;
                i += 1;
                lit += b;
                if b != 255 {
                    break;
                }
            }
        }
        ensure!(i + lit <= n, "xbox_bad_lz4: literals run past the end");
        ensure!(out.len() + lit <= limit, "xbox_bad_lz4: unpacks past the save limit");
        out.extend_from_slice(&src[i..i + lit]);
        i += lit;
        if i == n {
            break;
        }
        ensure!(i + 2 <= n, "xbox_bad_lz4: match offset ends early");
        let offset = src[i] as usize | ((src[i + 1] as usize) << 8);
        i += 2;
        let mut m = (token & 15) as usize;
        if m == 15 {
            loop {
                let b = *src.get(i).context("xbox_bad_lz4: match length ends early")? as usize;
                i += 1;
                m += b;
                if b != 255 {
                    break;
                }
            }
        }
        m += 4;
        ensure!(offset != 0 && offset <= out.len(), "xbox_bad_lz4: bad match offset");
        ensure!(out.len() + m <= limit, "xbox_bad_lz4: unpacks past the save limit");
        let start = out.len() - offset;
        if offset >= m {
            let piece = out[start..start + m].to_vec();
            out.extend_from_slice(&piece);
        } else {
            for k in 0..m {
                let byte = out[start + (k % offset)];
                out.push(byte);
            }
        }
    }
    Ok(out)
}

fn check_story_header(header: &AsavHeader, raw_len: Option<usize>, check_sizes: bool) -> Result<()> {
    ensure!(
        header.version == ASAV_PS5 || header.version == ASAV_XBOX,
        "xbox_unknown_version: ASAV version {}",
        header.version
    );
    ensure!(header.kind_code == STORY_KIND, "xbox_not_story: only story saves (SARC0000...) are read");
    let slot_bytes = header.slot.as_bytes();
    ensure!(
        slot_bytes.len() == 8
            && &slot_bytes[..4] == b"SARC"
            && slot_bytes[4..].iter().all(|b| b.is_ascii_digit()),
        "xbox_not_story: slot {:?} is not a story save slot",
        header.slot
    );
    ensure!(
        header.flags == STORY_FLAGS && header.mode == STORY_MODE,
        "xbox_unknown_flags: flags 0x{:x}, mode {}",
        header.flags,
        header.mode
    );
    ensure!(header.checksum_ok, "xbox_bad_checksum: the header checksum does not match");
    if check_sizes {
        let end = header.end as usize;
        ensure!(
            end >= HEADER_SIZE + 16 + TAG_SIZE && (end - HEADER_SIZE - TAG_SIZE) % 16 == 0,
            "xbox_bad_header: bad container end 0x{end:x}"
        );
        if let Some(len) = raw_len {
            ensure!(end <= len, "xbox_truncated: the header says {end} bytes, the file has {len}");
        }
        let clear = header.clear as usize;
        let decoded = header.decoded as usize;
        ensure!(
            HEADER_SIZE < clear && clear <= end - TAG_SIZE,
            "xbox_bad_header: bad packed size 0x{clear:x}"
        );
        ensure!(
            HEADER_SIZE < decoded && decoded <= HEADER_SIZE + MAX_JSAV,
            "xbox_bad_header: bad unpacked size 0x{decoded:x}"
        );
    }
    Ok(())
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}

fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(haystack.len());
    }
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&index| &haystack[index..index + needle.len()] == needle)
}

fn check_jsav(b: &[u8]) -> Result<(u32, u32)> {
    ensure!(b.len() >= 16 && &b[..4] == b"JSAV", "xbox_not_jsav: the content is not JSAV");
    let version = le_u32(b, 4);
    let n_code = le_u32(b, 8);
    let n_script = le_u32(b, 12);
    ensure!(version == 3, "xbox_bad_jsav: JSAV version {version}");
    let n = n_code as usize + n_script as usize;
    ensure!(
        n > 0 && n <= 4096 && 16 + 20 * n <= b.len(),
        "xbox_bad_jsav: {n} index entries"
    );
    for k in 0..n {
        let base = 16 + 20 * k;
        let h = le_u32(b, base);
        let off = le_u32(b, base + 12) as usize;
        let size = le_u32(b, base + 16) as usize;
        ensure!(
            off >= 16 + 20 * n && off.checked_add(size).is_some_and(|end| end <= b.len()),
            "xbox_bad_jsav: entry {k} points outside the file"
        );
        let section: serde_json::Value = serde_json::from_slice(&b[off..off + size])
            .context("xbox_bad_jsav: section JSON does not parse")?;
        let inner = section
            .as_object()
            .and_then(|obj| obj.values().next())
            .context("xbox_bad_jsav: section is not an object")?;
        let first = inner.as_object().and_then(|obj| obj.keys().next());
        ensure!(
            first.is_some_and(|key| key.eq_ignore_ascii_case(&format!("$0x{h:08x}"))),
            "xbox_bad_jsav: section {h:08x} does not hold its own block"
        );
    }
    let at = find_subslice(b, BODY_MAGIC).context("xbox_bad_jsav: no JSON body")?;
    let mut body = &b[at..];
    while body.last() == Some(&0) {
        body = &body[..body.len() - 1];
    }
    let doc: serde_json::Value = serde_json::from_slice(body).context("xbox_bad_jsav: the JSON body does not parse")?;
    let object = doc.as_object().context("xbox_bad_jsav: body is not an object")?;
    let code_len = object.get("CodeSaveBlocks").and_then(|v| v.as_array()).map_or(0, Vec::len);
    let script_len = object.get("ScriptSaveBlocks").and_then(|v| v.as_array()).map_or(0, Vec::len);
    ensure!(
        code_len == n_code as usize && script_len == n_script as usize,
        "xbox_bad_jsav: the body and the index disagree"
    );
    Ok((n_code, n_script))
}

fn decode_asav(raw: &[u8], keys: &SaveKeys, check_tag: bool) -> Result<(Vec<u8>, AsavHeader)> {
    ensure!(raw.len() <= MAX_ASAV_FILE, "xbox_too_big: {} bytes", raw.len());
    let header = parse_header_raw(raw).context("xbox_not_a_save: no ASAV header")?;
    check_story_header(&header, Some(raw.len()), true)?;
    let end = header.end as usize;
    if check_tag {
        let expected = save_tag(keys, &raw[..end - TAG_SIZE]);
        ensure!(
            raw[end - TAG_SIZE..end] == expected,
            "xbox_bad_tag: the integrity trailer does not match: damaged, or not written by the game"
        );
    }
    let decrypted = ctr_crypt(keys, &raw[HEADER_SIZE..end - TAG_SIZE]);
    let comp = pkcs7_unpad(&decrypted).context("xbox_bad_padding: the decrypted data has no valid padding")?;
    ensure!(
        HEADER_SIZE + comp.len() == header.clear as usize,
        "xbox_size_mismatch: packed size {}, the header says {}",
        comp.len(),
        header.clear as usize - HEADER_SIZE
    );
    let jsav = lz4_decompress(&comp, header.decoded as usize - HEADER_SIZE)?;
    ensure!(
        HEADER_SIZE + jsav.len() == header.decoded as usize,
        "xbox_size_mismatch: unpacked size {}, the header says {}",
        jsav.len(),
        header.decoded as usize - HEADER_SIZE
    );
    check_jsav(&jsav)?;
    Ok((jsav, header))
}

fn seal_container(head: &[u8; HEADER_SIZE], ciphertext: &[u8], keys: &SaveKeys) -> Vec<u8> {
    let mut header = *head;
    let end = (HEADER_SIZE + ciphertext.len() + TAG_SIZE) as u32;
    header[OFF_END..OFF_END + 4].copy_from_slice(&end.to_le_bytes());
    let checksum = header_checksum(&header);
    header[OFF_CHECKSUM..OFF_CHECKSUM + 4].copy_from_slice(&checksum.to_le_bytes());
    let mut out = Vec::with_capacity(HEADER_SIZE + ciphertext.len() + TAG_SIZE);
    out.extend_from_slice(&header);
    out.extend_from_slice(ciphertext);
    let tag = save_tag(keys, &out);
    out.extend_from_slice(&tag);
    out
}

fn encode_asav(jsav: &[u8], template: &[u8], keys: &SaveKeys, new_time: Option<u64>) -> Result<Vec<u8>> {
    let header = parse_header_raw(template).context("xbox_not_a_save: template has no ASAV header")?;
    check_story_header(&header, None, false)?;
    check_jsav(jsav)?;
    ensure!(jsav.len() <= MAX_JSAV, "xbox_too_big: the save is too large");
    let comp = lz4_flex::block::compress(jsav);
    ensure!(HEADER_SIZE + comp.len() <= u32::MAX as usize, "xbox_too_big: compressed save is too large");
    let mut head = [0u8; HEADER_SIZE];
    head.copy_from_slice(&template[..HEADER_SIZE]);
    let clear = (HEADER_SIZE + comp.len()) as u32;
    let decoded = (HEADER_SIZE + jsav.len()) as u32;
    head[OFF_CLEAR..OFF_CLEAR + 4].copy_from_slice(&clear.to_le_bytes());
    head[OFF_DECODED..OFF_DECODED + 4].copy_from_slice(&decoded.to_le_bytes());
    if let Some(time) = new_time {
        head[OFF_TIME..OFF_TIME + 8].copy_from_slice(&time.to_le_bytes());
    }
    let ciphertext = ctr_crypt(keys, &pkcs7_pad(&comp));
    let out = seal_container(&head, &ciphertext, keys);
    let (back, back_header) = decode_asav(&out, keys, false)?;
    ensure!(
        back == jsav && back_header.version == header.version,
        "xbox_verify_failed: the new container does not give the save back"
    );
    Ok(out)
}

/// Jenkins one-at-a-time over bytes (unsigned or signed view), seed 0.
const fn joaat(name: &str) -> u32 {
    let bytes = name.as_bytes();
    let mut h = 0u32;
    let mut index = 0;
    while index < bytes.len() {
        h = h.wrapping_add(bytes[index] as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        index += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

fn joaat_signed(data: &[u8], seed: u32) -> u32 {
    let mut h = seed;
    for &byte in data {
        let signed = (byte as i8 as i32) as u32;
        h = h.wrapping_add(signed);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

fn sgh_chain(b: &[u8]) -> u32 {
    let mut x = 0u32;
    for (lo, hi) in [
        (0x10usize, 0x18usize),
        (0x24, 0x124),
        (0x18, 0x1C),
        (0x1C, 0x20),
        (0x20, 0x24),
        (0x08, 0x0C),
    ] {
        x = joaat_signed(&b[lo..hi], x);
    }
    x
}

/// The 296-byte Xbox "Save Game Header" blob derived from an ASAV v2 container.
fn save_game_header(data: &[u8]) -> Result<[u8; SGH_SIZE]> {
    let header = parse_header_raw(data).context("xbox_not_a_save: no ASAV header")?;
    check_story_header(&header, Some(data.len()), true)?;
    ensure!(
        header.version == ASAV_XBOX && data.len() == header.end as usize,
        "xbox_bad_header: a Save Game Header goes with an Xbox container that ends where its header says"
    );
    let mut blob = [0u8; SGH_SIZE];
    blob[0..4].copy_from_slice(&SGH_VERSION.to_le_bytes());
    blob[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
    blob[8..12].copy_from_slice(&joaat_signed(data, 0).to_le_bytes());
    blob[0x10..0x18].copy_from_slice(&data[OFF_TIME..OFF_TIME + 8]);
    blob[0x18..0x1C].copy_from_slice(&data[OFF_LIST..OFF_LIST + 4]);
    blob[0x1C..0x24].copy_from_slice(&data[OFF_CLEAR..OFF_CLEAR + 8]);
    blob[0x24..0x124].copy_from_slice(&data[OFF_TITLE..OFF_SLOT]);
    let chain = sgh_chain(&blob);
    blob[0x0C..0x10].copy_from_slice(&chain.to_le_bytes());
    Ok(blob)
}

// ---------------------------------------------------------------------------
// JSAV v3 document and in-place JSON text editing
// ---------------------------------------------------------------------------

struct Jsav {
    entries: Vec<[u32; 5]>,
    secs: Vec<Vec<u8>>,
    gaps: Vec<Vec<u8>>,
    head: Vec<u8>,
    tail: Vec<u8>,
    min_len: usize,
}

impl Jsav {
    fn parse(raw: &[u8]) -> Result<Self> {
        let (n_code, n_script) = check_jsav(raw)?;
        let n = n_code as usize + n_script as usize;
        let mut entries = Vec::with_capacity(n);
        for index in 0..n {
            let at = 16 + 20 * index;
            entries.push([
                le_u32(raw, at),
                le_u32(raw, at + 4),
                le_u32(raw, at + 8),
                le_u32(raw, at + 12),
                le_u32(raw, at + 16),
            ]);
        }
        let first_off = entries[0][3] as usize;
        let mut secs = Vec::with_capacity(n);
        let mut gaps = Vec::with_capacity(n.saturating_sub(1));
        for index in 0..n {
            let off = entries[index][3] as usize;
            let size = entries[index][4] as usize;
            secs.push(raw[off..off + size].to_vec());
            if index + 1 < n {
                let next_off = entries[index + 1][3] as usize;
                gaps.push(raw[off + size..next_off].to_vec());
            }
        }
        let last = &entries[n - 1];
        let end = last[3] as usize + last[4] as usize;
        ensure!(end + 4 <= raw.len(), "xbox_bad_jsav: missing JSON body tail");
        Ok(Self {
            entries,
            secs,
            gaps,
            head: raw[..first_off].to_vec(),
            tail: raw[end..end + 4].to_vec(),
            min_len: raw.len(),
        })
    }

    fn section_index(&self, hash: u32) -> Option<usize> {
        self.entries.iter().position(|entry| entry[0] == hash)
    }

    fn section(&self, hash: u32) -> Option<&[u8]> {
        self.section_index(hash).map(|index| self.secs[index].as_slice())
    }

    fn rebuild(&self) -> Vec<u8> {
        let mut out = self.head.clone();
        for (index, section) in self.secs.iter().enumerate() {
            let off = out.len() as u32;
            let size = section.len() as u32;
            out.extend_from_slice(section);
            if index + 1 < self.secs.len() {
                out.extend_from_slice(&self.gaps[index]);
            }
            let at = 16 + 20 * index;
            out[at + 12..at + 16].copy_from_slice(&off.to_le_bytes());
            out[at + 16..at + 20].copy_from_slice(&size.to_le_bytes());
        }
        out.extend_from_slice(&self.tail);
        let body_end = out.len();
        let pad = 2 + (16 - ((body_end + 2) % 16)) % 16;
        out.resize(out.len() + pad, 0);
        if out.len() < self.min_len {
            out.resize(self.min_len, 0);
        }
        out
    }
}

#[derive(Clone, Copy)]
enum Step {
    Key(&'static str),
    Idx(usize),
}

fn skip_ws(text: &[u8], mut index: usize) -> usize {
    while index < text.len() && matches!(text[index], b' ' | b'\t' | b'\r' | b'\n') {
        index += 1;
    }
    index
}

fn skip_string(text: &[u8], index: usize) -> Result<usize> {
    ensure!(text.get(index) == Some(&b'"'), "layout_changed: expected JSON string");
    let mut pos = index + 1;
    while pos < text.len() {
        match text[pos] {
            b'\\' => pos += 2,
            b'"' => return Ok(pos + 1),
            _ => pos += 1,
        }
    }
    bail!("layout_changed: unterminated JSON string")
}

fn skip_value(text: &[u8], index: usize) -> Result<usize> {
    let start = skip_ws(text, index);
    let byte = *text.get(start).context("layout_changed: unexpected end of JSON")?;
    match byte {
        b'"' => skip_string(text, start),
        b'{' | b'[' => {
            let close = if byte == b'{' { b'}' } else { b']' };
            let mut pos = skip_ws(text, start + 1);
            if text.get(pos) == Some(&close) {
                return Ok(pos + 1);
            }
            loop {
                if byte == b'{' {
                    pos = skip_string(text, skip_ws(text, pos))?;
                    pos = skip_ws(text, pos);
                    ensure!(text.get(pos) == Some(&b':'), "layout_changed: expected colon in JSON object");
                    pos += 1;
                }
                pos = skip_ws(text, skip_value(text, pos)?);
                match text.get(pos).copied() {
                    Some(b',') => pos += 1,
                    Some(c) if c == close => return Ok(pos + 1),
                    _ => bail!("layout_changed: malformed JSON container"),
                }
            }
        }
        b'-' | b'0'..=b'9' => {
            let mut pos = start + 1;
            while pos < text.len()
                && matches!(text[pos], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
            {
                pos += 1;
            }
            Ok(pos)
        }
        b't' => {
            ensure!(text[start..].starts_with(b"true"), "layout_changed: bad JSON literal");
            Ok(start + 4)
        }
        b'f' => {
            ensure!(text[start..].starts_with(b"false"), "layout_changed: bad JSON literal");
            Ok(start + 5)
        }
        b'n' => {
            ensure!(text[start..].starts_with(b"null"), "layout_changed: bad JSON literal");
            Ok(start + 4)
        }
        _ => bail!("layout_changed: bad JSON value"),
    }
}

fn object_child_span(text: &[u8], start: usize, step: Step) -> Result<Option<(usize, usize)>> {
    ensure!(text.get(start) == Some(&b'{'), "layout_changed: expected JSON object");
    let end = skip_value(text, start)?;
    let mut pos = skip_ws(text, start + 1);
    if text.get(pos) == Some(&b'}') {
        return Ok(None);
    }
    loop {
        let key_start = skip_ws(text, pos);
        let key_end = skip_string(text, key_start)?;
        let colon = skip_ws(text, key_end);
        ensure!(text.get(colon) == Some(&b':'), "layout_changed: expected colon");
        let value_start = skip_ws(text, colon + 1);
        let value_end = skip_value(text, value_start)?;
        if let Step::Key(key) = step {
            if &text[key_start + 1..key_end - 1] == key.as_bytes() {
                return Ok(Some((value_start, value_end)));
            }
        }
        let after = skip_ws(text, value_end);
        match text.get(after).copied() {
            Some(b',') => pos = after + 1,
            Some(b'}') if after + 1 == end => return Ok(None),
            Some(b'}') => return Ok(None),
            _ => bail!("layout_changed: malformed JSON object"),
        }
    }
}

fn array_child_span(text: &[u8], start: usize, step: Step) -> Result<Option<(usize, usize)>> {
    ensure!(text.get(start) == Some(&b'['), "layout_changed: expected JSON array");
    let mut pos = skip_ws(text, start + 1);
    if text.get(pos) == Some(&b']') {
        return Ok(None);
    }
    let wanted = match step {
        Step::Idx(index) => index,
        Step::Key(_) => bail!("layout_changed: expected array index"),
    };
    let mut count = 0usize;
    loop {
        let value_start = skip_ws(text, pos);
        let value_end = skip_value(text, value_start)?;
        if count == wanted {
            return Ok(Some((value_start, value_end)));
        }
        count += 1;
        let after = skip_ws(text, value_end);
        match text.get(after).copied() {
            Some(b',') => pos = after + 1,
            Some(b']') => return Ok(None),
            _ => bail!("layout_changed: malformed JSON array"),
        }
    }
}

fn find_value(text: &[u8], path: &[Step]) -> Result<(usize, usize)> {
    let mut start = skip_ws(text, 0);
    let mut end = skip_value(text, start)?;
    for step in path {
        let (next_start, next_end) = match step {
            Step::Key(_) => object_child_span(text, start, *step)?.context("layout_changed: missing JSON key")?,
            Step::Idx(_) => array_child_span(text, start, *step)?.context("layout_changed: missing JSON index")?,
        };
        start = next_start;
        end = next_end;
    }
    Ok((start, end))
}

fn put_value(text: &mut Vec<u8>, path: &[Step], token: &[u8]) -> Result<()> {
    let (start, end) = find_value(text, path)?;
    text.splice(start..end, token.iter().copied());
    Ok(())
}

fn data_array_content_span(text: &[u8], value_start: usize) -> Result<(usize, usize)> {
    match text.get(value_start).copied() {
        Some(b'[') => {
            let end = skip_value(text, value_start)?;
            Ok((value_start + 1, end - 1))
        }
        Some(b'{') => {
            let (data_start, _) = object_child_span(text, value_start, Step::Key("$data"))?
                .context("layout_changed: missing typed $data array")?;
            ensure!(text.get(data_start) == Some(&b'['), "layout_changed: $data is not an array");
            let end = skip_value(text, data_start)?;
            Ok((data_start + 1, end - 1))
        }
        _ => bail!("layout_changed: expected array or typed array"),
    }
}

fn append_array_value(text: &mut Vec<u8>, path: &[Step], token: &[u8]) -> Result<()> {
    let (value_start, _) = find_value(text, path)?;
    let (content_start, content_end) = data_array_content_span(text, value_start)?;
    let empty = text[content_start..content_end].iter().all(|b| b.is_ascii_whitespace());
    let mut insertion = Vec::with_capacity(token.len() + 1);
    if !empty {
        insertion.push(b',');
    }
    insertion.extend_from_slice(token);
    text.splice(content_end..content_end, insertion);
    Ok(())
}

fn set_array_token(
    text: &mut Vec<u8>,
    path: &[Step],
    index: usize,
    old: &str,
    new: &str,
) -> Result<()> {
    let (value_start, _) = find_value(text, path)?;
    let (content_start, content_end) = data_array_content_span(text, value_start)?;
    let content = text[content_start..content_end].to_vec();
    let parts: Vec<&[u8]> = content.split(|&b| b == b',').collect();
    ensure!(index < parts.len(), "verify_failed: missing array row");
    ensure!(parts[index] == old.as_bytes(), "verify_failed: array value does not match");
    let mut rebuilt = Vec::with_capacity(content.len());
    for (part_index, part) in parts.iter().enumerate() {
        if part_index > 0 {
            rebuilt.push(b',');
        }
        if part_index == index {
            rebuilt.extend_from_slice(new.as_bytes());
        } else {
            rebuilt.extend_from_slice(part);
        }
    }
    text.splice(content_start..content_end, rebuilt);
    Ok(())
}

fn set_span_token(
    text: &mut Vec<u8>,
    span: (usize, usize),
    index: usize,
    old: &str,
    new: &str,
) -> Result<()> {
    let content = text[span.0..span.1].to_vec();
    let parts: Vec<&[u8]> = content.split(|&b| b == b',').collect();
    ensure!(index < parts.len(), "verify_failed: missing token");
    ensure!(parts[index] == old.as_bytes(), "verify_failed: token does not match");
    let mut rebuilt = Vec::with_capacity(content.len());
    for (part_index, part) in parts.iter().enumerate() {
        if part_index > 0 {
            rebuilt.push(b',');
        }
        if part_index == index {
            rebuilt.extend_from_slice(new.as_bytes());
        } else {
            rebuilt.extend_from_slice(part);
        }
    }
    text.splice(span.0..span.1, rebuilt);
    Ok(())
}

// ---------------------------------------------------------------------------
// Money editing (adapted from Save Garage money.py)
// ---------------------------------------------------------------------------

const CODE_KEY: &str = "$0x7a47cb05";
const SCRIPT_KEY: &str = "$0x24d043f2";
const SEC_INV: u32 = 0xd3f59a5e;
const SEC_STAT: u32 = 0x0635cbd9;
const SEC_LEDGER: u32 = 0x6296c122;
const SEC_INV_KEY: &str = "$0xd3f59a5e";
const SECTION_BANK_KEY: &str = "$0x6296c122";
const SECTION_SCRIPT_KEY: &str = "$0x45a134ec";

const K_MAIN: &str = "$0xfc8f2620";
const K_GUID: &str = "$0xb4bfeab1";
const K_PARENT: &str = "$0xc5730137";
const K_ITEM: &str = "$0xbe8e255c";
const K_SLOT: &str = "$0x12ae4287";
const K_QTY: &str = "$0xe3fead7a";
const K_FLAG: &str = "$0x63b44f39";
const K_ITEMS: &str = "$0xabb1e011";
const K_PARENTS: &str = "$0xd558e4da";
const K_INV_KEY: &str = "$0x789bdd41";
const K_SUBLISTS: [&str; 4] = ["$0x6ebbccb1", "$0xc500ddf4", "$0x9098d12e", "$0x1085013f"];

const K_STAT_NAMES: &str = "$0x50983a95";
const K_BASE: &str = "$0x92f37a48";
const K_OWNER: &str = "$0x46be9d78";
const K_VAL: &str = "$0x450ce2f0";
const MONEY_GROUP_KEY: &str = "$0x97232209";

const LEDGER_PENDING: &str = "$0x92a8e532";
const LEDGER_CHECKING: &str = "$0x1e1e8a08";
const LEDGER_SAVINGS: &str = "$0xf4a14422";
const K_ENTRY: &str = "$0x9d8e7980";
const K_OWNER_LEDGER: &str = "$0x6d0bd92f";
const K_DELTA: &str = "$0xa662d8be";
const K_BALANCE: &str = "$0x818f6f6d";

const MONEY_CAT: u32 = joaat("currency_cash");
const BANKS_SLOT: u32 = joaat("slotid_banks");
const BOX_SLOT: u32 = joaat("slotid_currency_cash_container");
const CASH_SLOT: u32 = joaat("slotid_currency_cash_20000");
const PENDING_ACCOUNT: u32 = 0x72151ac3;
const PROPERTY_STORAGE: u32 = joaat("property_storage");
const STASH_PREFERRED_BOX: u32 = 0xf03af3b9;
const CASH_MAX: i64 = 20000;
const ITEM_MAX: usize = 5492;
const ITEM_HEADROOM: usize = 300;
const STACK_BOX: u32 = 0x33894998;
const STACK_SLOT: u32 = 0x81cc2559;
const STACK_MAX: i64 = 85000;

const CHECKING_BOXES: [(u32, u32, i64); 4] = [
    (0x26457c8e, 0x006854cf, 15000),
    (0x33894998, 0x81cc2559, 85000),
    (0x00fc0216, 0x9e5f7b71, 400000),
    (0xdb44180c, 0x33aff5cf, 1500000),
];
const BIG_BOXES: [(u32, u32, i64); 3] = [
    (0xa61b8949, joaat("slotid_currency_cash_400000"), 400000),
    (0x6ab81283, joaat("slotid_currency_cash_500000"), 500000),
    (0x88e64edf, joaat("slotid_currency_cash_1000000"), 1000000),
];
const SAVINGS_BOXES_TABLE: [(u32, u32, i64); 5] = [
    (0xcfefdcf1, joaat("slotid_currency_cash_5000"), 5000),
    (0xb84a2da6, joaat("slotid_currency_cash_95000"), 95000),
    BIG_BOXES[0],
    BIG_BOXES[1],
    BIG_BOXES[2],
];
const SAVINGS_BOX_IDS: [u32; 5] = [0xcfefdcf1, 0xb84a2da6, 0xa61b8949, 0x6ab81283, 0x88e64edf];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MoneyKind {
    Cash,
    Bank,
    Savings,
    Stash,
}

impl MoneyKind {
    fn label(self) -> &'static str {
        match self {
            MoneyKind::Cash => "cash",
            MoneyKind::Bank => "checking",
            MoneyKind::Savings => "savings",
            MoneyKind::Stash => "stash",
        }
    }
}

fn account_root_and_caps(kind: MoneyKind) -> (u32, &'static [(u32, u32, i64)]) {
    match kind {
        MoneyKind::Bank => (joaat("bank_checking"), &CHECKING_BOXES),
        MoneyKind::Savings => (joaat("bank_savings"), &SAVINGS_BOXES_TABLE),
        _ => (0, &[]),
    }
}

fn value_data_array(value: &serde_json::Value) -> &[serde_json::Value] {
    if let Some(array) = value.as_array() {
        array
    } else if let Some(object) = value.as_object() {
        object
            .get("$data")
            .and_then(|data| data.as_array())
            .map_or(&[], Vec::as_slice)
    } else {
        &[]
    }
}

fn val_i128(value: &serde_json::Value) -> Option<i128> {
    if let Some(number) = value.as_i64() {
        Some(number as i128)
    } else if let Some(number) = value.as_u64() {
        Some(number as i128)
    } else if let Some(number) = value.as_f64() {
        if number.is_finite() && number.fract() == 0.0 {
            Some(number as i128)
        } else {
            None
        }
    } else {
        value.as_str().and_then(|text| text.parse().ok())
    }
}

fn val_i64(value: &serde_json::Value) -> Option<i64> {
    val_i128(value).and_then(|v| i64::try_from(v).ok())
}

fn val_u32(value: &serde_json::Value) -> Option<u32> {
    val_i128(value).map(|v| (v as u64 & 0xffff_ffff) as u32)
}

fn parse_hex_u32(text: &str) -> Option<u32> {
    let trimmed = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(trimmed, 16).ok()
}

struct InvView {
    guids: Vec<i128>,
    parent: Vec<i128>,
    item: Vec<u32>,
    slot: Vec<u32>,
    qty: Vec<i128>,
    parents: Vec<i128>,
    items_n: usize,
    used: HashSet<i128>,
}

fn parse_section_value(sec_txt: &[u8]) -> Result<serde_json::Value> {
    serde_json::from_slice(sec_txt).context("layout_changed: save section JSON does not parse")
}

fn inventory_view(sec_txt: &[u8], nth: usize) -> Result<InvView> {
    let root = parse_section_value(sec_txt)?;
    let inv = root
        .get(CODE_KEY)
        .and_then(|v| v.get(SEC_INV_KEY))
        .and_then(|v| v.get(K_INV_KEY))
        .and_then(|v| v.as_array())
        .and_then(|invs| invs.get(nth))
        .context("layout_changed: missing inventory")?;
    let main = inv.get(K_MAIN).context("layout_changed: missing inventory main list")?;
    let guids: Vec<i128> = value_data_array(main.get(K_GUID).context("layout_changed: missing Guids")?)
        .iter()
        .filter_map(val_i128)
        .collect();
    let parent: Vec<i128> = value_data_array(main.get(K_PARENT).context("layout_changed: missing ParentGuidIndices")?)
        .iter()
        .filter_map(val_i128)
        .collect();
    let item: Vec<u32> = value_data_array(main.get(K_ITEM).context("layout_changed: missing ItemIds")?)
        .iter()
        .filter_map(val_u32)
        .collect();
    let slot: Vec<u32> = value_data_array(main.get(K_SLOT).context("layout_changed: missing SlotIds")?)
        .iter()
        .filter_map(val_u32)
        .collect();
    let qty: Vec<i128> = value_data_array(main.get(K_QTY).context("layout_changed: missing Quantities")?)
        .iter()
        .filter_map(val_i128)
        .collect();
    let parents: Vec<i128> = inv
        .get(K_PARENTS)
        .map(|v| value_data_array(v).iter().filter_map(val_i128).collect())
        .unwrap_or_default();
    let items_n = inv
        .get(K_ITEMS)
        .map(|v| value_data_array(v).len())
        .unwrap_or(0);
    let mut used: HashSet<i128> = HashSet::new();
    used.extend(guids.iter().copied());
    used.extend(parents.iter().copied());
    for key in K_SUBLISTS {
        if let Some(sub) = inv.get(key) {
            if let Some(guid_values) = sub.get(K_GUID) {
                for value in value_data_array(guid_values) {
                    if let Some(guid) = val_i128(value) {
                        used.insert(guid);
                    }
                }
            }
        }
    }
    Ok(InvView {
        guids,
        parent,
        item,
        slot,
        qty,
        parents,
        items_n,
        used,
    })
}

#[derive(Clone, Debug)]
struct MoneyBoxInfo {
    box_item: u32,
    box_row: usize,
    money_row: Option<usize>,
    rows: Vec<usize>,
    qty: i64,
    first: i64,
    cap: Option<i64>,
    foreign: bool,
}

fn children_of(view: &InvView, row: usize) -> Vec<usize> {
    if row >= view.guids.len() {
        return Vec::new();
    }
    let guid = view.guids[row];
    let Some(parent_index) = view.parents.iter().position(|&value| value == guid) else {
        return Vec::new();
    };
    view.parent
        .iter()
        .enumerate()
        .filter(|(index, parent)| **parent == parent_index as i128 && *index != row)
        .map(|(index, _)| index)
        .collect()
}

fn children_rows(view: &InvView, row: usize) -> Vec<usize> {
    children_of(view, row)
}

fn account_boxes(view: &InvView, kind: MoneyKind) -> Option<Vec<MoneyBoxInfo>> {
    let (root_item, table) = account_root_and_caps(kind);
    let root_row = view.item.iter().position(|item| *item == root_item)?;
    let mut boxes = Vec::new();
    for row in children_rows(view, root_row) {
        if view.slot[row] != BOX_SLOT {
            continue;
        }
        let box_item = view.item[row];
        let rows: Vec<usize> = children_rows(view, row)
            .into_iter()
            .filter(|child| view.item[*child] == MONEY_CAT)
            .collect();
        let money_row = rows.first().copied();
        let qty = rows.iter().map(|child| view.qty[*child] as i64).sum();
        let first = money_row.map_or(0, |child| view.qty[child] as i64);
        let cap = table
            .iter()
            .find(|(item, _, _)| *item == box_item)
            .map(|(_, _, cap)| *cap);
        let foreign = kind == MoneyKind::Bank && SAVINGS_BOX_IDS.contains(&box_item);
        boxes.push(MoneyBoxInfo {
            box_item,
            box_row: row,
            money_row,
            rows,
            qty,
            first,
            cap,
            foreign,
        });
    }
    Some(boxes)
}

fn stash_boxes(view: &InvView) -> Option<Vec<MoneyBoxInfo>> {
    let root_row = view.item.iter().position(|item| *item == PROPERTY_STORAGE)?;
    let mut boxes = Vec::new();
    for row in children_rows(view, root_row) {
        if view.slot[row] != BOX_SLOT {
            continue;
        }
        let box_item = view.item[row];
        let rows: Vec<usize> = children_rows(view, row)
            .into_iter()
            .filter(|child| view.item[*child] == MONEY_CAT)
            .collect();
        let money_row = rows.first().copied();
        let qty = rows.iter().map(|child| view.qty[*child] as i64).sum();
        let first = money_row.map_or(0, |child| view.qty[child] as i64);
        boxes.push(MoneyBoxInfo {
            box_item,
            box_row: row,
            money_row,
            rows,
            qty,
            first,
            cap: Some(CASH_MAX.max(first)),
            foreign: false,
        });
    }
    if boxes.is_empty() { None } else { Some(boxes) }
}

fn checking_caps(boxes: &[MoneyBoxInfo]) -> HashMap<u32, i64> {
    let mut caps = HashMap::new();
    for (box_item, _, cap) in CHECKING_BOXES {
        let held: Vec<i64> = boxes
            .iter()
            .filter(|info| info.box_item == box_item)
            .map(|info| info.first)
            .collect();
        if !held.is_empty() {
            let mut best = cap;
            for value in held {
                best = best.max(value);
            }
            caps.insert(box_item, best);
        }
    }
    caps
}

fn own_limit(boxes: &[MoneyBoxInfo]) -> i64 {
    let caps: i64 = checking_caps(boxes).values().sum();
    let other: i64 = boxes
        .iter()
        .filter(|info| info.cap.is_none() && !info.foreign)
        .map(|info| info.qty)
        .sum();
    caps + other
}

fn savings_limit(boxes: &[MoneyBoxInfo]) -> i64 {
    let base: i64 = SAVINGS_BOXES_TABLE.iter().map(|(_, _, cap)| *cap).sum();
    let other: i64 = boxes
        .iter()
        .filter(|info| info.cap.is_none())
        .map(|info| info.qty)
        .sum();
    base + other
}

#[derive(Clone, Debug)]
struct MoneyItem {
    inv: usize,
    idx: usize,
    kind: MoneyKind,
    value: i64,
    max: i64,
    spendable: i64,
    stuck: i64,
}

fn scan_money_items(sec_inv: &[u8]) -> Result<Vec<MoneyItem>> {
    let root = parse_section_value(sec_inv)?;
    let n_inv = root
        .get(CODE_KEY)
        .and_then(|v| v.get(SEC_INV_KEY))
        .and_then(|v| v.get(K_INV_KEY))
        .and_then(|v| v.as_array())
        .map_or(0, Vec::len);
    let mut items = Vec::new();
    for nth in 0..n_inv.min(2) {
        let view = inventory_view(sec_inv, nth)?;
        if view.qty.is_empty() {
            continue;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        for kind in [MoneyKind::Bank, MoneyKind::Savings] {
            let Some(boxes) = account_boxes(&view, kind) else { continue };
            let rows: Vec<usize> = boxes.iter().filter_map(|info| info.money_row).collect();
            let own_lim = if kind == MoneyKind::Bank { own_limit(&boxes) } else { 0 };
            let empty_bank = kind == MoneyKind::Bank && rows.is_empty() && !boxes.is_empty() && own_lim > 0;
            if rows.is_empty() && !empty_bank {
                continue;
            }
            for info in &boxes {
                for row in &info.rows {
                    seen.insert(*row);
                }
            }
            let idx = if empty_bank {
                boxes
                    .iter()
                    .find(|info| info.cap.is_some())
                    .map_or(boxes[0].box_row, |info| info.box_row)
            } else {
                rows[0]
            };
            let value: i64 = boxes.iter().map(|info| info.qty).sum();
            let max = if kind == MoneyKind::Bank {
                own_lim
            } else {
                savings_limit(&boxes)
            };
            let spendable = if kind == MoneyKind::Bank {
                boxes.iter().filter(|info| !info.foreign).map(|info| info.qty).sum()
            } else {
                value
            };
            items.push(MoneyItem {
                inv: nth,
                idx,
                kind,
                value,
                max,
                spendable,
                stuck: value - spendable,
            });
        }
        if let Some(boxes) = stash_boxes(&view) {
            for info in &boxes {
                for row in &info.rows {
                    seen.insert(*row);
                }
            }
            let money_rows: Vec<usize> = boxes.iter().filter_map(|info| info.money_row).collect();
            let value: i64 = boxes.iter().map(|info| info.qty).sum();
            let max: i64 = boxes.iter().filter_map(|info| info.cap).sum();
            items.push(MoneyItem {
                inv: nth,
                idx: money_rows.first().copied().unwrap_or(boxes[0].box_row),
                kind: MoneyKind::Stash,
                value,
                max,
                spendable: value,
                stuck: 0,
            });
        }
        for row in 0..view.qty.len() {
            if view.item[row] == MONEY_CAT && !seen.contains(&row) && view.slot[row] == CASH_SLOT {
                let value = view.qty[row] as i64;
                items.push(MoneyItem {
                    inv: nth,
                    idx: row,
                    kind: MoneyKind::Cash,
                    value,
                    max: CASH_MAX,
                    spendable: value,
                    stuck: 0,
                });
            }
        }
    }
    Ok(items)
}

fn pending_qty(sec_inv: &[u8], nth: usize) -> Result<i64> {
    let view = inventory_view(sec_inv, nth)?;
    let Some(root_row) = view
        .item
        .iter()
        .enumerate()
        .find(|(index, item)| **item == PENDING_ACCOUNT && view.slot[*index] == BANKS_SLOT)
        .map(|(index, _)| index)
    else {
        return Ok(0);
    };
    let total: i64 = children_rows(&view, root_row)
        .into_iter()
        .filter(|child| view.item[*child] == MONEY_CAT)
        .map(|child| view.qty[child] as i64)
        .sum();
    Ok(total)
}

fn qty_path(nth: usize) -> [Step; 6] {
    [
        Step::Key(CODE_KEY),
        Step::Key(SEC_INV_KEY),
        Step::Key(K_INV_KEY),
        Step::Idx(nth),
        Step::Key(K_MAIN),
        Step::Key(K_QTY),
    ]
}

fn set_qty(txt: &mut Vec<u8>, nth: usize, row: usize, old: i64, new: i64) -> Result<()> {
    let path = qty_path(nth);
    set_array_token(txt, &path, row, &old.to_string(), &new.to_string())
}

fn inv_main_path(nth: usize, key: &'static str) -> [Step; 6] {
    [
        Step::Key(CODE_KEY),
        Step::Key(SEC_INV_KEY),
        Step::Key(K_INV_KEY),
        Step::Idx(nth),
        Step::Key(K_MAIN),
        Step::Key(key),
    ]
}

fn append_main(txt: &mut Vec<u8>, nth: usize, key: &'static str, value: &[u8]) -> Result<()> {
    let path = inv_main_path(nth, key);
    append_array_value(txt, &path, value)
}

fn append_direct(txt: &mut Vec<u8>, nth: usize, key: &'static str, value: &[u8]) -> Result<()> {
    let path = [
        Step::Key(CODE_KEY),
        Step::Key(SEC_INV_KEY),
        Step::Key(K_INV_KEY),
        Step::Idx(nth),
        Step::Key(key),
    ];
    append_array_value(txt, &path, value)
}

fn fresh_guid(view: &InvView) -> Result<i128> {
    let mut guid = view.guids.iter().copied().max().unwrap_or(0) + 1;
    while view.used.contains(&guid) {
        guid += 1;
    }
    ensure!(guid < (1i128 << 63), "out_of_range: inventory GUID space exhausted");
    Ok(guid)
}

#[allow(clippy::too_many_arguments)]
fn add_money_row(
    txt: &mut Vec<u8>,
    nth: usize,
    view: &InvView,
    parent_index: i64,
    item: u32,
    slot: u32,
    qty: i64,
) -> Result<(usize, i128)> {
    let guid = fresh_guid(view)?;
    let row = view.guids.len();
    append_main(txt, nth, K_GUID, guid.to_string().as_bytes())?;
    append_main(txt, nth, K_PARENT, parent_index.to_string().as_bytes())?;
    append_main(txt, nth, K_ITEM, item.to_string().as_bytes())?;
    append_main(txt, nth, K_SLOT, slot.to_string().as_bytes())?;
    append_main(txt, nth, K_QTY, qty.to_string().as_bytes())?;
    append_main(txt, nth, K_FLAG, b"false")?;
    append_direct(txt, nth, K_ITEMS, ((row << 4) | 1).to_string().as_bytes())?;
    Ok((row, guid))
}

fn parent_index(txt: &mut Vec<u8>, nth: usize, guid: i128) -> Result<i64> {
    let view = inventory_view(txt, nth)?;
    if let Some(index) = view.parents.iter().position(|value| *value == guid) {
        return Ok(index as i64);
    }
    let new_index = view.parents.len() as i64;
    append_direct(txt, nth, K_PARENTS, guid.to_string().as_bytes())?;
    Ok(new_index)
}

fn item_cap(n: usize) -> usize {
    (ITEM_MAX + ITEM_HEADROOM).max(n)
}

fn item_over(n: usize, add: usize) -> bool {
    add > 0 && n + add > item_cap(n)
}

fn set_account(txt: &mut Vec<u8>, nth: usize, kind: MoneyKind, target: i64) -> Result<()> {
    let (root_item, table) = account_root_and_caps(kind);
    let mut view = inventory_view(txt, nth)?;
    let boxes = account_boxes(&view, kind).context("layout_changed: missing bank account")?;
    let untyped: i64 = boxes
        .iter()
        .filter(|info| info.cap.is_none() && !info.foreign)
        .map(|info| info.qty)
        .sum();
    let mut left = target - untyped;
    ensure!(left >= 0, "out_of_range: amount is below the fixed account balance");

    let own_caps = if kind == MoneyKind::Bank {
        Some(checking_caps(&boxes))
    } else {
        None
    };
    let own_limit_for = |box_item: u32, cap: i64, caps: &HashMap<u32, i64>| -> i64 {
        caps.get(&box_item).copied().unwrap_or(cap)
    };

    let mut zeroed: Vec<(usize, i64)> = Vec::new();
    for info in &boxes {
        if info.foreign {
            for row in &info.rows {
                if view.qty[*row] != 0 {
                    zeroed.push((*row, view.qty[*row] as i64));
                }
            }
        }
    }
    let mut need = 0usize;
    let mut remaining_probe = left;
    for (box_item, _, cap) in table.iter().copied() {
        let cap = match &own_caps {
            Some(caps) => {
                if !caps.contains_key(&box_item) {
                    continue;
                }
                own_limit_for(box_item, cap, caps)
            }
            None => cap,
        };
        let amount = cap.min(remaining_probe);
        remaining_probe -= amount;
        let current = boxes.iter().find(|info| info.box_item == box_item);
        if amount > 0 && current.is_none_or(|info| info.money_row.is_none()) {
            need += if current.is_some() { 1 } else { 2 };
        }
    }
    ensure!(!item_over(view.items_n, need), "item_limit: too many inventory items to add boxes");
    if let Some(caps) = &own_caps {
        for info in &boxes {
            if caps.contains_key(&info.box_item) && info.box_item != STACK_BOX {
                for row in info.rows.iter().skip(1) {
                    if view.qty[*row] != 0 {
                        zeroed.push((*row, view.qty[*row] as i64));
                    }
                }
            }
        }
    }
    for (row, old) in zeroed {
        set_qty(txt, nth, row, old, 0)?;
    }

    for (box_item, slot, cap) in table.iter().copied() {
        let cap = match &own_caps {
            Some(caps) => {
                if !caps.contains_key(&box_item) {
                    continue;
                }
                own_limit_for(box_item, cap, caps)
            }
            None => cap,
        };
        let amount = cap.min(left);
        left -= amount;
        view = inventory_view(txt, nth)?;
        let current_boxes = account_boxes(&view, kind).unwrap_or_default();
        let current = current_boxes.iter().find(|info| info.box_item == box_item);
        if let Some(info) = current {
            if let Some(money_row) = info.money_row {
                if info.first != amount {
                    set_qty(txt, nth, money_row, info.first, amount)?;
                }
                continue;
            }
        }
        if amount == 0 {
            continue;
        }
        let box_guid = if let Some(info) = current {
            view.guids[info.box_row]
        } else {
            let root_row = view
                .item
                .iter()
                .position(|item| *item == root_item)
                .ok_or_else(|| anyhow!("layout_changed: missing account root item"))?;
            let root_guid = view.guids[root_row];
            let root_idx = parent_index(txt, nth, root_guid)?;
            let fresh = inventory_view(txt, nth)?;
            let (_box_row, guid) = add_money_row(txt, nth, &fresh, root_idx, box_item, BOX_SLOT, 1)?;
            guid
        };
        let box_idx = parent_index(txt, nth, box_guid)?;
        let fresh = inventory_view(txt, nth)?;
        add_money_row(txt, nth, &fresh, box_idx, MONEY_CAT, slot, amount)?;
    }
    if kind == MoneyKind::Bank {
        view = inventory_view(txt, nth)?;
        if let Some(stack) = account_boxes(&view, MoneyKind::Bank)
            .unwrap_or_default()
            .into_iter()
            .find(|info| info.box_item == STACK_BOX)
        {
            for row in stack.rows.iter().skip(1) {
                let amount = STACK_MAX.min(left);
                left -= amount;
                if view.qty[*row] as i64 != amount {
                    set_qty(txt, nth, *row, view.qty[*row] as i64, amount)?;
                }
            }
            // New 85,000 stacks are only needed above the own-box limit, which the scan caps edits to.
            if left > 0 {
                bail!("out_of_range: checking balance exceeds the available boxes");
            }
        }
    }
    ensure!(left == 0, "out_of_range: balance does not fit the account boxes");
    Ok(())
}

fn set_stash(txt: &mut Vec<u8>, nth: usize, target: i64) -> Result<()> {
    let view = inventory_view(txt, nth)?;
    let boxes = stash_boxes(&view).context("layout_changed: missing property storage boxes")?;
    let total_cap: i64 = boxes.iter().filter_map(|info| info.cap).sum();
    ensure!(target <= total_cap, "out_of_range: stash exceeds the existing boxes");
    let mut ordered: Vec<MoneyBoxInfo> = Vec::new();
    ordered.extend(boxes.iter().filter(|info| info.money_row.is_some()).cloned());
    ordered.extend(
        boxes
            .iter()
            .filter(|info| info.money_row.is_none() && info.box_item == STASH_PREFERRED_BOX)
            .cloned(),
    );
    ordered.extend(
        boxes
            .iter()
            .filter(|info| info.money_row.is_none() && info.box_item != STASH_PREFERRED_BOX)
            .cloned(),
    );
    let mut need = 0usize;
    let mut rem = target;
    for info in &ordered {
        let cap = info.cap.unwrap_or(CASH_MAX);
        let amount = cap.min(rem);
        rem -= amount;
        if amount > 0 && info.money_row.is_none() {
            need += 1;
        }
    }
    ensure!(!item_over(view.items_n, need), "item_limit: too many inventory items to add stash boxes");
    let mut zeroed: Vec<(usize, i64)> = Vec::new();
    for info in &boxes {
        for row in info.rows.iter().skip(1) {
            if view.qty[*row] != 0 {
                zeroed.push((*row, view.qty[*row] as i64));
            }
        }
    }
    for (row, old) in zeroed {
        set_qty(txt, nth, row, old, 0)?;
    }
    let mut left = target;
    for frame in &ordered {
        let cap = frame.cap.unwrap_or(CASH_MAX);
        let amount = cap.min(left);
        left -= amount;
        let fresh = inventory_view(txt, nth)?;
        let current = stash_boxes(&fresh)
            .unwrap_or_default()
            .into_iter()
            .find(|info| info.box_row == frame.box_row)
            .context("layout_changed: stash box vanished")?;
        if let Some(money_row) = current.money_row {
            if current.first != amount {
                set_qty(txt, nth, money_row, current.first, amount)?;
            }
            continue;
        }
        if amount == 0 {
            continue;
        }
        let box_guid = fresh.guids[current.box_row];
        let box_idx = parent_index(txt, nth, box_guid)?;
        let after = inventory_view(txt, nth)?;
        add_money_row(txt, nth, &after, box_idx, MONEY_CAT, CASH_SLOT, amount)?;
    }
    ensure!(left == 0, "out_of_range: stash amount does not fit");
    Ok(())
}

// ---- stats mirrors and bank ledger ---------------------------------------

struct MoneyStatBases {
    cash: Option<usize>,
    checking: Option<usize>,
    combined: Option<usize>,
    savings: Option<usize>,
    stash: Option<usize>,
}

struct StatState {
    ids: Vec<u32>,
    owners: Vec<i64>,
    vals: Vec<i64>,
    bases: MoneyStatBases,
}

fn lookup_base(names: &[u32], name: &str, usual: usize) -> Option<usize> {
    if let Some(index) = names.iter().position(|hash| *hash == joaat(name)) {
        return Some(index);
    }
    if usual < names.len() { Some(usual) } else { None }
}

fn parse_stat_state(sec: &[u8]) -> Result<StatState> {
    let root = parse_section_value(sec)?;
    let stat_root = root
        .get(CODE_KEY)
        .and_then(|v| v.get("$0x0635cbd9"))
        .context("layout_changed: missing stats section")?;
    let group = stat_root
        .get(MONEY_GROUP_KEY)
        .context("layout_changed: missing int64 stats group")?;
    let ids: Vec<u32> = value_data_array(group.get(K_BASE).context("layout_changed: missing stat baseIds")?)
        .iter()
        .filter_map(val_u32)
        .collect();
    let owners: Vec<i64> = value_data_array(group.get(K_OWNER).context("layout_changed: missing stat scopes")?)
        .iter()
        .filter_map(val_i64)
        .collect();
    let vals: Vec<i64> = value_data_array(group.get(K_VAL).context("layout_changed: missing stat values")?)
        .iter()
        .filter_map(val_i64)
        .collect();
    ensure!(
        ids.len() == owners.len() && ids.len() == vals.len(),
        "layout_changed: stat columns do not line up"
    );
    let names: Vec<u32> = stat_root
        .get(K_STAT_NAMES)
        .map(|v| value_data_array(v).iter().filter_map(val_u32).collect())
        .unwrap_or_default();
    let bases = MoneyStatBases {
        cash: lookup_base(&names, "moneyownednowpocket", 265),
        checking: lookup_base(&names, "moneyownednowbank", 262),
        combined: lookup_base(&names, "moneyownednow", 274),
        savings: lookup_base(&names, "moneyownednowsavings", 275),
        stash: lookup_base(&names, "moneyownednowstash", 266),
    };
    Ok(StatState {
        ids,
        owners,
        vals,
        bases,
    })
}

fn own_rows(state: &StatState, base: Option<usize>, inv: usize) -> Vec<usize> {
    let Some(base) = base else { return Vec::new() };
    state
        .ids
        .iter()
        .enumerate()
        .filter(|(index, sid)| **sid as usize == base && state.owners[*index] == inv as i64 + 1)
        .map(|(index, _)| index)
        .collect()
}

fn stat_span(txt: &[u8]) -> Result<(usize, usize)> {
    let p = find_subslice(txt, b"\"$0x97232209\":").context("layout_changed: missing int64 stats group")?;
    let p2 = find_subslice(&txt[p..], b"\"$0x450ce2f0\":")
        .map(|at| at + p)
        .context("layout_changed: missing stats values")?;
    let s = find_subslice(&txt[p2..], b"[")
        .map(|at| at + p2 + 1)
        .context("layout_changed: missing stats value array")?;
    let e = find_subslice(&txt[s..], b"]")
        .map(|at| at + s)
        .context("layout_changed: unterminated stats value array")?;
    Ok((s, e))
}

fn set_stat_value(txt: &mut Vec<u8>, state: &mut StatState, index: usize, new_value: i64) -> Result<()> {
    let old_value = state.vals[index];
    let span = stat_span(txt)?;
    set_span_token(txt, span, index, &old_value.to_string(), &new_value.to_string())?;
    state.vals[index] = new_value;
    Ok(())
}

struct LedgerEntryInfo {
    entry: i64,
    amount: i64,
    balance: i64,
}

struct LedgerInfo {
    ledger_last: Option<LedgerEntryInfo>,
    savings: Option<LedgerEntryInfo>,
}

fn ledger_entry_from(value: &serde_json::Value) -> Option<LedgerEntryInfo> {
    let object = value.as_object()?;
    Some(LedgerEntryInfo {
        entry: object.get(K_ENTRY).and_then(val_i64)?,
        amount: object.get(K_DELTA).and_then(val_i64)?,
        balance: object.get(K_BALANCE).and_then(val_i64)?,
    })
}

fn parse_ledger_info(sec: Option<&[u8]>) -> LedgerInfo {
    let mut info = LedgerInfo {
        ledger_last: None,
        savings: None,
    };
    let Some(sec) = sec else { return info };
    let Ok(root) = serde_json::from_slice::<serde_json::Value>(sec) else { return info };
    let Some(book) = root
        .get(SCRIPT_KEY)
        .and_then(|v| v.get(SECTION_BANK_KEY))
        .and_then(|v| v.get(SECTION_SCRIPT_KEY))
    else {
        return info;
    };
    if let Some(entries) = book.get(LEDGER_CHECKING).and_then(|v| v.as_array()) {
        let mut best: Option<(i64, LedgerEntryInfo)> = None;
        for entry in entries {
            let Some(object) = entry.as_object() else { continue };
            let owner = object.get(K_OWNER_LEDGER).and_then(val_i64).unwrap_or(0);
            if owner != 0xc0000002 && owner != 0xc0000003 {
                continue;
            }
            if let Some(info) = ledger_entry_from(entry) {
                if best.as_ref().is_none_or(|(id, _)| info.entry > *id) {
                    best = Some((info.entry, info));
                }
            }
        }
        info.ledger_last = best.map(|(_, entry)| entry);
    }
    if let Some(entries) = book.get(LEDGER_SAVINGS).and_then(|v| v.as_array()) {
        info.savings = entries.last().and_then(ledger_entry_from);
    }
    info
}

fn ledger_set(
    txt: &mut Vec<u8>,
    list_key: &str,
    entry_id: i64,
    delta: i64,
    balance: i64,
    new_delta: i64,
    new_balance: i64,
) -> Result<()> {
    let start_pattern = format!("\"{list_key}\":[");
    let start = find_subslice(txt, start_pattern.as_bytes()).context("ledger_not_found")?;
    let end = find_subslice(&txt[start..], b"]")
        .map(|at| at + start)
        .context("ledger_not_found")?;
    let entry_pattern = format!("\"{K_ENTRY}\":{entry_id},");
    let key_pos = rfind_subslice(&txt[start..end], entry_pattern.as_bytes())
        .map(|at| at + start)
        .context("ledger_not_found")?;
    let old_pattern = format!("\"{K_DELTA}\":{delta},\"{K_BALANCE}\":{balance}}}");
    let pos = find_subslice(&txt[key_pos..end], old_pattern.as_bytes())
        .map(|at| at + key_pos)
        .context("ledger_not_found")?;
    let new_pattern = format!("\"{K_DELTA}\":{new_delta},\"{K_BALANCE}\":{new_balance}}}");
    txt.splice(pos..pos + old_pattern.len(), new_pattern.into_bytes());
    Ok(())
}

struct MoneyChange {
    inv: usize,
    kind: MoneyKind,
    new_value: i64,
}

fn apply_money(doc: &mut Jsav, changes: &[MoneyChange]) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let i_inv = doc.section_index(SEC_INV).context("layout_changed: missing inventory section")?;
    let i_stat = doc.section_index(SEC_STAT).context("layout_changed: missing stats section")?;
    let i_ledger = doc.section_index(SEC_LEDGER);
    let mut inv_txt = doc.secs[i_inv].clone();
    let mut stat_txt = doc.secs[i_stat].clone();
    let mut ledger_txt = i_ledger.map(|index| doc.secs[index].clone());
    let items = scan_money_items(&inv_txt)?;
    let mut state = parse_stat_state(&stat_txt)?;
    let ledger_info = parse_ledger_info(i_ledger.map(|index| doc.secs[index].as_slice()));

    let mut order: Vec<usize> = (0..changes.len()).collect();
    order.sort_by_key(|&index| matches!(changes[index].kind, MoneyKind::Bank | MoneyKind::Savings));

    for change_index in order {
        let change = &changes[change_index];
        let invariant = items
            .iter()
            .find(|item| item.inv == change.inv && item.kind == change.kind)
            .with_context(|| {
                format!(
                    "This save has no editable {} row for the selected character",
                    change.kind.label()
                )
            })?;
        ensure!(
            (0..=2_147_483_647).contains(&change.new_value),
            "out_of_range: amount must be between 0 and 2147483647"
        );
        let old = invariant.value;
        let new_value = change.new_value.min(invariant.max);
        if new_value == old && !(change.kind == MoneyKind::Bank && invariant.stuck != 0) {
            continue;
        }
        match change.kind {
            MoneyKind::Bank | MoneyKind::Savings => {
                set_account(&mut inv_txt, change.inv, change.kind, new_value)?;
            }
            MoneyKind::Stash => {
                set_stash(&mut inv_txt, change.inv, new_value)?;
            }
            MoneyKind::Cash => {
                let path = qty_path(change.inv);
                set_array_token(
                    &mut inv_txt,
                    &path,
                    invariant.idx,
                    &old.to_string(),
                    &new_value.to_string(),
                )?;
            }
        }
        match change.kind {
            MoneyKind::Bank => {
                let spend = invariant.spendable;
                let pending_current = pending_qty(&inv_txt, change.inv)?;
                let mut bank_basis: Option<i64> = None;
                for si in own_rows(&state, state.bases.checking, change.inv) {
                    let current = state.vals[si];
                    let basis = if current == spend + pending_current {
                        Some(spend)
                    } else if current == old + pending_current {
                        Some(old)
                    } else if current == spend {
                        Some(spend)
                    } else if current == old {
                        Some(old)
                    } else {
                        None
                    };
                    if let Some(basis) = basis {
                        bank_basis = Some(basis);
                        set_stat_value(&mut stat_txt, &mut state, si, current - basis + new_value)?;
                    }
                }
                for si in own_rows(&state, state.bases.combined, change.inv) {
                    let current = state.vals[si];
                    if current >= spend {
                        let basis = if let Some(basis) = bank_basis {
                            basis
                        } else if current >= old + pending_current {
                            old
                        } else {
                            spend
                        };
                        if current >= basis {
                            set_stat_value(&mut stat_txt, &mut state, si, current - basis + new_value)?;
                        }
                    }
                }
                if let Some(entry) = &ledger_info.ledger_last {
                    if let Some(ledger) = ledger_txt.as_mut() {
                        ledger_set(
                            ledger,
                            LEDGER_CHECKING,
                            entry.entry,
                            entry.amount,
                            entry.balance,
                            entry.amount + new_value - entry.balance,
                            new_value,
                        )?;
                    }
                }
            }
            MoneyKind::Savings => {
                for si in 0..state.ids.len() {
                    if state.bases.savings == Some(state.ids[si] as usize) && state.vals[si] == old {
                        set_stat_value(&mut stat_txt, &mut state, si, new_value)?;
                    }
                }
                if let Some(entry) = &ledger_info.savings {
                    if let Some(ledger) = ledger_txt.as_mut() {
                        ledger_set(
                            ledger,
                            LEDGER_SAVINGS,
                            entry.entry,
                            entry.amount,
                            entry.balance,
                            entry.amount + new_value - entry.balance,
                            new_value,
                        )?;
                    }
                }
            }
            MoneyKind::Stash => {
                let stash_base = state.bases.stash;
                for inv_index in 0..=1 {
                    let mut moved = false;
                    for si in own_rows(&state, stash_base, inv_index) {
                        if state.vals[si] == old {
                            set_stat_value(&mut stat_txt, &mut state, si, new_value)?;
                            moved = true;
                        }
                    }
                    if moved {
                        for si in own_rows(&state, state.bases.combined, inv_index) {
                            let current = state.vals[si];
                            if current >= old {
                                set_stat_value(&mut stat_txt, &mut state, si, current - old + new_value)?;
                            }
                        }
                    }
                }
            }
            MoneyKind::Cash => {
                let mut moved = false;
                for si in own_rows(&state, state.bases.cash, change.inv) {
                    if state.vals[si] == old {
                        set_stat_value(&mut stat_txt, &mut state, si, new_value)?;
                        moved = true;
                    }
                }
                if moved {
                    for si in own_rows(&state, state.bases.combined, change.inv) {
                        let current = state.vals[si];
                        if current >= old {
                            set_stat_value(&mut stat_txt, &mut state, si, current - old + new_value)?;
                        }
                    }
                }
            }
        }
    }
    doc.secs[i_inv] = inv_txt;
    doc.secs[i_stat] = stat_txt;
    if let (Some(index), Some(ledger)) = (i_ledger, ledger_txt) {
        doc.secs[index] = ledger;
    }
    let _ = (LEDGER_PENDING, K_ITEMS, K_FLAG, STACK_SLOT);
    Ok(())
}

// ---------------------------------------------------------------------------
// Character and world editing (adapted from Save Garage world.py / player.py)
// ---------------------------------------------------------------------------

const SEC_SIMPLE: u32 = 0x765fb4e3;
const SEC_PERSIST: u32 = 0x5399d3f4;
const SEC_SPAWN: u32 = 0xec2a7ce9;
const SEC_PED: u32 = 0xe528fe31;
const SEC_PLAYER_CHAR: u32 = 0x22a87829;

const K_HOUR: &str = "$0xc8893d05";
const K_MINUTE: &str = "$0xfb8c5018";
const K_SECOND: &str = "$0xae65d6cb";
const K_DAY: &str = "$0xdbcb068b";
const K_MONTH: &str = "$0xbb64a995";
const K_YEAR: &str = "$0x9ebbbabf";
const K_HEALTH: &str = "$0x0834e1d0";
const K_SPAWN_DATA: &str = "$0xdee94c27";
const K_LAST_TIME: &str = "$0x98775f68";
const K_ATTR_SETS: &str = "$0xdad204f6";
const K_ATTR_NAME: &str = "$0xacec22be";
const K_ATTRS: &str = "$0x749dbb9e";
const PLAYER_SKILL_SLOTS: [usize; 7] = [9, 10, 13, 15, 19, 20, 35];
const PLAYER_METER_SLOT: usize = 24;

fn read_simple_clock(sec: &[u8]) -> Result<(i64, i64, i64, i64, i64, i64)> {
    let root = parse_section_value(sec)?;
    let simple = root
        .get(CODE_KEY)
        .and_then(|v| v.get("$0x765fb4e3"))
        .context("layout_changed: missing SimpleVariables section")?;
    let field = |key: &str| -> Result<i64> {
        simple
            .get(key)
            .and_then(val_i64)
            .with_context(|| format!("layout_changed: missing clock field {key}"))
    };
    Ok((
        field(K_HOUR)?,
        field(K_MINUTE)?,
        field(K_SECOND)?,
        field(K_DAY)?,
        field(K_MONTH)?,
        field(K_YEAR)?,
    ))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn apply_world_time(doc: &mut Jsav, new_hour: Option<i64>, new_minute: Option<i64>) -> Result<()> {
    let i_simple = doc.section_index(SEC_SIMPLE).context("layout_changed: missing SimpleVariables section")?;
    let i_persist = doc.section_index(SEC_PERSIST).context("layout_changed: missing Persistence section")?;
    let i_spawn = doc.section_index(SEC_SPAWN).context("layout_changed: missing ScriptInitialSpawn section")?;
    let (old_hour, old_minute, old_second, day, month_zero, year) = read_simple_clock(&doc.secs[i_simple])?;
    let hour = new_hour.unwrap_or(old_hour);
    let minute = new_minute.unwrap_or(old_minute);
    ensure!((0..=23).contains(&hour), "bad_time: hour must be between 0 and 23");
    ensure!((0..=59).contains(&minute), "bad_time: minute must be between 0 and 59");
    ensure!((0..=59).contains(&old_second), "bad_time: saved clock second is out of range");
    let second = old_second;
    let mut simple = doc.secs[i_simple].clone();
    for (key, value) in [(K_HOUR, hour), (K_MINUTE, minute), (K_SECOND, second)] {
        put_value(
            &mut simple,
            &[Step::Key(CODE_KEY), Step::Key("$0x765fb4e3"), Step::Key(key)],
            value.to_string().as_bytes(),
        )?;
    }
    doc.secs[i_simple] = simple;
    let mut persist = doc.secs[i_persist].clone();
    for (key, value) in [(K_HOUR, hour), (K_MINUTE, minute), (K_SECOND, second)] {
        put_value(
            &mut persist,
            &[Step::Key(CODE_KEY), Step::Key("$0x5399d3f4"), Step::Key(key)],
            value.to_string().as_bytes(),
        )?;
    }
    doc.secs[i_persist] = persist;
    let epoch = days_from_civil(year, month_zero + 1, day) * 86400 + hour * 3600 + minute * 60 + second;
    let mut spawn = doc.secs[i_spawn].clone();
    put_value(
        &mut spawn,
        &[
            Step::Key(SCRIPT_KEY),
            Step::Key("$0xec2a7ce9"),
            Step::Key(SECTION_SCRIPT_KEY),
            Step::Key(K_SPAWN_DATA),
            Step::Key(K_LAST_TIME),
        ],
        epoch.to_string().as_bytes(),
    )?;
    doc.secs[i_spawn] = spawn;
    Ok(())
}

fn apply_health(doc: &mut Jsav, value: f64) -> Result<()> {
    ensure!(value.is_finite() && (1.0..=250.0).contains(&value), "out_of_range: health must be between 1 and 250");
    let index = doc.section_index(SEC_PED).context("layout_changed: missing PlayerPed section")?;
    let mut sec = doc.secs[index].clone();
    find_value(
        &sec,
        &[Step::Key(CODE_KEY), Step::Key("$0xe528fe31"), Step::Key(K_HEALTH)],
    )?;
    put_value(
        &mut sec,
        &[Step::Key(CODE_KEY), Step::Key("$0xe528fe31"), Step::Key(K_HEALTH)],
        format!("{value:.6}").as_bytes(),
    )?;
    doc.secs[index] = sec;
    Ok(())
}

struct PlayerAttrLocation {
    element: usize,
    attrs: [i64; 37],
}

fn player_character_locations(sec: &[u8], who: &str) -> Result<Option<(usize, PlayerAttrLocation)>> {
    let root = parse_section_value(sec)?;
    let sets = root
        .get(CODE_KEY)
        .and_then(|v| v.get("$0x22a87829"))
        .and_then(|v| v.get(K_ATTR_SETS))
        .and_then(|v| v.as_array())
        .context("layout_changed: missing PlayerCharacter attributes")?;
    let wanted = joaat(who);
    for (element_index, element) in sets.iter().enumerate() {
        let name = element
            .get(K_ATTR_NAME)
            .and_then(|v| v.get("$data"))
            .and_then(|v| v.as_str())
            .and_then(parse_hex_u32);
        if name != Some(wanted) {
            continue;
        }
        let Some(array) = element.get(K_ATTRS).map(|v| value_data_array(v)) else {
            continue;
        };
        if array.len() != 37 {
            continue;
        }
        let mut attrs = [0i64; 37];
        for (slot, value) in array.iter().enumerate() {
            attrs[slot] = val_i64(value).with_context(|| format!("layout_changed: attribute slot {slot} is not an int"))?;
        }
        return Ok(Some((
            element_index,
            PlayerAttrLocation {
                element: element_index,
                attrs,
            },
        )));
    }
    Ok(None)
}

fn apply_player_attr(doc: &mut Jsav, who: &str, kind: &str, value: i64) -> Result<()> {
    let index = doc.section_index(SEC_PLAYER_CHAR).context("layout_changed: missing PlayerCharacter section")?;
    let mut sec = doc.secs[index].clone();
    let (element, location) = player_character_locations(&sec, who)?
        .with_context(|| format!("This save has no {} attribute set", if who == "lucia" { "Lucia" } else { "Jason" }))?;
    let element_index = location.element;
    if kind == "skills" {
        ensure!((0..=99).contains(&value), "out_of_range: skills must be between 0 and 99");
        let current_min = PLAYER_SKILL_SLOTS
            .iter()
            .map(|slot| location.attrs[*slot])
            .min()
            .unwrap_or(0);
        ensure!(value >= current_min, "bad_value: skills can only be raised in this editor");
        for slot in PLAYER_SKILL_SLOTS {
            if value > location.attrs[slot] {
                put_value(
                    &mut sec,
                    &[
                        Step::Key(CODE_KEY),
                        Step::Key("$0x22a87829"),
                        Step::Key(K_ATTR_SETS),
                        Step::Idx(element_index),
                        Step::Key(K_ATTRS),
                        Step::Key("$data"),
                        Step::Idx(slot),
                    ],
                    value.to_string().as_bytes(),
                )?;
            }
        }
    } else {
        ensure!((0..=100).contains(&value), "out_of_range: special meter must be between 0 and 100");
        ensure!(
            value >= location.attrs[PLAYER_METER_SLOT],
            "bad_value: the special meter can only be raised in this editor"
        );
        if value > location.attrs[PLAYER_METER_SLOT] {
            put_value(
                &mut sec,
                &[
                    Step::Key(CODE_KEY),
                    Step::Key("$0x22a87829"),
                    Step::Key(K_ATTR_SETS),
                    Step::Idx(element_index),
                    Step::Key(K_ATTRS),
                    Step::Key("$data"),
                    Step::Idx(PLAYER_METER_SLOT),
                ],
                value.to_string().as_bytes(),
            )?;
        }
    }
    let _ = element;
    doc.secs[index] = sec;
    Ok(())
}

// ---------------------------------------------------------------------------
// Field discovery / detail
// ---------------------------------------------------------------------------

fn read_health(doc: &Jsav) -> Option<f64> {
    let sec = doc.section(SEC_PED)?;
    let root = parse_section_value(sec).ok()?;
    let value = root
        .get(CODE_KEY)?
        .get("$0xe528fe31")?
        .get(K_HEALTH)?
        .as_f64()?;
    value.is_finite().then_some(value)
}

fn read_player_attrs(doc: &Jsav, who: &str) -> Option<[i64; 37]> {
    let sec = doc.section(SEC_PLAYER_CHAR)?;
    let (_, location) = player_character_locations(sec, who).ok()??;
    let _ = location.element;
    Some(location.attrs)
}

fn read_clock(doc: &Jsav) -> Option<(i64, i64, i64, i64, i64, i64)> {
    let sec = doc.section(SEC_SIMPLE)?;
    read_simple_clock(sec).ok()
}

fn read_fields(doc: &Jsav, header: &AsavHeader) -> (Vec<EditableField>, Vec<SummaryItem>) {
    let mut fields = Vec::new();

    if let Some(sec_inv) = doc.section(SEC_INV) {
        if let Ok(items) = scan_money_items(sec_inv) {
            for (inv, who, who_label) in [(0usize, "lucia", "Lucia"), (1usize, "jason", "Jason")] {
                for kind in [MoneyKind::Cash, MoneyKind::Bank, MoneyKind::Savings, MoneyKind::Stash] {
                    let Some(item) = items.iter().find(|item| item.inv == inv && item.kind == kind) else {
                        continue;
                    };
                    let (label, hint) = match kind {
                        MoneyKind::Cash => (
                            format!("{who_label} cash"),
                            format!("Wallet cash for {who_label}. Maximum {}.", CASH_MAX),
                        ),
                        MoneyKind::Bank => (
                            format!("{who_label} checking (BuckMe)"),
                            format!(
                                "BuckMe checking balance for {who_label}. This save's boxes hold up to {}.",
                                item.max
                            ),
                        ),
                        MoneyKind::Savings => (
                            format!("{who_label} Family Savings"),
                            format!("Family Savings for {who_label}. Available capacity up to {}.", item.max),
                        ),
                        MoneyKind::Stash => (
                            format!("{who_label} property stash"),
                            format!("Safehouse property stash for {who_label}. Capacity up to {}.", item.max),
                        ),
                    };
                    fields.push(EditableField {
                        id: format!("money.{who}.{}", kind.label()),
                        label,
                        group: "MONEY".to_owned(),
                        kind: "number".to_owned(),
                        value: serde_json::json!(item.value),
                        hint,
                    });
                }
            }
        }
    }

    if let Some(value) = read_health(doc) {
        fields.push(EditableField {
            id: "character.health".to_owned(),
            label: "Health".to_owned(),
            group: "CHARACTER".to_owned(),
            kind: "number".to_owned(),
            value: serde_json::json!(value),
            hint: "Current health (1-250).".to_owned(),
        });
    }
    for (who, who_label) in [("lucia", "Lucia"), ("jason", "Jason")] {
        if let Some(attrs) = read_player_attrs(doc, who) {
            let skills = PLAYER_SKILL_SLOTS
                .iter()
                .map(|slot| attrs[*slot])
                .min()
                .unwrap_or(0);
            fields.push(EditableField {
                id: format!("character.{who}.skills"),
                label: format!("{who_label} skills"),
                group: "CHARACTER".to_owned(),
                kind: "number".to_owned(),
                value: serde_json::json!(skills),
                hint: "Raises all 7 skill attributes to this value (max 99; never lowers).".to_owned(),
            });
            fields.push(EditableField {
                id: format!("character.{who}.special_meter"),
                label: format!("{who_label} special meter"),
                group: "CHARACTER".to_owned(),
                kind: "number".to_owned(),
                value: serde_json::json!(attrs[PLAYER_METER_SLOT]),
                hint: "Special ability meter (max 100; only raises).".to_owned(),
            });
        }
    }

    let clock = read_clock(doc);
    let can_edit_time = clock.is_some() && doc.section(SEC_PERSIST).is_some() && doc.section(SEC_SPAWN).is_some();
    if can_edit_time {
        let (hour, minute, _, _, _, _) = clock.unwrap();
        fields.push(EditableField {
            id: "world.time.hour".to_owned(),
            label: "Time of day (hour)".to_owned(),
            group: "WORLD".to_owned(),
            kind: "number".to_owned(),
            value: serde_json::json!(hour),
            hint: "In-game clock hour (0-23). Updates the world clock and spawn time together.".to_owned(),
        });
        fields.push(EditableField {
            id: "world.time.minute".to_owned(),
            label: "Time of day (minute)".to_owned(),
            group: "WORLD".to_owned(),
            kind: "number".to_owned(),
            value: serde_json::json!(minute),
            hint: "In-game clock minute (0-59). Updates the world clock and spawn time together.".to_owned(),
        });
    }

    let mut summary = vec![
        SummaryItem {
            label: "Completion".to_owned(),
            value: format!("{:.1}%", header.completion),
        },
        SummaryItem {
            label: "Saved at".to_owned(),
            value: header.saved_at.to_string(),
        },
    ];
    if let Some((hour, minute, _, day, month_zero, year)) = clock {
        summary.push(SummaryItem {
            label: "Game clock".to_owned(),
            value: format!("{year:04}-{:02}-{day:02} {hour:02}:{minute:02}", month_zero + 1),
        });
    }
    (fields, summary)
}

struct SlotLocation {
    container_name: String,
    container_dir: PathBuf,
    version_number: u32,
    version_dir: PathBuf,
    max_version_number: u32,
}

fn container_base_name(name: &str) -> &str {
    name.split_once('~').map_or(name, |(base, _)| base)
}

fn resolve_slot(data_dir: &Path, container: &str) -> Result<SlotLocation> {
    ensure!(!data_dir.as_os_str().is_empty(), "Set the Data Directory in Settings -> Game & Paths first");
    let container = container.trim();
    ensure!(!container.is_empty(), "Choose a save slot first");
    let saves_dir = saves::saves_dir_for(data_dir);
    ensure!(saves_dir.is_dir(), "No saves directory found at {}", saves_dir.display());
    let mut containers = Vec::new();
    let mut warnings = Vec::new();
    find_container_dirs(&saves_dir, 0, &mut containers, &mut warnings);
    let container_dir = containers
        .into_iter()
        .find(|dir| {
            let name = dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            name.eq_ignore_ascii_case(container)
                || container_base_name(&name).eq_ignore_ascii_case(container_base_name(container))
        })
        .with_context(|| format!("Save slot {container} was not found"))?;
    let container_name = container_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let entries = fs::read_dir(&container_dir).with_context(|| format!("Reading {}", container_dir.display()))?;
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
    ensure!(!versions.is_empty(), "Save slot {container_name} has no version folders");
    let max_version_number = versions[0].0;
    let mut chosen: Option<(u32, PathBuf, AsavHeader)> = None;
    for (number, dir) in &versions {
        let blob = dir.join("0");
        let Ok(meta) = fs::symlink_metadata(&blob) else { continue };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&blob) else { continue };
        let Some(header) = parse_header_raw(&bytes) else { continue };
        chosen = Some((*number, dir.clone(), header));
        break;
    }
    let (version_number, version_dir, _header) =
        chosen.with_context(|| format!("Save slot {container_name} has no readable ASAV version"))?;
    Ok(SlotLocation {
        container_name,
        container_dir,
        version_number,
        version_dir,
        max_version_number,
    })
}

fn detail_core(data_dir: &Path, container: &str, keys_path: &Path) -> Result<SaveSlotDetail> {
    let slot = resolve_slot(data_dir, container)?;
    let blob_path = slot.version_dir.join("0");
    let raw = fs::read(&blob_path).with_context(|| format!("Reading {}", blob_path.display()))?;
    let header = parse_header_raw(&raw).context("The save slot does not have a valid ASAV header")?;
    let base_detail = |decrypted: bool, error: Option<String>, fields: Vec<EditableField>, summary: Vec<SummaryItem>| SaveSlotDetail {
        container: slot.container_name.clone(),
        slot: header.slot.clone(),
        title: header.title.clone(),
        saved_at: header.saved_at,
        completion: header.completion,
        decrypted,
        error,
        fields,
        summary,
    };
    let basic_summary = vec![SummaryItem {
        label: "Completion".to_owned(),
        value: format!("{:.1}%", header.completion),
    }];
    let keys = match read_stored_keys(keys_path) {
        Ok(Some((keys, _source))) => keys,
        Ok(None) => {
            return Ok(base_detail(false, Some(MISSING_KEY_ERROR.to_owned()), Vec::new(), basic_summary));
        }
        Err(error) => {
            return Ok(base_detail(
                false,
                Some(format!("{error:#}")),
                Vec::new(),
                basic_summary,
            ));
        }
    };
    match decode_asav(&raw, &keys, true).and_then(|(jsav_bytes, header)| {
        let doc = Jsav::parse(&jsav_bytes)?;
        Ok((doc, header))
    }) {
        Ok((doc, decoded_header)) => {
            let (fields, summary) = read_fields(&doc, &decoded_header);
            Ok(SaveSlotDetail {
                container: slot.container_name,
                slot: decoded_header.slot,
                title: decoded_header.title,
                saved_at: decoded_header.saved_at,
                completion: decoded_header.completion,
                decrypted: true,
                error: None,
                fields,
                summary,
            })
        }
        Err(error) => Ok(base_detail(false, Some(format!("{error:#}")), Vec::new(), basic_summary)),
    }
}

// ---------------------------------------------------------------------------
// Apply edit
// ---------------------------------------------------------------------------

fn value_as_i64(value: &serde_json::Value) -> Result<i64> {
    if let Some(number) = value.as_i64() {
        return Ok(number);
    }
    if let Some(number) = value.as_u64() {
        return i64::try_from(number).context("Value is too large");
    }
    if let Some(number) = value.as_f64() {
        ensure!(number.is_finite() && number.fract() == 0.0, "Value must be a whole number");
        return Ok(number as i64);
    }
    bail!("Value must be a number")
}

fn value_as_f64(value: &serde_json::Value) -> Result<f64> {
    if let Some(number) = value.as_f64() {
        return Ok(number);
    }
    if let Some(text) = value.as_str() {
        if let Ok(number) = text.trim().parse::<f64>() {
            return Ok(number);
        }
    }
    bail!("Value must be a number")
}

fn build_manifest(slot: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for name in [slot, slot, "Save Game Data", "Save Game Header"] {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    out
}

fn apply_slot_core(
    base: &Path,
    data_dir: &Path,
    keys_path: &Path,
    container: &str,
    edits: Vec<SaveEdit>,
) -> Result<ApplyOutcome> {
    ensure!(!edits.is_empty(), "No edits were provided");
    let keys = match read_stored_keys(keys_path) {
        Ok(Some((keys, _source))) => keys,
        Ok(None) => bail!("{MISSING_KEY_ERROR}"),
        Err(error) => return Err(error).context("Reading imported save keys"),
    };
    let slot = resolve_slot(data_dir, container)?;
    ensure!(
        slot.version_number == slot.max_version_number,
        "Newest version folder v{} is not readable; refusing to edit older v{}",
        slot.max_version_number,
        slot.version_number
    );
    let target_version = slot
        .version_number
        .checked_add(1)
        .context("Save version number overflow")?;
    let target_dir = slot.container_dir.join(format!("v{target_version}"));
    ensure!(
        !target_dir.exists(),
        "Version folder v{target_version} already exists; nothing was written"
    );

    let source_blob = slot.version_dir.join("0");
    let raw = fs::read(&source_blob).with_context(|| format!("Reading {}", source_blob.display()))?;
    let (jsav_bytes, old_header) = decode_asav(&raw, &keys, true)?;
    ensure!(
        old_header.version == ASAV_XBOX,
        "Only Xbox-format (ASAV v2) story saves can be edited (found ASAV version {})",
        old_header.version
    );
    let doc = Jsav::parse(&jsav_bytes)?;
    let (old_fields, _) = read_fields(&doc, &old_header);

    let mut seen_ids = HashSet::new();
    let mut money_changes: Vec<MoneyChange> = Vec::new();
    let mut health: Option<f64> = None;
    let mut player_attrs: Vec<(String, String, i64)> = Vec::new();
    let mut time_hour: Option<i64> = None;
    let mut time_minute: Option<i64> = None;
    for edit in &edits {
        ensure!(seen_ids.insert(edit.id.clone()), "Duplicate edit for field {}", edit.id);
        match edit.id.as_str() {
            "money.lucia.cash" => money_changes.push(MoneyChange {
                inv: 0,
                kind: MoneyKind::Cash,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.lucia.checking" => money_changes.push(MoneyChange {
                inv: 0,
                kind: MoneyKind::Bank,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.lucia.savings" => money_changes.push(MoneyChange {
                inv: 0,
                kind: MoneyKind::Savings,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.lucia.stash" => money_changes.push(MoneyChange {
                inv: 0,
                kind: MoneyKind::Stash,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.jason.cash" => money_changes.push(MoneyChange {
                inv: 1,
                kind: MoneyKind::Cash,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.jason.checking" => money_changes.push(MoneyChange {
                inv: 1,
                kind: MoneyKind::Bank,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.jason.savings" => money_changes.push(MoneyChange {
                inv: 1,
                kind: MoneyKind::Savings,
                new_value: value_as_i64(&edit.value)?,
            }),
            "money.jason.stash" => money_changes.push(MoneyChange {
                inv: 1,
                kind: MoneyKind::Stash,
                new_value: value_as_i64(&edit.value)?,
            }),
            "character.health" => health = Some(value_as_f64(&edit.value)?),
            "character.lucia.skills" => player_attrs.push((
                "lucia".to_owned(),
                "skills".to_owned(),
                value_as_i64(&edit.value)?,
            )),
            "character.lucia.special_meter" => player_attrs.push((
                "lucia".to_owned(),
                "special_meter".to_owned(),
                value_as_i64(&edit.value)?,
            )),
            "character.jason.skills" => player_attrs.push((
                "jason".to_owned(),
                "skills".to_owned(),
                value_as_i64(&edit.value)?,
            )),
            "character.jason.special_meter" => player_attrs.push((
                "jason".to_owned(),
                "special_meter".to_owned(),
                value_as_i64(&edit.value)?,
            )),
            "world.time.hour" => time_hour = Some(value_as_i64(&edit.value)?),
            "world.time.minute" => time_minute = Some(value_as_i64(&edit.value)?),
            other => bail!("Unknown save field: {other}"),
        }
    }

    let mut working = doc;
    if let Some(value) = health {
        apply_health(&mut working, value)?;
    }
    for (who, kind, value) in &player_attrs {
        apply_player_attr(&mut working, who, kind, *value)?;
    }
    if time_hour.is_some() || time_minute.is_some() {
        apply_world_time(&mut working, time_hour, time_minute)?;
    }
    apply_money(&mut working, &money_changes)?;

    let new_jsav = working.rebuild();
    check_jsav(&new_jsav)?;
    let new_time = {
        let now = now_secs();
        if now <= old_header.saved_at { old_header.saved_at + 1 } else { now }
    };
    let new_asav = encode_asav(&new_jsav, &raw, &keys, Some(new_time))?;
    let new_header_blob = save_game_header(&new_asav)?;
    let manifest = fs::read(slot.version_dir.join("manifest"))
        .unwrap_or_else(|_| build_manifest(&old_header.slot));
    let new_doc = Jsav::parse(&new_jsav)?;
    let (new_fields, _) = read_fields(&new_doc, &parse_header_raw(&new_asav).context("Internal header parse failed")?);
    let old_map: HashMap<&str, &serde_json::Value> =
        old_fields.iter().map(|field| (field.id.as_str(), &field.value)).collect();
    let new_map: HashMap<&str, &serde_json::Value> =
        new_fields.iter().map(|field| (field.id.as_str(), &field.value)).collect();
    let mut changed = Vec::new();
    for edit in &edits {
        let old_value = old_map.get(edit.id.as_str()).copied();
        let new_value = new_map.get(edit.id.as_str()).copied();
        if old_value != new_value {
            changed.push(edit.id.clone());
        }
    }

    // Safety checkpoint before touching the live saves tree.
    saves::auto_checkpoint(
        base,
        data_dir,
        "pre-edit",
        &format!("Before save edit ({})", slot.container_name),
    )
    .context("Backing up saves before editing (nothing was changed)")?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let staging = slot
        .container_dir
        .join(format!(".edit-{}-{stamp}.tmp", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let staged_result = (|| -> Result<()> {
        fs::create_dir(&staging).with_context(|| format!("Creating {}", staging.display()))?;
        fs::write(staging.join("manifest"), &manifest).context("Writing manifest")?;
        fs::write(staging.join("0"), &new_asav).context("Writing edited save data blob")?;
        fs::write(staging.join("1"), new_header_blob).context("Writing save game header blob")?;
        Ok(())
    })();
    if let Err(error) = staged_result {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    if let Err(error) = fs::rename(&staging, &target_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error).with_context(|| format!("Publishing version v{target_version}"));
    }

    // Re-read from disk and verify checksum, trailer and decryption round-trip.
    let written = fs::read(target_dir.join("0")).with_context(|| format!("Reading back v{target_version}/0"))?;
    let (verified_jsav, verified_header) = decode_asav(&written, &keys, true)
        .with_context(|| format!("Verifying written version v{target_version}"))?;
    ensure!(verified_jsav == new_jsav, "Written save failed decryption round-trip verification");
    ensure!(verified_header.saved_at == new_time, "Written save has an unexpected timestamp");
    let verified_blob1 = fs::read(target_dir.join("1"))?;
    ensure!(
        verified_blob1 == save_game_header(&written)?,
        "Written save header blob does not match the save data"
    );
    let verified_doc = Jsav::parse(&verified_jsav)?;
    let (fields, _) = read_fields(&verified_doc, &verified_header);
    Ok(ApplyOutcome {
        container: slot.container_name,
        slot: verified_header.slot,
        saved_at: verified_header.saved_at,
        written_version: target_version,
        fields,
        changed,
    })
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn save_slots_state(config: Config) -> Reply<SaveSlotsState> {
    let data_dir = config.paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || reply(Ok::<_, anyhow::Error>(slots_state(&data_dir))))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn save_editor_key_status() -> Reply<SaveKeyStatus> {
    reply((|| {
        let path = default_keys_path()?;
        Ok(status_from_path(&path))
    })())
}

#[tauri::command]
pub fn save_editor_import_keys(path: String) -> Reply<SaveKeyStatus> {
    reply((|| {
        let source = PathBuf::from(path);
        let destination = default_keys_path()?;
        import_keys_core(&source, &destination)
    })())
}

#[tauri::command]
pub async fn save_slot_detail(config: Config, container: String) -> Reply<SaveSlotDetail> {
    let data_dir = config.paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply((|| {
            let keys_path = default_keys_path()?;
            detail_core(&data_dir, &container, &keys_path)
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn save_slot_apply(
    state: State<'_, Launcher>,
    config: Config,
    container: String,
    edits: Vec<SaveEdit>,
) -> Reply<ApplyOutcome> {
    if state.runner.busy() {
        return Err("Stop the game before editing saves".into());
    }
    let base = state.base.clone();
    let data_dir = config.paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        reply((|| {
            let keys_path = default_keys_path()?;
            apply_slot_core(&base, &data_dir, &keys_path, &container, edits)
        })())
    })
    .await
    .map_err(|error| error.to_string())?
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

    fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let target = dst.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy_dir_all(&path, &target)?;
            } else {
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }

    fn validation_data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../validation/profile/data")
    }

    /// Keys for integration tests: profile keys file, `SUBBOX_SAVE_KEYS_FILE`,
    /// or `SUBBOX_TEST_KEY_SOURCE` pointing at a local gta6_save_tool.py copy.
    fn test_keys() -> Option<SaveKeys> {
        let path = default_keys_path().ok()?;
        if let Ok(Some((keys, _))) = read_stored_keys(&path) {
            return Some(keys);
        }
        let source = env::var_os("SUBBOX_TEST_KEY_SOURCE").filter(|value| !value.is_empty())?;
        let bytes = fs::read(PathBuf::from(source)).ok()?;
        parse_keys_bytes(&bytes).ok()
    }

    fn fixture_container(data_dir: &Path) -> Option<(PathBuf, String, u32)> {
        let saves_dir = saves::saves_dir_for(data_dir);
        if !saves_dir.is_dir() {
            return None;
        }
        let mut containers = Vec::new();
        let mut warnings = Vec::new();
        find_container_dirs(&saves_dir, 0, &mut containers, &mut warnings);
        for dir in containers {
            let name = dir.file_name()?.to_string_lossy().into_owned();
            let base = container_base_name(&name);
            if base != "SARC0000" {
                continue;
            }
            let mut versions: Vec<(u32, PathBuf)> = Vec::new();
            for entry in fs::read_dir(&dir).ok()? {
                let entry = entry.ok()?;
                let version_name = entry.file_name().to_string_lossy().into_owned();
                if let Some(number) = version_dir_number(&version_name) {
                    if entry.path().join("0").is_file() {
                        versions.push((number, entry.path()));
                    }
                }
            }
            versions.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((number, _)) = versions.first() {
                return Some((dir, name, *number));
            }
        }
        None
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
    fn real_validation_saves_parse_with_valid_checksums_when_present() {
        let data_dir = validation_data_dir();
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

    #[test]
    fn key_import_parses_and_rejects_and_missing_key_error_is_clear() {
        let temp = tempfile::tempdir().unwrap();
        let bad = temp.path().join("bad.py");
        fs::write(&bad, b"SAVE_KEY = bytes.fromhex(\"00\")\n").unwrap();
        let dest = temp.path().join("save-keys.json");
        let error = import_keys_core(&bad, &dest).unwrap_err().to_string();
        assert!(!error.is_empty());
        assert!(!dest.exists(), "invalid key files must not be stored");

        let data = temp.path().join("data");
        let (_, container, _) = fixture_container(&validation_data_dir()).expect("validation fixture");
        copy_dir_all(&saves::saves_dir_for(&validation_data_dir()), &saves::saves_dir_for(&data)).unwrap();
        let detail = detail_core(&data, &container, &dest).unwrap();
        assert!(!detail.decrypted);
        assert_eq!(detail.error.as_deref(), Some(MISSING_KEY_ERROR));
        assert!(detail.fields.is_empty());
        let error = apply_slot_core(
            temp.path(),
            &data,
            &dest,
            &container,
            vec![SaveEdit {
                id: "character.health".to_owned(),
                value: serde_json::json!(200),
            }],
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains(MISSING_KEY_ERROR), "{error}");
    }

    #[test]
    fn validation_save_roundtrip_and_money_edit_work_on_temp_copy() {
        let Some(keys) = test_keys() else {
            return; // Skip cleanly when no local keys/fixture are available.
        };
        let fixture_data = validation_data_dir();
        let saves_dir = saves::saves_dir_for(&fixture_data);
        if !saves_dir.is_dir() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        copy_dir_all(&saves_dir, &saves::saves_dir_for(&data)).unwrap();
        let (container_dir, container_name, version) = fixture_container(&data).expect("SARC0000 fixture");
        let blob_path = container_dir.join(format!("v{version}")).join("0");
        let original = fs::read(&blob_path).unwrap();
        let (jsav, header) = decode_asav(&original, &keys, true).unwrap();
        assert!(header.checksum_ok);
        assert!(!jsav.is_empty());

        // Round-trip encode/decode gives back the same JSAV and valid checksum/tag.
        let resealed = encode_asav(&jsav, &original, &keys, None).unwrap();
        let (back_jsav, back_header) = decode_asav(&resealed, &keys, true).unwrap();
        assert_eq!(back_jsav, jsav);
        assert!(back_header.checksum_ok);
        assert_eq!(back_header.saved_at, header.saved_at);
        let sgh = save_game_header(&resealed).unwrap();
        assert_eq!(sgh.len(), SGH_SIZE);

        // Detail decrypts and exposes money/character/world fields.
        let keys_path = temp.path().join("save-keys.json");
        fs::write(&keys_path, keys_json_bytes(&keys, "test").unwrap()).unwrap();
        let detail = detail_core(&data, &container_name, &keys_path).unwrap();
        assert!(detail.decrypted, "{:?}", detail.error);
        assert!(detail.error.is_none());
        assert_eq!(detail.slot, "SARC0000");
        let savings_before = detail
            .fields
            .iter()
            .find(|field| field.id == "money.lucia.savings")
            .expect("lucia savings field");
        assert_eq!(savings_before.value, serde_json::json!(100));
        assert!(detail.fields.iter().any(|field| field.id == "character.health"));
        assert_eq!(
            detail
                .fields
                .iter()
                .find(|field| field.id == "character.lucia.skills")
                .expect("lucia skills field")
                .value,
            serde_json::json!(50)
        );
        assert!(detail.fields.iter().any(|field| field.id == "world.time.hour"));

        // Apply one money edit; a new v<N+1> folder appears, original stays untouched.
        let outcome = apply_slot_core(
            &base,
            &data,
            &keys_path,
            &container_name,
            vec![SaveEdit {
                id: "money.lucia.savings".to_owned(),
                value: serde_json::json!(2500),
            }],
        )
        .unwrap();
        assert_eq!(outcome.written_version, version + 1);
        assert_eq!(outcome.changed, vec!["money.lucia.savings".to_owned()]);
        assert_eq!(outcome.saved_at, outcome.saved_at.max(header.saved_at + 1));
        let new_dir = container_dir.join(format!("v{}", version + 1));
        assert!(new_dir.join("manifest").is_file());
        assert!(new_dir.join("0").is_file());
        assert_eq!(fs::read(new_dir.join("1")).unwrap().len(), SGH_SIZE);
        assert_eq!(fs::read(&blob_path).unwrap(), original, "original version must stay byte-for-byte untouched");
        assert!(base.join("save-checkpoints").is_dir(), "pre-edit checkpoint must be created");

        let written = fs::read(new_dir.join("0")).unwrap();
        let (written_jsav, written_header) = decode_asav(&written, &keys, true).unwrap();
        assert_eq!(written_header.saved_at, outcome.saved_at);
        let written_doc = Jsav::parse(&written_jsav).unwrap();
        let items = scan_money_items(written_doc.section(SEC_INV).unwrap()).unwrap();
        let savings_after = items
            .iter()
            .find(|item| item.inv == 0 && item.kind == MoneyKind::Savings)
            .unwrap();
        assert_eq!(savings_after.value, 2500);
        let stat_state = parse_stat_state(written_doc.section(SEC_STAT).unwrap()).unwrap();
        assert!(
            stat_state
                .ids
                .iter()
                .enumerate()
                .any(|(index, id)| Some(*id as usize) == stat_state.bases.savings && stat_state.vals[index] == 2500),
            "savings stat mirror must be updated"
        );
        let ledger = parse_ledger_info(written_doc.section(SEC_LEDGER));
        assert_eq!(ledger.savings.as_ref().map(|entry| entry.balance), Some(2500));
        let repeated = detail_core(&data, &container_name, &keys_path).unwrap();
        assert!(repeated.decrypted);
        assert_eq!(
            repeated
                .fields
                .iter()
                .find(|field| field.id == "money.lucia.savings")
                .unwrap()
                .value,
            serde_json::json!(2500)
        );
    }

    #[test]
    fn validation_save_imports_keys_and_applies_other_groups_on_temp_copy() {
        let fixture_data = validation_data_dir();
        let saves_dir = saves::saves_dir_for(&fixture_data);
        if !saves_dir.is_dir() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let base = temp.path().join("profile");
        fs::create_dir_all(&base).unwrap();
        copy_dir_all(&saves_dir, &saves::saves_dir_for(&data)).unwrap();
        let (container_dir, container_name, version) = fixture_container(&data).expect("SARC0000 fixture");

        // Prefer exercising the real key import path from a local source file.
        let keys_path = temp.path().join("save-keys.json");
        if let Some(source) = env::var_os("SUBBOX_TEST_KEY_SOURCE").filter(|value| !value.is_empty()) {
            let status = import_keys_core(Path::new(&source), &keys_path).unwrap();
            assert!(status.present);
            assert_eq!(status.fingerprint.as_deref(), Some(KEYS_FINGERPRINT));
            assert!(status.source.is_some());
            let reloaded = status_from_path(&keys_path);
            assert_eq!(reloaded, status);
            // The stored JSON form can also be re-imported.
            let second = temp.path().join("save-keys-2.json");
            let status2 = import_keys_core(&keys_path, &second).unwrap();
            assert!(status2.present);
            assert_eq!(status2.fingerprint.as_deref(), Some(KEYS_FINGERPRINT));
        } else if let Some(keys) = test_keys() {
            fs::write(&keys_path, keys_json_bytes(&keys, "test").unwrap()).unwrap();
        } else {
            return;
        }

        let blob_path = container_dir.join(format!("v{version}")).join("0");
        let original = fs::read(&blob_path).unwrap();
        let old_doc = Jsav::parse(&decode_asav(&original, &read_stored_keys(&keys_path).unwrap().unwrap().0, true).unwrap().0).unwrap();
        let old_stats = parse_stat_state(old_doc.section(SEC_STAT).unwrap()).unwrap();
        let old_ledger = parse_ledger_info(old_doc.section(SEC_LEDGER));

        let edits = vec![
            SaveEdit { id: "money.lucia.checking".into(), value: serde_json::json!(1000) },
            SaveEdit { id: "money.jason.cash".into(), value: serde_json::json!(1234) },
            SaveEdit { id: "money.lucia.stash".into(), value: serde_json::json!(12000) },
            SaveEdit { id: "character.health".into(), value: serde_json::json!(200) },
            SaveEdit { id: "character.lucia.skills".into(), value: serde_json::json!(60) },
            SaveEdit { id: "world.time.hour".into(), value: serde_json::json!(18) },
            SaveEdit { id: "world.time.minute".into(), value: serde_json::json!(45) },
        ];
        let outcome = apply_slot_core(&base, &data, &keys_path, &container_name, edits.clone()).unwrap();
        assert_eq!(outcome.written_version, version + 1);
        assert_eq!(outcome.changed.len(), edits.len(), "{:?}", outcome.changed);
        assert_eq!(fs::read(&blob_path).unwrap(), original);
        let field_value = |id: &str| -> serde_json::Value {
            outcome.fields.iter().find(|field| field.id == id).unwrap_or_else(|| panic!("missing field {id}")).value.clone()
        };
        assert_eq!(field_value("money.lucia.checking"), serde_json::json!(1000));
        assert_eq!(field_value("money.jason.cash"), serde_json::json!(1234));
        assert_eq!(field_value("money.lucia.stash"), serde_json::json!(12000));
        assert_eq!(field_value("character.health"), serde_json::json!(200.0));
        assert_eq!(field_value("character.lucia.skills"), serde_json::json!(60));
        assert_eq!(field_value("world.time.hour"), serde_json::json!(18));
        assert_eq!(field_value("world.time.minute"), serde_json::json!(45));

        let written = fs::read(container_dir.join(format!("v{}", version + 1)).join("0")).unwrap();
        let keys = read_stored_keys(&keys_path).unwrap().unwrap().0;
        let (written_jsav, _) = decode_asav(&written, &keys, true).unwrap();
        let written_doc = Jsav::parse(&written_jsav).unwrap();
        let items = scan_money_items(written_doc.section(SEC_INV).unwrap()).unwrap();
        assert_eq!(items.iter().find(|item| item.inv == 0 && item.kind == MoneyKind::Bank).unwrap().value, 1000);
        assert_eq!(items.iter().find(|item| item.inv == 1 && item.kind == MoneyKind::Cash).unwrap().value, 1234);
        assert_eq!(items.iter().find(|item| item.inv == 0 && item.kind == MoneyKind::Stash).unwrap().value, 12000);

        // Bank/cash/stash stat mirrors and the shared checking ledger move with the accounts.
        let new_stats = parse_stat_state(written_doc.section(SEC_STAT).unwrap()).unwrap();
        assert_ne!(new_stats.vals, old_stats.vals);
        let new_ledger = parse_ledger_info(written_doc.section(SEC_LEDGER));
        assert_eq!(new_ledger.ledger_last.as_ref().map(|entry| entry.balance), Some(1000));
        assert_ne!(
            old_ledger.ledger_last.as_ref().map(|entry| entry.balance),
            Some(1000)
        );
        let clock = read_simple_clock(written_doc.section(SEC_SIMPLE).unwrap()).unwrap();
        assert_eq!((clock.0, clock.1), (18, 45));

        // Applying to the newest version again creates v<N+2> and never touches v<N+1>.
        let second = apply_slot_core(
            &base,
            &data,
            &keys_path,
            &container_name,
            vec![SaveEdit { id: "money.lucia.checking".into(), value: serde_json::json!(5000) }],
        )
        .unwrap();
        assert_eq!(second.written_version, version + 2);
        assert_eq!(fs::read(container_dir.join(format!("v{}", version + 1)).join("0")).unwrap(), written);
        assert_eq!(
            second.fields.iter().find(|field| field.id == "money.lucia.checking").unwrap().value,
            serde_json::json!(5000)
        );
    }
}
