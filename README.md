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
src/                         main.ts, controls.ts, palette.ts, types.ts, CSS, assets/sub-box-mark.svg
src-tauri/                   Tauri 2 Rust backend
  src/main.rs                commands + app setup
  src/builds.rs              local build registry (ZIP/folder import, SHA-256, activate, rollback, history)
  src/session.rs             last-session record for the dashboard
  src/process.rs             process launcher, live logs, crash diagnosis, shader progress
  src/config.rs, settings.rs, bindings.rs, runtimes.rs, mods.rs, pcsetup.rs, migrate.rs, updater.rs, hardware.rs
  shipped-shaders.txt        shipped shader file names used to audit shader-replace/
  icons/icon.ico             Sub-Box chrome S icon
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

## What works (first pass)

- **Identity:** Sub-Box / Subzki naming, black/deep-purple default theme, chrome metallic S mark (SVG) and generated `icon.ico`, `dev.subbox.launcher` app identifier, GPL/attribution notice in PC Setup → About.
- **Dashboard (Play):** hero status, Play / Prepare Shaders, quick settings, facts bar showing GPU, active build + integrity, game folder, runtime verification and the last recorded session.
- **Builds tab (new):** import a local runtime build ZIP (safe extraction) or register a build folder; detects `subzki.exe` (then `tequila.exe`, `vodka.exe`, `larp.exe`), identifies builds by executable SHA-256 and records the source ZIP SHA-256; activate (re-verifies hash first), roll back to the previous build, forget registrations without deleting files, version history. Game folder, saves, settings and caches stay shared, so switching builds does not duplicate assets.
- **Existing launcher features kept:** Settings (graphics/upscaling/keybinds/game/advanced, capability-aware gating for Series S and GPU vendor), Palette Studio, PC Setup checks (now including CPU AVX2 detection and NVIDIA `nvprofile` check), verified runtime downloads/import, mods manager, VODKA profile migration, save import, console with crash diagnosis, custom updater code (disabled without a configured channel).

## Not yet implemented

See `../AUDIT.md` and `../STATUS.md` in the staging folder for the full gap matrix: editable performance preset list, per-build settings/config adapters, dependency/integrity repair beyond runtime SHA-256, channels/update previews, Keystone mod-loader integration and crash-triggered mod isolation, shader-cache fingerprinting/incremental warm-up, and F1 overlay configuration UI beyond existing overlay theme/flags.
