# Sub-Box default profile and preset contract (pass 2)

Recorded 2026-12-16 for the Sub-Box launcher (`staging/team/worker-subbox/sub-box/`). No performance claim is attached to any default or preset value. Target hardware from the workspace brief: Intel Core i9-14900KF, NVIDIA RTX 4070 Ti SUPER 16 GB, 32 GB DDR5, 3440×1440 21:9 180 Hz, native Windows, Direct3D 12.

## 1. Reviewable default profile: `Subzki Quality`

`Subzki Quality` (`presets.rs::builtin_presets`, id `subzki-quality`) is the designated default profile. It is editable like every other preset and is applied explicitly from **Play → Performance presets → Apply** (or via the existing "Apply Subzki Quality" callouts). Fresh profiles before any apply show the badge **Default profile** on `Subzki Quality` because their launcher defaults match its launch fields.

| Field (source of truth) | `Subzki Quality` value | Notes |
|---|---|---|
| Launcher `launch.console` | `series-x` | Series X-quality profile |
| Launcher `launch.keptMipsMb` | `2048` | `LARP_KEPT_MIPS_MB`; runtime README recommends 2048 MB on 16 GB+ GPUs |
| Launcher `launch.perfOverlay` | `true` | F9 performance overlay starts visible; F9 still toggles it |
| Launcher `launch.ultrawide` | not set by preset (fresh default `true`) | `LARP_ULTRAWIDE=1`, bundled VI-Ultrawide for native 21:9 |
| Launcher `launch.resolution` | not set by preset (fresh default `3440x1440`) | `LARP_RESOLUTION`; display preference, kept out of presets |
| Launcher `launch.rt` | `hardware` | Only supported RT path (`off` is migrated to `hardware` on load) |
| Launcher `launch.dlssPreset` | `default` (Preset K) | |
| Launcher `launch.useMfgUnlocker` | `true` | Needs Streamline + MFG-Unlocker runtimes installed from Runtimes |
| Launcher `launch.subrenderWorkers` / `asyncCompute` | `0` (Auto) / `true` | |
| Launcher `launch.vsync` / `allowTearing` | `false` / `true` | Lowest latency / VRR path (unchanged from before) |
| Launcher `launch.rainFix` / `weatherFix` / `quadPrewarm` | `false` / `false` / `false` | Opt-in features stay off |
| `settings.ini` `upscaler` | `dlss` | |
| `settings.ini` `upscaler_mode` | `quality` | Matches Subzki runtime pass-1 Quality default (2/3 scale) |
| `settings.ini` `frame_generation` / `frame_generator` | `2x` / `dlss` | Requires Streamline + MFG-Unlocker runtimes |
| `settings.ini` `ray_reconstruction` | `off` | RR separately controlled, defaults off in runtime |
| `settings.ini` `reflex` | `on` | |
| `settings.ini` `texture_detail` | `full` | |
| `settings.ini` `upscaler_sharpening`, `rain_fix`, `draw_scale`, `crowd_density`, `traffic_density` | `default` (runtime Auto) | Reset any prior overrides |

## 2. Fresh defaults changed in `LaunchOptions::default()` (`src-tauri/src/config.rs:79-116`)

These apply only when `launcher-config.json` does not exist yet or when a field is absent from an existing file.

| Field | Old default | New default | Why |
|---|---|---|---|
| `console` | `series-s` | `series-x` | Brief: Series X-style quality; runtime CLI already defaults to Series X |
| `resolution` | `default` (desktop) | `3440x1440` | Brief target 3440×1440; resolution `3440x1440` is a real option in the runtime settings schema |
| `ultrawide` | `false` | `true` | Native 21:9 via bundled ultrawide patch (`LARP_ULTRAWIDE=1`) |
| `perf_overlay` | `false` | `true` | FPS overlay available/visible by default (F9 toggles) |
| `kept_mips_mb` | `None` (Auto) | `Some(2048)` | Matches `Subzki Quality` and the runtime's 16 GB+ recommendation |
| `prepare_shaders_before_play` (pass 3) | (new field) | `true` for fresh profiles | Brief: shader preparation before play. Existing `launcher-config.json` files without the field load as `false` (manual preparation, previous behaviour) until enabled in Game & Paths; not marked dirty so they are not rewritten just for this field |

Unchanged fresh defaults: `rt = "hardware"`, `dlss_preset = "default"` (K), `use_mfg_unlocker = true`, `allow_tearing = true`, `vsync = false`, `skip_intro = true`, `async_compute = true`, `subrender_workers = 0` (Auto), `lazy_pipelines = false`, `weather_fix = false`, `rain_fix = false`, `texture_policy = None`, `stream_budget = None`, `card_budget = None`.

## 3. What is not a launcher default (profile / runtime / session concerns)

| Brief item | Where it lives | Status / reason |
|---|---|---|
| DLSS Quality + Frame Generation on + Reflex on | `settings.ini` via `Subzki Quality` preset | Not written automatically on fresh setup; applying the preset writes them (and reports GPU adaptation). Requires Streamline/MFG runtimes for DLSS FG |
| 180 Hz where supported | Windows display refresh + title `frame_rate` Auto (`default`); `settings.ini` frame-rate choices are only 20/30/40/60 | No engine 180 Hz constant exists; launcher does not change monitor refresh and does not fake a 180 cap |
| Fullscreen | `display_mode` title setting; runtime default borderless fullscreen, launcher leaves `display_mode` under user control | Not part of presets |
| HDR | `settings.ini hdr`; display-dependent | Not forced |
| Ray Reconstruction / Frame Warp | Runtime separate controls; Frame Warp was `ini_only` in the pass-2 schema and is a live settings.ini key (default off) in the synced 0.3.0 schema; needs non-redistributable `nvngx_latewarp.dll` (pass 6: optional pinned on-demand install or manual drop-in, never bundled; see §9) | Presets never write Frame Warp; Experimental documents it stays off |
| Ray tracing on "where stable" | Launcher `rt = hardware`; stability is scene/hardware-dependent | Cannot be auto-verified offline; Sub-Box has no RT-off path |
| Shader preparation before play | Explicit **Prepare Shaders** button (pass 2: `prepare-shaders --pipelines` with `translate --pipelines` fallback; pass 3 added automatic opt-out `prepare_shaders_before_play`, fresh default on; pass 5 added Fast/Balanced/Full modes, Fast default) | Available and preserved; pass 5 uses the selected preparation mode and refuses Balanced on old runtimes rather than downgrading |
| Solo free roam | Session choice / title | Launcher does not control session mode |
| Runtime-only memory/placement switches (`LARP_KEEP_GRAPHICS_PIPELINES`, `LARP_AUDIO_CORES`, `LARP_AUDIO_MMCSS`, `LARP_CORES`, `LARP_DRIVER_CACHE_TRIM`) | Runtime env defaults (`subzki/docs/SUBZKI_DEFAULTS.md`) | Not launcher fields; presets do not pretend to set them |
| Native KBM | Existing bindings editor and native actions | Unchanged |

