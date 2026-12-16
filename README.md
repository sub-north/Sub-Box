# Sub-Box launcher

Sub-Box is the native Windows launcher and management UI for the Subzki runtime (GTA VI compatibility project). This repository is the Sub-Box launcher project, derived from the Tequila launcher source (`tequila-main/launcher/`, Tequila pre-0.3.0, GPL-3.0).

- **Licence:** GNU General Public License v3.0 or later (`LICENSE`). Upstream Tequila notices and docs are kept in `UPSTREAM-README.md` and `UPSTREAM-CHANGELOG.md`; bundled font licences are in `src/fonts/OFL.txt`.
- **Attribution:** Derived from [Tequila](https://github.com/recompdev/tequila) (GPL-3.0), which builds on [VODKA](https://github.com/skuza-oss/vodka) / larp community work. Sub-Box is not affiliated with Rockstar Games or Take-Two Interactive.
- **No game files, runtime DLLs or proprietary binaries are included.** The launcher downloads or imports verified runtime components separately from their official sources.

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
cargo check
cargo test            # 58 tests: config, settings, process env, pcsetup, migrate, mods, builds, session, updater

# optional: vendored mod manager crate
cargo test --manifest-path crates/larp-modman/Cargo.toml
```

`src-tauri/build.rs` reads `TEQUILA_BUILD_ID`/`SUB_BOX_BUILD_ID` and embeds `SUB-BOX-BUILD-ID:<id>;` in the executable. `SUB_BOX_UPDATE_REPO` (`owner/repo`) is optional at build time; when unset, update checks report that no update channel is configured.

## What works

- **Identity:** Sub-Box / Subzki naming, black/deep-purple default theme, supplied purple ribbon S mark (`src/assets/sub-box-mark.png`, generated 512 px mark + multi-size `icon.ico`/`icon.png`), `dev.subbox.launcher` app identifier, GPL/attribution notice in PC Setup → About.
- **Dashboard (Play):** hero status, Play / Prepare Shaders, quick settings, performance presets panel, facts bar showing GPU, active build + integrity, game folder, runtime verification, applied profile and the last recorded session.
- **Performance presets (pass 2):** editable Subzki Balanced, Subzki Quality (default target profile), Subzki Performance, Subzki Low Memory, Subzki Stability, Subzki Experimental, Series S, Series X and Custom. Apply writes real launcher fields and validated `settings.ini` overrides; edits persist in `launcher-config.json` (`presets.overrides`); GPU/Series S capability gates adapt DLSS-only fields with warnings; "Capture current as Custom" snapshots current launch fields and managed settings. See `docs/DEFAULTS.md` for the complete default/preset contract.
- **Target-profile fresh defaults:** new profiles start at Series X, 3440×1440, ultrawide on, 2048 MB VRAM mip cache, FPS overlay visible, hardware RT, Preset K DLSS and MFG-Unlocker on. Existing `launcher-config.json` values are never overwritten by these defaults.
- **Builds tab:** import a local runtime build ZIP (safe extraction) or register a build folder; detects `subzki.exe` (then `tequila.exe`, `vodka.exe`, `larp.exe`), identifies builds by executable SHA-256 and records the source ZIP SHA-256; activate (re-verifies hash first), roll back to the previous build, forget registrations without deleting files, version history, and per-build configuration snapshots (`Save config` / `Load config`: launcher launch options + all managed `settings.ini` values). Game folder, saves, settings and caches stay shared, so switching builds does not duplicate assets. An automatic save checkpoint is taken before Play and before a build switch (skipped when the save tree is unchanged).
- **Shaders tab (Shader & cache management):** inventories the runtime's real cache layout under the configured Shader Cache Directory (`shaders/` translations, `pipelines/blobs*/`, `warm-manifest-v2-<identity>.bin` + legacy v1 + pipeline lists `created-*.bin`/`quad-pipelines.txt`/`drawn-pipelines.txt`, `dstorage/`, `images/`, unmanaged `other/`), with sizes, file counts, newest/oldest timestamps, BLAKE3/format verification of warm manifests (magic, identity, sorted records, digest), interrupted-preparation detection via leftover temp files, readiness status (ready/partial/interrupted/missing), and an explicit confirmed selective clear (nothing is ever deleted automatically; unselected categories and incompatible/other-build data are preserved; freed size reported). Cache directories are stamped with the active runtime build's SHA-256 plus a launcher-side fingerprint (shader-replace contents + `D3D12Core.dll` when present) and a warning is shown when the stamp differs from the active runtime; existing caches are kept by default.
- **Automatic shader preparation before Play:** `Prepare Shaders before Play` (Game & Paths; fresh defaults ON, existing profiles load OFF to preserve prior manual behaviour until enabled). Play runs the existing Prepare Shaders step first with normal progress/status, then starts the game only if preparation succeeds; failure/cancel stops before Play and reports the diagnosis. Manual Prepare Shaders and NVIDIA profile operations are unchanged.
- **Save checkpoints & backups (PC Setup):** manual backups, automatic checkpoints before Play / build switch (deduplicated by save-tree signature), pre-restore checkpoints, reversible restore (current saves always backed up first and moved to `saves-backup-*`), `.zip` save-profile export/import validated by manifest/size/paths/symlinks, list with timestamps/sizes/slots. Launcher-managed copies live in the launcher profile folder (`save-checkpoints/`, `save-profiles/`); live saves path comes from the configured Data Directory (`<dataDir>/7952987A/saves`). Originals are never deleted by backups; restore refuses while the game is running.
- **Opt-in Rain Fix:** `Rain Fix (opt-in, LARP_RAIN_FIX)` toggle in Game & Paths sends `LARP_RAIN_FIX=1` only when enabled (off by default); runtime schema synced with the Subzki runtime (`rain_fix` F10 override and DLSS Quality default).
- **Existing launcher features kept:** Settings (graphics/upscaling/keybinds/game/advanced, capability-aware gating for Series S and GPU vendor), Palette Studio, PC Setup checks (including CPU AVX2 detection and NVIDIA `nvprofile` check), verified runtime downloads/import, mods manager, VODKA profile migration, save import, console with crash diagnosis, custom updater code (disabled without a configured channel).

## Not yet implemented

See `docs/DEFAULTS.md` and the staging folder's `../AUDIT.md`, `../STATUS.md`: build channels/update previews, dependency/integrity repair beyond runtime SHA-256, Keystone mod-loader integration and crash-triggered mod isolation, runtime F1 overlay options (runtime only exposes F9 overlay size/theme), incremental shader warm-up/cache fingerprints from the runtime's internal translator identity, and VRAM-fit/limiter advisor. Frame Warp stays F10/ini-only in the runtime schema (DLL not shipped) and is not set by presets.
