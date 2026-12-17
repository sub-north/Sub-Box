# Sub-Box launcher

Sub-Box is the native Windows launcher and management UI for the Subzki runtime (GTA VI compatibility project). This repository is the Sub-Box launcher project, derived from the Tequila launcher source (`tequila-main/launcher/`, Tequila pre-0.3.0, GPL-3.0). Pass 5 syncs the vendored settings schema and compatible launcher additions with Tequila **v0.3.0** (`18c679df`, inspected at `main` `49973e7f`, GPL-3.0-or-later) while keeping Sub-Box identity/theme/presets and the Subzki DLSS Quality default.

- **Licence:** GNU General Public License v3.0 or later (`LICENSE`). Upstream Tequila notices and docs are kept in `UPSTREAM-README.md` and `UPSTREAM-CHANGELOG.md`; bundled font licences are in `src/fonts/OFL.txt`.
- **Attribution:** Derived from [Tequila](https://github.com/recompdev/tequila) (GPL-3.0), which builds on [VODKA](https://github.com/skuza-oss/vodka) / larp community work. Sub-Box is not affiliated with Rockstar Games or Take-Two Interactive.
- **No game files, runtime DLLs, shader packs or proprietary binaries are included.** The launcher downloads or imports verified runtime components separately from their official sources; vendor components under their own licences are never bundled.

## Stack decision

The Tequila launcher is **Tauri 2 (Rust) + a vanilla TypeScript/Vite frontend** with a WebView2 window — not Electron. It is lightweight (one native process, no Chromium bundle), already has a mature launcher surface (settings.ini editor, bindings editor, runtime SHA-256 verification, mods, PC Setup checks, VODKA profile migration, crash diagnostics), so the existing stack is kept and extended rather than rewritten. No Node runtime is needed at app runtime; Node is only used to build the frontend bundle.

## Layout

```
index.html, package.json, pnpm-lock.yaml, tsconfig.json   Vite + TypeScript frontend
src/                         main.ts, controls.ts, palette.ts, types.ts, CSS, assets/sub-box-mark.png
src-tauri/                   Tauri 2 Rust backend
  src/main.rs                commands + app setup
  src/builds.rs              local build registry (ZIP/folder import, SHA-256, activate, rollback, history)
  src/presets.rs             editable Subzki performance presets + capability-aware apply/default profile
  src/cache.rs               shader/pipeline cache inventory, warm-manifest validation, identity stamp, selective clear
  src/saves.rs               save checkpoints/backups, reversible restore, save-profile export/import
  src/snapshots.rs           per-build launch+settings snapshots
  src/session.rs             last-session record for the dashboard
  src/process.rs             process launcher, live logs, crash diagnosis, shader progress
  src/config.rs, settings.rs, bindings.rs, runtimes.rs, mods.rs, pcsetup.rs, migrate.rs, updater.rs, hardware.rs
  shipped-shaders.txt        shipped shader file names used to audit shader-replace/
  icons/icon.ico             Sub-Box purple S icon (generated from sub-box-mark.png)
crates/larp-modman/          vendored std-only mods folder manager (from Tequila crates/larp-modman)
crates/larp-game/src/settings.rs   vendored title settings definitions (from Tequila crates/larp-game)
```

## Build and check

Prerequisites: Node.js 22+ with pnpm, Rust (MSVC toolchain) 1.88+ on Windows.

```powershell
# frontend (from this folder)
pnpm install
pnpm build            # tsc --noEmit && vite build

# backend (from src-tauri)
cargo check --locked --offline
cargo test --locked --offline   # config, settings, process, runtime catalog/scan/import/shader-pack, cache, saves, snapshots, builds, updater, …

# optional: vendored mod manager crate
cargo test --manifest-path crates/larp-modman/Cargo.toml
```

`src-tauri/build.rs` reads `TEQUILA_BUILD_ID`/`SUB_BOX_BUILD_ID` and embeds `SUB-BOX-BUILD-ID:<id>;` in the executable. `SUB_BOX_UPDATE_REPO` (`owner/repo`) is optional at build time; when unset, update checks report that no update channel is configured. The configured update channel is the private repo `sub-north/Sub-Box-Updates` (GitHub releases carrying `sub-box-win64.zip` + `SHA256SUMS.txt`). For private-repo checks/downloads, put a read-only fine-grained token in `%APPDATA%\dev.subbox.launcher\update-token.txt` (or set `SUB_BOX_UPDATE_TOKEN`); the token is sent as a Bearer header to GitHub only. Source and builds stay in `sub-north/Sub-Box`.

## What works

- **Identity:** Sub-Box / Subzki naming, black/deep-purple default theme, supplied purple ribbon S mark (`src/assets/sub-box-mark.png`, generated 512 px mark + multi-size `icon.ico`/`icon.png`), `dev.subbox.launcher` app identifier, GPL/attribution notice in PC Setup → About.
- **Dashboard (Play):** hero status, Play / Prepare Shaders, quick settings, performance presets panel, facts bar showing GPU, active build + integrity, game folder, runtime verification, applied profile and the last recorded session.
- **Performance presets (pass 2):** editable Subzki Balanced, Subzki Quality (default target profile), Subzki Performance, Subzki Low Memory, Subzki Stability, Subzki Experimental, Series S, Series X and Custom. Apply writes real launcher fields and validated `settings.ini` overrides; edits persist in `launcher-config.json` (`presets.overrides`); GPU/Series S capability gates adapt DLSS-only fields with warnings; "Capture current as Custom" snapshots current launch fields and managed settings. See `docs/DEFAULTS.md` for the complete default/preset contract.
- **Target-profile fresh defaults:** new profiles start at Series X, 3440×1440, ultrawide on, 2048 MB VRAM mip cache, FPS overlay visible, hardware RT, Preset K DLSS and MFG-Unlocker on. Existing `launcher-config.json` values are never overwritten by these defaults.
- **Builds tab:** import a local runtime build ZIP (safe extraction) or register a build folder; detects `subzki.exe` (then `tequila.exe`, `vodka.exe`, `larp.exe`), identifies builds by executable SHA-256 and records the source ZIP SHA-256; activate (re-verifies hash first), roll back to the previous build, forget registrations without deleting files, version history, and per-build configuration snapshots (`Save config` / `Load config`: launcher launch options + all managed `settings.ini` values). Game folder, saves, settings and caches stay shared, so switching builds does not duplicate assets. An automatic save checkpoint is taken before Play and before a build switch (skipped when the save tree is unchanged).
- **Shaders tab (Shader & cache management):** inventories the runtime's real cache layout under the configured Shader Cache Directory (`shaders/` translations, `pipelines/blobs*/`, `warm-manifest-v2-<identity>.bin` + legacy v1 + pipeline lists `created-*.bin`/`quad-pipelines.txt`/`drawn-pipelines.txt`, `dstorage/`, `images/`, unmanaged `other/`), with sizes, file counts, newest/oldest timestamps, BLAKE3/format verification of warm manifests (magic, identity, sorted records, digest), interrupted-preparation detection via leftover temp files, readiness status (ready/partial/interrupted/missing), and an explicit confirmed selective clear (nothing is ever deleted automatically; unselected categories and incompatible/other-build data are preserved; freed size reported). Cache directories are stamped with the active runtime build's SHA-256 plus a launcher-side fingerprint (shader-replace contents + `D3D12Core.dll` when present) and a warning is shown when the stamp differs from the active runtime; existing caches are kept by default.
- **Automatic shader preparation before Play:** `Prepare Shaders before Play` (Game & Paths; fresh defaults ON, existing profiles load OFF to preserve prior manual behaviour until enabled). Play runs the existing Prepare Shaders step first with normal progress/status, then starts the game only if preparation succeeds; failure/cancel stops before Play and reports the diagnosis. Manual Prepare Shaders and NVIDIA profile operations are unchanged.
- **Save checkpoints & backups (PC Setup):** manual backups, automatic checkpoints before Play / build switch (deduplicated by save-tree signature), pre-restore checkpoints, reversible restore (current saves always backed up first and moved to `saves-backup-*`), `.zip` save-profile export/import validated by manifest/size/paths/symlinks, list with timestamps/sizes/slots. Launcher-managed copies live in the launcher profile folder (`save-checkpoints/`, `save-profiles/`); live saves path comes from the configured Data Directory (`<dataDir>/7952987A/saves`). Originals are never deleted by backups; restore refuses while the game is running.
- **Tequila v0.3.0 settings/launcher sync (pass 5):** vendored `crates/larp-game/src/settings.rs` synced with upstream v0.3.0 keeping the Sub-Box/Subzki `UpscalerScale` Quality default and Rain Fix. Adds `perf_alerts` (Graphics), HDR calibration (`hdr_peak_brightness`, `hdr_black_level`, `hdr_brightness`, `hdr_paper_white`; dimmed unless HDR is on), Neural Rendering + resolution (incl. 25%), live Frame Warp + reach, and restart-only `tree_tessellation_enabled` (advanced schema). Settings → Graphics has the **PS5 Pro Preset** callout with atomic `settings-old.ini` backup and **Restore Previous** exact-byte restore (59 validated keys; not a 10th editable preset). Advanced gains **Shader Preparation** modes Fast (default) / Balanced / Full (`--prepare-mode balanced` / `--pipelines`; Balanced is refused on older runtimes instead of silently downgrading) and named **Texture Mip Bias** modes `stable`/`auto-soft`/`auto`/`off` plus finite numeric override. DLSS presets accept `O` and `N`; fresh profiles default quad prewarm on with ≥24 GiB RAM (explicit stored values and the unchanged 9 presets win); `LARP_MIP_BIAS`/`LARP_QUAD_PREWARM`/`LARP_RT`/`LARP_ULTRAWIDE` reach preparation consistently. Frame Warp missing-DLL guidance stays manual-only (no installer) and matches the manual `dlss-latewarp` row; Neural Rendering callout installs the optional combined `dlss-nr` package. The F9 overlay low-FPS filter and FG row are recorded as runtime automatic behaviour; no separate launcher controls are claimed. Pass 5 also fixes the duplicate `saves-import` action warning by naming the Setup save-source action `saves-import-source`. See `docs/DEFAULTS.md` §8 for the full contract and skipped upstream items (bundled shader-sidecar repair, Tequila updater rewrite, topbar/theme/branding changes, `same-file` guard).
- **Opt-in Rain Fix:** `Rain Fix (opt-in, LARP_RAIN_FIX)` toggle in Game & Paths sends `LARP_RAIN_FIX=1` only when enabled (off by default); runtime schema synced with the Subzki runtime (`rain_fix` F10 override and DLSS Quality default).
- **Runtimes & Components tab (pass 4):** grouped catalog (core / graphics & upscaling / frame generation & Reflex / shaders & data) covering the 9 SHA-256-pinned runtime packages with licence-complete members and per-row official source links, licence, redistribution label and SHA-256 status; optional experimental DLSS 5 Neural Rendering (`dlss-nr`, 745 MB third-party archive, excluded from bulk install); manual-only NVIDIA Reflex 2 Frame Warp detection (`LARP_LATEWARP_PATH` / `LARP_DLSS_PATH` / `LARP_STREAMLINE_DIR`, runtime folder, `dlss\`, `streamline\`, NVIDIA NGX `latewarp` models folder) with official instruction links and no Install button; runtime-bundled BCPack table notice with unresolved-redistribution caveat; managed `shader-replace` component (195 shipped names, present/foreign/missing counts, content fingerprint, older/partial-pack reporting, local folder import that copies only missing shipped names and never deletes files). **Existing installs & local import:** read-only scanner for VODKA, victory/VIctory, detected workspace build/validation/Subsystem folders and optional Downloads larp ZIP, plus Scan folder / Scan ZIP; matches files by member SHA-256, reports different versions honestly (e.g. SDL3 3.4.22, Agility 1.614.1) and imports verified files per package or bulk. File import now also accepts folders and ZIP/nupkg archives for raw-file packages (`fsr`, `dlss`, `dlss-rr`). Play adds a components-readiness callout and shader-pack fact; PC Setup flags incomplete shader packs with an Open Runtimes action and checks the Visual C++ x64 runtime DLLs with an official download link. The top navigation uses a flex brand/nav/controls layout, mark-only brand button (no overlapping fallback wordmark), auto-hidden runtime pill on tighter widths and icon-only tabs at narrow widths.
- **Existing launcher features kept:** Settings (graphics/upscaling/keybinds/game/advanced, capability-aware gating for Series S and GPU vendor), Palette Studio, PC Setup checks (including CPU AVX2 detection and NVIDIA `nvprofile` check), verified runtime downloads/import, mods manager, VODKA profile migration, save import, console with crash diagnosis, custom updater code (disabled without a configured channel).

## Not yet implemented

See `docs/DEFAULTS.md` and the staging folder's `../AUDIT.md`, `../STATUS.md`: build channels/update previews, dependency/integrity repair beyond runtime SHA-256, Keystone mod-loader integration and crash-triggered mod isolation, runtime F1 overlay options (runtime only exposes F9 overlay size/theme), incremental shader warm-up/cache fingerprints from the runtime's internal translator identity, and VRAM-fit/limiter advisor. Frame Warp is exposed as a live settings.ini key (default off) in the synced 0.3.0 schema, but `nvngx_latewarp.dll` stays manual-only and never shipped/downloaded, and presets never write Frame Warp; shader-replace is local-import only and never bundled; BCPack tables stay runtime-side with their unresolved licence exception. Optional VISE/PushFPS Native/Nemesis mod layers are not part of the core Runtimes catalog.