## 4. Editable presets (all nine from the brief)

Built-in catalog (`presets.rs:260`), in fixed order, each editable and persisted as an override in `launcher-config.json.presets.overrides[id]`:

1. **Subzki Balanced** — Series X, DLSS Balanced, DLSS FG 2×, hardware RT, Reflex on, Auto VRAM mip cache.
2. **Subzki Quality** — default target profile above.
3. **Subzki Performance** — Series X, DLSS Performance, Reflex Boost, DLSS FG 2×, 2048 MB mip cache.
4. **Subzki Low Memory** — Series S, DLSS Balanced, Texture Detail −2 levels, FG off, 512 MB mip cache, texture policy `vram`, draw scale 100%, crowd/traffic 65%. Does not change runtime pipeline retention (no launcher field exists for it; stated in preset description).
5. **Subzki Stability** — Series X, DLSS Quality, FG off, MFG-Unlocker off, RR off, Auto workers/budgets; hardware RT stays on.
6. **Subzki Experimental** — Series X, DLSS Quality, Reflex on, texture policy `full`, LOD quad prewarm, Rain Fix (`LARP_RAIN_FIX=1`), DLSS RR on (needs `nvngx_dlssd.dll`), 2048 MB mip cache. Descriptions state unverified/opt-in status; Frame Warp untouched.
7. **Series S** — Series S, DLSS Balanced (Native/DLAA is gated), DLSS FG 2×, Auto budgets.
8. **Series X** — Series X, DLSS Quality, DLSS FG 2×, hardware RT, Reflex on, Auto budgets.
9. **Custom** — starts as a copy of Subzki Quality; editable name/fields; **Capture current as Custom** snapshots current launcher fields plus the 12 managed `settings.ini` keys.

Managed launcher fields (`PresetLaunch`, `presets.rs:33`): `console`, `dlssPreset`, `rt`, `perfOverlay`, `vsync`, `allowTearing`, `subrenderWorkers`, `asyncCompute`, `lazyPipelines`, `keptMipsMb`, `streamBudget`, `cardBudget`, `texturePolicy`, `quadPrewarm`, `weatherFix`, `rainFix`, `dlssInt8`, `useMfgUnlocker`. Fields outside this list (paths, resolution, ultrawide, mipBias, controller, entitlements, custom MFG DLL) are never changed by presets.

Managed `settings.ini` keys (`MANAGED_SETTING_KEYS`, `presets.rs:173`): `upscaler`, `upscaler_mode`, `upscaler_sharpening`, `frame_generation`, `frame_generator`, `ray_reconstruction`, `reflex`, `texture_detail`, `rain_fix`, `draw_scale`, `crowd_density`, `traffic_density`. Every key and value is validated against the runtime schema (`crates/larp-game/src/settings.rs`, synced with worker-subzki pass 2); launch-only and ini-only keys are rejected.

### Applying a preset (`apply_preset`, `presets.rs:465-565`)

1. Loads the effective preset (override or built-in).
2. Capability adaptation (`adapt_preset_for_gpu`, `presets.rs:386`):
   - GPU not detected as NVIDIA (or undetected): DLSS-only fields switch to FSR fallbacks (`upscaler dlss→fsr`, `frame_generator dlss→fsr`, `upscaler_mode native→quality`, `ray_reconstruction on→off`, DLSS preset default, DLSS INT8 off, MFG-Unlocker off) and a warning explains the Subzki runtime's NVIDIA-targeted path is unsupported on that GPU.
   - Series S + `upscaler_mode=native` (e.g. edited Custom): switched to `quality` with a warning (mirrors the existing frontend gate).
   - VRAM < 11 GB with a Series X-class preset: advisory warning only (no silent downgrade).
3. If `paths.dataDir` is set, writes the preset's `settings.ini` keys atomically preserving comments (`settings::save`); if not set, launch fields still apply but `settings.ini` is not written and the warning/notice says so.
4. Applies managed launch fields, sets `presets.activeId`, validates and atomically saves `launcher-config.json`.

`save_preset` validates and persists an override; `reset_preset` removes the override; `capture_custom_preset` snapshots current state into Custom. All newcomer state is validated by `Config::validate` (`presets::validate_presets`).

## 5. File compatibility and migration path

- **Existing `launcher-config.json` values are never overwritten by the new defaults.** `Config::load` deserializes saved values; serde `#[serde(default)]` only fills fields missing from the file (e.g. old files without `rainFix` get `false`, without `presets` get empty overrides and `activeId: null`). No dirty flag is set by the new fields, so the file is not rewritten on load. Existing upstream one-time migrations still behave as before (`workersReviewed` review, `rt off→hardware`, legacy runtime exe name migration).
- **Old profiles stay as the user left them** (e.g. `console: series-s`, `resolution: default`, `perfOverlay: false`) until the user chooses a preset or edits the fields. The new `Subzki Quality` preset is available to apply at any time; it is not auto-applied to existing profiles.
- **Theme:** legacy `sunset`/`ember` values still validate; the UI resolves them to the Sub-Box default palette (unchanged from pass 1).
- **Revert buttons / Reset to default** in Settings now reset to the new fresh defaults (`LaunchOptions::default()`) because that is what the launcher reports as `defaultLaunch`.
- **Runtime schema sync:** `crates/larp-game/src/settings.rs` was updated to worker-subzki's pass-2 version (SHA-256 `f276570a261469b6764127a6ca8548dcc304581ccdc91f4a78fa33bc3027b825`): `upscaler_mode` layer default `quality`, new `rain_fix` live override setting (`default` follows `LARP_RAIN_FIX`; F10). Launcher README/docs updated; provenance in `../PROVENANCE.md`.
- **Opt-in Rain Fix:** new `LaunchOptions.rainFix` (default `false`) → `LARP_RAIN_FIX=1` only when enabled; managed env key so it is cleared otherwise. Runtime only activates it on title builds it recognises; F10 override remains runtime-side.
- **Rollback of this pass:** revert commit `87db1ae` (code) or run `git revert`; no config file schema break because unknown `presets`/`rainFix` fields are ignored by older builds? (serde in older build would reject unknown fields only if deny_unknown_fields — Config has `#[serde(default)]` without deny, so older builds ignore them.)

