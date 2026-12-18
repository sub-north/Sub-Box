//! Named and shareable settings profiles for Sub-Box.
//!
//! Adapted in spirit from VODKA PR #521 (`e3882f86`) while keeping Sub-Box's
//! 9 built-in performance presets in `presets.rs` completely intact.
//!
//! Profiles are stored in `<base>/profiles.json` so existing
//! `launcher-config.json` files remain forward- and backward-compatible.
//! Exported and imported JSON files enforce a 256 KiB cap, reject duplicate
//! object keys and unknown fields, and strictly isolate local paths and DLC
//! flags (never overwriting `ultimateEdition`, `viceCityPack`, or local paths).

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{
    Launcher, Reply,
    config::{Config, LaunchOptions},
    reply,
    settings::{self, Values},
};

/// Maximum accepted size for an imported or exported profile JSON payload.
pub const MAX_PROFILE_BYTES: u64 = 256 * 1024;
const PROFILES_FILE: &str = "profiles.json";
const MAX_NAME_CHARS: usize = 40;
const SCHEMA_VERSION: u32 = 1;

/// Launch fields that belong strictly to the local machine or game edition and
/// must never be overwritten when switching, exporting, or importing a profile.
const LOCAL_ONLY_LAUNCH_KEYS: &[&str] = &[
    "ultimateEdition",
    "viceCityPack",
    "useMfgUnlocker",
    "mfgUnlocker",
    "workersReviewed",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProfileRecord {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub launch: serde_json::Map<String, serde_json::Value>,
    pub settings: Values,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProfileStore {
    pub schema: u32,
    pub active_id: Option<String>,
    pub profiles: Vec<ProfileRecord>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSummary {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub active: bool,
    pub setting_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileListResult {
    pub active_id: Option<String>,
    pub profiles: Vec<ProfileSummary>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectProfileResult {
    pub active_id: String,
    pub name: String,
    pub config: Config,
    pub settings: Values,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PortableProfileFile {
    #[serde(default = "default_schema")]
    schema: u32,
    name: String,
    #[serde(deserialize_with = "portable_launch")]
    launch: serde_json::Map<String, serde_json::Value>,
    #[serde(deserialize_with = "unique_fields")]
    settings: Values,
}

fn default_schema() -> u32 {
    SCHEMA_VERSION
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn store_path(base: &Path) -> PathBuf {
    base.join(PROFILES_FILE)
}

fn validate_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    ensure!(!trimmed.is_empty(), "Profile name cannot be empty");
    ensure!(
        trimmed.chars().count() <= MAX_NAME_CHARS,
        "Profile name must be at most {MAX_NAME_CHARS} characters"
    );
    ensure!(
        !trimmed.chars().any(char::is_control),
        "Profile name cannot contain control characters"
    );
    Ok(trimmed.to_owned())
}

fn slug_id(name: &str, existing: &[ProfileRecord]) -> String {
    let base: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    let stem = if base.is_empty() { "profile" } else { &base };
    let mut candidate = stem.to_owned();
    let mut n = 2usize;
    while existing.iter().any(|p| p.id == candidate) {
        candidate = format!("{stem}-{n}");
        n += 1;
    }
    candidate
}

// Reject ambiguous JSON objects instead of silently keeping the last key.
fn unique_fields<'de, D, V>(input: D) -> std::result::Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Fields<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Fields<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("object with unique keys")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut fields = BTreeMap::new();
            while let Some((key, value)) = map.next_entry()? {
                if fields.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate profile field"));
                }
            }
            Ok(fields)
        }
    }
    input.deserialize_map(Fields(std::marker::PhantomData))
}

fn portable_launch<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<serde_json::Map<String, serde_json::Value>, D::Error> {
    use serde::de::Error;
    let mut fields = unique_fields::<_, serde_json::Value>(input)?;
    for local_key in LOCAL_ONLY_LAUNCH_KEYS {
        fields.remove(*local_key);
    }
    let schema = serde_json::to_value(LaunchOptions::default()).map_err(D::Error::custom)?;
    if let Some(bad) = fields.keys().find(|key| schema.get(key.as_str()).is_none()) {
        return Err(D::Error::custom(format!("unknown launch field: {bad}")));
    }
    Ok(fields.into_iter().collect())
}

fn sanitize_launch(launch: &LaunchOptions) -> Result<serde_json::Map<String, serde_json::Value>> {
    let value = serde_json::to_value(launch).context("Serializing launch options")?;
    let Some(mut map) = value.as_object().cloned() else {
        bail!("Launch options did not serialize to an object");
    };
    for local_key in LOCAL_ONLY_LAUNCH_KEYS {
        map.remove(*local_key);
    }
    Ok(map)
}

fn apply_portable_launch(
    target: &LaunchOptions,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<LaunchOptions> {
    let mut merged = serde_json::to_value(target)
        .context("Serializing current launch options")?
        .as_object()
        .cloned()
        .context("Launch options must be an object")?;
    let schema = serde_json::to_value(LaunchOptions::default())?;
    for (key, value) in patch {
        if LOCAL_ONLY_LAUNCH_KEYS.contains(&key.as_str()) {
            continue;
        }
        if schema.get(key.as_str()).is_some() {
            merged.insert(key.clone(), value.clone());
        }
    }
    let next: LaunchOptions =
        serde_json::from_value(serde_json::Value::Object(merged)).context("Invalid launch options in profile")?;
    Ok(next)
}

fn parse_profile_bytes(bytes: &[u8]) -> Result<PortableProfileFile> {
    ensure!(
        bytes.len() as u64 <= MAX_PROFILE_BYTES,
        "Profile exceeds the 256 KiB limit"
    );
    let trimmed = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    ensure!(
        trimmed.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "Profile must be a JSON object"
    );
    let parsed: PortableProfileFile =
        serde_json::from_slice(trimmed).context("Invalid profile JSON schema")?;
    ensure!(parsed.schema <= SCHEMA_VERSION, "Unsupported profile schema version");
    let _ = validate_name(&parsed.name)?;
    Ok(parsed)
}

fn read_profile_file(path: &Path) -> Result<PortableProfileFile> {
    let file = fs::File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "Profile path is not a regular file");
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    parse_profile_bytes(&bytes)
}

pub fn load_store(base: &Path) -> Result<ProfileStore> {
    let path = store_path(base);
    if !path.is_file() {
        return Ok(ProfileStore {
            schema: SCHEMA_VERSION,
            active_id: None,
            profiles: Vec::new(),
        });
    }
    let bytes = fs::read(&path).with_context(|| format!("Reading {}", path.display()))?;
    let mut store: ProfileStore =
        serde_json::from_slice(&bytes).with_context(|| format!("Parsing {}", path.display()))?;
    if store.schema == 0 {
        store.schema = SCHEMA_VERSION;
    }
    Ok(store)
}

fn save_store(base: &Path, store: &ProfileStore) -> Result<()> {
    fs::create_dir_all(base).with_context(|| format!("Creating {}", base.display()))?;
    let path = store_path(base);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(store)?;
    fs::write(&tmp, data).with_context(|| format!("Writing {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("Replacing {}", path.display()))?;
    Ok(())
}

fn summarize(store: &ProfileStore) -> ProfileListResult {
    let profiles = store
        .profiles
        .iter()
        .map(|p| ProfileSummary {
            id: p.id.clone(),
            name: p.name.clone(),
            created_at: p.created_at,
            updated_at: p.updated_at,
            active: store.active_id.as_deref() == Some(p.id.as_str()),
            setting_count: p.settings.len(),
        })
        .collect();
    ProfileListResult {
        active_id: store.active_id.clone(),
        profiles,
    }
}

fn current_settings(config: &Config) -> Values {
    if config.paths.data_dir.as_os_str().is_empty() {
        return Values::new();
    }
    let Ok(data) = crate::config::data_dir(&config.paths.data_dir) else {
        return Values::new();
    };
    settings::load(&data).unwrap_or_default()
}

fn ensure_unique_name(store: &ProfileStore, name: &str, exclude_id: Option<&str>) -> Result<()> {
    let folded = name.to_lowercase();
    let clash = store
        .profiles
        .iter()
        .any(|p| exclude_id != Some(p.id.as_str()) && p.name.to_lowercase() == folded);
    ensure!(!clash, "A profile named \"{name}\" already exists");
    Ok(())
}

#[tauri::command]
pub fn list_profiles(state: State<'_, Launcher>) -> Reply<ProfileListResult> {
    reply(load_store(&state.base).map(|store| summarize(&store)))
}

#[tauri::command]
pub fn create_profile(
    state: State<'_, Launcher>,
    name: String,
    config: Config,
) -> Reply<ProfileListResult> {
    reply((|| {
        let name = validate_name(&name)?;
        let mut store = load_store(&state.base)?;
        ensure_unique_name(&store, &name, None)?;
        let now = now_secs();
        let id = slug_id(&name, &store.profiles);
        let record = ProfileRecord {
            id: id.clone(),
            name,
            created_at: now,
            updated_at: now,
            launch: sanitize_launch(&config.launch)?,
            settings: current_settings(&config),
        };
        store.profiles.push(record);
        store.active_id = Some(id);
        save_store(&state.base, &store)?;
        Ok(summarize(&store))
    })())
}

#[tauri::command]
pub fn rename_profile(
    state: State<'_, Launcher>,
    id: String,
    name: String,
) -> Reply<ProfileListResult> {
    reply((|| {
        let name = validate_name(&name)?;
        let mut store = load_store(&state.base)?;
        ensure_unique_name(&store, &name, Some(&id))?;
        let record = store
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .context("Profile not found")?;
        record.name = name;
        record.updated_at = now_secs();
        save_store(&state.base, &store)?;
        Ok(summarize(&store))
    })())
}

#[tauri::command]
pub fn select_profile(
    state: State<'_, Launcher>,
    id: String,
    mut config: Config,
) -> Reply<SelectProfileResult> {
    reply((|| {
        let mut store = load_store(&state.base)?;
        let record = store
            .profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .context("Profile not found")?;
        let next_launch = apply_portable_launch(&config.launch, &record.launch)?;
        config.launch = next_launch;
        config.save(&state.base)?;
        let mut settings_out = current_settings(&config);
        if !config.paths.data_dir.as_os_str().is_empty() && !record.settings.is_empty() {
            let data = crate::config::data_dir(&config.paths.data_dir)?;
            settings_out = settings::save(&data, &record.settings)?;
        }
        store.active_id = Some(record.id.clone());
        save_store(&state.base, &store)?;
        Ok(SelectProfileResult {
            active_id: record.id,
            name: record.name,
            config,
            settings: settings_out,
        })
    })())
}

#[tauri::command]
pub fn delete_profile(state: State<'_, Launcher>, id: String) -> Reply<ProfileListResult> {
    reply((|| {
        let mut store = load_store(&state.base)?;
        let before = store.profiles.len();
        store.profiles.retain(|p| p.id != id);
        ensure!(store.profiles.len() < before, "Profile not found");
        if store.active_id.as_deref() == Some(id.as_str()) {
            store.active_id = None;
        }
        save_store(&state.base, &store)?;
        Ok(summarize(&store))
    })())
}

#[tauri::command]
pub fn export_profile(state: State<'_, Launcher>, id: String) -> Reply<String> {
    reply((|| {
        let store = load_store(&state.base)?;
        let record = store
            .profiles
            .iter()
            .find(|p| p.id == id)
            .context("Profile not found")?;
        let mut launch = record.launch.clone();
        for local_key in LOCAL_ONLY_LAUNCH_KEYS {
            launch.remove(*local_key);
        }
        let payload = PortableProfileFile {
            schema: SCHEMA_VERSION,
            name: record.name.clone(),
            launch,
            settings: record.settings.clone(),
        };
        let json = serde_json::to_string_pretty(&payload)?;
        ensure!(
            json.len() as u64 <= MAX_PROFILE_BYTES,
            "Exported profile exceeds the 256 KiB limit"
        );
        Ok(json)
    })())
}

#[tauri::command]
pub fn import_profile(
    state: State<'_, Launcher>,
    json: Option<String>,
    path: Option<PathBuf>,
) -> Reply<ProfileListResult> {
    reply((|| {
        let parsed = if let Some(raw) = json {
            parse_profile_bytes(raw.as_bytes())?
        } else if let Some(file_path) = path {
            read_profile_file(&file_path)?
        } else {
            bail!("Provide either profile JSON or a file path");
        };
        let mut store = load_store(&state.base)?;
        let base_name = validate_name(&parsed.name)?;
        let mut unique_name = base_name.clone();
        let mut n = 2usize;
        while store
            .profiles
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&unique_name))
        {
            unique_name = format!("{base_name} ({n})");
            n += 1;
        }
        let now = now_secs();
        let id = slug_id(&unique_name, &store.profiles);
        store.profiles.push(ProfileRecord {
            id: id.clone(),
            name: unique_name,
            created_at: now,
            updated_at: now,
            launch: parsed.launch,
            settings: parsed.settings,
        });
        store.active_id = Some(id);
        save_store(&state.base, &store)?;
        Ok(summarize(&store))
    })())
}