## 6. Open naming contract (recorded for coordinator)

- Runtime binary target remains `tequila.exe` (CLI name `subzki`, build marker `SUBZKI-BUILD-ID`); Sub-Box discovery prefers `subzki.exe`, then `tequila.exe`, `vodka.exe`, `larp.exe`.
- Environment variables remain `LARP_*` (`LARP_RAIN_FIX`, `LARP_KEEP_MIPS_MB`, `LARP_OVERLAY_THEME`, etc.); launcher config field stays `larpExe`; data directory default/contract remains `%LOCALAPPDATA%\larp` (`7952987A\settings.ini`, saves) when not using the launcher profile data dir.
- Sub-Box app identity: `sub-box-launcher.exe` (Cargo/package), product `Sub-Box`, identifier `dev.subbox.launcher`, config dir `%APPDATA%\dev.subbox.launcher` (or portable `launcher-config.json`), launcher profile data folder fallback `base/data`.

## 7. Pass 4 runtime and component policy (recorded 2026-12-16)

Pass 4 changes no gameplay, preset, or launcher-config defaults. It adds the component catalog/guidance contract:

| Component / policy | Default / behavior | Reason |
|---|---|---|
| 9 runtime packages (`agility`, `sdl`, `dlss`, `dlss-rr`, `dlss-int8`, `fsr`, `xess`, `streamline`, `mfg`) | SHA-256 pinned; archives pinned where available; now include vendor licence/notice members (`LICENSE-CODE.txt`, DLSS `LICENSE.txt`, FSR `LICENSE.md`, Streamline `license.txt` + `3rd-party-licenses.md` + `nvngx_dlss.license.txt` + `reflex.license.txt`). Missing licences are reported like missing binaries and filled by Install/Import. | Licence-complete installs; source/licence/redistribution metadata shown per row. |
| `dlss-nr` DLSS 5 Neural Rendering | Optional, experimental; excluded from **Install missing** and readiness denominator; one 745 MB third-party archive (verified size/SHA-256) places signed `dlss/nvngx_dlssnr.dll` (RTX 50) and pinned openNR `dlss-nr-compat/nvngx_dlssnr.dll` (RTX 20/30/40); runtime requires driver 610.88+. | Experimental; not an NVIDIA download; not silently bulk-installed. |
| `dlss-latewarp` Frame Warp (`nvngx_latewarp.dll`) | **Pass 4 policy (superseded by pass 6, §9.1):** was manual-only/optional, never bundled/downloaded/copied. Detection follows Subzki's order: `LARP_LATEWARP_PATH`, `LARP_DLSS_PATH`, `LARP_STREAMLINE_DIR`, runtime folder, `dlss\`, `streamline\`, `%ProgramData%\NVIDIA\NGX\models\latewarp` + up to 3 subfolders; reports path and SHA-256 when found and links NVIDIA's Reflex 2 guide, extraction instructions and DepotDownloader. **Pass 6 user-approved override:** optional, pinned on-demand install package from the pinned third-party mirror (never bundled in repos/builds), with manual drop-in/import and detection kept. | NVIDIA proprietary, not redistributable; Frame Warp defaults off in the runtime schema (live key in synced 0.3.0, exposed in Upscaling tab with reach; pass 5) and is never written by presets. |
| `shader-pack` (`shader-replace/`) | Local-import only; never bundled/downloaded. Audit against `shipped-shaders.txt` (195 names) reports present/foreign/missing and content fingerprint. Import copies only missing shipped names atomically from a chosen built pack/runtime folder and never deletes existing files. Validation runtime complete (195/195); VODKA pack reported partial (163/195, 32 missing). PC Setup warns on incomplete packs and links to Runtimes. | GPL project shader output; avoid foreign packs/black world; no vendor shader binaries in repo. |
| BCPack texture tables | Informational runtime-side row; Subzki embeds the table; not hosted/copied by Sub-Box. | Upstream `bcpack-tables.bin` GPL exception unresolved (`AGENTS.md`). |
| Visual C++ x64 runtime | PC Setup check for `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` in runtime folder or Windows System32; link opens Microsoft's official `vc_redist.x64.exe` (`https://aka.ms/vs/17/release/vc_redist.x64.exe`). | Fresh systems may lack VC++; link-only per Microsoft redistribution terms. |
| Existing install scanner/import | Read-only scan of VODKA, victory/VIctory, workspace validation/build/Subsystem roots when present, optional `Downloads\larp-v1.3.1-rc.2-windows-FULL.zip`, and user-picked folder/ZIP. Nothing copies until Import. Different versions (e.g. SDL3 3.4.22, Agility 1.614.1) reported as other versions, never silently used. | Reuse local verified files; keep pins strict and honest. |
| Top navigation | Flex brand / tabs / window controls; top-bar wordmark span removed (mark-only home button with aria-label/title); brand pill hidden ≤1280 px; compact spacing ≤1080 px; icon-only tabs with titles ≤1000 px. | Prevent overlap at 1120×740 default and 860×580 minimum widths. |

## 8. Pass 5 — Tequila v0.3.0 launcher/settings sync (recorded 2026-12-17)

Upstream reference: Tequila release **v0.3.0** commit `18c679dfa04460005d7e7146696c73d48ffe5d75`, inspected at `main` HEAD `49973e7f50b6cb96efb03f3d2658d59bf44b4f96` (v0.3.0 + 2 README commits). Sub-Box remains standalone, local-commits-only, with no game launch and no performance claims.

### 8.1 Synced runtime settings schema (`crates/larp-game/src/settings.rs`)

Copied from upstream 0.3.0 `crates/larp-game/src/settings.rs` (upstream SHA-256 `c8a2e79a…`), with **one intentional Sub-Box/Subzki deviation**: `Target::UpscalerScale => Some("quality")` (and its test assertion) stays Quality rather than upstream `None`, preserving the Subzki runtime's DLSS Quality default. Synced file SHA-256 `a8d37935…`; existing Sub-Box additions (`rain_fix`, `panel_scale`) remain present. The launcher `src-tauri/src/settings.rs` is upstream 0.3.0 verbatim except the repo-relative schema path (`../../crates/larp-game/src/settings.rs`).

| Upstream schema delta | Sub-Box behavior |
|---|---|
| `perf_alerts` (`auto` default / `always` / `off`) | Exposed in Settings → Graphics with an honest description (F11 hides alerts). The F9 overlay low-FPS filter and frame-generation row are automatic runtime behaviour, not separate launcher controls. |
| `hdr_peak_brightness`, `hdr_black_level`, `hdr_brightness`, `hdr_paper_white` | New **HDR Calibration** section under Graphics; dimmed unless `hdr = on`; no forced values (schema/game defaults, applied next launch). |
| `neural_rendering` (default off) + `neural_rendering_scale` (100/75/50/**25%** new) | Added to Upscaling & Frame Gen; resolution dimmed unless Neural Rendering is on; missing package callout installs the optional combined `dlss-nr` package. |
| `frame_warp` (default off, now a live schema key) + `frame_warp_reach` (default 1.9; choices 1.0/1.5/1.9/2.5/3.0/4.0) | Added to Upscaling & Frame Gen; reach dimmed unless Frame Warp is on. UI offers schema choices only (runtime env `LARP_FRAME_WARP_MAX_DEG` accepts 0.5–15.0; wider values are not invented as UI options). Pass 5 missing `nvngx_latewarp.dll` showed manual-only guidance with an Open Runtimes button and no installer; **pass 6 (§9.1) supersedes** that with install-on-demand of the optional pinned package and manual copies still detected. |
| `tree_tessellation_enabled` | Appears in Untested Title Graphics with the schema's restart note (takes effect next start). |
| `upscaler_mode` help text, `neural_rendering`/`frame_warp` text, other 0.3.0 schema changes/tests | Taken from 0.3.0; Sub-Box friendly overrides keep neutral wording and the Sub-Box/Subzki DLSS Quality default. |

### 8.2 Launcher config, backend and process changes

- **`LaunchOptions` (`src-tauri/src/config.rs`):** `mip_bias`/`mip_bias_mode` share one wire key `mipBias` through getter `mip_bias_value()`; deserialization accepts `null`, text or number and migrates numeric strings to the numeric override with mode `stable`; validation accepts `stable|auto-soft|auto|off` plus a finite offset. Fresh defaults: `mip_bias_mode = "stable"` (no override), `prepare_mode = "fast"`, `quad_prewarm = prewarm_for_ram(host_ram())` (true with ≥24 GiB physical RAM, false below; target 32 GB → true; explicit stored preferences always win). Saved `launcher-config.json` values are preserved; Sub-Box fields (`rain_fix`, `prepare_shaders_before_play`, `presets`, defaults/theme/detection) are unchanged. DLSS presets accept `O` and `N` in addition to prior values.
- **Mip bias UI:** `mipBias` is a named-mode input+datalist (`stable` default / `auto-soft` / `auto` / `off`, or finite numeric offset such as `-0.6`); invalid values show a notice and are not saved. It stays outside the 9 editable presets.
- **Shader preparation modes:** `prepareMode` segmented Fast (default) / Balanced / Full in Advanced (`fast` = no args; `balanced` = `--prepare-mode balanced`; `full` = `--pipelines`). `prepare-shaders` and the compatibility `translate` fallback use the selected mode. Balanced on an old runtime that rejects `--prepare-mode` is refused with "Balanced requires a newer Subzki runtime. Update it or choose Fast or Full." instead of silently running another mode. Prepare commands receive the same absolute `LARP_DATA_DIR`, `LARP_RT`, `LARP_ULTRAWIDE` and `LARP_MIP_BIAS` as Play and do not create bindings/plugin files; `LARP_QUAD_PREWARM` is always set to `1`/`0` and `LARP_MIP_BIAS` always carries the mode/offset. Sub-Box automatic pre-Play preparation, cache stamping, save checkpoints and session recording are unchanged.
- **PS5 Pro Preset + atomic backup/restore:** Settings → Graphics callout **Apply PS5 Pro Preset** writes upstream's 59-key PS5 Pro profile (`PS5_PRO_PRESET`: 10 `[picture]` + 49 `[untested]` raw keys validated against the synced schema) to `<dataDir>/7952987A/settings.ini` and atomically saves the previous file bytes to sibling `settings-old.ini` (empty if no previous file). **Restore Previous** appears only when a backup exists (`has_settings_backup`), restores the exact previous bytes atomically, then removes the backup. Apply/restore run through the settings write queue so unsaved edits are flushed first and never overwritten; backup/read/write failures leave the previous file/backup intact. The 9 editable Sub-Box presets remain unchanged; PS5 Pro is an atomic Settings callout, not a 10th preset. Tested (5 settings tests): 59 valid pairs, exact byte restore, no-prior-file restore, backup-failure atomicity, restore-failure backup retention.
- **Commands (`main.rs`):** `has_settings_backup`, `apply_ps5_pro_preset` and `restore_settings_backup` added and registered; existing commands unchanged.
- **Runtime callouts/labels:** `dlss-nr` is described as the optional combined Neural Rendering package (NVIDIA-signed RTX 50 model + hash-pinned openNR RTX 20/30/40 backend, 745 MB); pass 5 described `dlss-latewarp` as manual-only (no download/bundle/install) — **superseded by pass 6 (§9.1), where it is an optional pinned on-demand package; manual copies still detected**. Existing Sub-Box branding/version/theme, token-channel updater, 9 presets, Runtimes catalog/scanner/shader pack and save/build/snapshot managers are unchanged.
- **Small pass-4 cleanup:** the duplicate `saves-import` switch case that caused a Vite warning in pass 4 is resolved by renaming the Setup save-source action to `saves-import-source`; the pass-4 save-profile import keeps `saves-import`.

### 8.3 Explicitly skipped upstream v0.3.0 items

| Upstream item | Reason / retained Sub-Box behavior |
|---|---|
| Bundled shader-sidecar repair (`launcher/src-tauri/src/pcsetup.rs` embedded `include_bytes!("../../../shaders/replace/...")` repair, `crates/larp-gpu/src/retired_shaders.rs`, `installed_build_id` pairing) | Standalone `sub-box` repo has no bundled shader binaries or `larp-gpu` crate and policy forbids bundling shaders. Pass-4 local `shader-pack` audit/import (195-name manifest, non-destructive local import) remains. |
| Tequila updater rewrite (sidecar allowlist/retired-shader pruning/`installed_build_id`/bootstrap-asset flow) | Tied to upstream Tequila release layout; Sub-Box keeps its private token-channel updater (`SUB_BOX_UPDATE_REPO` plus optional read-only token `update-token.txt`/`SUB_BOX_UPDATE_TOKEN`) and honest no-channel notice. |
| Upstream topbar/theme/branding changes (Sunset/Vice Album, About moved into Settings → Game, Tequila names/copy) | Sub-Box identity/theme/layout/About card intentionally kept; attribution credit remains Tequila (GPL-3.0-or-later), VODKA/larp community. |
| `same-file` crate/runtime guard from upstream launcher | Not ported; existing Sub-Box write/lock paths (atomic `NamedTempFile`/update lock) were not changed. |

### 8.4 Pass 5 verification

- `pnpm build` (repo root) → **exit 0**, 0 warnings: `tsc --noEmit && vite build`; CSS 98.07 kB, JS 239.89 kB.
- `cargo check --locked --offline` (`src-tauri/`) → **exit 0**, 0 warnings.
- `cargo test --locked --offline` (`src-tauri/`) → **exit 0: 113 passed, 0 failed, 1 ignored** (network `updater::tests::github_release_is_usable`).
- `cargo build --release --locked --offline` (`src-tauri/`) → **exit 0** (1m 08s).
- Not run: GUI/Tauri launch, game launch, live PS5 preset/settings backup click-through, live runtime behavior of Frame Warp/Neural Rendering/other new schema keys, real Fast/Balanced/Full preparation against a runtime binary. No performance claims.

## 9. Pass 6 — pinned Frame Warp package, live PC probes and updater retry (recorded 2026-12-17/18)

Policy override: user-approved `dlss-latewarp` policy override (2026-12-17, recorded in workspace `AGENTS.md` and `staging/team/pass6-research/launcher.md`). The coordinator verified `nvngx_latewarp.dll` (931,952 B, SHA-256 `4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2`, NVIDIA Authenticode-valid `NVIDIA Latewarp` 310.7.0.0) in `staging/team/validation/runtime/dlss/` and enabled `frame_warp = on` in the validation profile `settings.ini`. No runtime-side changes and no `crates/larp-game/src/settings.rs` schema changes in this pass; the 9 editable presets are unchanged.

### 9.1 `dlss-latewarp` as an optional, SHA-256-pinned, on-demand package (P1)

| Field | Value |
|---|---|
| Package id / folder | `dlss-latewarp` / `dlss` |
| Title / detail | `NVIDIA Reflex 2 Frame Warp 310.7` / `Reduces camera input latency on RTX cards (optional).` |
| Source | `Source::Files { base: "https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7" }` (pinned third-party mirror, per upstream Tequila 0.3.0 package definition; not an NVIDIA official URL) |
| Member | `nvngx_latewarp.dll` (in_archive `nvngx_latewarp.dll`) — SHA-256 `4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2`; verified fixture size 931,952 B |
| Metadata | `optional: true`; `action: "download"`; licence `NVIDIA proprietary — not redistributable`; redistribution `On-demand from pinned third-party mirror only; never bundled in repos/builds`; note records optional/experimental Reflex 2 Frame Warp runtime pinned per upstream Tequila 0.3.0, on-demand install, manual drop-in/import still works, Frame Warp stays off until enabled in runtime settings |
| Links | new pinned release link `latewarp-release` → `https://github.com/skuza-oss/vodka-runtimes/releases/tag/latewarp-310.7`, plus existing NVIDIA Reflex 2 guide, extraction instructions and DepotDownloader; allowlisted in `main.rs` `COMMUNITY_LINKS` |

- **Install/optional behavior:** explicit Install downloads the single pinned member to `<runtime>\dlss\nvngx_latewarp.dll`, verifies SHA-256 before atomic commit, and Repair repairs a mismatched file. `optional: true` keeps it out of the 9 required download packages/readiness denominator and out of bulk `install(None)` (on-demand only). Never bundled in repos/builds; no binary added to `sub-box`. Scanner now matches/imports the pinned file; manual import/drop-in remains supported.
- **Status/detection:** `latewarp_status` now uses the `PACKAGES` entry and reports exactly one row (`list` filters it out of the generic loop and pushes it once). Detection order preserved: environment (`LARP_LATEWARP_PATH`/`LARP_DLSS_PATH`/`LARP_STREAMLINE_DIR`), runtime root, `dlss\`, `streamline\`, NGX `latewarp` tree (3 subfolders). File in runtime `dlss\` matching pin → `Verified` with found path/hash; mismatched hash → `Installed` + `mismatched` for Repair; file found elsewhere → `Detected`; none → `Missing` with `nvngx_latewarp.dll` listed.
- **UI:** Runtimes row shows `Optional · pinned 310.7`, Install/Import/links/Folder actions; Upscaling missing-DLL callout now offers **Install Reflex 2 Frame Warp** and states the pinned 310.7 runtime downloads on demand from the third-party mirror, is never bundled, and a manual copy is still detected. `frame_warp` friendly description, framegen category hint and `runtimeHighlights` updated; obsolete manual-only badge branch removed.
- **Tests:** metadata (title/detail/folder/member pin/in_archive/source/optional/action/download links/licence/redistribution/note/single row/required denominator still 9); missing status/action/optional/missing name; detection in `streamline\` → `Detected`, mismatched file in `dlss\` → `Installed`; validation runtime fixture → `Verified` with pinned hash/path, scanner matches 1, importing the fixture file into a temp root verifies and lists once. Link allowlist test passes.

### 9.2 Live Hardware-accelerated GPU scheduling (HAGS) state (P2 #1)

- `pcsetup.rs`: `query_hags_live` opens the selected DXGI adapter LUID with `D3DKMTOpenAdapterFromLuid` and queries `D3DKMTQueryAdapterInfo(KMTQAITYPE_WDDM_2_7_CAPS)`, reading `D3DKMT_WDDM_2_7_CAPS` bits `HwSchSupported` (bit 0) / `HwSchEnabled` (bit 1; verified against Windows SDK `d3dkmdt.h`), then closes the adapter. `hags_result` gives live kernel state precedence: enabled → OK `On (live kernel state; needed for DLSS Frame Generation).`; registry `HwSchMode=2` but kernel reports off → Warn `Requested in the registry (HwSchMode=2) but the kernel reports it off. Restart Windows to apply it; if it stays off, update the GPU driver or BIOS.` with **no admin fix**; live unsupported → Warn without fix; live off otherwise → Warn with existing **Turn on** registry fix. If the live query is unavailable, falls back to registry `HwSchMode` exactly as before. The existing elevated fix (`HwSchMode=2`) is unchanged.
- Tests: `hags_uses_live_state_and_warns_when_registry_on_but_kernel_off` covers live on/off, restart warning/no fix, unsupported/no fix, and registry fallback. A temporary live check on this target machine (removed afterwards) returned `hags_live=Some(HagsLive { supported: true, enabled: true })` for the RTX 4070 Ti SUPER, confirming the live WDK query works on this host; the registry fallback remains for query failure/older OS.
- Provenance: concept from VODKA v0.7.7 #3192 (`@PowerGame2002`) verified in pass6 research (`staging/team/pass6-research/launcher.md`); original Rust implementation here, no VODKA source copied.

### 9.3 GPU upload heaps readout + direct upload controls (P2 #3)

- **PC Setup readout:** `probe_gpu_upload_heaps` creates a D3D12 device on the selected DXGI adapter and queries `D3D12_FEATURE_D3D12_OPTIONS16::GPUUploadHeapSupported` (same query the Subzki runtime uses before CPU-mapped card-memory uploads; read-only inspection of worker-subzki `host.rs`/`heapfeed/direct.rs`). `check_gpu_upload` adds `gpuupload` **GPU upload heaps (ReBAR)**: `Status::Ok` `Supported: D3D12 GPU upload heaps are available (CPU-accessible VRAM path; large BAR/ReBAR with Windows 11 24H2+ and a WDDM driver)...` when true; `Status::Info` `Not reported by this OS/driver/GPU... Subzki still runs; direct heap/object uploads fall back to copy-queue uploads.` when false; omitted when the probe cannot run. Live probe on this host returned `Some(false)` (honest: feature not available in this environment); test covers both readout statuses and absent probe.
- **Controls:** `LaunchOptions` adds `heap_direct`/`object_direct` (`heapDirect`/`objectDirect`) fresh and legacy-absent defaults `true` (matching Subzki 0.3.0 runtime defaults); validation/serde round-trip tested. Advanced adds **Direct heap uploads (GPU upload heaps)** and **Direct object uploads (GPU upload heaps)** toggles with honest descriptions. `process.rs` manages `LARP_HEAP_DIRECT`/`LARP_OBJECT_DIRECT` (inherited values cleared) and only sets `"0"` when the toggle is Off; On leaves the runtime default intact. Test checks all four on/off combinations and managed keys. Explicitly **no master GPU-uploads-off switch** exists (it would need engine gates Subzki does not have); fields are outside the 9 editable presets and snapshots capture them automatically with `LaunchOptions`.
- Provenance: readout concept from Jaxe PR #120 (`docs/rebar.md`, verified in pass6 research); runtime env semantics and fallback read from worker-subzki source (read-only); original Rust implementation here, no Jaxe code copied.

### 9.4 Updater transient GET retry (P2 #2)

- `updater.rs`: `is_transient_connection_error` walks the error source chain for a `std::io::Error` with `BrokenPipe`, `ConnectionAborted` or `ConnectionReset`; `retry_once_on_reset` retries once before any response body is read. Applied to the checksum GET and the ZIP asset GET only. HTTP status validation happens after `send`, and body reads/hash/write happen after the retry, so there is **no retry on HTTP error status or partial files**. The metadata `check_source` GET is unchanged.
- Tests: wrapped-io error chain classification, two transient failures (exactly 2 calls), success on second attempt, non-transient timeout (exactly 1 call). Provenance: VODKA #2283 (`@HombaGay420`) retry pattern verified in pass6 research; original implementation.
- `build.rs` now emits `cargo:rerun-if-env-changed=SUB_BOX_UPDATE_REPO` so configured release rebuilds track the channel env; pass-6 release build used `SUB_BOX_UPDATE_REPO=sub-north/Sub-Box-Updates`.

### 9.5 Deferred P2 items and reasons

| Candidate | Status / reason |
|---|---|
| #4 Named settings-profile import/export (VODKA v0.7.7 #521 analog) | **Deferred.** Sub-Box persistence is 9 built-ins with overrides keyed by built-in IDs (`presets.rs` validates `is_builtin_id`), and pass-5's reviewed PS5 preset is an atomic Settings callout. Arbitrary named profile CRUD + JSON import/export (stripping local paths/DLC) needs a new persisted schema/UI and validation flow; doing it in pass 6 would risk destabilising the reviewed presets/settings write queue without a dedicated design/test pass. Existing per-build snapshots, save-profile ZIP export/import, PS5 backup/restore and 9 editable presets remain. |
| #5 Capability manifest / drift warning or cache compatibility manifest | **Deferred.** A truthful per-build capability manifest/drift check or cache compatibility manifest needs runtime capability pins/translator/cache identity not exposed by the runtime; guessing would risk mixing caches or false warnings. Existing SHA-256 build identity, per-build snapshots, cache identity stamp/mismatch warning and reactive Balanced-refusal stay. |

### 9.6 Pass 6 verification

- `pnpm install --frozen-lockfile --store-dir C:\pnpm-store` (repo root) → **exit 0** (19 packages reused, lockfile up-to-date).
- `pnpm build` (repo root) → **exit 0**, 0 warnings: `tsc --noEmit && vite build`; CSS 98.07 kB, JS 240.20 kB.
- `cargo check --locked --offline` (`src-tauri/`) → **exit 0**, 0 warnings.
- `cargo test --locked --offline` (`src-tauri/`) → **exit 0: 118 passed, 0 failed, 1 ignored** (network `updater::tests::github_release_is_usable`).
- `SUB_BOX_UPDATE_REPO=sub-north/Sub-Box-Updates cargo build --release --locked --offline` (`src-tauri/`) → **exit 0** (1m 50s); `target/release/sub-box-launcher.exe` (16,946,176 B) contains both `sub-north/Sub-Box-Updates` and `SUB-BOX-BUILD-ID` strings.
- Not run: GUI/Tauri app launch, game launch, real UI download/import click or network download of the pinned latewarp URL (the validation fixture file was hashed/validated, not downloaded), live behavior of Frame Warp/HAGS/GPU upload paths in game. No performance claims.

## 10. Pass 8 — Tequila v0.4.0 contract sync (recorded 2026-12-18)

Upstream reference: Tequila **v0.4.0** (`16ffc3a`, including `63fc1490` and `0ea2535c`). Static contract sync only: zero compilation, testing, benchmarking, gameplay launches, downloads, or remote pushes. All Sub-Box branding, 9 built-in presets, Named Profiles, Capability Drift, Cache Compat, Save Editor, Save Isolation Audit, `dlss-latewarp`, and PushFPS Native 1.3.0 are preserved.

| Item | Change | Preserved / Notes |
|---|---|---|
| P8-L01 (`crates/larp-game/src/settings.rs`) | Synced `Target::DrawScale` layer default `"150%"` → `"100%"`, updated `about` text, and added `draw_scale_defaults_to_100_percent_and_fits_the_menu`. | Preserved Sub-Box's `Target::UpscalerScale => Some("quality")` and its test. |
| P8-L02 (`src-tauri/src/settings.rs`) | Synced all 14 updated `PS5_PRO_PRESET` keys (`reflex=on`, `draw_scale=100%`, `bvh_quality=high`, `rt_lod_light_shadows=off`, `directional_shadow_quality=high`, `local_shadow_quality=high`, `shadow_soft_shadows=high`, `directional_screen_space_shadow_quality=0`, `async_compute_enabled=off`, `texture_streaming_quality=high`, `shadow_long_shadows=off`, `tree_tessellation_enabled=off`, `volumetrics_raymarch_resolution_unclamped=off`, `vrs_enabled=off`) and added `HIGH_STREAMING_MIN_VRAM_BYTES = 14 << 30` so GPUs under 14 GiB fall back to `texture_streaming_quality = medium`. | `apply_ps5_pro_preset` signature unchanged; delegates to `apply_ps5_pro_preset_for_vram`. 9 editable Sub-Box presets unchanged. |
| P8-L03 (`src-tauri/src/cache.rs`, `docs/DEFAULTS.md`) | Documented Tequila v0.4.0's `host_native_16bit()` addition in `crates/larp-gpu/src/pipeline/manifest.rs` (`translation_settings_for()`), which invalidates v0.3.0 shader/pipeline caches and triggers a one-time shader recompile on upgrade. | `src-tauri/src/capabilities.rs` `MANAGED_ENV_VARS` remains strictly equal to the 32 `LARP_*` vars emitted by `process.rs`; v0.4.0 `RUNTIME_ONLY` guard switches (`LARP_SSS_ABOVE_OFF`, `LARP_VRS_ALLOW`, `LARP_TREE_TESSELLATION_ALLOW`, `LARP_VOLUMETRICS_UNCLAMPED_ALLOW`, `LARP_RECSET_GUARD`, `LARP_SDL`, `LARP_HEAP_RECOVER`, `LARP_RR_FORCE`, `LARP_CHILD_GUARD`, `LARP_RT_ULTRA`, `LARP_RT_EXPERIMENTAL`) are NOT added to `MANAGED_ENV_VARS`. `LARP_FINITE_BLOOM` stays opt-in off in v0.4.0. |

## 11. Pass 10 — Tequila v0.4.1 contract sync (recorded 2026-12-18)

Upstream reference: Tequila **v0.4.1** (`efb4973`, launcher commits `99b21a9`, `0e55a17`, `ae6837e`). Static contract sync only: zero compilation, testing, benchmarking, gameplay launches, downloads, or remote pushes. All Sub-Box branding, 9 built-in presets, Named Profiles, Capability Drift, Cache Compat, Save Editor, Save Isolation Audit, `dlss-latewarp`, and PushFPS Native 1.3.0 are preserved.

| Item | Change | Preserved / Notes |
|---|---|---|
| P10-L01 (`src-tauri/src/config.rs`, `src/controls.ts`) | Bumped `prewarm_for_ram` threshold from `24 GiB` → **`40 GiB`** (keeps 32 GB DDR5 systems off by default). Added `#[serde(default)] pub prewarm_reviewed: bool` and one-time `review_prewarm()` migration on load (turns inherited `quadPrewarm: true` off once below 40 GiB; fresh profiles start `prewarm_reviewed: true` and later explicit choices are kept). Updated `quadPrewarm` description. | Mirrors `review_workers` pattern; unit test updated for 32/40/64 GiB and one-time review. |
| P10-L02 (`src/controls.ts`, `src/main.ts`) | Updated DLSS SR preset default label from `Default (K)` → **`Default (M)`** in both `controls.ts` and `main.ts` preset editor dropdown, with DLSS 4.5 description, fallback-to-K (<310.4), and RR E/F (`LARP_RR_PRESET`) note. | `dlssPreset` wire value remains `"default"`. |
| P10-L03 (`src/main.ts`, `docs/DEFAULTS.md`) | Gated `asyncCompute` inactive-worker hint on `!dim.disabled`. Documented Tequila v0.4.1's experimental `CPU Profile` table below. | **Zero shader rebuilds** on `tequila-v0.4.0..v0.4.1`: no `pipeline/manifest.rs` fingerprint change. `capabilities.rs` `MANAGED_ENV_VARS` is unchanged (un-emitted env vars are NOT added). |

### Upstream v0.4.1 `CPU Profile` reference (not wired as a new Sub-Box field)

Tequila v0.4.1 (`ae6837e`) introduced an experimental launcher-side `cpuProfile` selector mapping to `LARP_SUBRENDER_WORKERS` and `LARP_ASYNC_COMPUTE` (runtime-only, **no shader/pipeline cache invalidation**):

- `auto` — selects `x3d` / `hybrid` / `safe` from the detected CPU topology.
- `x3d` — 8 recording workers, `asyncCompute = false` (1 + 2×8 > 12 context slots).
- `hybrid` — 5 recording workers, `asyncCompute = true`.
- `safe` — 5 recording workers, `asyncCompute = true`.
- `custom` (default) — preserves manual `subrenderWorkers` and `asyncCompute` choices.

Sub-Box already exposes `subrenderWorkers` and `asyncCompute` directly with the `>5` workers rule enforced by `review_workers` and the gated `asyncCompute` hint. No un-emitted env vars are added to `capabilities.rs` `MANAGED_ENV_VARS`.

## 12. Pass 11 — Tequila v0.4.3 & VODKA v0.8.1 contract sync (recorded 2026-12-19)

Upstream references: Tequila **v0.4.3** (`7c09631`, including `e3a51c1`, `0bda4d6`, `f1c2bf8`, `13d78c5`, `0adef6b`) and VODKA **v0.8.1** (`b6eba2c`/`1b58668`, `94ca6b8`, `#2835`, `#4317`). Static contract sync only: zero builds, tests, launches, downloads, or pushes. All Sub-Box branding, 9 built-in presets, `prewarm_reviewed` ≥40 GiB gate (32 GB DDR5 stays off), and `capabilities.rs` `MANAGED_ENV_VARS` (strictly the 32 vars emitted by `process.rs`) are preserved.

### Tequila v0.4.3 env & CPU profile contracts (runtime-side; not added to `MANAGED_ENV_VARS`)

| Env / Profile | Default / Semantics | Status / Notes |
|---|---|---|
| `LARP_HEAP_AHEAD` | Default **OFF** in Tequila v0.4.3 (`0bda4d6`); `=1` restores old behavior | Fixes NPC T-pose/A-pose regression |
| `LARP_NR_DIRECT_LEGACY` | Allows openNR alongside FG + MFG Unlocker on RTX 20/30/40 (`0bda4d6`); `=0` restores pause | Surface with honest experimental label |
| `LARP_DLSS_SANITIZE` | NaN/Inf color + motion-vector sanitize pass (`dlss/sanitize.rs`, `0bda4d6`) | **Experimental / unverified in-game** |
| `LARP_MODS_KEEP_JOB_HOOKS` | Opt-in escape hatch to keep ASI mod job hooks (`0adef6b`; auto-disabled by default) | Medium risk when enabled |
| `LARP_PINGPONG_EXCHANGE` | Default **OFF** per VODKA v0.8.0 (`#2835`); `=1` opt-in | **Rejected/Gated** (doubled/smeared Wave32 reflections on NVIDIA + irradiance slowdown) |
| `hybrid_large` CPU profile | 24+T Intel P+E topology (matches i9-14900KF 24C/32T): **8 workers + Async Compute Off** (`13d78c5`) | Reference profile; Sub-Box exposes `subrenderWorkers` and `asyncCompute` directly |

### RTX 40 Frame Generation safe guidance & DLSS Preset K vs M tradeoff

- **RTX 40 FG safe guidance (`skuza-oss/vodka#4317`):** Repeated `0xC0000409`/`0xC0000005` crashes in `nvwgf2umx.dll` have been reported on RTX 40 with DLSS FG (driver `621.47`, especially with MFG Unlocker). Default to **native 2× DLSS FG without MFG Unlocker**, and keep FG easy to toggle off if crashes occur.
- **DLSS SR Preset K vs M:** **Preset M** (default, DLSS 4.5) provides sharper fine detail and newer transformer reconstruction; **Preset K** is the lighter fallback on runtimes older than 310.4 or when preferring softer reconstruction. Ray Reconstruction uses E/F (`LARP_RR_PRESET`).

## 13. Pass 13 — safety & readiness checks (recorded 2026-12-19)

Inspired by VODKA `v0.8.0`/`v0.8.1` and `vilauncher` (`2.5.5` PR `#547`). Static mode only: zero builds, tests, launches, downloads, or pushes. No new Cargo/pnpm dependencies; Sub-Box branding, purple ribbon mark, and user preferences preserved.

- **Runtime baseline note:** `rebase-tequila-v0.4.3` is now at **`20fe6c4`** with `P12-R01`, `P12-R02`, and 14 NVIDIA-gated Xiaohu `v3.3.10` shaders.
- **Build metadata / schema mismatch (`src-tauri/src/capabilities.rs`):** Builds on existing `active-build-drift`, `fg-stack-conflict`, `unknown-prepare-mode`, and `profiles.rs` `SCHEMA_VERSION` checks by adding read-only `check_build_metadata` for `candidate.json` next to the runtime executable (warns on invalid JSON, `schema`/`schemaVersion != 1`, or `sha256` mismatch against `builds.json`).
- **Pagefile / low commit-charge headroom (`src-tauri/src/pcsetup.rs`):** Extends the existing `check_pagefile` (36 GB floor, `os error 1455`, `<20 GB` free managed check) with a Quad Prewarm + heavy RT commit warning when `quad_prewarm` is enabled on `<= 32 GB` RAM (`<32 GB` free managed or `<64 GB` total custom commit limit).
- **Missing runner binary quarantine hint (`src-tauri/src/process.rs`, `src-tauri/src/capabilities.rs`):** When a configured `.exe` is suddenly missing from an existing parent folder, `runtime_dir` and `runtime-missing` advise checking Windows Security (Protection history) or antivirus quarantine, or re-importing the build. Read-only plain-English guidance only; never disables Defender or modifies security settings.

## 14. Pass 14 — XSEmu v0.7.9-inspired lifecycle & save-isolation notes (recorded 2026-12-19)

Static edits only: zero builds, tests, launches, downloads, or pushes. No new Cargo/pnpm dependencies; Sub-Box branding, purple ribbon mark, and user preferences preserved.

- **Pass 13 runtime sync (baseline SHA `4fb8642`):**
  - **`P13-R01`:** DirectStorage zlib retry hardening.
  - **`P13-R02`:** Shadow `FastSet`/`FastMap` lookup optimization.
  - **`P13-R03`:** Opt-in `LARP_FRAME_CATCH_UP=1` runtime switch (not added to `capabilities.rs` `MANAGED_ENV_VARS` because `process.rs` does not emit it).
- **3-state runner lifecycle helper (`src-tauri/src/capabilities.rs`):** Adds `InstallHealth` (`installed` / `missing` / `corrupt`), `UpstreamAvailability` (`available` / `withdrawn` / `unknown`), `RunnerLifecycle`, `classify_runner_health`, and `runner_lifecycle`. Withdrawn runners preserve user saves and settings (`preserves_user_data = true`) while disabling `can_install`, `can_repair`, and `can_update`.
- **Version-aware save discovery (`src-tauri/src/saves.rs`):** Adds read-only `discover_save_locations(data_dir, runtime_dir)` checking shared app-data storage (`<data_dir>/7952987A/saves`) and legacy package-local storage (`<runtime_dir>/data/7952987A/saves`, `<runtime_dir>/saves`) without overwriting, copying, or moving user saves.
