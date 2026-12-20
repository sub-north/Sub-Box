import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open } from '@tauri-apps/plugin-dialog'
import subBoxMarkUrl from './assets/sub-box-mark.png'
import {
  advancedEngineFields,
  advancedGroup,
  advancedGroups,
  advancedOverrideFields,
  autoCenterOptions,
  friendlyDescriptions,
  gameTabLaunchFields,
  dualsenseFields,
  gameTabPathKeys,
  graphicsTabFields,
  hdrTuningFields,
  icons,
  isBinarySwitchDef,
  keybindGroups,
  launchFields,
  pathFields,
  postfxFields,
  worldFields,
  promptStyleOptions,
  runtimeHighlights,
  segmentedTitleControls,
  settingsTabs,
  sprintModeOptions,
  upscalingTabFields,
  type LaunchFieldMeta,
  type SegmentedOption,
} from './controls'
import {
  createProfile,
  deleteProfile,
  exportProfile,
  importProfileFromPath,
  listProfiles,
  renameProfile,
  selectProfile,
  type ProfileListResult,
} from './profiles'
import {
  applyThemeToDocument,
  buildThemeForPreset,
  contrastInkForHex,
  CORE_TOKEN_KEYS,
  detectActivePreset,
  formatCssTokensSnippet,
  getPreset,
  hasCustomTokenOverrides,
  isValidHex,
  normalizeHex,
  PALETTE_PRESETS,
  resolveEffectiveTokens,
  THEME_TOKENS,
} from './palette'
import type {
  ActivateOutcome,
  ApplyPresetOutcome,
  AutoCenterMode,
  Bindings,
  BindingsPayload,
  Bootstrap,
  BuildSnapshotInfo,
  BuildState,
  BuildView,
  CacheCategory,
  CacheCompatManifest,
  CacheInventory,
  CheckpointOutcome,
  ClearCacheOutcome,
  Config,
  ExportSaveOutcome,
  ImportSaveOutcome,
  RestoreSaveOutcome,
  RestoreSnapshotOutcome,
  RuntimeCapabilityManifest,
  ApplyOutcome,
  EditableField,
  SaveEdit,
  SaveKeyStatus,
  SaveSlotsState,
  SaveSlotDetail,
  SaveSlotRow,
  SaveState,
  SandboxSlotOutcome,
  SandboxSlotStatus,
  Definition,
  Hardware,
  LaunchOptions,
  LiveTelemetry,
  LogFilter,
  LogLine,
  ModList,
  ModRow,
  Package,
  PathCheckState,
  Paths,
  PerformancePreset,
  PresetId,
  PresetLaunch,
  PresetUpdate,
  ProcessKind,
  ProcessStatus,
  PromptStyle,
  RuntimeProgress,
  SaveSource,
  ScanReport,
  ScannedPackage,
  SetupCheck,
  SettingsTab,
  ShaderPackImportReport,
  ShaderStats,
  SaveIsolationAudit,
  SprintMode,
  StoredLogLine,
  Tab,
  UpdateInfo,
  UpdateProgress,
  Values,
  VodkaImportOptions,
  VodkaImportReport,
  VodkaProfilePreview,
} from './types'
import './theme.css'
import './style.css'
import './shell.css'
import './tequila-ui.css'

const TABS: { id: Tab; label: string; icon: string }[] = [
  { id: 'Play', label: 'Play', icon: icons.play },
  { id: 'Builds', label: 'Builds', icon: icons.builds },
  { id: 'Setup', label: 'PC Setup', icon: icons.setup },
  { id: 'Settings', label: 'Settings', icon: icons.settings },
  { id: 'Runtimes', label: 'Runtimes', icon: icons.runtimes },
  { id: 'Cache', label: 'Shaders', icon: icons.shaders },
  { id: 'Mods', label: 'Mods', icon: icons.mods },
  { id: 'Saves', label: 'Saves', icon: icons.saves },
  { id: 'Console', label: 'Console', icon: icons.console },
]

const TITLE_CASE: Values = {
  default: 'Auto',
  borderless: 'Borderless',
  windowed: 'Windowed',
  dlss: 'DLSS',
  fsr: 'FSR',
  xess: 'XeSS',
  subps: 'SubPS (Native)',
  rcas: 'RCAS',
  cas: 'CAS',
  off: 'Off',
  on: 'On',
  boost: 'Boost',
  hardware: 'Hardware',
  native: 'Native / DLAA (Experimental)',
  quality: 'Quality',
  balanced: 'Balanced',
  performance: 'Perf',
  'ultra quality': 'Ultra Quality (Experimental)',
  'ultra performance': 'Ultra Perf',
  '2x': '2×',
  '3x': '3×',
  '4x': '4×',
  low: 'Low',
  medium: 'Medium',
  high: 'High',
  ultra: 'Ultra',
  full: 'Full',
}

const MAX_LOG_LINES = 8000
const app = document.querySelector<HTMLDivElement>('#app')!

/* Application State */
let boot: Bootstrap
let config: Config
let tab: Tab = 'Play'
let hardware: Hardware | undefined
let values: Values = {}
let definitions = new Map<string, Definition>()
let process: ProcessStatus | undefined
let starting = false
let stopping = false
let runtimeBusy = false
let runtimeLoading = false
let runtimeProgress: RuntimeProgress | undefined
let updateInfo: UpdateInfo | undefined
let updateChecking = false
let updateInstalling = false
let updateProgress: UpdateProgress | undefined
let updateDismissed = false
let packages: Package[] = []
let runtimesChecked = false
let runtimeRequest = 0
let scanReport: ScanReport | undefined
let scanBusy = false
let scanError: string | undefined
let modList: ModList | undefined
let modsError: string | undefined
let modsBusy = false
let modsRequest = 0
let buildState: BuildState | undefined
let buildsError: string | undefined
let buildsBusy = false
let buildsRequest = 0
let presets: PerformancePreset[] = []
let presetEditing: string | null = null
let presetDraft: PerformancePreset | null = null
let presetBusy = false
let buildSnapshots: Record<string, BuildSnapshotInfo> = {}
let cacheInventory: CacheInventory | undefined
let cacheError: string | undefined
let cacheBusy = false
let cacheSelected: string[] = []
let cacheConfirm = false
let cacheRequest = 0
let cacheCompat: CacheCompatManifest | undefined
let cacheCompatBusy = false
let profileState: ProfileListResult = { activeId: null, profiles: [] }
let profileBusy = false
let capabilityManifest: RuntimeCapabilityManifest | undefined
let capabilityBusy = false
let backupState: SaveState | undefined
let backupError: string | undefined
let backupBusy = false
let sandboxSlot: SandboxSlotStatus | undefined
let sandboxBusy = false
let saveIsolationAudit: SaveIsolationAudit | undefined
let saveIsolationBusy = false
let backupLabel = ''
let backupConfirm: string | null = null
let backupRequest = 0
let saveStudio: SaveSlotsState | undefined
let saveStudioError: string | undefined
let saveStudioRequest = 0
let saveKey: SaveKeyStatus | undefined
let saveKeyError: string | undefined
let saveKeyBusy = false
let saveKeyRequest = 0
let saveEditorContainer = ''
let saveEditorDetail: SaveSlotDetail | undefined
let saveEditorDetailError: string | undefined
let saveEditorDetailBusy = false
let saveEditorDetailRequest = 0
let saveEditorEdits: Record<string, unknown> = {}
let saveEditorConfirm = false
let saveEditorApplyBusy = false
let saveEditorApplyError: string | undefined
let saveEditorWritten: { version: number; changed: string[] } | undefined
/** A picked file that would replace an installed mod, waiting for confirmation. */
let modReplace: string | undefined
let settingsRequest = 0
let hasSettingsBackup = false
let ps5PresetBusy = false
let configQueue: Promise<void> = Promise.resolve()
let settingsQueue: Promise<boolean> = Promise.resolve(true)
let pendingSettingWrites: Values = {}
let settingFlushTimer: number | undefined
let savingCount = 0
let saveFlashText = ''
let saveFlashTimer: number | undefined
let ready = false
let pathStates: Record<keyof Paths, PathCheckState> = {
  gameDir: { state: 'missing', detail: 'Checking…' },
  larpExe: { state: 'missing', detail: 'Checking…' },
  dataDir: { state: 'missing', detail: 'Checking…' },
  cacheDir: { state: 'missing', detail: 'Checking…' },
  bindings: { state: 'optional', detail: 'Optional' },
  shaderReplace: { state: 'optional', detail: 'Auto' },
}
type NoticeAction = { label: string; action: string; primary?: boolean }
let notice: { text: string; error: boolean; actions?: NoticeAction[] } | undefined
let logLines: StoredLogLine[] = []
let logFilter: LogFilter = 'all'
let autoScroll = true
let search = ''
let settingsTab: SettingsTab = 'graphics'
let untestedOpen = false
let paletteOpen = false
let tokensOpen = false
let colorSaveTimer: number | undefined
let copyFeedbackTimer: number | undefined
let bindingsState: Bindings | undefined
let bindingsPath = ''
let bindingsExists = false
let bindingsLoading = false
let bindingsError: string | undefined
let bindingsSaveTimer: number | undefined
let capturingBind: { action: string; index: number | null } | null = null
let lookKeysOpen = false

let telemetry: LiveTelemetry = { startedAt: null, fps: null, frameMs: null }
let shaderStats: ShaderStats = { translated: null, total: null, cached: null, pipelines: null }
let shaderPipelineSum = 0

/* ============================================================================
 * Utilities
 * ============================================================================ */

function el<T extends HTMLElement = HTMLElement>(id: string): T | null {
  return document.getElementById(id) as T | null
}

function esc(value: unknown): string {
  return String(value ?? '').replace(/[&<>"']/g, ch => ({
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    "'": '&#39;',
  })[ch]!)
}

function displayToken(value: string): string {
  return TITLE_CASE[value] ?? value
}

function baseName(path: string): string {
  const clean = path.replace(/[\\/]+$/, '')
  return clean.split(/[\\/]/).pop() || clean
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return (bytes / 1024 ** 3).toFixed(1).replace(/\.0$/, '') + ' GiB'
  if (bytes >= 1024 ** 2) return (bytes / 1024 ** 2).toFixed(1).replace(/\.0$/, '') + ' MiB'
  if (bytes >= 1024) return Math.round(bytes / 1024) + ' KiB'
  return bytes + ' B'
}

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000))
  const hours = Math.floor(totalSec / 3600)
  const mins = Math.floor((totalSec % 3600) / 60)
  const secs = totalSec % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return hours > 0 ? `${pad(hours)}:${pad(mins)}:${pad(secs)}` : `${pad(mins)}:${pad(secs)}`
}

function formatTimestamp(): string {
  const d = new Date()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

function compactGpuName(gpu: string | null | undefined): string {
  if (!gpu) return hardware ? 'No GPU reported' : 'Detecting…'
  return gpu
    .replace(/\bNVIDIA\s+GeForce\s+/i, '')
    .replace(/\bAMD\s+Radeon\s+/i, 'Radeon ')
    .replace(/\bIntel\(R\)\s+/i, 'Intel ')
    .replace(/\(TM\)|\(R\)/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}

function isLegacyGtxGpu(): boolean {
  const gpu = hardware?.gpu
  if (!gpu) return false
  return /\bgtx\b/i.test(gpu) && !/\brtx\b/i.test(gpu)
}

function isNvidiaGpu(): boolean {
  if (isLegacyGtxGpu()) return false
  return !hardware?.gpu || /nvidia|geforce|rtx/i.test(hardware.gpu)
}

function isIntelGpu(): boolean {
  return Boolean(hardware?.gpu && /\bintel\b|\barc\b/i.test(hardware.gpu))
}

function frameGenerationOptions(): SegmentedOption[] {
  const gen = settingValue('frame_generator')
  const xessNonIntel = gen === 'xess' && !isIntelGpu()
  const fsrOnly2x = gen === 'fsr'
  if (!xessNonIntel && !fsrOnly2x) return segmentedTitleControls.frame_generation
  const reason = fsrOnly2x
    ? 'FSR Frame Generation supports 2× only.'
    : 'Intel XeSS Frame Generation runs at 2× on NVIDIA/AMD GPUs (3×/4× require Intel Arc).'
  return segmentedTitleControls.frame_generation.map(opt =>
    opt.value === '3x' || opt.value === '4x' ? { ...opt, disabled: true, title: reason } : opt,
  )
}

function larpRootDir(): string {
  return config.paths.larpExe.replace(/[\\/][^\\/]+$/, '')
}

function isBusyProcess(): boolean {
  return starting || !!process?.active
}

function settingValue(key: string): string {
  return pendingSettingWrites[key] ?? values[key] ?? 'default'
}

function isTitleModified(key: string): boolean {
  return settingValue(key) !== 'default'
}

function isLaunchModified(key: keyof LaunchOptions): boolean {
  return config.launch[key] !== boot.defaultLaunch[key]
}

function isFieldModified(key: string): boolean {
  if (key === 'resolution') return config.launch.resolution !== boot.defaultLaunch.resolution
  const def = definitions.get(key)
  if (def && !def.launchOnly) return isTitleModified(key)
  return isLaunchModified(key as keyof LaunchOptions)
}

function dlssFgStackState(): {
  checked: boolean
  dlssReady: boolean
  streamlineReady: boolean
  mfgReady: boolean
  missingIds: string[]
} {
  if (!runtimesChecked || packages.length === 0) {
    return { checked: false, dlssReady: false, streamlineReady: false, mfgReady: false, missingIds: [] }
  }
  const ok = (id: string) => {
    const p = packages.find(pkg => pkg.id === id)
    return !!p && p.status !== 'Missing'
  }
  const dlssReady = ok('dlss')
  const streamlineReady = ok('streamline')
  const mfgReady = ok('mfg')
  const missingIds: string[] = []
  if (!dlssReady) missingIds.push('dlss')
  if (!streamlineReady) missingIds.push('streamline')
  if (!mfgReady) missingIds.push('mfg')
  return { checked: true, dlssReady, streamlineReady, mfgReady, missingIds }
}

/** Contextual dimming rules inspired by Downhill Revived (`when` + `offHint`). */
function getFieldDimState(key: string): { disabled: boolean; offHint?: string } {
  const up = settingValue('upscaler')
  const fg = settingValue('frame_generation')
  const fgOff = fg === 'default' || fg === 'off'
  const gen = settingValue('frame_generator')

  if (key === 'upscaler_mode' || key === 'upscaler_sharpening') {
    if (up === 'off') return { disabled: true, offHint: 'Only when Upscaler is enabled.' }
  }
  if (
    ['hdr_peak_brightness', 'hdr_black_level', 'hdr_brightness', 'hdr_paper_white'].includes(key) &&
    settingValue('hdr') !== 'on'
  ) {
    return { disabled: true, offHint: 'Turn on HDR above to change HDR calibration.' }
  }
  if (key === 'neural_rendering_scale' && settingValue('neural_rendering') !== 'on') {
    return { disabled: true, offHint: 'Turn on Neural Rendering to change its resolution.' }
  }
  if (key === 'neural_rendering_passes' && settingValue('neural_rendering') !== 'on') {
    return { disabled: true, offHint: 'Turn on Neural Rendering to configure 2-pass evaluation (experimental scaffold).' }
  }
  if (key === 'neural_rendering_pass2_scale') {
    if (settingValue('neural_rendering') !== 'on') {
      return { disabled: true, offHint: 'Turn on Neural Rendering to change Pass 2 scale.' }
    }
    if (settingValue('neural_rendering_passes') !== '2') {
      return { disabled: true, offHint: 'Set Neural Rendering passes to 2 to adjust Pass 2 scale.' }
    }
  }
  if (key === 'neural_rendering_borrow') {
    if (settingValue('neural_rendering') !== 'on') {
      return { disabled: true, offHint: 'Turn on Neural Rendering to use pass borrowing (experimental scaffold).' }
    }
    if (settingValue('neural_rendering_passes') !== '2') {
      return { disabled: true, offHint: 'Set Neural Rendering passes to 2 to enable pass borrowing (experimental scaffold).' }
    }
    const p1 = settingValue('neural_rendering_scale')
    const p2 = settingValue('neural_rendering_pass2_scale')
    const p1Norm = p1 === 'default' ? '100%' : p1
    const p2Norm = p2 === 'default' ? '100%' : p2
    if (p1Norm !== p2Norm) {
      return { disabled: true, offHint: 'Auto-off: Pass 1 and Pass 2 scales differ.' }
    }
  }
  if (key === 'frame_warp_reach' && settingValue('frame_warp') !== 'on') {
    return { disabled: true, offHint: 'Turn on Frame Warp to adjust its reach.' }
  }
  if (key === 'dlssPreset' || key === 'ray_reconstruction' || key === 'dlssInt8') {
    if (up === 'off' || up === 'fsr' || up === 'xess') {
      return { disabled: true, offHint: 'Only when Upscaler is set to DLSS or Auto.' }
    }
  }
  if (key === 'upscaler_sharpener') {
    if (up === 'off' || up === 'fsr' || up === 'xess') {
      return { disabled: true, offHint: 'Only when Upscaler is set to DLSS or Auto (FSR/XeSS handle sharpening).' }
    }
    const sharp = settingValue('upscaler_sharpening')
    if (sharp === 'off') {
      return { disabled: true, offHint: 'Turn on Upscaler Sharpening above to choose RCAS or CAS.' }
    }
  }
  if (key === 'frame_generator') {
    if (fgOff) return { disabled: true, offHint: 'Turn on Frame Generation above to choose SubPS (Native), DLSS, FSR, or XeSS.' }
  }
  if (key === 'useMfgUnlocker') {
    if (fgOff) return { disabled: true, offHint: 'Turn on Frame Generation above to use MFG-Unlocker.' }
    if (gen === 'subps') return { disabled: true, offHint: 'Not needed with SubPS Native Frame Generation.' }
    if (gen === 'fsr' || gen === 'xess') return { disabled: true, offHint: 'Only used with DLSS Frame Generation.' }
  }
  return { disabled: false }
}

/* ============================================================================
 * Notices & Instant Auto-Save Persistence
 * ============================================================================ */

function setNotice(text?: unknown, error = false, actions?: NoticeAction[]): void {
  notice = text === undefined || text === '' ? undefined : { text: String(text), error, actions }
  renderNotice()
}

function refineFailureNotice(raw: string): { text: string; actions: NoticeAction[] } {
  const isPagefileOom = /os error 1455|virtual memory \/ pagefile|paging file is too small/i.test(raw)
  const isGpuReset = /0x887a000[567]|gpu driver reset|device removed|dxgi_error_device_/i.test(raw)
  const isVramOrOom = !isPagefileOom && /out of vram/i.test(raw)
  const missingFixes = setupChecks.filter(c => c.fix && c.id !== 'gpu' && c.id !== 'driver')
  const warnings = setupChecks.filter(c => (c.status === 'bad' || c.status === 'warn') && !c.fix)

  const actions: NoticeAction[] = []
  if (missingFixes.length > 0) {
    actions.push({ label: `Apply missing fixes (${missingFixes.length})`, action: 'setup-apply-all', primary: true })
    actions.push({ label: 'Open PC Setup', action: 'notice-open-setup' })
  }

  if (isPagefileOom) {
    const pf = setupChecks.find(c => c.id === 'pagefile')
    if (pf?.fix) {
      return {
        text: `Windows ran out of virtual memory / pagefile (os error 1455): ${pf.detail} Click below to set your pagefile to System Managed, then restart Windows.`,
        actions: [
          { label: 'Set Pagefile to System Managed', action: 'setup-apply-all', primary: true },
          { label: 'Open PC Setup', action: 'notice-open-setup' },
          { label: 'Open Logs Folder', action: 'open-logs' },
        ],
      }
    }
    const detail = pf?.status === 'warn' ? ` ${pf.detail}` : ' Free up 20+ GB on your Windows drive (or add a pagefile on another SSD) and close browsers/heavy apps.'
    return {
      text: `Windows ran out of virtual memory / pagefile (os error 1455): Commit limit was exhausted.${detail}`,
      actions: [
        { label: 'Open PC Setup', action: 'notice-open-setup' },
        { label: 'Open Logs Folder', action: 'open-logs' },
      ],
    }
  }

  if (isGpuReset || /0xc0000409/i.test(raw)) {
    // Never infer a removal HRESULT, or replace a panic with memory advice.
    return {
      text: raw,
      actions: [
        { label: 'Open Logs Folder', action: 'open-logs', primary: true },
        { label: 'Open Graphics Settings', action: 'notice-open-graphics' },
      ],
    }
  }
  if (isVramOrOom) {
    const prefix = 'Out of video memory'

    if (missingFixes.length > 0) {
      const names = missingFixes.map(c => c.title).join(', ')
      return {
        text: `${prefix}: ${missingFixes.length} PC Setup ${missingFixes.length === 1 ? 'fix is' : 'fixes are'} not applied yet (${names}). Apply them below and try again.`,
        actions: [...actions, { label: 'Open Logs Folder', action: 'open-logs' }],
      }
    }

    // All PC Setup fixes are already applied — only suggest settings not yet lowered.
    const tips: string[] = []
    const tex = String(settingValue('texture_detail') ?? 'default').toLowerCase()
    if (tex === 'default' || tex === 'full' || tex === '0') tips.push('lower Texture Detail (-1 or -2)')
    const fg = String(settingValue('frame_generation') ?? 'off').toLowerCase()
    if (fg !== 'off' && fg !== 'default' && fg !== '0') tips.push('try Frame Generation Off')
    const mode = String(settingValue('upscaler_mode') ?? '').toLowerCase()
    if (mode === 'native' || mode === 'ultra quality' || mode === 'quality') {
      tips.push('lower Upscaler Mode to Balanced or Performance')
    }
    if (config.launch.console === 'series-x') {
      tips.push('try Series S profile to cut VRAM usage')
    }
    if (warnings.length > 0) {
      tips.push(`check ${warnings.map(w => w.title).join(', ')} in PC Setup`)
    }
    tips.push('close browsers and overlays (Discord, GeForce Experience, RivaTuner)')

    const nextStep = tips.length > 0 ? `To reduce GPU memory pressure: ${tips.join('; ')}.` : ''
    return {
      text: `${prefix}: your PC Setup checks already pass. ${nextStep} If it keeps happening, share your logs from Open Logs Folder.`,
      actions: [
        { label: 'Open Graphics Settings', action: 'notice-open-graphics', primary: true },
        { label: 'Open Logs Folder', action: 'open-logs' },
      ],
    }
  }

  actions.push({ label: 'Open Logs Folder', action: 'open-logs' })
  return { text: raw, actions }
}

function renderNotice(): void {
  const host = el('notice')
  if (!host) return
  if (!notice) {
    host.hidden = true
    return
  }
  host.hidden = false
  host.classList.toggle('error', notice.error)
  const actionsHtml = notice.actions?.length
    ? `<div class="notice-actions">${notice.actions
        .map(a => `<button type="button" class="btn sm${a.primary ? ' primary' : ''}" data-action="${esc(a.action)}"><span>${esc(a.label)}</span></button>`)
        .join('')}</div>`
    : ''
  host.innerHTML = `<div class="notice-body"><span>${esc(notice.text)}</span>${actionsHtml}</div>
    <button type="button" class="notice-close" data-action="dismiss-notice" aria-label="Dismiss notice">${icons.close}</button>`
}

function flashSaved(label: string): void {
  saveFlashText = label
  window.clearTimeout(saveFlashTimer)
  updateSyncPill()
  saveFlashTimer = window.setTimeout(() => {
    saveFlashText = ''
    updateSyncPill()
  }, 2400)
}

function updateSyncPill(): void {
  const pill = el('settings-sync-pill')
  if (!pill) return
  if (savingCount > 0) {
    pill.classList.add('is-busy')
    pill.innerHTML = `<span class="dot live"></span><span>Saving…</span>`
  } else if (saveFlashText) {
    pill.classList.remove('is-busy')
    pill.innerHTML = `<span class="dot ok"></span><span>${esc(saveFlashText)}</span>`
  } else {
    pill.classList.remove('is-busy')
    pill.innerHTML = `<span class="dot ok"></span><span>Auto-saved</span>`
  }
  pill.classList.toggle('is-flash', savingCount === 0 && !!saveFlashText)
  pill.title = 'Changes save automatically'
}

function saveConfig(flashLabel?: string): Promise<void> {
  const snapshot = structuredClone(config)
  savingCount++
  updateSyncPill()
  const write = configQueue.then(() => invoke<void>('save_config', { config: snapshot }))
  configQueue = write
    .then(() => {
      if (flashLabel) flashSaved(`Saved · ${flashLabel}`)
    })
    .catch(error => setNotice(error, true))
    .finally(() => {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
    })
  return write
}

// Carry failures through the current batch so a preset never replaces unsaved edits.
function queueSettingsWrite(write: (previousSaved: boolean) => Promise<void>): Promise<boolean> {
  savingCount++
  settingsRequest++
  updateSyncPill()
  const queued = settingsQueue
    .then(async previousSaved => {
      await write(previousSaved)
      return previousSaved
    })
    .catch(error => {
      setNotice(error, true)
      return false
    })
    .then(saved => {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
      if (settingsQueue === queued) {
        settingsQueue = Promise.resolve(true)
        if (!saved) void refreshSettings()
      }
      return saved
    })
  settingsQueue = queued
  return queued
}

function flushSettingWrites(flashLabel?: string): Promise<boolean> {
  window.clearTimeout(settingFlushTimer)
  settingFlushTimer = undefined
  const batch = { ...pendingSettingWrites }
  const keys = Object.keys(batch)
  if (!keys.length) return settingsQueue
  pendingSettingWrites = {}

  if (!config.paths.dataDir) {
    setNotice('Configure Data Directory in Settings → Game & Paths to save settings.ini.', true)
    return Promise.resolve(false)
  }

  const dataDir = config.paths.dataDir
  return queueSettingsWrite(async () => {
    values = await invoke<Values>('save_settings', { dataDir, changes: batch })
    if (flashLabel) flashSaved(`Saved · ${flashLabel}`)
  })
}

function saveTitleSetting(key: string, nextValue: string, label?: string, debounceMs = 0): void {
  if (nextValue === 'default') delete values[key]
  else values[key] = nextValue
  pendingSettingWrites[key] = nextValue

  // Clamp 3x/4x down to 2x when switching to a generator that caps this GPU at 2x.
  if (key === 'frame_generator' && (nextValue === 'fsr' || (nextValue === 'xess' && !isIntelGpu()))) {
    const fg = settingValue('frame_generation')
    if (fg === '3x' || fg === '4x') {
      values.frame_generation = '2x'
      pendingSettingWrites.frame_generation = '2x'
    }
  }

  const readable = label ?? definitions.get(key)?.label ?? key
  const valLabel = nextValue === 'default' ? 'Auto' : formatChoiceLabel(nextValue)
  const flashMsg = `${readable}: ${valLabel}`

  if (debounceMs > 0) {
    window.clearTimeout(settingFlushTimer)
    settingFlushTimer = window.setTimeout(() => {
      void flushSettingWrites(flashMsg)
    }, debounceMs)
  } else {
    void flushSettingWrites(flashMsg)
  }
}

function scheduleColorSave(): void {
  window.clearTimeout(colorSaveTimer)
  colorSaveTimer = window.setTimeout(() => {
    void saveConfig().catch(() => undefined)
  }, 220)
}

/* ============================================================================
 * Live Process Log Parsing (FPS & Shader Prep Counters)
 * ============================================================================ */

// Only show paths observed in the current game session. A queue can be
// available while the title submits no work to it.
const runtime = { workers: 0, async: 'waiting', direct: false, ahead: false, cpuDetile: false }
function observeRuntime(text: string): void {
  const workers = text.match(/(?:Tequila|Subzki) runtime workers=([5-8])\b/)
  if (workers) runtime.workers = Number(workers[1])
  if (text.includes('Tequila runtime async_work=disabled') || text.includes('Subzki runtime async_work=disabled')) runtime.async = 'off'
  if (text.includes('Tequila runtime async_work=observed') || text.includes('Subzki runtime async_work=observed')) runtime.async = 'active'
  if (text.includes('title queue calls run in order on larp-submit-ahead')) runtime.ahead = true
  if (/LARP_REBAR_FAST_PATH:.*cpu_detile=true/.test(text)) runtime.cpuDetile = true
  if (/LARP_(HEAP|OBJECT)_DIRECT=1.*?\b(?!0+(?:\.0+)? %)[0-9.]+ % in place/.test(text)) runtime.direct = true
}

function resetLiveMetrics(kind: ProcessKind): void {
  Object.assign(runtime, { workers: 0, async: 'waiting', direct: false, ahead: false, cpuDetile: false })
  telemetry = { startedAt: Date.now(), fps: null, frameMs: null }
  if (kind === 'shaders') {
    shaderStats = { translated: null, total: null, cached: null, pipelines: null }
    shaderPipelineSum = 0
  }
}

function ingestLogMetrics(line: LogLine): void {
  const text = line.text
  if (process?.active && process.kind === 'play') {
    observeRuntime(text)
    const fpsMatch = text.match(/\b(\d+(?:\.\d+)?)\s*fps(?:,\s*(\d+(?:\.\d+)?)\s*ms\/frame)?/i)
    if (fpsMatch) {
      const fps = Number.parseFloat(fpsMatch[1])
      if (Number.isFinite(fps)) telemetry.fps = fps
      if (fpsMatch[2]) {
        const ms = Number.parseFloat(fpsMatch[2])
        if (Number.isFinite(ms)) telemetry.frameMs = ms
      }
      updateHeroLiveReadout()
      updateTopbarLiveChip()
    }
  }

  if (process?.active && process.kind === 'shaders') {
    let changed = false
    const prog = text.match(/PROGRESS\s+(\d+)\/(\d+)/i)
    if (prog) {
      shaderStats.translated = Number.parseInt(prog[1], 10)
      shaderStats.total = Number.parseInt(prog[2], 10)
      changed = true
    }
    const progs = text.match(/programs\s+(\d+)\s+translated\s+of\s+(\d+)/i)
    if (progs) {
      shaderStats.translated = Number.parseInt(progs[1], 10)
      shaderStats.total = Number.parseInt(progs[2], 10)
      changed = true
    }
    const cachedKv = text.match(/(?:cached|cache\s*hits?)[=:\s]+(\d+)/i)
    if (cachedKv) {
      shaderStats.cached = Number.parseInt(cachedKv[1], 10)
      changed = true
    } else {
      const dups = text.match(/containers\s+\d+\s+\((\d+)\s+duplicates?\s+skipped\)/i)
      if (dups) {
        shaderStats.cached = Number.parseInt(dups[1], 10)
        changed = true
      }
    }
    const pipeKv = text.match(/pipelines[=:\s]+(\d+)/i)
    if (pipeKv) {
      shaderStats.pipelines = Number.parseInt(pipeKv[1], 10)
      changed = true
    } else {
      const dxilPipe = text.match(/(\d+)\s+pipelines\b/i)
      if (dxilPipe) {
        shaderPipelineSum += Number.parseInt(dxilPipe[1], 10)
        shaderStats.pipelines = shaderPipelineSum
        changed = true
      }
    }
    if (changed) updateShaderDrawer()
  }
}

/* ============================================================================
 * Chrome, Navigation & Live Indicator Updates
 * ============================================================================ */

function getPageTitleHtml(): string {
  if (tab === 'Setup') return 'PC <b>Setup</b>'
  if (tab === 'Cache') return 'Shaders &amp; <b>cache</b>'
  if (tab === 'Saves') return 'Save <b>Studio</b>'
  if (tab !== 'Play') return esc(tab)
  if (process?.active && process.kind === 'play') return 'Playing <b>GTA VI</b>'
  if (process?.active && process.kind === 'shaders') return 'Preparing <b>shaders</b>'
  if (!ready) return 'Set up <b>Sub-Box</b>'
  return 'Ready to <b>play</b>'
}

function getTopbarSubtitle(): string {
  switch (tab) {
    case 'Play':
      return ready
        ? `Sub-Box v${boot?.appVersion ?? ''} · Quick settings save automatically and apply when the game starts.`
        : 'Two steps: point Sub-Box at the game and at the Subzki runtime. Everything else is set up for you.'
    case 'Builds':
      return 'Register ZIP or folder builds, verify their SHA-256 and switch the active runtime without duplicating game assets.'
    case 'Setup':
      return 'Checks your PC for the usual causes of crashes and low FPS, and fixes them in one click.'
    case 'Settings':
      return 'Synced with settings.ini and the launcher config. Changes save automatically and apply the next time the game starts.'
    case 'Runtimes': {
      if (!runtimesChecked) return 'Runtimes, shaders & components'
      const core = packages.filter(p => p.action === 'download' && !p.optional)
      const verified = core.filter(p => p.status === 'Verified').length
      const shader = packages.find(p => p.id === 'shader-pack')
      return `${verified} / ${core.length || 9} runtimes verified${shader ? ` · shaders ${shader.present ?? 0}/${shader.total ?? 195}` : ''} · SHA-256`
    }
    case 'Cache':
      return cacheInventory
        ? `${cacheInventory.readiness} · ${formatBytes(cacheInventory.totalSizeBytes)} in ${cacheInventory.totalFiles.toLocaleString()} file(s)`
        : 'Shader translations, pipeline blobs and warm-manifest readiness'
    case 'Mods':
      return 'Add, order and switch off the mods loaded with the game.'
    case 'Saves': {
      if (saveStudioError) return 'Save Studio could not read the saves folder.'
      if (!saveStudio) return 'Inspect save slots, use the Save Editor, and manage checkpoints and profiles.'
      const count = saveStudio.slots.length
      if (!saveStudio.savesExists) return `No saves folder at ${saveStudio.savesDir}`
      return `${count} save slot${count === 1 ? '' : 's'} in ${saveStudio.savesDir}`
    }
    case 'Console':
      return `${logLines.length.toLocaleString()} lines captured`
  }
}

function updateTopbarLiveChip(): void {
  const chip = el('topbar-live-chip')
  if (!chip) return
  if (process?.active) {
    chip.hidden = false
    const label = el('topbar-live-label')
    if (label) {
      if (process.kind === 'play') {
        const elapsed = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
        const fpsPart = telemetry.fps != null ? ` · ${telemetry.fps.toFixed(0)} FPS` : ''
        label.textContent = `Running ${elapsed}${fpsPart}`
      } else if (process.kind === 'shaders') {
        const pct =
          process.done != null && process.total != null && process.total > 0
            ? ` ${Math.round((Math.min(process.done, process.total) / process.total) * 100)}%`
            : ''
        label.textContent = `Shaders${pct}`
      } else {
        label.textContent = 'NV Profile…'
      }
    }
  } else if (runtimeBusy) {
    chip.hidden = false
    const label = el('topbar-live-label')
    if (label) label.textContent = runtimeProgress?.message ? `Installing · ${runtimeProgress.message}` : 'Installing runtimes…'
  } else {
    chip.hidden = true
  }
}

function updatePaletteTrigger(): void {
  const active = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const preset = getPreset(active)
  const resolved = resolveEffectiveTokens(config.theme)
  const nameEl = el('palette-trigger-name')
  const swatchesEl = el('palette-trigger-swatches')
  if (nameEl) nameEl.textContent = custom ? `${preset.name} (Custom)` : preset.name
  if (swatchesEl) {
    swatchesEl.innerHTML = [resolved.bg, resolved.surface, resolved.accent]
      .map(c => `<span class="swatch-dot" style="background:${c}"></span>`)
      .join('')
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('.theme-chip[data-preset]')) {
    btn.setAttribute('aria-pressed', String(btn.dataset.preset === active && !custom))
  }
}

function updateChrome(): void {
  el('app-frame')?.setAttribute('data-tab', tab)
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-tab]')) {
    const selected = btn.dataset.tab === tab
    btn.setAttribute('aria-selected', String(selected))
    btn.tabIndex = selected ? 0 : -1
  }

  const runtimesBadge = el('nav-badge-runtimes')
  if (runtimesBadge) {
    const missing = packages.filter(
      p => ((p.action === 'download' && !p.optional) || p.id === 'shader-pack') && p.status !== 'Verified',
    ).length
    if (!runtimesChecked || packages.length === 0 || missing === 0) {
      runtimesBadge.hidden = true
    } else {
      runtimesBadge.hidden = false
      runtimesBadge.textContent = String(missing)
    }
  }

  const consoleDot = el('nav-dot-console')
  if (consoleDot) consoleDot.hidden = !process?.active

  const statusDot = el('rail-status-dot')
  const statusText = el('rail-status-text')
  if (statusDot && statusText) {
    statusDot.className = 'dot'
    if (stopping) {
      statusDot.classList.add('warn')
      statusText.textContent = 'Stopping…'
    } else if (process?.active) {
      statusDot.classList.add('live')
      if (process.kind === 'play') {
        const elapsed = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
        statusText.textContent = `Running · ${elapsed}`
      } else if (process.kind === 'shaders') {
        const pct =
          process.done != null && process.total != null && process.total > 0
            ? ` · ${Math.round((Math.min(process.done, process.total) / process.total) * 100)}%`
            : ''
        statusText.textContent = `Shaders${pct}`
      } else {
        statusText.textContent = 'NV Profile…'
      }
    } else if (starting) {
      statusDot.classList.add('live')
      statusText.textContent = 'Starting…'
    } else if (updateInstalling) {
      statusDot.classList.add('live')
      statusText.textContent = 'Updating…'
    } else if (runtimeBusy) {
      statusDot.classList.add('live')
      statusText.textContent = 'Installing…'
    } else if (process?.failed) {
      statusDot.classList.add('danger')
      statusText.textContent = 'Last run failed'
    } else if (ready) {
      statusDot.classList.add('ok')
      statusText.textContent = 'Ready to play'
    } else {
      statusDot.classList.add('warn')
      statusText.textContent = 'Setup required'
    }
  }

  const titleEl = el('topbar-title')
  const metaEl = el('topbar-meta')
  if (titleEl) titleEl.innerHTML = getPageTitleHtml()
  if (metaEl) metaEl.textContent = getTopbarSubtitle()
  updateTopbarLiveChip()
  updatePaletteTrigger()

  const quickLaunch = el<HTMLButtonElement>('topbar-launch')
  if (quickLaunch) {
    const isRunning = !!process?.active
    const label = isRunning
      ? stopping
        ? process?.kind === 'play' ? 'Stopping…' : 'Canceling…'
        : process?.kind === 'play' ? 'Stop' : 'Cancel'
      : starting
        ? 'Starting…'
        : 'Play'
    quickLaunch.innerHTML = `${isRunning ? icons.stop : icons.play}<span>${label}</span>`
    quickLaunch.classList.toggle('is-running', isRunning)
    quickLaunch.disabled = stopping || starting || runtimeBusy || updateInstalling || (!isRunning && !ready)
    quickLaunch.title = !isRunning && !ready ? 'Finish setup on the Play page first' : ''
  }

  updateHeroButtons()
  updateShaderDrawer()
  updateSyncPill()
  drawUpdateUi()

  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-process]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || !config.paths.larpExe
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-runtime]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || btn.dataset.unavailable === 'true'
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-action="install-dlss-fg"]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || !config.paths.larpExe
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('.ps5-pro-preset button')) {
    btn.disabled = ps5PresetDisabled()
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-action="import-shader-pack"]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || btn.dataset.unavailable === 'true'
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>(
    '[data-action="scan-runtimes"], [data-action="scan-runtimes-folder"], [data-action="scan-runtimes-zip"]',
  )) {
    btn.disabled = scanBusy || runtimeBusy || isBusyProcess() || updateInstalling
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>(
    '[data-action="import-scanned-package"], [data-action="import-all-scanned"]',
  )) {
    btn.disabled =
      scanBusy || runtimeBusy || isBusyProcess() || updateInstalling || btn.dataset.unavailable === 'true'
  }
}

/* ============================================================================
 * Shared Control Renderers (Clean Flat Hairline Rows)
 * ============================================================================ */

function formatChoiceLabel(value: string): string {
  if (TITLE_CASE[value]) return TITLE_CASE[value]
  if (/^\d+x\d+$/.test(value)) return value.replace('x', '×')
  return value.charAt(0).toUpperCase() + value.slice(1)
}

function renderSegmentedHtml(
  kind: 'setting' | 'option',
  key: string,
  current: string,
  options: SegmentedOption[],
  disabled = false,
): string {
  return `<div class="segmented" role="radiogroup" aria-label="${esc(key)}">${options
    .map(opt => {
      const pressed = opt.matches ? opt.matches.includes(current) : current === opt.value
      const isDisabled = disabled || Boolean(opt.disabled)
      const titleAttr = opt.title ? ` title="${esc(opt.title)}"` : ''
      return `<button type="button" class="seg-btn" data-seg-kind="${kind}" data-seg-key="${esc(key)}" data-seg-value="${esc(opt.value)}" aria-pressed="${pressed}"${titleAttr}${isDisabled ? ' disabled' : ''}>${esc(opt.label)}</button>`
    })
    .join('')}</div>`
}

function formatSliderReadout(
  key: string,
  val: string,
): { text: string; isDefault: boolean; index: number; min: number; max: number; pct: number } {
  if (key === 'upscaler_sharpening') {
    const steps = ['off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1']
    if (val === 'default') return { text: 'Auto (0.2)', isDefault: true, index: 2, min: 0, max: 10, pct: 20 }
    if (val === 'off') return { text: 'Off', isDefault: false, index: 0, min: 0, max: 10, pct: 0 }
    const idx = Math.max(0, steps.indexOf(val))
    const numeric = Number.parseFloat(val)
    return {
      text: Number.isFinite(numeric) ? numeric.toFixed(1) : val,
      isDefault: false,
      index: idx,
      min: 0,
      max: 10,
      pct: (idx / 10) * 100,
    }
  }
  if (val === 'default') {
    return { text: 'Auto (2.40)', isDefault: true, index: 15, min: 0, max: 30, pct: 50 }
  }
  const num = Number.parseInt(val, 10)
  const clamped = Number.isFinite(num) ? Math.min(30, Math.max(0, num)) : 15
  const gammaVal = (clamped * 0.0533 + 1.6).toFixed(2)
  return {
    text: `${clamped} · ${gammaVal}γ`,
    isDefault: false,
    index: clamped,
    min: 0,
    max: 30,
    pct: (clamped / 30) * 100,
  }
}

function renderResolutionSelectHtml(id: string): string {
  const resDef = definitions.get('resolution')
  const choices = resDef?.choices ?? ['1280x720', '1600x900', '1920x1080', '2560x1440', '3440x1440', '3840x2160']
  const current = config.launch.resolution
  const opts: [string, string][] = [
    ['default', 'Auto (Desktop)'],
    ...choices.map(c => [c, formatChoiceLabel(c)] as [string, string]),
  ]
  return `
    <div class="select-wrap">
      <select id="${id}" class="select-native" data-option="resolution">
        ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`
}

/** The game asserts at a native render size on Series S, so Native / DLAA is Series X only. */
function isSeriesS(): boolean {
  return config.launch.console === 'series-s'
}

/** A setting's choices as this console can take them. */
function choicesFor(key: string, choices: string[]): string[] {
  return key === 'upscaler_mode' && isSeriesS() ? choices.filter(c => c !== 'native') : choices
}

/** On Series S a saved Native / DLAA becomes Quality. */
function dropNativeOnSeriesS(): void {
  if (isSeriesS() && settingValue('upscaler_mode') === 'native') {
    saveTitleSetting('upscaler_mode', 'quality', 'Upscaler Mode (Native is Series X only)')
  }
}

function renderUpscalerModeSelectHtml(id: string, disabled = false): string {
  const def = definitions.get('upscaler_mode')
  const choices = choicesFor('upscaler_mode', def?.choices ?? ['native', 'ultra quality', 'quality', 'balanced', 'performance', 'ultra performance'])
  const current = settingValue('upscaler_mode')
  const opts: [string, string][] = [
    ['default', 'Auto'],
    ...choices.map(c => [c, formatChoiceLabel(c)] as [string, string]),
  ]
  return `
    <div class="select-wrap">
      <select id="${id}" class="select-native" data-setting="upscaler_mode"${disabled ? ' disabled' : ''}>
        ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`
}

/* ============================================================================
 * PLAY VIEW (First-Run 2-Step Setup OR Ready Quick-Launch + Quick Graphics)
 * ============================================================================ */

// The Play/Stop button lives in the footer (updateChrome); the Play page only shows live stats.
function updateHeroButtons(): void {
  updateHeroLiveReadout()
}

function updateHeroLiveReadout(): void {
  const box = el('hero-telemetry')
  if (!box) return
  const show = !!process?.active && process.kind === 'play'
  box.hidden = !show
  if (!show) return

  const effective = el('telemetry-runtime')
  if (effective) {
    const asyncState = runtime.workers > 5 ? 'off (worker limit)' : runtime.async
    effective.textContent = [
      'Workers ' + (runtime.workers || '…'),
      'Game async ' + asyncState,
      'ReBAR writes ' + (runtime.direct ? 'active' : 'not observed'),
      ...(runtime.ahead ? ['Submit ahead active'] : []),
      ...(runtime.cpuDetile ? ['CPU detiling requested'] : []),
    ].join(' · ')
  }
  const elapsedEl = el('telemetry-elapsed')
  const fpsEl = el('telemetry-fps')
  const msEl = el('telemetry-ms')
  if (elapsedEl) {
    elapsedEl.textContent = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
  }
  if (fpsEl) {
    fpsEl.innerHTML = telemetry.fps != null ? `${telemetry.fps.toFixed(1)}<small>fps</small>` : '—'
  }
  if (msEl) {
    msEl.innerHTML = telemetry.frameMs != null ? `${telemetry.frameMs.toFixed(1)}<small>ms</small>` : '—'
  }
}

function updateShaderDrawer(): void {
  const drawer = el('shader-drawer')
  if (!drawer) return
  const show = !!process?.active && process.kind === 'shaders'
  drawer.hidden = !show
  if (!show || !process) return

  const msgEl = el('shader-msg')
  const pctEl = el('shader-pct')
  const track = el('shader-track')
  const fill = el('shader-fill')
  const cTrans = el('shader-c-translated')
  const cCached = el('shader-c-cached')
  const cPipes = el('shader-c-pipelines')
  const cElapsed = el('shader-c-elapsed')
  const cancelBtn = el<HTMLButtonElement>('shader-cancel')

  const done = process.done ?? shaderStats.translated
  const total = process.total ?? shaderStats.total
  const hasDeterminate = done != null && total != null && total > 0
  const pct = hasDeterminate ? Math.min(100, Math.round((Math.min(done, total) / total) * 100)) : null

  if (msgEl) {
    if (hasDeterminate) {
      msgEl.textContent = `Translating shaders · ${done.toLocaleString()} / ${total.toLocaleString()}`
    } else if (!process.message || /^preparing shaders$/i.test(process.message.trim()) || /^starting/i.test(process.message.trim())) {
      msgEl.textContent = 'Scanning game shader archives (~1–2 min on first pass)…'
    } else {
      msgEl.textContent = process.message
    }
  }
  if (cancelBtn) cancelBtn.disabled = stopping

  if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
  if (track && fill) {
    track.classList.toggle('indeterminate', !hasDeterminate)
    fill.style.width = pct != null ? `${pct}%` : '34%'
  }

  if (cTrans) {
    cTrans.textContent =
      done != null && total != null ? `${done.toLocaleString()} / ${total.toLocaleString()}` : done != null ? done.toLocaleString() : '—'
  }
  if (cCached) cCached.textContent = shaderStats.cached != null ? shaderStats.cached.toLocaleString() : '—'
  if (cPipes) cPipes.textContent = shaderStats.pipelines != null ? shaderStats.pipelines.toLocaleString() : '—'
  if (cElapsed) {
    cElapsed.textContent = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
  }
}

function renderFirstRunSetup(): string {
  const step1Done = pathStates.gameDir.state === 'ok'
  const step2Done = pathStates.larpExe.state === 'ok'
  const extraIssue =
    pathStates.dataDir.state !== 'ok'
      ? `Data directory: ${pathStates.dataDir.detail}`
      : pathStates.cacheDir.state !== 'ok'
        ? `Cache directory: ${pathStates.cacheDir.detail}`
        : ''

  return `
    <section class="onboarding-card" aria-label="First-time setup">
      <ol class="setup-steps">
        <li class="setup-step ${step1Done ? 'done' : 'now'}">
          <span class="step-num">${step1Done ? icons.check : '1'}</span>
          <div class="step-copy">
            <strong>Choose your game folder</strong>
            <small class="${pathStates.gameDir.state === 'error' ? 'bad' : ''}">${esc(
              step1Done ? config.paths.gameDir : pathStates.gameDir.state === 'error' ? pathStates.gameDir.detail : 'Folder containing game_scarlett_master.exe',
            )}</small>
          </div>
          <button type="button" class="btn ${step1Done ? 'sm' : 'primary sm'}" data-pick="gameDir">
            ${icons.folder}<span>${step1Done ? 'Change' : 'Choose Folder'}</span>
          </button>
        </li>
        <li class="setup-step ${step2Done ? 'done' : step1Done ? 'now' : ''}">
          <span class="step-num">${step2Done ? icons.check : '2'}</span>
          <div class="step-copy">
            <strong>Locate the Subzki runtime</strong>
            <small class="${pathStates.larpExe.state === 'error' ? 'bad' : ''}">${esc(
              step2Done ? config.paths.larpExe : pathStates.larpExe.state === 'error' ? pathStates.larpExe.detail : 'subzki.exe (or your preferred runtime build) — found automatically when placed beside the launcher',
            )}</small>
          </div>
          <button type="button" class="btn ${step2Done ? 'sm' : step1Done ? 'primary sm' : 'sm'}" data-pick="larpExe">
            ${icons.folder}<span>${step2Done ? 'Change' : 'Browse'}</span>
          </button>
        </li>
      </ol>
      ${
        extraIssue
          ? `<div class="setup-extra-issue">
              <span class="dot warn"></span>
              <span>${esc(extraIssue)}</span>
              <button type="button" class="link-btn" data-jump-settings="game">Fix in Game &amp; Paths</button>
            </div>`
          : ''
      }
    </section>`
}

function coreRuntimePackages(): Package[] {
  return packages.filter(pkg => pkg.action === 'download' && !pkg.optional)
}

function renderComponentReadinessOnPlay(): string {
  if (!runtimesChecked || packages.length === 0) return ''
  const missingCore = coreRuntimePackages().filter(pkg => pkg.status !== 'Verified')
  const shader = packages.find(pkg => pkg.id === 'shader-pack')
  const shaderIssue = !!shader && shader.status !== 'Verified'
  if (!missingCore.length && !shaderIssue) return ''
  const unavailable = !config.paths.larpExe
  const disabled = unavailable || runtimeBusy || isBusyProcess() || updateInstalling
  const parts: string[] = []
  if (missingCore.length) {
    const names = missingCore.slice(0, 3).map(pkg => pkg.title).join(', ')
    parts.push(
      `${missingCore.length} runtime${missingCore.length === 1 ? '' : 's'} missing (${names}${missingCore.length > 3 ? ', …' : ''})`,
    )
  }
  if (shaderIssue && shader) {
    parts.push(
      shader.status === 'Missing'
        ? 'shader pack folder missing'
        : `shader pack incomplete (${shader.present ?? 0}/${shader.total ?? 195} shipped files${(shader.foreign ?? 0) > 0 ? `, ${shader.foreign} foreign` : ''})`,
    )
  }
  const title = shaderIssue && !missingCore.length ? 'Shader pack incomplete' : 'Runtime components missing'
  return `
    <div class="mfg-inline-bar is-missing component-readiness-bar">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>${esc(title)}</strong>
          <span class="mfg-inline-sub">${esc(parts.join(' · '))}</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        ${
          missingCore.length
            ? `<button type="button" class="btn sm primary" data-runtime="all" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>${icons.download}<span>Install missing (${missingCore.length})</span></button>`
            : ''
        }
        <button type="button" class="btn sm" data-tab="Runtimes">${icons.runtimes}<span>Open Runtimes</span></button>
      </div>
    </div>`
}

function renderMfgBannerOnPlay(): string {
  if (!isNvidiaGpu()) return ''
  const stack = dlssFgStackState()
  const fgVal = settingValue('frame_generation')
  const fgActive = fgVal !== 'default' && fgVal !== 'off'
  const genVal = settingValue('frame_generator')
  const usingSubpsFg = fgActive && genVal === 'subps'
  const usingDlssFg = fgActive && genVal !== 'fsr' && genVal !== 'xess' && genVal !== 'subps'

  if (usingSubpsFg) {
    return `
      <div class="mfg-inline-bar">
        <div class="mfg-inline-info">
          <span class="dot ok"></span>
          <span>
            <strong>SubPS Native D3D12 Frame Gen</strong>
            <span class="mfg-inline-sub">Active (<code>subps</code>) · toggle strip with <code>,</code> · no MFG-Unlocker needed · DLSS/FSR/XeSS still selectable</span>
          </span>
        </div>
      </div>`
  }

  if (!stack.checked) return ''

  if (stack.streamlineReady && stack.mfgReady) {
    const enabled = config.launch.useMfgUnlocker
    return `
      <div class="mfg-inline-bar">
        <div class="mfg-inline-info">
          <span class="dot ${enabled ? 'ok' : 'hollow'}"></span>
          <span>
            <strong>MFG-Unlocker v1.7.3</strong>
            <span class="mfg-inline-sub">${
              enabled
                ? usingDlssFg
                  ? 'Active · DLSS Frame Gen unlocked for RTX 20/30/40'
                  : 'Ready · unlocks DLSS Frame Gen (2×–4×) on RTX 20/30/40'
                : 'Installed but turned off'
            }</span>
          </span>
        </div>
        <div class="mfg-inline-actions">
          ${
            !usingDlssFg
              ? `<button type="button" class="btn sm" data-action="apply-best-preset">Apply Subzki Quality</button>`
              : ''
          }
          <label class="switch" title="Toggle built-in MFG-Unlocker">
            <input type="checkbox" data-option="useMfgUnlocker"${enabled ? ' checked' : ''}>
            <span class="switch-track"></span>
          </label>
        </div>
      </div>`
  }

  return `
    <div class="mfg-inline-bar is-missing">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>Unlock Native DLSS Frame Generation</strong>
          <span class="mfg-inline-sub">Install Streamline + built-in MFG-Unlocker (RTX 20/30/40) — much cleaner than FSR FG.</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm primary" data-action="install-dlss-fg">
          ${icons.download}<span>Install &amp; Unlock</span>
        </button>
      </div>
    </div>`
}

function renderXessBannerOnPlay(): string {
  if (!runtimesChecked) return ''
  const up = settingValue('upscaler')
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const gen = settingValue('frame_generator')
  const wantsXess = up === 'xess' || (fgActive && gen === 'xess')
  if (!wantsXess) return ''
  const missing = packages.some(pkg => pkg.id === 'xess' && pkg.status === 'Missing')
  if (!missing) return ''
  const unavailable = !config.paths.larpExe
  const disabled = unavailable || runtimeBusy || isBusyProcess() || updateInstalling
  return `
    <div class="mfg-inline-bar is-missing">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>Intel XeSS 3.0.2 Runtime Required</strong>
          <span class="mfg-inline-sub">Download verified Intel XeSS SR + Frame Gen + XeLL DLLs in one click.</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm primary" data-runtime="xess" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
          ${icons.download}<span>Install XeSS</span>
        </button>
      </div>
    </div>`
}

function renderQuickGraphicsInner(): string {
  const up = settingValue('upscaler')
  const fg = settingValue('frame_generation')
  const fgOff = fg === 'default' || fg === 'off'
  const gen = settingValue('frame_generator')

  const row = (label: string, hint: string, control: string): string => `
      <div class="quick-item">
        <div class="quick-copy">
          <span class="quick-label">${label}</span>
          <small class="quick-hint">${hint}</small>
        </div>
        <div class="quick-pair">${control}</div>
      </div>`

  return `
    <div class="quick-grid">
      ${row(
        'Console profile',
        'Which Xbox the game runs as. Series S asks less of the GPU.',
        renderSegmentedHtml('option', 'console', config.launch.console, [
          { value: 'series-s', label: 'Series S' },
          { value: 'series-x', label: 'Series X' },
        ]),
      )}
      ${row('Resolution', 'Size of the game window.', renderResolutionSelectHtml('quick-resolution'))}
      ${row(
        'Upscaler',
        'Draws at a lower resolution and upscales the picture.',
        renderSegmentedHtml('setting', 'upscaler', up, segmentedTitleControls.upscaler) +
          renderUpscalerModeSelectHtml('quick-upscaler-mode', up === 'off'),
      )}
      ${row(
        'Frame generation',
        !fgOff && gen === 'subps'
          ? 'SubPS Native D3D12 Frame Gen (strip toggle: ,; no MFG-Unlocker needed).'
          : !fgOff && gen === 'xess' && !isIntelGpu()
            ? 'Intel XeSS runs at 2× on NVIDIA/AMD (3×/4× require Intel Arc).'
            : !fgOff && gen === 'fsr'
              ? 'AMD FSR inserts 1 generated frame (2×) on any GPU.'
              : 'Inserts generated frames between rendered ones. SubPS (Native) needs no MFG-Unlocker.',
        renderSegmentedHtml('setting', 'frame_generation', fg, frameGenerationOptions()) +
          renderSegmentedHtml('setting', 'frame_generator', gen, segmentedTitleControls.frame_generator, fgOff),
      )}
      ${row(
        'FPS cap',
        'Highest frame rate the game runs at.',
        renderSegmentedHtml('setting', 'frame_rate', settingValue('frame_rate'), segmentedTitleControls.frame_rate),
      )}
      <div class="quick-item quick-item-engine">
        <div class="quick-copy">
          <span class="quick-label">Subzki runtime options</span>
          <small class="quick-hint">Engine, shader and diagnostic launch options are saved to the selected build's config.</small>
        </div>
        <div class="quick-pair">
          <button type="button" class="btn sm" data-jump-settings="advanced">Configure</button>
        </div>
      </div>
    </div>
    ${renderComponentReadinessOnPlay()}
    ${renderXessBannerOnPlay()}
    ${renderMfgBannerOnPlay()}`
}

function updateQuickGraphics(): void {
  const host = el('quick-graphics-body')
  if (host) host.innerHTML = renderQuickGraphicsInner()
  updateChrome()
}

function renderFactsBarInner(): string {
  const gpuShort = compactGpuName(hardware?.gpu)
  const vram = hardware?.vramBytes != null ? formatBytes(hardware.vramBytes) : ''
  const gpuLine = vram ? `${gpuShort} · ${vram}` : gpuShort
  const gameName = config.paths.gameDir ? baseName(config.paths.gameDir) : 'Not set'
  const corePackages = packages.filter(pkg => pkg.action === 'download' && !pkg.optional)
  const verifiedCount = corePackages.filter(pkg => pkg.status === 'Verified').length
  const totalCount = corePackages.length
  const rtOk = runtimesChecked && totalCount > 0 && verifiedCount === totalCount
  const rtLabel = !runtimesChecked
    ? 'Checking components…'
    : totalCount === 0
      ? 'Runtimes not checked'
      : rtOk
        ? `${verifiedCount}/${totalCount} runtimes verified`
        : `${totalCount - verifiedCount} runtime${totalCount - verifiedCount === 1 ? '' : 's'} missing`
  const shaderPkg = packages.find(pkg => pkg.id === 'shader-pack')
  const shaderOk = shaderPkg?.status === 'Verified'
  const shaderLabel = shaderPkg ? `Shaders ${shaderPkg.present ?? 0}/${shaderPkg.total ?? 195}` : ''
  const shaderTitle = shaderPkg
    ? `Shader pack: ${shaderPkg.present ?? 0}/${shaderPkg.total ?? 195} shipped files${(shaderPkg.foreign ?? 0) > 0 ? ` · ${shaderPkg.foreign} foreign` : ''}${(shaderPkg.missing?.length ?? 0) > 0 ? ` · ${shaderPkg.missing.length} missing` : ''}${shaderPkg.fingerprint ? ` · fingerprint ${shaderPkg.fingerprint.slice(0, 12)}…` : ''}`
    : ''

  const activeBuild = buildState?.builds.find(build => build.active)
  const buildDot = activeBuild ? (activeBuild.integrity === 'verified' ? 'ok' : 'warn') : 'hollow'
  const buildLabel = activeBuild
    ? `${activeBuild.name} · ${activeBuild.integrity === 'verified' ? 'verified' : activeBuild.integrity}`
    : config.paths.larpExe
      ? 'Runtime not registered'
      : 'No runtime selected'
  const buildTitle = activeBuild ? activeBuild.exePath : config.paths.larpExe || 'Choose a runtime executable'
  const appliedPresetId = config.presets?.activeId ?? null
  const appliedPresetName = appliedPresetId
    ? presets.find(preset => preset.id === appliedPresetId)?.name ?? appliedPresetId
    : 'Subzki Quality (default)'
  const last = boot?.lastSession ?? null
  const lastLabel = last
    ? `Last ${last.kind === 'play' ? 'session' : last.kind === 'shaders' ? 'shader prep' : 'NV profile'}: ${last.failed ? 'failed' : 'ok'} · ${new Date(last.finishedAt * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`
    : 'No session recorded yet'

  return `
    <span class="fact-item" title="${esc(hardware?.gpu ?? '')}">
      <span class="dot ok"></span>
      <span>${esc(gpuLine)}</span>
    </span>
    <button type="button" class="fact-item clickable" data-tab="Builds" title="${esc(buildTitle)}">
      ${icons.builds}
      <span class="dot ${buildDot}"></span>
      <span>${esc(buildLabel)}</span>
    </button>
    <button type="button" class="fact-item clickable" data-jump-settings="game" title="${esc(config.paths.gameDir)}">
      ${icons.folder}
      <span>${esc(gameName)}</span>
    </button>
    <button type="button" class="fact-item clickable" data-tab="Runtimes" title="Open runtimes, shaders & components">
      <span class="dot ${!runtimesChecked ? 'hollow' : rtOk ? 'ok' : 'warn'}"></span>
      <span>${esc(rtLabel)}</span>
    </button>
    ${
      shaderPkg
        ? `<button type="button" class="fact-item clickable" data-tab="Runtimes" title="${esc(shaderTitle)}">
      <span class="dot ${!runtimesChecked ? 'hollow' : shaderOk ? 'ok' : 'warn'}"></span>
      <span>${esc(shaderLabel)}</span>
    </button>`
        : ''
    }
    <button type="button" class="fact-item clickable" data-scroll-presets="true" title="Performance presets">
      <span class="dot ok"></span>
      <span>Profile: ${esc(appliedPresetName)}</span>
    </button>
    <button type="button" class="fact-item clickable" data-tab="Console" title="${esc(last?.message ?? 'Run Play or Prepare Shaders to record a session')}">
      <span class="dot ${last ? (last.failed ? 'danger' : 'ok') : 'hollow'}"></span>
      <span>${esc(lastLabel)}</span>
    </button>`
}

function updateFactsBar(): void {
  const bar = el('play-facts')
  if (bar) bar.innerHTML = renderFactsBarInner()
}

function renderPlay(): string {
  if (!ready) {
    return `
      <div class="play-stack">
        ${renderFirstRunSetup()}
        <footer class="facts-bar" id="play-facts">${renderFactsBarInner()}</footer>
      </div>`
  }

  return `
    <div class="play-stack">
      <section class="live-panel" id="hero-telemetry" aria-label="Live game stats" hidden>
        <div class="live-stat">
          <span class="live-stat-label">Frame rate</span>
          <span class="live-stat-val" id="telemetry-fps">—</span>
        </div>
        <div class="live-stat">
          <span class="live-stat-label">Frame time</span>
          <span class="live-stat-val" id="telemetry-ms">—</span>
        </div>
        <div class="live-stat">
          <span class="live-stat-label">Session</span>
          <span class="live-stat-val" id="telemetry-elapsed">00:00</span>
        </div>
        <div class="live-runtime" id="telemetry-runtime"></div>
      </section>
        <div class="shader-drawer" id="shader-drawer" aria-label="Shader preparation" hidden>
          <div class="shader-drawer-top">
            <div class="shader-drawer-title">
              <span class="dot live"></span>
              <span>Preparing Shaders</span>
              <span class="shader-drawer-msg" id="shader-msg">Starting…</span>
            </div>
            <div class="shader-drawer-right">
              <span class="shader-pct" id="shader-pct">…</span>
              <button type="button" class="btn sm" id="shader-cancel" data-action="stop-process">Cancel</button>
            </div>
          </div>
          <div class="progress-track indeterminate" id="shader-track" role="progressbar" aria-label="Shader preparation progress">
            <div class="progress-fill" id="shader-fill"></div>
          </div>
          <dl class="shader-counters">
            <div class="shader-counter"><dt>Translated</dt><dd id="shader-c-translated">—</dd></div>
            <div class="shader-counter"><dt>Cached</dt><dd id="shader-c-cached">—</dd></div>
            <div class="shader-counter"><dt>Pipelines</dt><dd id="shader-c-pipelines">—</dd></div>
            <div class="shader-counter"><dt>Elapsed</dt><dd id="shader-c-elapsed">00:00</dd></div>
          </dl>
        </div>

      ${renderPresetsSection()}

      <section class="quick-card" aria-label="Quick graphics settings">
        <div class="section-head">
          <h2 class="section-title">Quick settings</h2>
          <button type="button" class="link-btn" data-jump-settings="graphics">
            <span>All settings</span>${icons.arrowRight}
          </button>
        </div>
        <div id="quick-graphics-body">${renderQuickGraphicsInner()}</div>
      </section>

      <footer class="facts-bar" id="play-facts">${renderFactsBarInner()}</footer>
    </div>`
}

/* ============================================================================
 * SETTINGS VIEW (Downhill Revived Style: Clean Tabs, Flat Rows, Auto-Save)
 * ============================================================================ */

function renderTitleSettingRow(def: Definition): string {
  const isRes = def.launchOnly && def.key === 'resolution'
  const current = isRes ? config.launch.resolution : settingValue(def.key)
  const modified = isRes ? isLaunchModified('resolution') : isTitleModified(def.key)
  const dim = getFieldDimState(def.key)
  const id = 'setting-' + def.key
  const desc = dim.disabled && dim.offHint ? dim.offHint : friendlyDescriptions[def.key] ?? def.description

  let controlHtml = ''
  let cellClass = 'setting-control-cell'

  if (!isRes && (def.key === 'upscaler_sharpening' || def.key === 'gamma')) {
    const sl = formatSliderReadout(def.key, current)
    controlHtml = `
      <div class="slider-control">
        <input type="range" id="${id}" class="slider-input ${sl.isDefault ? 'is-default' : ''}"
          data-slider="${esc(def.key)}" min="${sl.min}" max="${sl.max}" step="1" value="${sl.index}"
          style="--fill:${sl.pct}%" aria-label="${esc(def.label)}"${dim.disabled ? ' disabled' : ''}>
        <span class="slider-readout ${sl.isDefault ? 'is-default' : ''}" id="slider-readout-${esc(def.key)}">${esc(sl.text)}</span>
      </div>`
  } else if (!isRes && segmentedTitleControls[def.key]) {
    const segOptions = def.key === 'frame_generation' ? frameGenerationOptions() : segmentedTitleControls[def.key]
    controlHtml = renderSegmentedHtml('setting', def.key, current, segOptions, dim.disabled)
  } else if (!isRes && isBinarySwitchDef(def)) {
    controlHtml = renderSegmentedHtml(
      'setting',
      def.key,
      current,
      [
        { value: 'default', label: 'Auto' },
        { value: 'off', label: 'Off' },
        { value: 'on', label: 'On' },
      ],
      dim.disabled,
    )
  } else {
    cellClass += ' wide'
    const defaultLabel = isRes
      ? 'Auto (Desktop)'
      : def.defaultDetail
        ? `Auto (${formatChoiceLabel(def.defaultDetail)})`
        : 'Auto'
    const opts: [string, string][] = [
      ['default', defaultLabel],
      ...choicesFor(def.key, def.choices).map(choice => [choice, formatChoiceLabel(choice)] as [string, string]),
    ]
    const attr = isRes ? 'data-option="resolution"' : `data-setting="${esc(def.key)}"`
    controlHtml = `
      <div class="select-wrap">
        <select id="${id}" class="select-native" ${attr}${dim.disabled ? ' disabled' : ''}>
          ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
        </select>
        <span class="select-chevron">${icons.chevron}</span>
      </div>`
  }

  return `
    <div class="setting-row ${modified ? 'is-modified' : ''} ${dim.disabled ? 'is-dimmed' : ''}" data-row-key="${esc(def.key)}">
      <div class="setting-info">
        <div class="setting-label-row">
          <label class="setting-label" for="${id}">${esc(def.label)}</label>
          <span class="mod-dot" title="Modified from default"></span>
        </div>
        <p class="setting-desc">${esc(desc)}</p>
      </div>
      <div class="${cellClass}">
        <button type="button" class="btn sm icon-only ghost revert-btn"
          data-revert-kind="${isRes ? 'option' : 'setting'}" data-revert-key="${esc(def.key)}"
          title="Reset ${esc(def.label)}" aria-label="Reset ${esc(def.label)}"${dim.disabled ? ' disabled' : ''}>${icons.revert}</button>
        ${controlHtml}
      </div>
    </div>`
}

function renderLaunchFieldRow(field: LaunchFieldMeta): string {
  const id = field.control === 'dll' ? 'path-mfgUnlocker' : 'option-' + field.key
  const val = config.launch[field.key]
  const modified = isLaunchModified(field.key)
  const dim = getFieldDimState(field.key)

  let desc = dim.disabled && dim.offHint ? dim.offHint : field.description
  let extraAction = ''
  if (field.key === 'asyncCompute' && !dim.disabled && config.launch.asyncCompute && config.launch.subrenderWorkers > 5) {
    desc = 'Inactive with the selected worker count. Select Auto or 5 in Subrender Workers to enable game async compute.'
  }

  if (field.key === 'useMfgUnlocker' && !dim.disabled) {
    const stack = dlssFgStackState()
    if (stack.checked) {
      if (stack.streamlineReady && stack.mfgReady) {
        desc = 'MFG-Unlocker v1.7.3 verified — unlocks native DLSS Frame Gen (2×–4×) on RTX 20/30/40.'
      } else {
        desc = 'Requires NVIDIA Streamline + MFG-Unlocker runtimes to unlock DLSS Frame Gen on RTX 20/30/40.'
        extraAction = `<button type="button" class="btn sm primary" data-action="install-dlss-fg">${icons.download}<span>Install</span></button>`
      }
    }
  }

  if (field.control === 'dll') {
    const strVal = String(val ?? '')
    return `
      <div class="setting-row is-path-row ${modified ? 'is-modified' : ''}" data-row-key="${esc(field.key)}">
        <div class="setting-path-head">
          <div class="setting-info">
            <div class="setting-label-row">
              <label class="setting-label" for="${id}">${esc(field.label)}</label>
              <span class="mod-dot" title="Modified from default"></span>
            </div>
            <p class="setting-desc">${esc(desc)}</p>
          </div>
          <button type="button" class="btn sm icon-only ghost revert-btn"
            data-revert-kind="option" data-revert-key="${esc(field.key)}"
            title="Clear ${esc(field.label)}" aria-label="Clear ${esc(field.label)}">${icons.revert}</button>
        </div>
        <div class="path-input-group">
          <input class="input" id="${id}" data-path="mfgUnlocker" spellcheck="false"
            value="${esc(strVal)}" placeholder="Auto · uses built-in mfg/MFGUnlocker.dll" title="${esc(strVal)}">
          ${strVal ? `<button type="button" class="btn sm icon-only ghost" data-clear-path="mfgUnlocker" title="Clear override" aria-label="Clear override">${icons.close}</button>` : ''}
          <button type="button" class="btn sm" data-pick="mfgUnlocker">${icons.folder}<span>Browse</span></button>
        </div>
      </div>`
  }

  let controlHtml = ''
  let cellClass = 'setting-control-cell'

  if (field.control === 'segmented' && field.choices) {
    controlHtml = renderSegmentedHtml(
      'option',
      field.key,
      String(val),
      field.choices.map(([v, l]) => ({ value: v, label: l })),
      dim.disabled,
    )
  } else if (field.control === 'select' && field.choices) {
    cellClass += ' wide'
    controlHtml = `
      <div class="select-wrap">
        <select id="${id}" class="select-native" data-option="${esc(field.key)}"${dim.disabled ? ' disabled' : ''}>
          ${field.choices.map(([v, l]) => `<option value="${esc(v)}"${(val == null ? v === '' : String(val) === v) ? ' selected' : ''}>${esc(l)}</option>`).join('')}
        </select>
        <span class="select-chevron">${icons.chevron}</span>
      </div>`
  } else if (field.control === 'bias') {
    controlHtml = `
      <input id="${id}" class="input" data-option="mipBias" list="bias-modes" spellcheck="false"
        value="${esc(val)}" placeholder="stable" aria-label="Mip bias mode or numeric offset">
      <datalist id="bias-modes">${field.choices?.map(([v]) => `<option value="${esc(v)}"></option>`).join('')}</datalist>`
  } else if (field.control === 'toggle') {
    controlHtml = `
      ${extraAction}
      <label class="switch">
        <input id="${id}" type="checkbox" data-option="${esc(field.key)}"${val ? ' checked' : ''}${dim.disabled ? ' disabled' : ''}>
        <span class="switch-track"></span>
      </label>`
  } else {
    cellClass += ' num-cell'
    controlHtml = `
      <div class="num-wrap ${field.unit ? 'has-unit' : ''}">
        <input id="${id}" class="input" type="number" data-option="${esc(field.key)}"
          value="${val == null ? '' : esc(val)}"
          ${field.min != null ? `min="${field.min}"` : ''}
          ${field.max != null ? `max="${field.max}"` : ''}
          step="${field.control === 'integer' ? '1' : 'any'}"
          placeholder="${esc(field.placeholder ?? '')}"${dim.disabled ? ' disabled' : ''}>
        ${field.unit ? `<span class="num-unit">${esc(field.unit)}</span>` : ''}
      </div>`
  }

  return `
    <div class="setting-row ${modified ? 'is-modified' : ''} ${dim.disabled ? 'is-dimmed' : ''}" data-row-key="${esc(field.key)}">
      <div class="setting-info">
        <div class="setting-label-row">
          <label class="setting-label" for="${id}">${esc(field.label)}</label>
          <span class="mod-dot" title="Modified from default"></span>
        </div>
        <p class="setting-desc">${esc(desc)}</p>
      </div>
      <div class="${cellClass}">
        <button type="button" class="btn sm icon-only ghost revert-btn"
          data-revert-kind="option" data-revert-key="${esc(field.key)}"
          title="Reset ${esc(field.label)}" aria-label="Reset ${esc(field.label)}"${dim.disabled ? ' disabled' : ''}>${icons.revert}</button>
        ${controlHtml}
      </div>
    </div>`
}

function renderPathSettingRow(key: keyof Paths): string {
  const field = pathFields.find(f => f.key === key)!
  const val = config.paths[key]
  const st = pathStates[key]
  const dotCls = st.state === 'ok' ? 'ok' : st.state === 'optional' ? 'hollow' : 'warn'
  const stateCls = st.state === 'ok' ? 'ok' : st.state === 'optional' ? '' : 'warn'
  const clearBtn =
    field.optional && val
      ? `<button type="button" class="btn sm icon-only ghost" data-clear-path="${field.key}" title="Clear ${esc(field.label)}" aria-label="Clear ${esc(field.label)}">${icons.close}</button>`
      : ''

  return `
    <div class="setting-row is-path-row" data-path-row="${field.key}">
      <div class="setting-path-head">
        <div class="setting-info">
          <div class="setting-label-row">
            <span class="dot ${dotCls}" id="path-dot-${field.key}"></span>
            <label class="setting-label" for="path-${field.key}">${esc(field.label)}</label>
            <span class="path-state-inline ${stateCls}" id="path-state-${field.key}">${esc(st.detail)}</span>
          </div>
          <p class="setting-desc">${esc(field.help)}</p>
        </div>
      </div>
      <div class="path-input-group">
        <input class="input" id="path-${field.key}" data-path="${field.key}" spellcheck="false"
          value="${esc(val)}" placeholder="${esc(field.help)}" title="${esc(val)}">
        ${clearBtn}
        <button type="button" class="btn sm" data-pick="${field.key}">${icons.folder}<span>Browse</span></button>
      </div>
    </div>`
}

function renderFieldByKey(key: string): string {
  const def = definitions.get(key)
  if (def) return renderTitleSettingRow(def)
  const lf = launchFields.find(f => f.key === key)
  if (lf) return renderLaunchFieldRow(lf)
  return ''
}

function ps5PresetDisabled(): boolean {
  return !config.paths.dataDir || isBusyProcess() || ps5PresetBusy
}

function renderPs5ProPreset(): string {
  const disabled = ps5PresetDisabled() ? ' disabled' : ''
  return `
    <div class="callout ps5-pro-preset" role="note">
      <div class="callout-body">
        <span class="callout-icon">${icons.spark}</span>
        <p class="callout-text">
          <strong>PS5 Pro Preset</strong><br>
          Balanced RTX graphics targeting 60 FPS with DLSS Quality and Ray Reconstruction.
          Ultra BVH and vehicle textures, High GI, reflections, water and lighting, with tuned shadows and volumetrics.
          GPUs under 14 GiB VRAM automatically select Medium texture streaming.<br>
          Replaces settings.ini and automatically saves the previous version to settings-old.ini. Check your resolution after applying.
        </p>
      </div>
      <div class="callout-actions">
        <button type="button" class="btn sm primary" id="apply-ps5-pro-preset" data-action="apply-ps5-pro-preset"${disabled}>Apply PS5 Pro Preset</button>
        ${hasSettingsBackup ? `<button type="button" class="btn sm" id="restore-settings-backup" data-action="restore-settings-backup"${disabled}>Restore Previous</button>` : ''}
      </div>
    </div>`
}

function renderUpscalingCallout(): string {
  if (isLegacyGtxGpu()) {
    const gpuLabel = compactGpuName(hardware?.gpu)
    return `
      <div class="callout callout-warn" role="alert">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">
            <strong>Legacy GPU (Unsupported):</strong> <strong>${esc(gpuLabel)}</strong> is a pre-RTX NVIDIA GeForce GTX card. It lacks hardware ray tracing, DLSS, and DLSS Frame Generation — expect missing features or unstable rendering. If launching, use <strong>FSR Quality</strong> and keep ray tracing and DLSS off.
          </p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm" data-action="apply-best-preset">Apply Subzki Quality (FSR fallback)</button>
        </div>
      </div>`
  }

  const nvidia = isNvidiaGpu()
  const stack = dlssFgStackState()

  if (!nvidia) {
    return `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">
            <strong>Recommended Setup:</strong> Enable <strong>FSR Quality</strong> and <strong>FSR 2× Frame Generation</strong> for smooth 60+ FPS on AMD and Intel GPUs.
          </p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-action="apply-best-preset">Apply Subzki Quality (FSR fallback)</button>
        </div>
      </div>`
  }

  const needsInstall = stack.checked && (!stack.streamlineReady || !stack.mfgReady)
  return `
    <div class="callout" role="note">
      <div class="callout-body">
        <span class="callout-icon">${icons.spark}</span>
        <p class="callout-text">
          <strong>SubPS Native D3D12 Frame Gen (<code>subps</code>):</strong> Built-in native D3D12 frame generation — toggle the live strip with <code>,</code>, no <code>MFGUnlocker</code> needed. DLSS, FSR, and XeSS remain selectable.
        </p>
      </div>
      <div class="callout-actions">
        ${
          needsInstall
            ? `<button type="button" class="btn sm primary" data-action="install-dlss-fg">${icons.download}<span>Install DLSS FG + MFG</span></button>`
            : ''
        }
        <button type="button" class="btn sm ${needsInstall ? '' : 'primary'}" data-action="apply-best-preset">Apply Subzki Quality</button>
      </div>
    </div>`
}

function renderDlssRuntimeCallouts(): string {
  if (!runtimesChecked) return ''
  const dlssAvailable = !getFieldDimState('dlssInt8').disabled
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const wantsXess = settingValue('upscaler') === 'xess' || (fgActive && settingValue('frame_generator') === 'xess')
  const wantsNr = settingValue('neural_rendering') === 'on'
  const wantsFrameWarp = settingValue('frame_warp') === 'on'
  const features = [
    { enabled: wantsFrameWarp, id: 'dlss-latewarp', label: 'Reflex 2 Frame Warp' },
    { enabled: wantsNr, id: 'dlss-nr', label: 'DLSS 5 Neural Rendering package' },
    { enabled: wantsXess, id: 'xess', label: 'Intel XeSS 3.0.2' },
    { enabled: dlssAvailable && settingValue('ray_reconstruction') === 'on', id: 'dlss-rr', label: 'DLSS Ray Reconstruction' },
    { enabled: dlssAvailable && config.launch.dlssInt8 !== 'off', id: 'dlss-int8', label: 'DLSS INT8 Accelerator' },
  ]
  const unavailable = !config.paths.larpExe
  const disabled = unavailable || runtimeBusy || isBusyProcess() || updateInstalling
  return features
    .filter(({ enabled, id }) => enabled && packages.some(pkg => pkg.id === id && pkg.status === 'Missing'))
    .map(({ id, label }) => `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">Install the optional <strong>${esc(label)}</strong> runtime to use this setting.${
            id === 'dlss-latewarp'
              ? ' The pinned 310.7 runtime downloads on demand from the third-party mirror (never bundled); a manual <code>nvngx_latewarp.dll</code> copy is still detected.'
              : ''
          }</p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-runtime="${esc(id)}" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
            ${icons.download}<span>Install ${esc(label)}</span>
          </button>
        </div>
      </div>`)
    .join('')
}

function formatKeyLabel(token: string): string {
  const map: Record<string, string> = {
    Mouse1: 'LMB',
    Mouse2: 'RMB',
    Mouse3: 'MMB',
    Mouse4: 'MB4',
    Mouse5: 'MB5',
    WheelUp: 'Wheel ↑',
    WheelDown: 'Wheel ↓',
    CapsLock: 'Caps',
    Backspace: 'Bksp',
    Left: '←',
    Up: '↑',
    Right: '→',
    Down: '↓',
  }
  if (map[token]) return map[token]
  if (/^0x[0-9a-f]{2}$/i.test(token)) {
    const code = Number.parseInt(token.slice(2), 16)
    if (code >= 0x70 && code <= 0x7b) return `F${code - 0x6f}`
    if (code >= 0x60 && code <= 0x69) return `Num${code - 0x60}`
    const vkNames: Record<number, string> = {
      0x14: 'Caps',
      0x21: 'PgUp',
      0x22: 'PgDn',
      0x23: 'End',
      0x24: 'Home',
      0x2d: 'Ins',
      0x2e: 'Del',
      0xa0: 'LShift',
      0xa1: 'RShift',
      0xa2: 'LCtrl',
      0xa3: 'RCtrl',
      0xa4: 'LAlt',
      0xa5: 'RAlt',
      0xba: ';',
      0xbb: '=',
      0xbc: ',',
      0xbd: '-',
      0xbe: '.',
      0xbf: '/',
      0xc0: '`',
      0xdb: '[',
      0xdc: '\\',
      0xdd: ']',
      0xde: "'",
    }
    if (vkNames[code]) return vkNames[code]
  }
  return token
}

function domKeyToToken(event: KeyboardEvent): string | null {
  const { code, key } = event
  if (/^Key([A-Z])$/.test(code)) return code.slice(3)
  if (/^Digit([0-9])$/.test(code)) return code.slice(5)
  if (key.length === 1 && /^[a-z0-9]$/i.test(key)) return key.toUpperCase()
  const named: Record<string, string> = {
    Backspace: 'Backspace',
    Tab: 'Tab',
    Enter: 'Enter',
    NumpadEnter: 'Enter',
    ShiftLeft: 'Shift',
    ShiftRight: 'Shift',
    ControlLeft: 'Ctrl',
    ControlRight: 'Ctrl',
    AltLeft: 'Alt',
    AltRight: 'Alt',
    CapsLock: 'CapsLock',
    Space: 'Space',
    ArrowLeft: 'Left',
    ArrowUp: 'Up',
    ArrowRight: 'Right',
    ArrowDown: 'Down',
  }
  if (named[code]) return named[code]
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    return code
  }
  if (/^Numpad([0-9])$/.test(code)) {
    return 'Num' + code.slice(6)
  }
  const extraVk: Record<string, number> = {
    CapsLock: 0x14,
    PageUp: 0x21,
    PageDown: 0x22,
    End: 0x23,
    Home: 0x24,
    Insert: 0x2d,
    Delete: 0x2e,
    Semicolon: 0xba,
    Equal: 0xbb,
    Comma: 0xbc,
    Minus: 0xbd,
    Period: 0xbe,
    Slash: 0xbf,
    Backquote: 0xc0,
    BracketLeft: 0xdb,
    Backslash: 0xdc,
    BracketRight: 0xdd,
    Quote: 0xde,
  }
  if (extraVk[code] != null) {
    return '0x' + extraVk[code].toString(16).toUpperCase().padStart(2, '0')
  }
  return null
}

function mouseButtonToToken(button: number): string | null {
  switch (button) {
    case 0:
      return 'Mouse1'
    case 2:
      return 'Mouse2'
    case 1:
      return 'Mouse3'
    case 3:
      return 'Mouse4'
    case 4:
      return 'Mouse5'
    default:
      return null
  }
}

async function refreshBindings(notify = false): Promise<void> {
  bindingsLoading = true
  bindingsError = undefined
  try {
    const payload = await invoke<BindingsPayload>('load_bindings', {
      bindingsPath: config.paths.bindings,
      gameDir: config.paths.gameDir,
    })
    bindingsState = payload.bindings
    bindingsPath = payload.path
    bindingsExists = payload.exists
    if (notify) setNotice('Reloaded bindings.ini from disk.')
  } catch (error) {
    bindingsError = error instanceof Error ? error.message : String(error)
    if (notify) setNotice(error, true)
  } finally {
    bindingsLoading = false
    if (tab === 'Settings' && settingsTab === 'keybinds') drawSettingsTabContent()
  }
}

async function persistBindings(label = 'Saved'): Promise<void> {
  if (!bindingsState) return
  savingCount++
  updateSyncPill()
  try {
    const payload = await invoke<BindingsPayload>('save_bindings', {
      bindingsPath: config.paths.bindings,
      gameDir: config.paths.gameDir,
      bindings: bindingsState,
    })
    bindingsState = payload.bindings
    bindingsPath = payload.path
    bindingsExists = payload.exists
    bindingsError = undefined
    if (!config.paths.bindings && payload.path) {
      config.paths.bindings = payload.path
      await invoke<void>('save_config', { config })
    }
    flashSaved(label)
  } catch (error) {
    setNotice(error, true)
  } finally {
    savingCount = Math.max(0, savingCount - 1)
    updateSyncPill()
  }
}

function scheduleBindingsSave(label = 'Saved', delay = 180): void {
  window.clearTimeout(bindingsSaveTimer)
  bindingsSaveTimer = window.setTimeout(() => {
    void persistBindings(label)
  }, delay)
}

function commitCapturedKey(token: string): void {
  if (!capturingBind || !bindingsState) return
  const { action, index } = capturingBind
  capturingBind = null
  const current = [...(bindingsState.keys[action] ?? [])]
  const existingIdx = current.findIndex(k => k.toLowerCase() === token.toLowerCase())
  if (index === null) {
    if (existingIdx === -1) current.push(token)
  } else {
    if (existingIdx !== -1 && existingIdx !== index) {
      current.splice(existingIdx, 1)
    }
    const targetIdx = Math.min(index, current.length)
    if (targetIdx < current.length) current[targetIdx] = token
    else current.push(token)
  }
  bindingsState.keys[action] = current
  drawSettingsTabContent()
  void persistBindings('Keybind saved')
}

function renderAppearanceSection(): string {
  const active = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const preset = getPreset(active)
  const resolved = resolveEffectiveTokens(config.theme)
  const chips = PALETTE_PRESETS.map(p => {
    const pressed = p.id === active && !custom
    return `<button type="button" class="theme-chip" data-preset="${p.id}" aria-pressed="${pressed}" title="${esc(p.tagline)}">
      <span class="theme-chip-dots" aria-hidden="true">
        <span style="background:${p.tokens.bg}"></span>
        <span style="background:${p.tokens.surface}"></span>
        <span style="background:${p.tokens.accent}"></span>
      </span>
      <span>${esc(p.name)}</span>
    </button>`
  }).join('')

  return `
    <div class="adv-section">
      <h3 class="adv-section-title">Appearance &amp; Theme</h3>
      <div class="flat-rows">
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">Interface size</span>
            </div>
            <p class="setting-desc">Auto grows the launcher with its window, so a maximized window on a big screen gets bigger text and controls.</p>
          </div>
          <div class="setting-control-cell">${renderUiScaleControl()}</div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">Color Theme</span>
            </div>
            <p class="setting-desc">Applies to the Sub-Box launcher and all in-game overlays (F9 performance HUD, F10 menu, pipeline progress). Default: Sub-Box.</p>
          </div>
          <div class="setting-control-cell">
            <div class="theme-presets-inline">${chips}</div>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">Palette Studio</span>
            </div>
            <p class="setting-desc">Fine-tune individual background, surface, text, and accent colors for both launcher and overlays.</p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="palette-trigger" id="palette-trigger"
              data-action="open-palette" aria-haspopup="dialog" aria-expanded="${paletteOpen}" aria-controls="palette-drawer">
              <span class="swatch-trio" id="palette-trigger-swatches" aria-hidden="true">
                ${[resolved.bg, resolved.surface, resolved.accent].map(c => `<span class="swatch-dot" style="background:${c}"></span>`).join('')}
              </span>
              <span id="palette-trigger-name">${esc(custom ? `${preset.name} (Custom)` : preset.name)}</span>
            </button>
          </div>
        </div>
      </div>
    </div>`
}

function renderKeybindsTab(): string {
  if (bindingsLoading && !bindingsState) {
    return `<div class="empty-state">Loading bindings.ini…</div>`
  }
  if (!bindingsState) {
    return `<div class="empty-state">${esc(bindingsError || 'Could not load bindings.ini.')}
      <div style="margin-top:10px"><button type="button" class="btn sm" data-action="reload-bindings">${icons.refresh}<span>Retry</span></button></div>
    </div>`
  }
  const b = bindingsState
  const aimSliderPct = Math.max(0, Math.min(100, ((b.aimSensitivity - 0.0001) / (0.01 - 0.0001)) * 100))
  const stickSliderPct = Math.max(0, Math.min(100, ((b.sensitivity - 0.01) / (0.5 - 0.01)) * 100))

  const groupsHtml = keybindGroups
    .map(group => {
      const rowsHtml = group.actions
        .map(action => {
          const bound = b.keys[action.key] ?? []
          const isCapturingHere = capturingBind?.action === action.key
          const pillsHtml = bound
            .map((token, idx) => {
              if (isCapturingHere && capturingBind?.index === idx) {
                return `<span class="kb-capture-box">
                  <span class="kb-capture-prompt">Press key / mouse…</span>
                  <button type="button" class="btn sm ghost" data-kb-bind-esc="1" title="Bind Escape key">Esc</button>
                  <button type="button" class="btn sm ghost" data-kb-cancel="1">Cancel</button>
                </span>`
              }
              return `<span class="kb-pill">
                <button type="button" class="kb-pill-key" data-kb-capture="${esc(action.key)}" data-kb-index="${idx}" title="Click to rebind (${esc(token)})">${esc(formatKeyLabel(token))}</button>
                <button type="button" class="kb-pill-remove" data-kb-remove="${esc(action.key)}" data-kb-index="${idx}" aria-label="Remove ${esc(token)} from ${esc(action.label)}">${icons.close}</button>
              </span>`
            })
            .join('')

          const addCaptureHtml =
            isCapturingHere && capturingBind?.index === null
              ? `<span class="kb-capture-box">
                  <span class="kb-capture-prompt">Press key / mouse…</span>
                  <button type="button" class="btn sm ghost" data-kb-bind-esc="1" title="Bind Escape key">Esc</button>
                  <button type="button" class="btn sm ghost" data-kb-cancel="1">Cancel</button>
                </span>`
              : `<button type="button" class="kb-add-btn" data-kb-capture="${esc(action.key)}">${bound.length ? '+ Add' : '+ Bind'}</button>`

          return `
            <div class="setting-row">
              <div class="setting-info">
                <div class="setting-label-row">
                  <span class="setting-label">${esc(action.label)}</span>
                  <span class="kb-pad-tag">${esc(action.pad)}</span>
                </div>
                <p class="setting-desc">${esc(action.description)}</p>
              </div>
              <div class="setting-control-cell">
                <div class="kb-pills">${pillsHtml}${addCaptureHtml}</div>
              </div>
            </div>`
        })
        .join('')

      if (group.collapsible) {
        return `
          <details class="card adv-disclosure" id="kb-look-disclosure"${lookKeysOpen ? ' open' : ''}>
            <summary>
              <span class="card-head-left">
                <span class="card-title">${esc(group.title)}</span>
                <span class="card-subtitle">Hold Alt + mouse or use I/J/K/L for 360° minigames (hotwiring, lockpicking, fishing)</span>
              </span>
              <span class="chevron">${icons.chevron}</span>
            </summary>
            <div class="flat-rows inset">${rowsHtml}</div>
          </details>`
      }

      return `
        <div class="adv-section">
          <h3 class="adv-section-title">${esc(group.title)}</h3>
          <div class="flat-rows">${rowsHtml}</div>
        </div>`
    })
    .join('')

  return `
    <div class="kb-toolbar">
      <div class="kb-toolbar-meta">
        <span class="kb-toolbar-path" title="${esc(bindingsPath)}">${esc(bindingsPath || 'bindings.ini')}${bindingsExists ? '' : ' (will be created on edit)'}</span>
        <span class="kb-toolbar-hint">Click any binding to rebind with keyboard, mouse buttons (LMB–MB5), or scroll wheel. Esc cancels capture.</span>
      </div>
      <button type="button" class="btn sm ghost" data-action="reload-bindings" title="Reload bindings.ini from disk">
        ${icons.refresh}<span>Reload</span>
      </button>
    </div>

    <div class="callout">
      <div class="callout-body">
        <span class="callout-icon">${icons.info}</span>
        <span class="callout-text"><strong>In-game preset: Classic.</strong> Make sure GTA VI's in-game controller scheme (<strong>Pause → Settings → Controls</strong>) is set to <strong>Classic</strong> so <strong>Shift</strong> sprints, <strong>Ctrl</strong> crouches, <strong>Space</strong> jumps, and PC key prompts match your bindings.</span>
      </div>
    </div>

    <div class="adv-section">
      <h3 class="adv-section-title">DualSense Controller</h3>
      <div class="flat-rows">${dualsenseFields.map(renderFieldByKey).join('')}</div>
    </div>

    <div class="adv-section">
      <h3 class="adv-section-title">Mouse, Aim &amp; Sprint</h3>
      <div class="flat-rows">
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Native 1:1 Mouse Aim</span></div>
            <p class="setting-desc">Hooks the game camera for raw 1:1 mouse input without stick acceleration.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="nativeAim"${b.nativeAim ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">1:1 Aim Sensitivity</span></div>
            <p class="setting-desc">Radians per mouse count when Native 1:1 Aim is enabled (default 0.0015).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="aimSensitivity" min="0.0001" max="0.01" step="0.0001"
                value="${Math.min(0.01, Math.max(0.0001, b.aimSensitivity))}" style="--fill:${aimSliderPct}%">
              <input type="number" class="input num" data-kb-num="aimSensitivity" min="0.00005" max="0.05" step="0.0001"
                value="${b.aimSensitivity}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Stick Look Sensitivity</span></div>
            <p class="setting-desc">Fallback right-stick deflection per pixel when Native Aim is off or in weapon wheel (default 0.135).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="sensitivity" min="0.01" max="0.5" step="0.005"
                value="${Math.min(0.5, Math.max(0.01, b.sensitivity))}" style="--fill:${stickSliderPct}%">
              <input type="number" class="input num" data-kb-num="sensitivity" min="0.005" max="5" step="0.005"
                value="${b.sensitivity}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Invert Y-Axis</span></div>
            <p class="setting-desc">Swaps vertical up and down look direction for 1:1 mouse aim.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="invertY"${b.invertY ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Menu &amp; Map Mouse Cursor</span></div>
            <p class="setting-desc">Enables hover selection, left/right click, wheel scroll, and map dragging with the mouse.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="menuMouse"${b.menuMouse ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">On-Screen Button Prompts</span></div>
            <p class="setting-desc">Shows PC keyboard key caps matching your bindings.ini, PlayStation symbols, or Xbox icons (applies on next launch).</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Button Prompts">${promptStyleOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-prompts="${esc(opt.value)}" aria-pressed="${b.prompts === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Native PC Actions</span></div>
            <p class="setting-desc">Hooks GTA VI's native control system for H headlights, G quick-throw, X shoulder swap, Ctrl dive, RMB drive-by aim, and 0 ms minigame detection.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="nativeActions"${b.nativeActions ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Scroll-Wheel Weapon Switch</span></div>
            <p class="setting-desc">Scroll wheel cycles weapons on foot and items inside the Weapon Wheel (Map zoom and Menus unaffected).</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="wheelWeaponSwitch"${b.wheelWeaponSwitch ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Per-Seat Keyboard Driving &amp; Aircraft</span></div>
            <p class="setting-desc">W/S gas &amp; brake, Space handbrake (cars) / boat jump (boats) / Auto Drive (Cinematic), Q/E aircraft yaw. F5 toggles off live.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="keyboardDriving"${b.keyboardDriving ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Vehicle Camera Auto-Center</span></div>
            <p class="setting-desc">Auto holds the camera free for 1.5s after mouse motion (GTA V PC feel). F8 cycles live in-game.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Vehicle Camera Auto-Center">${autoCenterOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-autocenter="${esc(opt.value)}" aria-pressed="${b.vehicleAutoCenter === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Sprint Mode</span></div>
            <p class="setting-desc">Only used if you bind an extra Auto-Sprint key (Shift already sprints on Classic via A).</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Sprint Mode">${sprintModeOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-sprint="${esc(opt.value)}" aria-pressed="${b.sprintMode === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>
      </div>
    </div>

    ${groupsHtml}`
}

function drawSettingsTabContent(): void {
  const host = el('settings-content')
  if (!host) return

  // Update underline tabs active state
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-settings-tab]')) {
    const active = btn.dataset.settingsTab === settingsTab
    btn.setAttribute('aria-selected', String(active))
  }

  // Update Reset Tab button label/visibility
  const resetBtn = el<HTMLButtonElement>('reset-tab-btn')
  if (resetBtn) {
    resetBtn.hidden = settingsTab === 'game'
  }

  if (settingsTab === 'graphics') {
    host.innerHTML = `
      ${renderPs5ProPreset()}
      <div class="flat-rows">${graphicsTabFields.map(renderFieldByKey).join('')}</div>
      <div class="adv-section">
        <h3 class="adv-section-title">HDR Calibration</h3>
        <div class="flat-rows">${hdrTuningFields.map(renderFieldByKey).join('')}</div>
      </div>
      <div class="adv-section">
        <h3 class="adv-section-title">Post-Processing &amp; Screen Effects</h3>
        <div class="flat-rows">${postfxFields.map(renderFieldByKey).join('')}</div>
      </div>
      <div class="adv-section">
        <h3 class="adv-section-title">World &amp; Performance</h3>
        <div class="flat-rows">${worldFields.map(renderFieldByKey).join('')}</div>
      </div>`
    return
  }

  if (settingsTab === 'upscaling') {
    host.innerHTML = `
      ${renderUpscalingCallout()}
      ${renderDlssRuntimeCallouts()}
      <div class="flat-rows">${upscalingTabFields.map(renderFieldByKey).join('')}</div>`
    return
  }

  if (settingsTab === 'keybinds') {
    if (!bindingsState && !bindingsLoading && !bindingsError) {
      void refreshBindings()
    }
    host.innerHTML = renderKeybindsTab()
    return
  }

  if (settingsTab === 'game') {
    host.innerHTML = `
      <div class="flat-rows">
        ${gameTabLaunchFields.map(renderFieldByKey).join('')}
      </div>
      ${renderAppearanceSection()}
      <div class="adv-section">
        <h3 class="adv-section-title">Paths &amp; Driver Profile</h3>
        <div class="flat-rows">
          ${gameTabPathKeys.map(renderPathSettingRow).join('')}
          <div class="setting-row">
            <div class="setting-info">
              <div class="setting-label-row">
                <span class="setting-label">NVIDIA Driver Shader Profile</span>
              </div>
              <p class="setting-desc">Applies NVIDIA driver profile tweaks via the runtime's <code>nvprofile</code> command (may ask for admin rights).</p>
            </div>
            <div class="setting-control-cell">
              <button type="button" class="btn sm" data-process="profile">${icons.spark}<span>Apply NV Profile</span></button>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-info">
              <div class="setting-label-row">
                <span class="setting-label">Migrate from VODKA</span>
              </div>
              <p class="setting-desc">Copy saves, <code>settings.ini</code>, <code>bindings.ini</code>, and game paths/options from an existing VODKA profile (copy-only, automatic backup, keeps the selected runtime &amp; Sub-Box theme).</p>
            </div>
            <div class="setting-control-cell">
              <button type="button" class="btn sm primary" data-action="open-vodka-migrate">${icons.download}<span>Import from VODKA</span></button>
            </div>
          </div>
        </div>
      </div>`
    updateChrome()
    return
  }

  // Advanced tab: search bar + Engine Tuning + Overrides + Untested 65 engine fields
  const words = search.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const matches = (...parts: string[]): boolean => {
    if (!words.length) return true
    const hay = parts.join(' ').toLowerCase()
    return words.every(w => hay.includes(w))
  }

  const filterKeys = (keys: string[], groupLabel: string): string =>
    keys
      .map(key => {
        const def = definitions.get(key)
        if (def && matches(groupLabel, key, def.label, def.description, ...def.choices)) {
          return renderTitleSettingRow(def)
        }
        const lf = launchFields.find(f => f.key === key)
        if (lf && matches(groupLabel, key, lf.label, lf.description, ...(lf.choices?.map(c => c[1]) ?? []))) {
          return renderLaunchFieldRow(lf)
        }
        return ''
      })
      .join('')

  const engineHtml = filterKeys(advancedEngineFields, 'engine performance tuning')
  const overridesHtml =
    filterKeys(advancedOverrideFields, 'overrides entitlements mfg unlocker') +
    (matches('shader replacements folder override', 'shaderReplace') ? renderPathSettingRow('shaderReplace') : '')

  const advancedDefs = [...definitions.values()].filter(def => def.advanced)
  let untestedCount = 0
  const untestedGroupsHtml = advancedGroups
    .map(group => {
      const defs = advancedDefs.filter(
        def =>
          advancedGroup(def) === group &&
          matches('untested engine graphics', group, def.key, def.label, def.description, ...def.choices),
      )
      if (!defs.length) return ''
      untestedCount += defs.length
      return `<div class="adv-group-title">${esc(group)} · ${defs.length}</div>
        <div class="flat-rows inset">${defs.map(renderTitleSettingRow).join('')}</div>`
    })
    .join('')

  let sections = ''
  if (engineHtml) {
    sections += `
      <div class="adv-section">
        <h3 class="adv-section-title">Engine &amp; Performance Tuning</h3>
        <div class="flat-rows">${engineHtml}</div>
      </div>`
  }
  if (overridesHtml) {
    sections += `
      <div class="adv-section">
        <h3 class="adv-section-title">Overrides &amp; Entitlements</h3>
        <div class="flat-rows">${overridesHtml}</div>
      </div>`
  }
  if (untestedGroupsHtml) {
    const isOpen = words.length > 0 || untestedOpen
    sections += `
      <details class="card adv-disclosure" id="advanced-disclosure"${isOpen ? ' open' : ''}>
        <summary>
          <span class="card-head-left">
            <span class="card-title">Untested Title Graphics</span>
            <span class="card-subtitle">${untestedCount} raw engine settings · host effect untested</span>
          </span>
          <span class="chevron">${icons.chevron}</span>
        </summary>
        ${untestedGroupsHtml}
      </details>`
  }

  host.innerHTML = `
    <div class="adv-search-row">
      <div class="search-wrap">
        <span class="search-icon">${icons.search}</span>
        <input type="text" class="input" id="setting-search" value="${esc(search)}"
          placeholder="Filter advanced &amp; engine settings…" autocomplete="off" spellcheck="false" aria-label="Filter advanced settings">
        <button type="button" class="search-clear" id="search-clear" data-action="clear-search" aria-label="Clear search"${search ? '' : ' hidden'}>${icons.close}</button>
      </div>
      <button type="button" class="btn sm ghost" data-action="reload-settings" title="Reload settings.ini from disk">
        ${icons.refresh}<span>Reload INI</span>
      </button>
    </div>
    ${sections || `<div class="empty-state">No advanced settings match “${esc(search.trim())}”.</div>`}`
}

function renderCapabilityBadge(): string {
  const cap = capabilityManifest
  if (!cap) {
    return `<button type="button" class="sync-pill cap-pill" data-action="refresh-capabilities" title="Check runtime capability manifest and config drift"><span class="dot hollow"></span><span>Capabilities</span></button>`
  }
  const warns = cap.driftFindings.filter(f => f.severity === 'warn')
  const dotClass = cap.status === 'aligned' ? 'ok' : cap.status === 'drift' ? 'warn' : 'danger'
  const label = cap.status === 'aligned' ? 'Aligned' : cap.status === 'drift' ? `Drift (${warns.length})` : 'Runtime missing'
  const title = cap.driftFindings.length
    ? cap.driftFindings.map(f => `[${f.code}] ${f.message}`).join('\n')
    : `${cap.runtimeFamily} · ${cap.supportedSettingsKeys.length} settings · ${cap.managedEnvVars.length} LARP_* vars`
  return `<button type="button" class="sync-pill cap-pill" data-action="refresh-capabilities" title="${esc(title)}"><span class="dot ${dotClass}"></span><span>${esc(label)}</span></button>`
}

function renderProfilesBar(): string {
  const active = profileState.profiles.find(p => p.id === profileState.activeId)
  const options = profileState.profiles.length
    ? profileState.profiles
        .map(p => `<option value="${esc(p.id)}"${p.active ? ' selected' : ''}>${esc(p.name)} (${p.settingCount})</option>`)
        .join('')
    : '<option value="">No saved profiles</option>'
  return `
    <div class="profiles-bar" aria-label="Named settings profiles">
      <span class="profiles-label">Profile</span>
      <select class="profiles-select" id="profile-select"${!profileState.profiles.length || profileBusy ? ' disabled' : ''}>${options}</select>
      <button type="button" class="btn sm" data-action="profile-create"${profileBusy ? ' disabled' : ''}>New</button>
      <button type="button" class="btn sm" data-action="profile-rename"${!active || profileBusy ? ' disabled' : ''}>Rename</button>
      <button type="button" class="btn sm" data-action="profile-export"${!active || profileBusy ? ' disabled' : ''}>Export</button>
      <button type="button" class="btn sm" data-action="profile-import"${profileBusy ? ' disabled' : ''}>Import</button>
      <button type="button" class="btn sm quiet" data-action="profile-delete"${!active || profileBusy ? ' disabled' : ''}>Delete</button>
    </div>`
}

async function refreshProfiles(rerender = true): Promise<void> {
  try {
    profileState = await listProfiles()
    if (rerender && tab === 'Settings') renderPane()
  } catch (error) {
    setNotice(error, true)
  }
}

async function refreshCapabilities(rerender = true): Promise<void> {
  if (capabilityBusy) return
  capabilityBusy = true
  try {
    capabilityManifest = await invoke<RuntimeCapabilityManifest>('runtime_capabilities', { config })
    if (rerender && tab === 'Settings') renderPane()
  } catch (error) {
    setNotice(error, true)
  } finally {
    capabilityBusy = false
  }
}

async function verifyCacheCompat(): Promise<void> {
  if (cacheCompatBusy) return
  cacheCompatBusy = true
  if (tab === 'Cache') renderPane()
  try {
    cacheCompat = await invoke<CacheCompatManifest>('verify_cache_integrity', { config })
  } catch (error) {
    setNotice(error, true)
  } finally {
    cacheCompatBusy = false
    if (tab === 'Cache') renderPane()
  }
}

function renderCacheCompatCard(): string {
  const compat = cacheCompat
  const badgeClass =
    compat?.status === 'compatible' ? 'setup-tag-ok' : compat?.status === 'rebuildRecommended' ? 'setup-tag-warn' : ''
  const badgeText =
    compat?.status === 'compatible'
      ? 'Compatible'
      : compat?.status === 'rebuildRecommended'
        ? 'Rebuild recommended'
        : compat
          ? 'Unknown'
          : 'Not verified'
  return `
    <section class="runtimes-header-bar cache-compat-bar">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Cache compatibility manifest</span>
          <span class="setup-tag ${badgeClass}">${esc(badgeText)}</span>
        </div>
        <div class="runtimes-dir">
          <span class="runtimes-dir-text">${esc(compat?.recommendation ?? 'Read-only SHA-256 check of runtime exe, D3D12Core.dll, and shader-replace fingerprint. Never runs external scripts.')}</span>
        </div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="cache-verify-compat"${cacheCompatBusy ? ' disabled' : ''}>${cacheCompatBusy ? 'Verifying…' : 'Verify integrity'}</button>
      </div>
    </section>`
}

function renderAdapterDriversCard(): string {
  const adapters = hardware?.adapters ?? []
  if (!adapters.length) return ''
  const rows = adapters
    .map(a => {
      const vramGb = (a.vramBytes / (1024 ** 3)).toFixed(1)
      const drv = a.nvidiaVersion ?? a.driverVersion ?? 'unknown'
      return `<article class="runtime-row adapter-row">
        <div class="runtime-info">
          <div class="runtime-title-line">
            <span class="dot ${a.vendor === 'NVIDIA' ? 'ok' : 'warn'}"></span>
            <h2 class="runtime-title">${esc(a.name)}</h2>
            <span class="runtime-folder-tag">${esc(a.vendor)} · ${vramGb} GB VRAM</span>
            <span class="setup-tag">Driver ${esc(drv)}</span>
          </div>
          ${a.driverVersion && a.nvidiaVersion ? `<p class="runtime-files-note">UMD ${esc(a.driverVersion)} · NVIDIA ${esc(a.nvidiaVersion)}</p>` : ''}
        </div>
      </article>`
    })
    .join('')
  return `<section class="card" aria-label="Display adapters and driver versions">${rows}</section>`
}

function renderSettings(): string {
  return `
    <div class="settings-shell">
      ${renderProfilesBar()}
      <div class="tabs-row">
        <div class="underline-tabs" role="tablist" aria-label="Settings categories">
          ${settingsTabs
            .map(
              t => `<button type="button" class="underline-tab" role="tab" data-settings-tab="${t.id}" aria-selected="${settingsTab === t.id}">${esc(t.label)}</button>`,
            )
            .join('')}
        </div>
        <div class="settings-header-right">
          ${renderCapabilityBadge()}
          <span class="sync-pill" id="settings-sync-pill"><span class="dot ok"></span><span>Auto-saved</span></span>
          <button type="button" class="link-btn quiet" id="reset-tab-btn" data-action="reset-tab">
            ${icons.revert}<span>Reset tab</span>
          </button>
        </div>
      </div>
      <div class="settings-content" id="settings-content"></div>
    </div>`
}

function syncSliderInPlace(key: string): void {
  const current = settingValue(key)
  const slider = document.querySelector<HTMLInputElement>(`input[data-slider="${CSS.escape(key)}"]`)
  if (!slider) return
  const sl = formatSliderReadout(key, current)
  slider.value = String(sl.index)
  slider.style.setProperty('--fill', `${sl.pct}%`)
  slider.classList.toggle('is-default', sl.isDefault)
  const readout = el('slider-readout-' + key)
  if (readout) {
    readout.textContent = sl.text
    readout.classList.toggle('is-default', sl.isDefault)
  }
  const row = slider.closest<HTMLElement>('.setting-row')
  if (row) row.classList.toggle('is-modified', isTitleModified(key))
}

function refreshSettingsViewPreservingFocus(): void {
  if (tab === 'Play') {
    updateQuickGraphics()
    return
  }
  if (tab !== 'Settings') return
  const activeEl = document.activeElement
  const activeKey =
    activeEl instanceof HTMLElement
      ? activeEl.id || activeEl.dataset.segKey || activeEl.dataset.option || activeEl.dataset.setting
      : undefined
  const activeSegVal = activeEl instanceof HTMLElement ? activeEl.dataset.segValue : undefined
  drawSettingsTabContent()
  if (activeKey) {
    const nextFocus = activeSegVal
      ? document.querySelector<HTMLElement>(
          `button[data-seg-key="${CSS.escape(activeKey)}"][data-seg-value="${CSS.escape(activeSegVal)}"]`,
        )
      : el(activeKey)
    nextFocus?.focus({ preventScroll: true })
  }
}

/* ============================================================================
 * RUNTIMES VIEW
 * ============================================================================ */

const RUNTIME_CATEGORIES: { id: string; label: string; hint: string }[] = [
  {
    id: 'core',
    label: 'Core runtime',
    hint: 'Direct3D 12 and window/input foundation used by every launch.',
  },
  {
    id: 'graphics',
    label: 'Graphics & upscaling',
    hint: 'DLSS, ray reconstruction, neural rendering, FSR and XeSS runtimes.',
  },
  {
    id: 'framegen',
    label: 'Frame generation & Reflex',
    hint: 'Streamline, MFG-Unlocker and optional Reflex 2 Frame Warp.',
  },
  {
    id: 'shaders',
    label: 'Shaders & data',
    hint: 'Built shader replacements and runtime-side texture tables.',
  },
]

function runtimeFolderFor(pkg: Package): string {
  if (pkg.path) return pkg.path
  const root = larpRootDir()
  if (!root) return ''
  return pkg.folder ? `${root}\\${pkg.folder}` : root
}

function runtimeIsTracked(pkg: Package): boolean {
  return (pkg.action === 'download' && !pkg.optional) || pkg.id === 'shader-pack'
}

function runtimeIsReady(pkg: Package): boolean {
  return pkg.status === 'Verified'
}

function runtimeDotClass(status: string, pkg?: Package): string {
  if (status === 'Verified' || status === 'Detected' || status === 'Bundled') return 'ok'
  if (status === 'Downloading') return 'live'
  if (status === 'Installed' || status === 'Partial') return 'warn'
  if (!pkg) return 'hollow'
  if ((pkg.action === 'download' && !pkg.optional) || pkg.id === 'shader-pack') return 'warn'
  return 'hollow'
}

function renderRuntimeBadgeHtml(status: string, pkg?: Package): string {
  if (status === 'Verified') return `${icons.shieldCheck}<span>SHA-256 Verified</span>`
  if (status === 'Downloading') return `<span class="dot live"></span><span>${pkg?.action === 'local' ? 'Importing' : 'Downloading'}</span>`
  if (status === 'Installed') return `<span class="dot warn"></span><span>Hash Mismatch</span>`
  if (status === 'Partial') return `<span class="dot warn"></span><span>${pkg?.id === 'shader-pack' ? 'Incomplete' : 'Partial'}</span>`
  if (status === 'Detected') return `${icons.shieldCheck}<span>Detected</span>`
  if (status === 'Bundled') return `<span class="dot ok"></span><span>Built in</span>`
  if (pkg?.id === 'bcpack') return `<span class="dot hollow"></span><span>No runtime configured</span>`
  if (pkg?.optional) return `<span class="dot hollow"></span><span>Optional · not found</span>`
  const dot = pkg && ((pkg.action === 'download' && !pkg.optional) || pkg.id === 'shader-pack') ? 'warn' : 'hollow'
  return `<span class="dot ${dot}"></span><span>Missing</span>`
}

function renderRuntimeRow(pkg: Package): string {
  const root = larpRootDir()
  const isDownloading = runtimeBusy && runtimeProgress?.id === pkg.id
  const status = isDownloading ? 'Downloading' : pkg.status
  const installLabel = pkg.status === 'Installed' ? 'Repair' : 'Install'
  const highlight = runtimeHighlights[pkg.id]
  const location = pkg.location || (pkg.folder ? `${pkg.folder}\\` : '.\\')
  const dotCls = runtimeDotClass(status, pkg)
  const notes: string[] = []
  let statsHtml = ''

  if (pkg.id === 'shader-pack') {
    const present = pkg.present ?? 0
    const total = pkg.total ?? 195
    const foreign = pkg.foreign ?? 0
    statsHtml = `<p class="runtime-stats-note">Shipped files: <strong>${present}/${total}</strong> · Foreign/extra: <strong>${foreign}</strong>${pkg.fingerprint ? ` · Fingerprint <code title="${esc(pkg.fingerprint)}">${esc(pkg.fingerprint.slice(0, 12))}…</code>` : ''}</p>`
    if (pkg.status === 'Verified') {
      notes.push(`Complete built pack (${total}/${total} shipped files, no foreign files).`)
    } else if (pkg.status === 'Missing') {
      notes.push('No built shader pack found. Import a complete pack from a local runtime or shader-replace folder.')
    } else if (pkg.missing.length) {
      const sample = pkg.missing.slice(0, 5).join(', ')
      notes.push(
        `Missing ${pkg.missing.length} shipped file(s): ${sample}${pkg.missing.length > 5 ? `, +${pkg.missing.length - 5} more` : ''}. Older packs (e.g. 163-file VODKA) are partial; import a complete built pack.`,
      )
    }
    if (foreign > 0) {
      notes.push(`${foreign} foreign/extra file(s) present — remove them in PC Setup (foreign packs can black-screen the 3D world).`)
    }
    if (pkg.status === 'Partial' && !pkg.missing.length && foreign === 0) {
      notes.push('Source checkout detected; a built shader pack is required.')
    }
  } else {
    if (pkg.missing.length) notes.push(`Missing: ${pkg.missing.join(', ')}`)
    if (pkg.mismatched.length) notes.push(`SHA-256 differs (repair): ${pkg.mismatched.join(', ')}`)
    if (pkg.foundPath) {
      notes.push(`Detected: ${pkg.foundPath}${pkg.foundSha256 ? ` · SHA-256 ${pkg.foundSha256.slice(0, 16)}…` : ''}`)
    }
  }

  const safety = pkg.safety
  const safetyChips: string[] = []
  const safetyWarnings: string[] = []
  if (safety) {
    if (safety.brokenVersions.length) {
      const brokenList = safety.brokenVersions.join(', ')
      safetyChips.push(
        `<span class="runtime-tag runtime-tag-danger" title="Withdrawn / known broken version(s): ${esc(brokenList)}. Already-installed copies remain launchable.">Withdrawn / Broken</span>`,
      )
      safetyWarnings.push(
        `Withdrawn / broken version(s): ${brokenList}. Existing installed copies remain launchable, but avoid reinstalling withdrawn releases.`,
      )
    }
    if (safety.supersededVersions.length) {
      const oldList = safety.supersededVersions.join(', ')
      safetyChips.push(
        `<span class="runtime-tag runtime-tag-optional" title="Superseded by the current pinned version: ${esc(oldList)}. Existing installed copies remain launchable.">Superseded: ${esc(oldList)}</span>`,
      )
    }
    if (safety.clearOnVersionChange) {
      safetyChips.push(
        `<span class="runtime-tag" title="Shader/runtime caches should be cleared when this package version changes.">Clears cache on update</span>`,
      )
    }
    if (safety.termsKey) {
      const shortTerms = safety.termsKey.length > 24 ? `${safety.termsKey.slice(0, 24)}…` : safety.termsKey
      safetyChips.push(
        `<span class="runtime-tag" title="Terms key: ${esc(safety.termsKey)}">Terms: ${esc(shortTerms)}</span>`,
      )
    }
  }

  const missingHtml = notes.map(note => `<p class="runtime-files-note">${esc(note)}</p>`).join('')
  const safetyWarnHtml = safetyWarnings.map(w => `<p class="runtime-files-note runtime-files-warn">${esc(w)}</p>`).join('')
  const caveatHtml = pkg.note ? `<p class="runtime-caveat-note">${esc(pkg.note)}</p>` : ''
  const metaLine = `<p class="runtime-source-line"><span class="runtime-tag">${esc(pkg.redistribution)}</span><span>Licence: ${esc(pkg.licence)}</span>${safetyChips.join('')}</p>`
  const actions: string[] = []
  actions.push(
    `<span class="verify-badge" id="badge-${esc(pkg.id)}" data-status="${esc(status)}">${renderRuntimeBadgeHtml(status, pkg)}</span>`,
  )
  const unavailable = !config.paths.larpExe
  if (pkg.action === 'download') {
    if (status !== 'Verified') {
      actions.push(
        `<button type="button" class="btn sm ${pkg.optional ? '' : 'primary'}" data-runtime="${esc(pkg.id)}" data-unavailable="${unavailable}">${icons.download}<span>${esc(installLabel)}</span></button>`,
      )
    }
    actions.push(
      `<button type="button" class="btn sm" data-runtime="import" data-package="${esc(pkg.id)}" data-unavailable="${unavailable}" title="Import verified file(s), folder or ZIP">${icons.upload}<span>Import</span></button>`,
    )
  } else if (pkg.action === 'local') {
    actions.push(
      `<button type="button" class="btn sm primary" data-action="import-shader-pack" data-unavailable="${unavailable}" title="Choose a built shader-replace folder or runtime folder; only missing shipped files are copied, nothing is deleted.">${icons.upload}<span>Import pack</span></button>`,
    )
  }
  for (const link of pkg.links) {
    actions.push(
      `<button type="button" class="btn sm" data-action="open-link" data-link="${esc(link.key)}" title="${esc(link.url)}">${icons.info}<span>${esc(link.label)}</span></button>`,
    )
  }
  const folderDisabled = !root && !pkg.path
  actions.push(
    `<button type="button" class="btn sm ghost" data-open-runtime-folder="${esc(pkg.id)}" ${folderDisabled ? 'disabled' : ''} title="Open ${esc(runtimeFolderFor(pkg) || 'runtime folder')}">${icons.folder}<span>Folder</span></button>`,
  )

  return `
    <article class="runtime-row" data-id="${esc(pkg.id)}" data-status="${esc(pkg.status)}">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${dotCls}" id="rt-dot-${esc(pkg.id)}"></span>
          <h2 class="runtime-title">${esc(pkg.title)}</h2>
          ${highlight ? `<span class="runtime-tag">${esc(highlight)}</span>` : ''}
          ${pkg.optional ? '<span class="runtime-tag runtime-tag-optional">Optional</span>' : ''}
          <span class="runtime-folder-tag">${esc(location)}</span>
        </div>
        <p class="runtime-detail">${esc(pkg.detail)}</p>
        ${statsHtml}
        ${missingHtml}
        ${safetyWarnHtml}
        ${caveatHtml}
        ${metaLine}
      </div>
      <div class="runtime-actions">${actions.join('')}</div>
      <div class="runtime-progress-slot" id="progress-${esc(pkg.id)}" hidden>
        <div class="runtime-progress-meta">
          <span id="progress-label-${esc(pkg.id)}"></span>
          <span id="progress-pct-${esc(pkg.id)}"></span>
        </div>
        <div class="progress-track indeterminate" id="progress-track-${esc(pkg.id)}">
          <div class="progress-fill" id="progress-fill-${esc(pkg.id)}"></div>
        </div>
      </div>
    </article>`
}

function renderScanPanel(): string {
  const report = scanReport
  const withMatches = report
    ? report.packages.filter(pkg => pkg.matchedCount > 0 || pkg.otherVersions.length > 0)
    : []
  const importable = report
    ? report.packages.filter(
        pkg =>
          pkg.matchedCount > 0 && packages.find(installed => installed.id === pkg.id)?.status !== 'Verified',
      )
    : []
  const rootsLine = report
    ? report.roots.length
      ? `Scanned ${report.roots.length} source(s): ${report.roots.map(root => `${root.label} (${root.filesScanned} file${root.filesScanned === 1 ? '' : 's'})`).join(' · ')}`
      : 'No VODKA/victory install folders were found — use Scan folder or Scan ZIP.'
    : 'Read-only scan of VODKA, victory/VIctory and any folder or ZIP you choose. Nothing is copied until you press Import.'
  const rows = withMatches
    .map(pkg => {
      const installed = packages.find(entry => entry.id === pkg.id)
      const verified = installed?.status === 'Verified'
      const missingNames =
        pkg.missing.slice(0, 4).join(', ') + (pkg.missing.length > 4 ? `, +${pkg.missing.length - 4} more` : '')
      const otherHtml = pkg.otherVersions
        .map(other => `<p class="runtime-files-note">Other version found: ${esc(other.note)}</p>`)
        .join('')
      const filesCount = new Set(pkg.matched.map(match => match.path)).size
      return `<article class="runtime-row scan-row">
        <div class="runtime-info">
          <div class="runtime-title-line">
            <span class="dot ${verified ? 'ok' : pkg.matchedCount === pkg.memberCount ? 'ok' : pkg.matchedCount > 0 ? 'warn' : 'hollow'}"></span>
            <h2 class="runtime-title">${esc(pkg.title)}</h2>
            <span class="runtime-tag">${pkg.matchedCount}/${pkg.memberCount} members found</span>
            <span class="runtime-folder-tag">${esc(pkg.roots.join(', ') || 'selected source')}</span>
          </div>
          ${
            pkg.missing.length
              ? `<p class="runtime-files-note">Not found locally: ${esc(missingNames)}</p>`
              : '<p class="runtime-stats-note">All members found locally.</p>'
          }
          ${otherHtml}
        </div>
        <div class="runtime-actions">
          <span class="verify-badge" data-status="${verified ? 'Verified' : pkg.matchedCount > 0 ? 'Installed' : 'Missing'}">${
            verified
              ? 'Installed'
              : pkg.matchedCount > 0
                ? `${pkg.matchedCount} member${pkg.matchedCount === 1 ? '' : 's'} ready`
                : 'Other version only'
          }</span>
          ${
            pkg.matchedCount > 0 && !verified
              ? `<button type="button" class="btn sm primary" data-action="import-scanned-package" data-package-id="${esc(pkg.id)}" data-unavailable="${!config.paths.larpExe}"${runtimeBusy || scanBusy ? ' disabled' : ''}>${icons.upload}<span>Import matched (${filesCount})</span></button>`
              : ''
          }
        </div>
      </article>`
    })
    .join('')
  const empty =
    report && withMatches.length === 0
      ? '<div class="empty-state">No verified runtime members or other-version DLLs were found in the scanned sources.</div>'
      : ''
  return `
    <section class="runtimes-header-bar scan-panel-bar" aria-label="Existing installs">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Existing installs &amp; local import</span>
          <span class="readiness-pill">
            <span class="dot ${scanBusy ? 'live' : report ? 'ok' : 'hollow'}"></span>
            <span>${scanBusy ? 'Scanning…' : report ? `${withMatches.length} detected` : 'Not scanned'}</span>
          </span>
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text" title="${esc(rootsLine)}">${esc(rootsLine)}</span></div>
        ${scanError ? `<p class="runtime-files-note">${esc(scanError)}</p>` : ''}
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="scan-runtimes"${scanBusy || runtimeBusy ? ' disabled' : ''}>${icons.refresh}<span>Scan local installs</span></button>
        <button type="button" class="btn sm" data-action="scan-runtimes-folder"${scanBusy || runtimeBusy ? ' disabled' : ''}>${icons.folder}<span>Scan folder…</span></button>
        <button type="button" class="btn sm" data-action="scan-runtimes-zip"${scanBusy || runtimeBusy ? ' disabled' : ''}>${icons.upload}<span>Scan ZIP…</span></button>
        ${
          importable.length
            ? `<button type="button" class="btn sm primary" data-action="import-all-scanned" data-unavailable="${!config.paths.larpExe}"${scanBusy || runtimeBusy ? ' disabled' : ''}>${icons.download}<span>Import all detected (${importable.length})</span></button>`
            : ''
        }
      </div>
    </section>
    ${report ? `<section class="card scan-results" aria-label="Detected runtime files">${rows || empty}</section>` : ''}`
}

function renderRuntimes(): string {
  const root = larpRootDir()
  const core = coreRuntimePackages()
  const missingCore = core.filter(pkg => pkg.status !== 'Verified').length
  const verifiedCore = core.filter(pkg => pkg.status === 'Verified').length
  const shader = packages.find(pkg => pkg.id === 'shader-pack')
  const canInstallAll = missingCore > 0 && !!config.paths.larpExe

  const grouped = RUNTIME_CATEGORIES.map(category => {
    const items = packages.filter(pkg => pkg.category === category.id)
    if (!items.length) return ''
    const tracked = items.filter(runtimeIsTracked)
    const ready = tracked.filter(runtimeIsReady).length
    const pill = tracked.length
      ? `<span class="readiness-pill"><span class="dot ${ready === tracked.length ? 'ok' : 'warn'}"></span><span>${ready}/${tracked.length} ready</span></span>`
      : `<span class="readiness-pill"><span class="dot ${items.every(item => ['Bundled', 'Detected', 'Verified'].includes(item.status)) ? 'ok' : 'hollow'}"></span><span>${items.length} component${items.length === 1 ? '' : 's'}</span></span>`
    return `
      <section class="runtimes-category" data-category="${esc(category.id)}">
        <div class="runtimes-category-head">
          <div>
            <h2 class="runtimes-category-title">${esc(category.label)}</h2>
            <p class="runtimes-category-hint">${esc(category.hint)}</p>
          </div>
          ${pill}
        </div>
        <div class="card runtime-list">${items.map(renderRuntimeRow).join('')}</div>
      </section>`
  }).join('')

  const listHtml = packages.length
    ? grouped
    : `<div class="card"><div class="empty-state">${runtimeLoading ? 'Verifying local runtime SHA-256 digests…' : 'Configure the Subzki runtime executable first to inspect runtimes.'}</div></div>`

  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Runtimes &amp; Components</span>
            <span class="readiness-pill"><span class="dot ${core.length > 0 && verifiedCore === core.length ? 'ok' : 'warn'}"></span><span>${verifiedCore}/${core.length || 9} runtimes verified</span></span>
            ${shader ? `<span class="readiness-pill"><span class="dot ${shader.status === 'Verified' ? 'ok' : 'warn'}"></span><span>${shader.present ?? 0}/${shader.total ?? 195} shaders</span></span>` : ''}
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text" title="${esc(root || 'Not configured')}">${esc(root || 'Configure the Subzki runtime executable to set the runtime directory')}</span>
            ${root ? `<button type="button" class="btn sm icon-only ghost" data-action="copy-runtime-dir" title="Copy runtime folder path" aria-label="Copy runtime folder path">${icons.copy}</button>` : ''}
          </div>
          <p class="runtime-stats-note">Downloads are SHA-256 pinned. Vendor runtimes are never bundled; optional and non-redistributable components show their own instructions.</p>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="refresh-runtimes"${runtimeLoading ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
          <button type="button" class="btn sm" data-open-runtime-folder="" ${!root ? 'disabled' : ''}>${icons.folder}<span>Open Folder</span></button>
          <button type="button" class="btn primary" data-runtime="all" data-unavailable="${!canInstallAll}">${icons.download}<span>${missingCore > 0 ? `Install missing (${missingCore})` : 'All runtimes verified'}</span></button>
        </div>
      </section>
      ${renderScanPanel()}
      ${listHtml}
    </div>`
}

function drawRuntimeProgress(): void {
  for (const pkg of packages) {
    const slot = el('progress-' + pkg.id)
    const badge = el('badge-' + pkg.id)
    const dot = el('rt-dot-' + pkg.id)
    if (!slot || !badge) continue

    const update = runtimeProgress
    if (runtimeBusy && update?.id === pkg.id) {
      slot.hidden = false
      badge.dataset.status = 'Downloading'
      badge.innerHTML = renderRuntimeBadgeHtml('Downloading', pkg)
      if (dot) dot.className = 'dot live'

      const labelEl = el('progress-label-' + pkg.id)
      const pctEl = el('progress-pct-' + pkg.id)
      const track = el('progress-track-' + pkg.id)
      const fill = el('progress-fill-' + pkg.id)

      const sizeText = update.total
        ? `${formatBytes(update.bytes)} / ${formatBytes(update.total)}`
        : update.bytes > 0
          ? formatBytes(update.bytes)
          : ''
      if (labelEl) labelEl.textContent = sizeText ? `${update.message} · ${sizeText}` : update.message

      const hasTotal = update.total != null && update.total > 0
      const pct = hasTotal ? Math.min(100, Math.round((Math.min(update.bytes, update.total!) / update.total!) * 100)) : null
      if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
      if (track && fill) {
        track.classList.toggle('indeterminate', !hasTotal)
        fill.style.width = pct != null ? `${pct}%` : '34%'
      }
    } else {
      slot.hidden = true
      badge.dataset.status = pkg.status
      badge.innerHTML = renderRuntimeBadgeHtml(pkg.status, pkg)
      if (dot) dot.className = 'dot ' + runtimeDotClass(pkg.status, pkg)
    }
  }
}

/* ============================================================================
 * CONSOLE VIEW
 * ============================================================================ */

function filteredLogs(): StoredLogLine[] {
  if (logFilter === 'all') return logLines
  return logLines.filter(line => line.category === logFilter)
}

function logFilterCounts(): { all: number; game: number; shaders: number } {
  let game = 0
  let shaders = 0
  for (const line of logLines) {
    if (line.category === 'shaders') shaders++
    else game++
  }
  return { all: logLines.length, game, shaders }
}

function formatPlainLog(line: StoredLogLine): string {
  return `[${line.timestamp}] [${line.source}] ${line.text}\n`
}

function createLogRowElement(line: StoredLogLine): HTMLDivElement {
  const row = document.createElement('div')
  row.className = 'log-row'
  row.dataset.source = line.source

  const time = document.createElement('span')
  time.className = 'log-time'
  time.textContent = line.timestamp

  const src = document.createElement('span')
  src.className = 'log-src'
  src.textContent = line.source === 'stdout' ? 'OUT' : line.source === 'stderr' ? 'ERR' : 'SYS'

  const msg = document.createElement('span')
  msg.className = 'log-msg'
  msg.textContent = line.text

  row.append(time, src, msg)
  return row
}

function updateConsoleFilterCounts(): void {
  const counts = logFilterCounts()
  const cAll = el('log-count-all')
  const cGame = el('log-count-game')
  const cShaders = el('log-count-shaders')
  if (cAll) cAll.textContent = String(counts.all)
  if (cGame) cGame.textContent = String(counts.game)
  if (cShaders) cShaders.textContent = String(counts.shaders)
  if (tab === 'Console') {
    const meta = el('topbar-meta')
    if (meta) meta.textContent = getTopbarSubtitle()
  }
}

function renderConsole(): string {
  const counts = logFilterCounts()
  return `
    <div class="console-shell">
      <div class="console-toolbar">
        <div class="pill-bar" role="group" aria-label="Console output filter">
          <button type="button" class="filter-pill" data-log-filter="all" aria-pressed="${logFilter === 'all'}">
            <span>All</span><span class="filter-pill-count" id="log-count-all">${counts.all}</span>
          </button>
          <button type="button" class="filter-pill" data-log-filter="game" aria-pressed="${logFilter === 'game'}">
            <span>Game</span><span class="filter-pill-count" id="log-count-game">${counts.game}</span>
          </button>
          <button type="button" class="filter-pill" data-log-filter="shaders" aria-pressed="${logFilter === 'shaders'}">
            <span>Shaders</span><span class="filter-pill-count" id="log-count-shaders">${counts.shaders}</span>
          </button>
        </div>
        <div class="console-actions">
          <button type="button" class="filter-pill" id="toggle-autoscroll" data-action="toggle-autoscroll" aria-pressed="${autoScroll}">
            <span>Auto-scroll</span>
          </button>
          <button type="button" class="btn sm" id="copy-logs-btn" data-action="copy-logs">${icons.copy}<span>Copy</span></button>
          <button type="button" class="btn sm" data-action="clear-logs">Clear</button>
          <button type="button" class="btn sm" data-action="open-logs">${icons.folder}<span>Open Logs Folder</span></button>
        </div>
      </div>
      <div class="console-surface">
        <div class="console-output" id="log-console" role="log" aria-label="Process output" tabindex="0"></div>
        <button type="button" class="btn sm primary jump-latest" id="jump-latest" data-action="jump-latest" hidden>Jump to latest</button>
      </div>
    </div>`
}

function appendConsoleLines(lines: StoredLogLine[], reset = false): void {
  const output = el('log-console')
  if (!output) return

  const matching = logFilter === 'all' ? lines : lines.filter(l => l.category === logFilter)

  if (reset) {
    output.replaceChildren()
    if (!matching.length) {
      output.innerHTML = `<div class="console-empty">No ${logFilter === 'all' ? '' : logFilter + ' '}output yet. Launch the game or prepare shaders to stream live logs.</div>`
      return
    }
  } else {
    if (!matching.length) return
    const empty = output.querySelector('.console-empty')
    if (empty) empty.remove()
  }

  const fragment = document.createDocumentFragment()
  for (const line of matching) fragment.append(createLogRowElement(line))
  output.append(fragment)

  while (output.childElementCount > MAX_LOG_LINES) {
    output.firstElementChild?.remove()
  }

  if (autoScroll) {
    output.scrollTop = output.scrollHeight
    const jump = el('jump-latest')
    if (jump) jump.hidden = true
  }
}

/* ============================================================================
 * PALETTE STUDIO (Slide-over Drawer)
 * ============================================================================ */

function setPaletteOpen(next: boolean): void {
  paletteOpen = next
  const drawer = el('palette-drawer')
  const backdrop = el('drawer-backdrop')
  const trigger = el('palette-trigger')
  if (drawer) {
    drawer.classList.toggle('open', next)
    drawer.setAttribute('aria-hidden', String(!next))
  }
  if (backdrop) backdrop.classList.toggle('open', next)
  if (trigger) trigger.setAttribute('aria-expanded', String(next))

  if (next) {
    drawPaletteDrawer()
    window.setTimeout(() => {
      drawer?.querySelector<HTMLElement>('button, input')?.focus()
    }, 50)
  } else {
    trigger?.focus()
  }
}

function drawPaletteDrawer(): void {
  const body = el('palette-drawer-body')
  const resetBtn = el<HTMLButtonElement>('palette-reset-btn')
  if (!body) return

  const activePreset = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const resolved = resolveEffectiveTokens(config.theme)

  const presetsHtml = PALETTE_PRESETS.map(preset => {
    const isPressed = preset.id === activePreset && !custom
    return `
      <button type="button" class="preset-card" data-preset="${preset.id}" aria-pressed="${isPressed}">
        <span class="preset-card-left">
          <span class="preset-chip" aria-hidden="true">
            <span style="background:${preset.tokens.bg}"></span>
            <span style="background:${preset.tokens.surface}"></span>
            <span style="background:${preset.tokens.accent}"></span>
          </span>
          <span>
            <span class="preset-name">${esc(preset.name)}</span><br>
            <span class="preset-tagline">${esc(preset.tagline)}</span>
          </span>
        </span>
        <span class="preset-check">${icons.check}</span>
      </button>`
  }).join('')

  const coreHtml = CORE_TOKEN_KEYS.map(key => {
    const meta = THEME_TOKENS.find(t => t.key === key)!
    const val = resolved[key]
    return `
      <div class="swatch-field">
        <span class="swatch-field-label">${esc(meta.label)}</span>
        <div class="swatch-input-row">
          <input type="color" class="swatch-picker" data-swatch-picker="${key}" value="${val}" aria-label="${esc(meta.label)} color picker">
          <input type="text" class="swatch-hex" data-swatch-hex="${key}" value="${val}" maxlength="7" spellcheck="false" aria-label="${esc(meta.label)} hex">
        </div>
      </div>`
  }).join('')

  const allTokensHtml = THEME_TOKENS.map(meta => {
    const val = resolved[meta.key]
    return `
      <div class="token-row">
        <span class="token-row-label" title="--${meta.key}">${esc(meta.label)}</span>
        <input type="color" class="swatch-picker" data-swatch-picker="${meta.key}" value="${val}" aria-label="${esc(meta.label)} picker">
        <input type="text" class="swatch-hex" data-swatch-hex="${meta.key}" value="${val}" maxlength="7" spellcheck="false" aria-label="${esc(meta.label)} hex">
      </div>`
  }).join('')

  body.innerHTML = `
    <div>
      <div class="drawer-section-label">Color Presets</div>
      <div class="preset-list">${presetsHtml}</div>
    </div>
    <div>
      <div class="drawer-section-label">Quick Swatches</div>
      <div class="swatch-grid">${coreHtml}</div>
    </div>
    <details class="tokens-disclosure" id="palette-tokens-disclosure"${tokensOpen ? ' open' : ''}>
      <summary>
        <span>All 14 CSS Tokens</span>
        <span class="chevron">${icons.chevron}</span>
      </summary>
      <div class="token-list">${allTokensHtml}</div>
    </details>`

  if (resetBtn) {
    resetBtn.textContent = custom ? 'Reset Overrides' : 'Reset Default'
    resetBtn.disabled = !custom && activePreset === 'subbox'
  }
}

function applyTokenColorChange(tokenKey: string, hexValue: string, fromCoreAccent = false): void {
  const normalized = normalizeHex(hexValue)
  if (!isValidHex(normalized)) return

  if (detectActivePreset(config.theme) === 'ink') {
    const inkTokens = getPreset('ink').tokens
    config.theme.colors = { ...inkTokens, ...config.theme.colors }
  }

  config.theme.colors[tokenKey] = normalized

  if (fromCoreAccent && tokenKey === 'accent') {
    const autoInk = contrastInkForHex(normalized)
    config.theme.colors['accent-fg'] = autoInk
    for (const input of document.querySelectorAll<HTMLInputElement>(
      `[data-swatch-picker="accent-fg"], [data-swatch-hex="accent-fg"]`,
    )) {
      input.value = autoInk
      input.removeAttribute('aria-invalid')
    }
  }

  for (const input of document.querySelectorAll<HTMLInputElement>(
    `[data-swatch-picker="${CSS.escape(tokenKey)}"], [data-swatch-hex="${CSS.escape(tokenKey)}"]`,
  )) {
    if (document.activeElement !== input) input.value = normalized
    input.removeAttribute('aria-invalid')
  }

  applyThemeToDocument(config.theme)
  updatePaletteTrigger()

  const activePreset = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  for (const btn of document.querySelectorAll<HTMLButtonElement>('.preset-card[data-preset]')) {
    btn.setAttribute('aria-pressed', String(btn.dataset.preset === activePreset && !custom))
  }
  const resetBtn = el<HTMLButtonElement>('palette-reset-btn')
  if (resetBtn) {
    resetBtn.textContent = custom ? 'Reset Overrides' : 'Reset Default'
    resetBtn.disabled = !custom && activePreset === 'subbox'
  }

  scheduleColorSave()
}

/* ============================================================================
 * Mods
 * ============================================================================ */

function renderModRow(mod: ModRow, enabledCount: number, locked: boolean): string {
  const name = esc(mod.name)
  const lock = locked ? 'disabled' : ''
  const position = mod.position ?? 0
  const detail = mod.enabled ? `Loads ${position} of ${enabledCount}` : 'Disabled · not loaded'
  const order = mod.enabled
    ? `<button type="button" class="btn sm icon-only ghost" data-mod-move="${name}" data-mod-position="${position - 1}"
         title="Load earlier" aria-label="Load ${name} earlier" ${locked || position <= 1 ? 'disabled' : ''}>${icons.chevronUp}</button>
       <button type="button" class="btn sm icon-only ghost" data-mod-move="${name}" data-mod-position="${position + 1}"
         title="Load later" aria-label="Load ${name} later" ${locked || position >= enabledCount ? 'disabled' : ''}>${icons.chevron}</button>`
    : ''

  return `
    <article class="runtime-row">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${mod.enabled ? 'ok' : 'hollow'}"></span>
          <h2 class="runtime-title" title="${esc(mod.path)}">${name}</h2>
          <span class="runtime-folder-tag">${esc(mod.kind.toUpperCase())}</span>
        </div>
        <p class="runtime-detail">${detail} · ${formatBytes(mod.size)}</p>
      </div>
      <div class="runtime-actions">
        ${order}
        <button type="button" class="btn sm ghost" data-mod-remove="${name}" ${lock}>Remove</button>
        <label class="switch">
          <input type="checkbox" data-mod-toggle="${name}" aria-label="Enable ${name}" ${mod.enabled ? 'checked' : ''} ${lock}>
          <span class="switch-track"></span>
        </label>
      </div>
    </article>`
}

function renderModsCallout(title: string, text: string, actions = ''): string {
  return `
    <div class="callout" role="note">
      <div class="callout-body">
        <span class="callout-icon">${icons.info}</span>
        <p class="callout-text"><strong>${title}</strong> ${text}</p>
      </div>
      ${actions ? `<div class="callout-actions">${actions}</div>` : ''}
    </div>`
}

function renderMods(): string {
  const list = modList
  const locked = modsBusy || !list || !!list.gameFolder
  const enabledCount = list ? list.mods.filter(mod => mod.enabled).length : 0
  const off = !!list && (list.allOff || list.envOff)

  let summary = modsError ? 'Mods unavailable' : 'Reading the mods folder…'
  if (list) {
    if (off) summary = 'All mods are off'
    else if (list.mods.length === 0) summary = 'No mods installed'
    else summary = `${enabledCount} of ${list.mods.length} enabled`
  }

  let rows = `<div class="empty-state">${esc(modsError ?? 'Reading the mods folder…')}</div>`
  if (list) {
    rows = list.mods.length
      ? list.mods.map(mod => renderModRow(mod, enabledCount, locked)).join('')
      : '<div class="empty-state">No mods yet. Use “Add mod…” to copy a .dll or .asi file into the mods folder.</div>'
  }

  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Mods</span>
            <span class="readiness-pill"><span class="dot ${list && !off ? 'ok' : 'warn'}"></span><span>${summary}</span></span>
          </div>
          ${list ? `<div class="runtimes-dir"><span class="runtimes-dir-text" title="${esc(list.dir)}">${esc(list.dir)}</span></div>` : ''}
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm primary" data-action="mods-add" ${locked ? 'disabled' : ''}>${icons.upload}<span>Add mod…</span></button>
          <button type="button" class="btn sm" data-action="mods-folder" ${list ? '' : 'disabled'}>${icons.folder}<span>Open folder</span></button>
          <button type="button" class="btn sm" data-action="mods-refresh">${icons.refresh}<span>Refresh</span></button>
          <button type="button" class="btn sm" data-action="${list?.allOff ? 'mods-all-on' : 'mods-all-off'}" ${locked ? 'disabled' : ''}>${list?.allOff ? 'Turn mods back on' : 'Turn all mods off'}</button>
        </div>
      </section>
      ${renderModsCallout(
        'Mods are native code with full access to your PC.',
        'Only install mods from sources you trust. Changes apply the next time the game starts.',
      )}
      ${list?.envOff ? renderModsCallout('LARP_NO_MODS=1 is set.', 'No mod loads until you remove that environment variable and restart the launcher.') : ''}
      ${list?.gameFolder ? renderModsCallout('Read only.', 'The runtime executable is inside the game folder, where Sub-Box never writes. Move it out of the game folder to manage mods here.') : ''}
      ${modReplace ? renderModsCallout(
        `${esc(baseName(modReplace))} is already installed.`,
        'Replace it? The old copy is moved to mods\\removed.',
        `<button type="button" class="btn sm primary" data-action="mods-replace" ${locked ? 'disabled' : ''}>Replace</button>
         <button type="button" class="btn sm ghost" data-action="mods-replace-cancel">Cancel</button>`,
      ) : ''}
      <section class="card" aria-label="Installed mods">${rows}</section>
    </div>`
}

async function refreshMods(): Promise<void> {
  const request = ++modsRequest
  try {
    const next = await invoke<ModList>('list_mods', { config })
    if (request !== modsRequest) return
    modList = next
    modsError = undefined
  } catch (error) {
    if (request !== modsRequest) return
    modList = undefined
    modsError = String(error)
  }
  if (tab === 'Mods') renderPane()
}

/** Runs one command that changes the mods folder and shows the list it returns. */
async function changeMods(command: string, args: Record<string, unknown>): Promise<boolean> {
  if (modsBusy) return false
  modsBusy = true
  const request = ++modsRequest
  let changed = false
  try {
    const next = await invoke<ModList>(command, { config, ...args })
    changed = true
    if (request === modsRequest) {
      modList = next
      modsError = undefined
    }
  } catch (error) {
    setNotice(error, true)
  }
  modsBusy = false
  // After a failure, read the folder again so the switches show what is on disk.
  if (!changed) await refreshMods()
  if (tab === 'Mods') renderPane()
  return changed
}

async function addMod(source: string, overwrite: boolean): Promise<void> {
  modReplace = undefined
  if (await changeMods('add_mod', { source, overwrite })) {
    setNotice(`Added ${baseName(source)}. It loads the next time the game starts.`)
  }
}

async function pickMod(): Promise<void> {
  const chosen = await open({
    title: 'Add a mod (only from a source you trust)',
    directory: false,
    multiple: false,
    filters: [{ name: 'Mods', extensions: ['dll', 'asi'] }],
  })
  if (typeof chosen !== 'string') return
  const name = baseName(chosen).toLowerCase()
  if (modList?.mods.some(mod => mod.name.toLowerCase() === name)) {
    modReplace = chosen
    renderPane()
    return
  }
  await addMod(chosen, false)
}

/* ============================================================================
 * Builds & Versions (local runtime build registry)
 * ============================================================================ */

function formatBuildTime(secs: number): string {
  if (!secs) return '—'
  return new Date(secs * 1000).toLocaleString([], {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
}

function renderBuildIntegrity(build: BuildView): string {
  if (build.integrity === 'verified') return '<span class="runtime-tag setup-tag-ok">SHA-256 verified</span>'
  if (build.integrity === 'changed') return '<span class="runtime-tag setup-tag-bad">Executable changed</span>'
  return '<span class="runtime-tag setup-tag-bad">Executable missing</span>'
}

function renderBuildRow(build: BuildView): string {
  const busy = buildsBusy || isBusyProcess() || runtimeBusy
  const dot = build.integrity === 'verified' ? 'ok' : 'warn'
  const snapshot = buildSnapshots[build.id]
  const tags = [
    build.active ? '<span class="runtime-tag setup-tag-ok">Active</span>' : '',
    build.previous ? '<span class="runtime-tag">Previous · rollback</span>' : '',
    `<span class="runtime-tag">${esc(build.source === 'zip' ? 'ZIP archive' : 'Folder')}</span>`,
    build.managed ? '<span class="runtime-tag">Managed copy</span>' : '',
    snapshot ? '<span class="runtime-tag setup-tag-ok">Config snapshot</span>' : '',
    renderBuildIntegrity(build),
  ]
    .filter(Boolean)
    .join('')
  const archiveLine = build.archiveSha256
    ? `Archive SHA-256 <code title="${esc(build.archiveSha256)}">${esc(build.archiveSha256.slice(0, 16))}…</code> · `
    : ''
  const canActivate = !build.active && build.integrity === 'verified' && !busy
  const canForget = !build.active && !build.previous && !busy
  return `
    <article class="runtime-row">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${dot}"></span>
          <h2 class="runtime-title" title="${esc(build.exePath)}">${esc(build.name)}</h2>
          ${tags}
        </div>
        <p class="runtime-detail">${esc(build.exePath)}</p>
        <p class="runtime-files-note">Executable SHA-256 <code title="${esc(build.exeSha256)}">${esc(build.exeSha256.slice(0, 16))}…</code> · ${archiveLine}Imported ${esc(formatBuildTime(build.importedAt))}</p>
        <p class="runtime-files-note">${snapshot ? `Config snapshot ${esc(formatBuildTime(snapshot.capturedAt))} · ${snapshot.settingsCount} settings.ini override(s) saved` : 'No configuration snapshot saved for this build yet.'}</p>
      </div>
      <div class="runtime-actions">
        ${
          build.active
            ? ''
            : `<button type="button" class="btn sm primary" data-action="builds-activate" data-build-id="${esc(build.id)}"${canActivate ? '' : ' disabled'}>${icons.check}<span>Activate</span></button>`
        }
        <button type="button" class="btn sm" data-action="builds-snapshot-save" data-build-id="${esc(build.id)}"${busy ? ' disabled' : ''} title="Snapshot the current launcher launch options and settings.ini overrides for this build">Save config</button>
        ${
          snapshot
            ? `<button type="button" class="btn sm" data-action="builds-snapshot-restore" data-build-id="${esc(build.id)}"${busy ? ' disabled' : ''} title="Restore this build's saved launch options and settings.ini overrides">Load config</button>`
            : ''
        }
        <button type="button" class="btn sm ghost" data-action="builds-forget" data-build-id="${esc(build.id)}"${canForget ? '' : ' disabled'} title="Remove the registration only; files are never deleted">Forget</button>
      </div>
    </article>`
}

function renderBuilds(): string {
  const state = buildState
  const busy = buildsBusy || isBusyProcess() || runtimeBusy
  const active = state?.builds.find(build => build.active)
  const previous = state?.builds.find(build => build.previous)
  const rows = state
    ? state.builds.length
      ? state.builds.map(renderBuildRow).join('')
      : '<div class="empty-state">No builds registered yet. Import a Subzki runtime ZIP or add a local build folder to get started.</div>'
    : `<div class="empty-state">${buildsError ? esc(buildsError) : 'Reading the build registry…'}</div>`
  const history = state?.history.length
    ? state.history
        .slice(-8)
        .reverse()
        .map(
          entry => `<article class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ${entry.action === 'rollback' ? 'warn' : 'ok'}"></span>
                <h2 class="runtime-title">${esc(entry.name)}</h2>
                <span class="runtime-tag">${esc(entry.action)}</span>
              </div>
              <p class="runtime-detail">${esc(entry.detail)}</p>
            </div>
            <span class="path-state-inline">${esc(formatBuildTime(entry.at))}</span>
          </article>`,
        )
        .join('')
    : '<div class="empty-state">No build changes recorded yet.</div>'

  const summary = active
    ? `${active.name}${active.integrity === 'verified' ? '' : ` · ${active.integrity}`}`
    : state?.configuredExe
      ? 'Runtime not registered'
      : 'No runtime selected'

  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Builds &amp; versions</span>
            <span class="readiness-pill"><span class="dot ${active && active.integrity === 'verified' ? 'ok' : 'warn'}"></span><span>${esc(summary)}</span></span>
          </div>
          <div class="runtimes-dir"><span class="runtimes-dir-text" title="${esc(state?.buildsDir ?? '')}">${state?.buildsDir ? `Managed builds folder: ${esc(state.buildsDir)}` : 'ZIP builds are extracted into the Sub-Box profile builds folder.'}</span></div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm primary" data-action="builds-import-zip"${busy ? ' disabled' : ''}>${icons.upload}<span>Import build ZIP…</span></button>
          <button type="button" class="btn sm" data-action="builds-import-folder"${busy ? ' disabled' : ''}>${icons.folder}<span>Add build folder…</span></button>
          <button type="button" class="btn sm" data-action="builds-refresh"${buildsBusy ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
        </div>
      </section>
      ${renderModsCallout(
        'Switching builds never duplicates game assets.',
        'Only the runtime executable changes. The game folder, saves, settings.ini, shader cache and mods keep their configured locations, so every build shares them. Activating re-checks the executable SHA-256 first.',
        active && previous
          ? `<button type="button" class="btn sm" data-action="builds-rollback"${busy || previous.integrity !== 'verified' ? ' disabled' : ''} title="${esc(previous.exePath)}">Rollback to ${esc(previous.name)}</button>`
          : '',
      )}
      ${buildsError && state ? renderModsCallout('Build action failed.', esc(buildsError)) : ''}
      <section class="card" aria-label="Registered builds">${rows}</section>
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top"><span class="card-title">Version history</span></div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">Imports, activations, rollbacks and removed registrations.</span></div>
        </div>
      </section>
      <section class="card" aria-label="Build history">${history}</section>
    </div>`
}

async function refreshBuilds(rerender = true): Promise<void> {
  const request = ++buildsRequest
  try {
    const next = await invoke<BuildState>('list_builds', { config })
    if (request !== buildsRequest) return
    buildState = next
    buildsError = undefined
  } catch (error) {
    if (request !== buildsRequest) return
    buildsError = String(error)
  }
  if (tab === 'Builds' && rerender) renderPane()
  else if (tab === 'Play') {
    updateFactsBar()
    updateChrome()
  }
}

async function refreshBuildSnapshots(rerender = true): Promise<void> {
  try {
    const list = await invoke<BuildSnapshotInfo[]>('list_build_snapshots')
    const map: Record<string, BuildSnapshotInfo> = {}
    for (const info of list) map[info.buildId] = info
    buildSnapshots = map
  } catch {
    // Keep the previously shown snapshot metadata; capture/restore report errors directly.
  }
  if (rerender && tab === 'Builds') renderPane()
}

async function afterBuildSwitch(notice: string): Promise<void> {
  setNotice(notice)
  // The runtime folder changed: drop cached runtime/mod state and re-verify.
  packages = []
  runtimesChecked = false
  runtimeRequest++
  modList = undefined
  modsError = undefined
  modsRequest++
  await refreshReady()
  void refreshRuntimes(false)
  if (tab === 'Mods') void refreshMods()
  if (tab === 'Builds') renderPane()
  else updateChrome()
}

/* ============================================================================
 * Shader & cache management (brief section 07)
 * ============================================================================ */

function cacheReadinessDot(readiness: string): string {
  return readiness === 'ready' ? 'ok' : readiness === 'missing' ? 'hollow' : 'warn'
}

function cacheReadinessLabel(readiness: string): string {
  if (readiness === 'ready') return 'Warm manifest ready'
  if (readiness === 'interrupted') return 'Interrupted preparation detected'
  if (readiness === 'partial') return 'Partial / rebuild needed'
  return 'No cache yet'
}

function cacheManifestTag(state: string): string {
  if (state === 'ok') return '<span class="runtime-tag setup-tag-ok">valid · BLAKE3 ok</span>'
  if (state === 'empty') return '<span class="runtime-tag setup-tag-warn">valid · empty</span>'
  if (state === 'legacy-v1') return '<span class="runtime-tag">legacy v1 · untouched</span>'
  return `<span class="runtime-tag setup-tag-bad">${esc(state)}</span>`
}

function renderCacheCategoryRow(cat: CacheCategory, busy: boolean): string {
  const selected = cacheSelected.includes(cat.id)
  const selectable = cat.clearable && cat.exists && !busy
  return `
    <article class="runtime-row cache-cat-row${selected ? ' is-selected' : ''}">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <input type="checkbox" class="cache-cat-check" data-cache-toggle="${esc(cat.id)}"${selected ? ' checked' : ''}${selectable ? '' : ' disabled'} aria-label="Select ${esc(cat.label)} for clearing">
          <span class="dot ${cat.files > 0 ? 'ok' : 'hollow'}"></span>
          <h2 class="runtime-title">${esc(cat.label)}</h2>
          <span class="runtime-tag">${esc(cat.id)}</span>
          <span class="runtime-folder-tag">${formatBytes(cat.sizeBytes)} · ${cat.files.toLocaleString()} file(s)</span>
        </div>
        <p class="runtime-detail">${esc(cat.description)}</p>
        <p class="runtime-files-note">${esc(cat.detail)}${cat.paths.length ? ` · ${esc(cat.paths[0])}${cat.paths.length > 1 ? ` (+${cat.paths.length - 1} more)` : ''}` : ''}</p>
        <p class="runtime-files-note">Newest ${cat.newest ? esc(formatBuildTime(cat.newest)) : '—'} · Oldest ${cat.oldest ? esc(formatBuildTime(cat.oldest)) : '—'}${cat.clearable ? ' · selectable for clearing' : ' · never cleared by Sub-Box'}</p>
      </div>
    </article>`
}

function renderCache(): string {
  const inv = cacheInventory
  if (!inv) {
    return `<div class="runtimes-stack"><section class="card"><div class="empty-state">${cacheError ? esc(cacheError) : 'Scanning shader and pipeline cache…'}</div></section></div>`
  }
  const busy = cacheBusy || isBusyProcess() || runtimeBusy
  const selected = inv.categories.filter(cat => cacheSelected.includes(cat.id))
  const selectedBytes = selected.reduce((sum, cat) => sum + cat.sizeBytes, 0)
  const selectedFiles = selected.reduce((sum, cat) => sum + cat.files, 0)
  const id = inv.identity
  const assoc = inv.association
  const assocLabel =
    inv.associationStatus === 'match'
      ? 'Associated with active runtime'
      : inv.associationStatus === 'mismatch'
        ? 'Stamped with another runtime configuration'
        : inv.associationStatus === 'none'
          ? 'Not stamped yet'
          : 'Identity unavailable'
  const assocTagClass = inv.associationStatus === 'match' ? 'setup-tag-ok' : inv.associationStatus === 'none' ? '' : 'setup-tag-warn'

  const categoryRows = inv.categories.length
    ? inv.categories.map(cat => renderCacheCategoryRow(cat, busy)).join('')
    : '<div class="empty-state">No cache directories or files found yet. Run Prepare Shaders to create them.</div>'

  const manifestRows = [...inv.manifests, ...inv.legacyManifests]
  const manifestHtml = manifestRows.length
    ? manifestRows
        .map(
          m => `<article class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ${m.state === 'ok' ? 'ok' : m.state === 'empty' || m.state === 'legacy-v1' ? 'warn' : 'danger'}"></span>
                <h2 class="runtime-title" title="${esc(m.path)}">${esc(m.fileName)}</h2>
                ${cacheManifestTag(m.state)}
                <span class="runtime-folder-tag">${formatBytes(m.sizeBytes)}${m.entries != null ? ` · ${m.entries.toLocaleString()} record(s)` : ''}</span>
              </div>
              <p class="runtime-files-note">Modified ${m.modified ? esc(formatBuildTime(m.modified)) : '—'}${m.state === 'legacy-v1' ? ' · legacy v1 manifests are left untouched by the runtime' : ' · header identity, sorted records and BLAKE3 digest verified'}</p>
            </div>
          </article>`,
        )
        .join('')
    : '<div class="empty-state">No warm manifest files found. The runtime rebuilds them from pipeline descriptions when Prepare Shaders runs.</div>'

  const indexHtml = inv.pipelineIndex.length
    ? inv.pipelineIndex
        .map(
          f => `<article class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ${f.tagOk === false ? 'danger' : f.tagOk === true ? 'ok' : 'hollow'}"></span>
                <h2 class="runtime-title" title="${esc(f.path)}">${esc(f.fileName)}</h2>
                <span class="runtime-tag">${f.tagOk == null ? 'text list' : f.tagOk ? 'header tag ok' : 'bad header tag'}</span>
                <span class="runtime-folder-tag">${formatBytes(f.sizeBytes)}</span>
              </div>
              <p class="runtime-files-note">Modified ${f.modified ? esc(formatBuildTime(f.modified)) : '—'} · ${f.tagOk == null ? 'deep structure not parsed' : 'header tag checked; deep structure not parsed'}</p>
            </div>
          </article>`,
        )
        .join('')
    : '<div class="empty-state">No pipeline list files found.</div>'

  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Shaders &amp; cache</span>
            <span class="readiness-pill"><span class="dot ${cacheReadinessDot(inv.readiness)}"></span><span>${esc(cacheReadinessLabel(inv.readiness))}</span></span>
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text" title="${esc(inv.cacheDir || 'Not configured')}">${inv.cacheDir ? `${esc(inv.cacheDir)} · ${formatBytes(inv.totalSizeBytes)} · ${inv.totalFiles.toLocaleString()} file(s)` : 'Shader Cache Directory not set (Settings → Game &amp; Paths)'}</span>
            ${inv.cacheDir ? `<button type="button" class="btn sm icon-only ghost" data-action="cache-copy-dir" title="Copy cache directory path" aria-label="Copy cache directory path">${icons.copy}</button>` : ''}
          </div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="cache-refresh"${cacheBusy ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
          <button type="button" class="btn sm" data-action="cache-open-folder"${inv.cacheDirExists ? '' : ' disabled'}>${icons.folder}<span>Open folder</span></button>
          <button type="button" class="btn sm primary" data-process="shaders" title="Run the existing Prepare Shaders preparation (prepares shaders, pipeline blobs and the warm manifest)">${icons.shaders}<span>Prepare Shaders</span></button>
        </div>
      </section>

      ${renderModsCallout('Cache readiness', esc(inv.readinessDetail))}
      ${inv.warnings.length ? `<div class="callout cache-warnings" role="note"><div class="callout-body"><span class="callout-icon">${icons.info}</span><div class="callout-text"><strong>Runtime identity &amp; cache warnings</strong><ul class="cache-warn-list">${inv.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul></div></div></div>` : ''}
      ${cacheError ? renderModsCallout('Cache action failed.', esc(cacheError)) : ''}

      <section class="card" aria-label="Runtime cache identity">
        <div class="cache-identity-grid">
          <div class="cache-identity-cell">
            <span class="cache-identity-label">Active runtime build</span>
            <span class="cache-identity-value">${id.runtimePresent ? esc(id.buildName ?? id.runtimeExe) : 'Runtime executable missing'}</span>
            <small>${id.runtimePresent ? `SHA-256 ${esc(id.exeSha256?.slice(0, 24) ?? 'unreadable')}…${id.buildId ? ` · build ${esc(id.buildId)}` : ' · not in build registry'}` : esc(id.runtimeExe)}</small>
          </div>
          <div class="cache-identity-cell">
            <span class="cache-identity-label">Launcher cache fingerprint</span>
            <span class="cache-identity-value" title="${esc(id.launcherFingerprint ?? '')}">${id.launcherFingerprint ? `${esc(id.launcherFingerprint.slice(0, 24))}…` : 'unavailable'}</span>
            <small>shader-replace ${id.shaderReplaceFingerprint ? `sha256 ${esc(id.shaderReplaceFingerprint.slice(0, 12))}…` : 'not found'} · D3D12Core ${id.d3d12coreSha256 ? `${esc(id.d3d12coreSha256.slice(0, 12))}…` : 'not found in runtime folder'}</small>
          </div>
          <div class="cache-identity-cell">
            <span class="cache-identity-label">Cache association</span>
            <span class="cache-identity-value"><span class="runtime-tag ${assocTagClass}">${esc(assocLabel)}</span></span>
            <small>${assoc ? `Last stamped ${esc(formatBuildTime(assoc.stampedAt))} for ${esc(assoc.buildName ?? assoc.runtimeExe)} (${esc(assoc.exeSha256.slice(0, 12))}…)` : 'Stamped when Play or Prepare Shaders next starts.'}</small>
          </div>
        </div>
        <p class="runtime-files-note cache-fingerprint-note">${esc(id.fingerprintNote)}</p>
      </section>

      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Cache categories</span>
            <span class="readiness-pill"><span class="dot ${selected.length ? 'warn' : 'hollow'}"></span><span>${selected.length} selected · ${formatBytes(selectedBytes)} · ${selectedFiles.toLocaleString()} file(s)</span></span>
          </div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">Selecting categories only selects them; nothing is deleted until you confirm. Unselected categories and unmanaged files are preserved.</span></div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="cache-select-clearable"${busy ? ' disabled' : ''}>Select clearable</button>
          <button type="button" class="btn sm ghost" data-action="cache-select-none"${!cacheSelected.length || busy ? ' disabled' : ''}>Clear selection</button>
          <button type="button" class="btn sm primary" data-action="cache-clear-prompt"${!selected.length || busy ? ' disabled' : ''}>Clear selected…</button>
        </div>
      </section>
      ${
        cacheConfirm && selected.length
          ? `<div class="callout cache-confirm" role="note">
              <div class="callout-body">
                <span class="callout-icon">${icons.info}</span>
                <p class="callout-text"><strong>Clear ${selected.length} selected cache category(ies)?</strong> This removes ${selectedFiles.toLocaleString()} file(s) (${formatBytes(selectedBytes)}) from ${esc(selected.map(cat => cat.label).join(', '))} under <code>${esc(inv.cacheDir)}</code>. Unselected categories, ${inv.associationStatus === 'mismatch' ? 'other-build stamps, ' : ''}and unmanaged files stay; existing compatible caches are kept unless selected. This cannot be undone.</p>
              </div>
              <div class="callout-actions">
                <button type="button" class="btn sm" data-action="cache-clear-cancel"${cacheBusy ? ' disabled' : ''}>Cancel</button>
                <button type="button" class="btn sm primary" data-action="cache-clear-confirm"${cacheBusy ? ' disabled' : ''}>Confirm clear</button>
              </div>
            </div>`
          : ''
      }
      <section class="card" aria-label="Cache categories">${categoryRows}</section>

      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top"><span class="card-title">Warm manifests</span><span class="readiness-pill"><span class="dot ${inv.manifests.some(m => m.state === 'ok') ? 'ok' : 'warn'}"></span><span>${inv.manifests.filter(m => m.state === 'ok').length} valid v2 · ${inv.legacyManifests.length} legacy</span></span></div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">warm-manifest-v2-&lt;identity&gt;.bin beside pipeline blobs; damaged or missing manifests are rebuilt by the runtime, leftover .tmp files indicate an interrupted write/preparation.</span></div>
        </div>
      </section>
      <section class="card" aria-label="Warm manifests">${manifestHtml}</section>

      ${renderCacheCompatCard()}

      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top"><span class="card-title">Pipeline lists</span></div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">Derived pipeline creation/quad/drawn lists used for preload and quad variants.</span></div>
        </div>
      </section>
      <section class="card" aria-label="Pipeline lists">${indexHtml}</section>

      ${
        inv.tempFiles.length
          ? `<section class="runtimes-header-bar"><div class="runtimes-summary"><div class="runtimes-summary-top"><span class="card-title">Leftover temporary files</span><span class="readiness-pill"><span class="dot warn"></span><span>${inv.tempFiles.length} shown</span></span></div><div class="runtimes-dir"><span class="runtimes-dir-text">Markers of interrupted preparation or cache writes. Re-run Prepare Shaders; clear the owning category only if you want them removed.</span></div></div></section>
            <section class="card" aria-label="Temporary files"><article class="runtime-row"><div class="runtime-info"><p class="runtime-detail">${inv.tempFiles.map(f => `<code>${esc(f)}</code>`).join('<br>')}</p></div></article></section>`
          : ''
      }
    </div>`
}

async function refreshCache(rerender = true): Promise<void> {
  const request = ++cacheRequest
  cacheBusy = true
  if (rerender && tab === 'Cache') renderPane()
  try {
    const next = await invoke<CacheInventory>('cache_status', { config })
    if (request !== cacheRequest) return
    cacheInventory = next
    cacheError = undefined
    cacheSelected = cacheSelected.filter(id => next.categories.some(cat => cat.id === id && cat.clearable && cat.exists))
  } catch (error) {
    if (request !== cacheRequest) return
    cacheError = String(error)
  } finally {
    if (request === cacheRequest) {
      cacheBusy = false
      if (tab === 'Cache') renderPane()
      updateChrome()
    }
  }
}

/* ============================================================================
 * Save checkpoints & backups (brief section 09)
 * ============================================================================ */

function backupKindLabel(kind: string): string {
  switch (kind) {
    case 'manual':
      return 'Manual backup'
    case 'auto-play':
      return 'Auto · before Play'
    case 'auto-build-switch':
      return 'Auto · build switch'
    case 'pre-restore':
      return 'Auto · pre-restore'
    case 'imported':
      return 'Imported profile'
    default:
      return kind
  }
}

function renderSaveBackups(options: { embedded?: boolean } = {}): string {
  const embedded = Boolean(options.embedded)
  const state = backupState
  const busy = backupBusy || isBusyProcess() || runtimeBusy
  const hasLive = Boolean(state?.savesExists && state.currentFiles > 0)
  const warningHtml = [
    ...(state?.warnings ?? []).filter(w => !embedded || !saveStudio?.warnings?.includes(w)),
    ...(backupError ? [`Last backup action failed: ${backupError}`] : []),
  ]
  const checkpoints = state?.checkpoints ?? []
  const checkpointRows = checkpoints.length
    ? checkpoints
        .map(cp => {
          const confirming = backupConfirm === cp.id
          return `
            <article class="runtime-row">
              <div class="runtime-info">
                <div class="runtime-title-line">
                  <span class="dot ${cp.kind === 'imported' ? 'ok' : 'ok'}"></span>
                  <h2 class="runtime-title">${esc(cp.label)}</h2>
                  <span class="runtime-tag ${cp.kind === 'imported' ? 'setup-tag-ok' : ''}">${esc(backupKindLabel(cp.kind))}</span>
                  <span class="runtime-folder-tag">${formatBytes(cp.bytes)} · ${cp.files.toLocaleString()} file(s) · ${cp.slots} slot(s)</span>
                </div>
                <p class="runtime-detail">Created ${esc(formatBuildTime(cp.createdAt))}${cp.note ? ` · ${esc(cp.note)}` : ''}${cp.archiveSha256 ? ` · archive SHA-256 ${esc(cp.archiveSha256.slice(0, 16))}…` : ''}</p>
                <p class="runtime-files-note">id ${esc(cp.id)} · copied from ${esc(cp.dataDir)}</p>
              </div>
              <div class="runtime-actions">
                <button type="button" class="btn sm" data-action="saves-restore-prompt" data-checkpoint-id="${esc(cp.id)}"${busy ? ' disabled' : ''} title="Restore this checkpoint into the live saves folder (current saves are backed up first)">Restore…</button>
              </div>
            </article>
            ${
              confirming
                ? `<div class="callout cache-confirm" role="note">
                    <div class="callout-body">
                      <span class="callout-icon">${icons.info}</span>
                      <p class="callout-text"><strong>Restore "${esc(cp.label)}"?</strong> The ${cp.files.toLocaleString()} file(s) in this checkpoint replace the live saves at <code>${esc(state?.savesDir ?? '')}</code>. Current saves are backed up first (a pre-restore checkpoint and a <code>saves-backup-*</code> folder beside the live saves), so the restore is reversible.</p>
                    </div>
                    <div class="callout-actions">
                      <button type="button" class="btn sm" data-action="saves-restore-cancel"${backupBusy ? ' disabled' : ''}>Cancel</button>
                      <button type="button" class="btn sm primary" data-action="saves-restore-confirm"${backupBusy ? ' disabled' : ''}>Restore now</button>
                    </div>
                  </div>`
                : ''
            }`
        })
        .join('')
    : `<div class="empty-state">${backupState ? 'No checkpoints yet. Back up now, or let the automatic checkpoint run before your next Play or build switch.' : 'Reading save backups…'}</div>`

  const exportRows = state?.exports.length
    ? state.exports
        .map(
          file => `<article class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ok"></span>
                <h2 class="runtime-title" title="${esc(file.path)}">${esc(file.name)}</h2>
                <span class="runtime-folder-tag">${formatBytes(file.sizeBytes)}</span>
              </div>
              <p class="runtime-files-note">${file.modified ? `Exported ${esc(formatBuildTime(file.modified))} · ` : ''}${esc(file.path)}</p>
            </div>
          </article>`,
        )
        .join('')
    : ''

  return `
    <section class="runtimes-header-bar" id="save-backups-section">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">${embedded ? 'Checkpoints &amp; backups' : 'Save checkpoints &amp; backups'}</span>
          <span class="readiness-pill"><span class="dot ${hasLive ? 'ok' : 'warn'}"></span><span>${state ? (hasLive ? `${state.currentFiles} live file(s) · ${state.currentSlots} slot(s)` : 'No live saves found') : 'Reading…'}</span></span>
        </div>
        <div class="runtimes-dir">
          <span class="runtimes-dir-text" title="${esc(state?.savesDir ?? '')}">${state ? (state.savesDir ? `Live saves: ${esc(state.savesDir)} · ${formatBytes(state.currentBytes)}` : 'Data Directory not set') : ''}</span>
        </div>
      </div>
      ${
        embedded
          ? ''
          : `<div class="runtimes-top-actions">
        <input class="input backup-label-input" id="backup-label" data-backup-label="true" placeholder="Label (optional)" value="${esc(backupLabel)}" maxlength="80" aria-label="Checkpoint or export label">
        <button type="button" class="btn sm primary" data-action="saves-backup-create"${busy || !hasLive ? ' disabled' : ''}>${icons.download}<span>Backup now</span></button>
        <button type="button" class="btn sm" data-action="saves-export"${busy || !hasLive ? ' disabled' : ''} title="Export live saves as a .zip save-profile archive">Export profile</button>
        <button type="button" class="btn sm" data-action="saves-import"${busy ? ' disabled' : ''} title="Import a save-profile archive as a new checkpoint">Import profile…</button>
        <button type="button" class="btn sm" data-action="saves-isolation-check"${saveIsolationBusy ? ' disabled' : ''} title="Read-only check for foreign save or achievement folders outside your Data Directory">Check isolation</button>
        <button type="button" class="btn sm" data-action="saves-backup-refresh"${backupBusy ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
      </div>`
      }
    </section>
    ${renderModsCallout(
      'Saves are never deleted automatically.',
      'Checkpoints are copied into the launcher profile folder (<code>save-checkpoints</code>), exports into <code>save-profiles</code>. An automatic checkpoint is taken before Play and before a build switch (skipped when the save tree is unchanged); restores always back up current saves first. Originals are never modified by a backup.',
    )}
    ${warningHtml.length ? `<div class="callout cache-warnings" role="note"><div class="callout-body"><span class="callout-icon">${icons.info}</span><div class="callout-text"><ul class="cache-warn-list">${warningHtml.map(w => `<li>${esc(w)}</li>`).join('')}</ul></div></div></div>` : ''}
    ${
      saveIsolationAudit
        ? `<div class="callout${saveIsolationAudit.isolated ? '' : ' cache-warnings'}" role="note"><div class="callout-body"><span class="callout-icon">${saveIsolationAudit.isolated ? icons.check : icons.info}</span><div class="callout-text"><strong>${saveIsolationAudit.isolated ? 'Save isolation OK' : 'Save isolation warning'}</strong> — ${esc(saveIsolationAudit.summary)}${saveIsolationAudit.findings.length ? `<ul class="cache-warn-list">${saveIsolationAudit.findings.map(f => `<li><strong>${esc(f.label)}:</strong> <code>${esc(f.path)}</code> · ${f.exists ? `${f.fileCount} file(s)` : 'not present'}${f.overlapsDataDir ? ' · <strong>OVERLAPS Data Directory</strong>' : ''}</li>`).join('')}</ul>` : ''}</div></div></div>`
        : ''
    }
    <section class="card" aria-label="Save checkpoints">${checkpointRows}</section>
    ${
      exportRows
        ? `<section class="runtimes-header-bar"><div class="runtimes-summary"><div class="runtimes-summary-top"><span class="card-title">Exported save profiles</span></div><div class="runtimes-dir"><span class="runtimes-dir-text">${esc(state?.exportsDir ?? '')}</span></div></div></section><section class="card" aria-label="Save profile exports">${exportRows}</section>`
        : ''
    }`
}

async function refreshBackupState(rerender = true): Promise<void> {
  const request = ++backupRequest
  try {
    const next = await invoke<SaveState>('save_checkpoints_state', { config })
    if (request !== backupRequest) return
    backupState = next
    backupError = undefined
    try {
      sandboxSlot = await invoke<SandboxSlotStatus>('sandbox_slot_state', { config })
    } catch {
      // Keep previous sandbox status if backend check fails transiently.
    }
  } catch (error) {
    if (request !== backupRequest) return
    backupError = String(error)
  }
  if (rerender && (tab === 'Setup' || tab === 'Saves')) renderPane()
}

async function refreshSaveStudio(rerender = true): Promise<void> {
  const request = ++saveStudioRequest
  try {
    const next = await invoke<SaveSlotsState>('save_slots_state', { config })
    if (request !== saveStudioRequest) return
    saveStudio = next
    saveStudioError = undefined
  } catch (error) {
    if (request !== saveStudioRequest) return
    saveStudioError = String(error)
  }
  if (rerender && tab === 'Saves') renderPane()
}

/* ============================================================================
 * Save Studio: live save slots, Save Editor and backups
 * ============================================================================ */

function saveSlotKindLabel(kind: SaveSlotRow['kind']): string {
  switch (kind) {
    case 'manual':
      return 'Manual'
    case 'autosave':
      return 'Autosave'
    case 'player':
      return 'Player'
    case 'settings':
      return 'Settings'
    default:
      return 'Other'
  }
}

function saveSlotKindTagClass(kind: SaveSlotRow['kind']): string {
  switch (kind) {
    case 'manual':
      return 'setup-tag-ok'
    case 'autosave':
      return 'setup-tag-warn'
    default:
      return ''
  }
}

function renderSaveSlotRow(row: SaveSlotRow): string {
  const title = row.title?.trim() || row.slot || 'Untitled save'
  const saved = row.savedAt ? formatBuildTime(row.savedAt) : '—'
  const completion = Number.isFinite(row.completion) ? `${row.completion.toFixed(1)}%` : '—'
  const checksum = row.headerChecksumOk ? 'OK' : 'Mismatch'
  const checksumClass = row.headerChecksumOk ? 'is-ok' : 'is-bad'
  const kind = saveSlotKindLabel(row.kind)
  return `
    <article class="runtime-row save-slot-row">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${row.headerChecksumOk ? 'ok' : 'warn'}"></span>
          <h2 class="runtime-title">${esc(title)}</h2>
          <span class="runtime-tag save-slot-id">${esc(row.slot)}</span>
          <span class="runtime-tag ${saveSlotKindTagClass(row.kind)}">${esc(kind)}</span>
          ${row.encrypted ? '<span class="runtime-tag save-slot-encrypted">Encrypted</span>' : ''}
        </div>
        <p class="runtime-detail">Saved ${esc(saved)} · Completion ${completion} · v${row.version} · ${formatBytes(row.size)}</p>
        <p class="runtime-files-note">Container ${esc(row.container)} · Header checksum ${row.headerChecksumOk ? 'OK' : 'Mismatch'}</p>
      </div>
      <div class="save-slot-meta">
        <span class="save-slot-checksum ${checksumClass}"><span class="dot ${row.headerChecksumOk ? 'ok' : 'warn'}"></span>${checksum}</span>
        <span class="runtime-folder-tag">${formatBytes(row.size)}</span>
      </div>
    </article>`
}

function isEditableSaveSlot(row: SaveSlotRow): boolean {
  return row.kind === 'manual' || row.kind === 'autosave'
}

function saveBoolValue(value: unknown): boolean {
  if (typeof value === 'boolean') return value
  if (typeof value === 'number') return value !== 0
  if (typeof value === 'string') return value === 'true' || value === '1'
  return Boolean(value)
}

function parseSaveEditorNumber(value: unknown): number | null {
  if (typeof value === 'number') return Number.isFinite(value) ? value : null
  if (typeof value !== 'string' || value.trim() === '') return null
  const parsed = Number(value)
  return Number.isFinite(parsed) ? parsed : null
}

function saveFieldDraftEqual(field: EditableField, value: unknown): boolean {
  if (field.kind === 'bool') return saveBoolValue(value) === saveBoolValue(field.value)
  if (field.kind === 'number') {
    const base = parseSaveEditorNumber(field.value)
    const next = parseSaveEditorNumber(value)
    if (base === null || next === null) return String(value ?? '') === String(field.value ?? '')
    return base === next
  }
  return String(value ?? '') === String(field.value ?? '')
}

function saveFieldDisplayValue(field: EditableField, value: unknown, draft = false): string {
  if (field.kind === 'bool') return saveBoolValue(value) ? 'On' : 'Off'
  if (field.kind === 'number') {
    if (!draft && typeof value === 'number' && Number.isFinite(value)) return String(value)
    const raw = String(value ?? '').trim()
    return raw === '' ? '(empty)' : raw
  }
  const text = String(value ?? '')
  return text === '' ? '(empty)' : text
}

function saveEditorChangedFields(): EditableField[] {
  const detail = saveEditorDetail
  if (!detail) return []
  return detail.fields.filter(field => Object.prototype.hasOwnProperty.call(saveEditorEdits, field.id))
}

function saveEditorInvalidFields(fields = saveEditorChangedFields()): EditableField[] {
  return fields.filter(field => field.kind === 'number' && parseSaveEditorNumber(saveEditorEdits[field.id]) === null)
}

function renderSaveEditorField(field: EditableField, index: number, locked: boolean): string {
  const hasDraft = Object.prototype.hasOwnProperty.call(saveEditorEdits, field.id)
  const value = hasDraft ? saveEditorEdits[field.id] : field.value
  const inputId = `save-editor-field-${index}`
  const disabled = locked ? ' disabled' : ''
  let control: string
  if (field.kind === 'bool') {
    control = `<label class="switch save-editor-switch"><input id="${inputId}" type="checkbox" data-save-edit-id="${esc(field.id)}" data-save-edit-kind="bool" aria-label="${esc(field.label)}"${saveBoolValue(value) ? ' checked' : ''}${disabled}><span class="switch-track"></span></label>`
  } else if (field.kind === 'number') {
    const invalid = hasDraft && parseSaveEditorNumber(value) === null
    control = `<input id="${inputId}" class="input save-editor-input" type="number" step="any" inputmode="decimal" data-save-edit-id="${esc(field.id)}" data-save-edit-kind="number" aria-label="${esc(field.label)}" value="${esc(String(value ?? ''))}"${invalid ? ' aria-invalid="true"' : ''}${disabled}>`
  } else {
    control = `<input id="${inputId}" class="input save-editor-input" type="text" data-save-edit-id="${esc(field.id)}" data-save-edit-kind="text" aria-label="${esc(field.label)}" value="${esc(String(value ?? ''))}"${disabled}>`
  }
  return `
    <div class="save-editor-field${hasDraft ? ' is-edited' : ''}" data-field-id="${esc(field.id)}">
      <div class="save-editor-field-info">
        <label class="save-editor-field-label" for="${inputId}">${esc(field.label || field.id)}</label>
        ${field.hint ? `<span class="save-editor-field-hint">${esc(field.hint)}</span>` : ''}
      </div>
      <div class="save-editor-field-control">${control}</div>
    </div>`
}

function renderSaveEditorPending(): string {
  const detail = saveEditorDetail
  if (!detail) return ''
  const changed = saveEditorChangedFields()
  const invalid = saveEditorInvalidFields(changed)
  const invalidIds = new Set(invalid.map(field => field.id))
  const busy = saveEditorApplyBusy || isBusyProcess() || runtimeBusy
  const canApply = changed.length > 0 && invalid.length === 0 && !busy
  const rows = changed.length
    ? `<ul class="save-editor-pending-list">${changed
        .map(field => {
          const draft = saveEditorEdits[field.id]
          const bad = invalidIds.has(field.id)
          return `<li>
            <span class="save-editor-pending-label">${esc(field.label || field.id)}</span>
            <span class="save-editor-pending-diff">
              <span class="old">${esc(saveFieldDisplayValue(field, field.value))}</span>
              <span class="arrow">→</span>
              <span class="new${bad ? ' is-invalid' : ''}">${esc(saveFieldDisplayValue(field, draft, true))}</span>
            </span>
          </li>`
        })
        .join('')}</ul>`
    : '<p class="save-editor-pending-empty">No edits yet. Change a field above to stage it; only edited fields are written.</p>'
  const confirmHtml =
    saveEditorConfirm && changed.length
      ? `<div class="callout cache-confirm save-editor-confirm" role="note">
          <div class="callout-body">
            <span class="callout-icon">${icons.info}</span>
            <p class="callout-text"><strong>Write a new save version and auto-checkpoint first?</strong> A checkpoint is created, then your edits are written as a new version of this slot. Older versions stay on disk and are never deleted.</p>
          </div>
          <div class="callout-actions">
            <button type="button" class="btn sm" data-action="save-editor-apply-cancel"${saveEditorApplyBusy ? ' disabled' : ''}>Cancel</button>
            <button type="button" class="btn sm primary" data-action="save-editor-apply-confirm"${canApply ? '' : ' disabled'}>${saveEditorApplyBusy ? 'Applying…' : 'Confirm &amp; apply'}</button>
          </div>
        </div>`
      : `<div class="save-editor-apply-row">
          <button type="button" class="btn sm primary" data-action="save-editor-apply-prompt"${canApply ? '' : ' disabled'}>${icons.check}<span>Apply changes</span></button>
          <button type="button" class="btn sm ghost" data-action="save-editor-discard-edits"${!changed.length || saveEditorApplyBusy ? ' disabled' : ''}>Discard</button>
        </div>`
  const invalidHtml = invalid.length ? '<p class="save-editor-invalid-note">Fix highlighted number fields before applying.</p>' : ''
  const errorHtml = saveEditorApplyError
    ? `<div class="callout cache-warnings save-editor-error" role="alert"><div class="callout-body"><span class="callout-icon">${icons.info}</span><div class="callout-text">${esc(saveEditorApplyError)}</div></div></div>`
    : ''
  return `
    <div class="save-editor-pending-head">
      <span class="preset-subhead">Pending changes</span>
      ${changed.length ? `<span class="runtime-tag">${changed.length}</span>` : ''}
    </div>
    ${rows}
    ${invalidHtml}
    ${confirmHtml}
    ${errorHtml}`
}

function renderSaveEditorDetail(detail: SaveSlotDetail): string {
  const title = detail.title?.trim() || detail.slot || 'Untitled save'
  const saved = detail.savedAt ? formatBuildTime(detail.savedAt) : '—'
  const completion = Number.isFinite(detail.completion) ? `${detail.completion.toFixed(1)}%` : '—'
  const row = saveStudio?.slots.find(item => item.container === detail.container)
  const kindTag = row ? `<span class="runtime-tag ${saveSlotKindTagClass(row.kind)}">${esc(saveSlotKindLabel(row.kind))}</span>` : ''
  const meta = `
    <article class="runtime-row save-editor-detail-head">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${detail.error ? 'warn' : 'ok'}"></span>
          <h2 class="runtime-title">${esc(title)}</h2>
          <span class="runtime-tag save-slot-id">${esc(detail.slot)}</span>
          ${kindTag}
          <span class="runtime-tag ${detail.decrypted ? 'setup-tag-ok' : 'setup-tag-warn'}">${detail.decrypted ? 'Decrypted' : 'Not decrypted'}</span>
        </div>
        <p class="runtime-detail">Saved ${esc(saved)} · Completion ${completion} · Container ${esc(detail.container)}</p>
      </div>
    </article>`
  if (detail.error) {
    return `${meta}${renderModsCallout('Could not read this slot.', esc(detail.error))}`
  }
  const writtenHtml = saveEditorWritten
    ? `<div class="callout save-editor-success" role="status"><div class="callout-body"><span class="callout-icon">${icons.check}</span><p class="callout-text"><strong>Wrote version ${saveEditorWritten.version}.</strong> ${saveEditorWritten.changed.length} field${saveEditorWritten.changed.length === 1 ? '' : 's'} updated${saveEditorWritten.changed.length ? ` (${esc(saveEditorWritten.changed.join(', '))})` : ''}. A checkpoint was taken first.</p></div></div>`
    : ''
  if (!detail.fields.length) {
    return `${meta}${writtenHtml}<div class="empty-state">No editable fields were found in this slot.</div>`
  }
  const groups = new Map<string, EditableField[]>()
  for (const field of detail.fields) {
    const group = field.group?.trim() || 'General'
    const list = groups.get(group)
    if (list) list.push(field)
    else groups.set(group, [field])
  }
  let index = 0
  const locked = saveEditorApplyBusy || isBusyProcess() || runtimeBusy
  const groupsHtml = [...groups.entries()]
    .map(([group, fields]) => {
      const rows = fields.map(field => renderSaveEditorField(field, index++, locked)).join('')
      return `
        <section class="card save-editor-group" aria-label="${esc(group)}">
          <div class="save-editor-group-head">
            <span class="preset-subhead">${esc(group)}</span>
            <span class="runtime-folder-tag">${fields.length} field${fields.length === 1 ? '' : 's'}</span>
          </div>
          <div class="save-editor-fields">${rows}</div>
        </section>`
    })
    .join('')
  return `
    ${meta}
    ${writtenHtml}
    <div class="save-editor-groups">${groupsHtml}</div>
    <div class="save-editor-pending" id="save-editor-pending">${renderSaveEditorPending()}</div>`
}

function renderSaveEditorCard(): string {
  const key = saveKey
  const present = Boolean(key?.present)
  const keyBusy = saveKeyBusy
  const pillDot = keyBusy ? 'hollow' : present ? 'ok' : 'warn'
  const pillLabel = keyBusy ? 'Checking…' : present ? 'Key loaded' : 'Key needed'
  const keySource = key?.source
    ? `Key source: ${key.source}${key.fingerprint ? ` · Fingerprint ${key.fingerprint}` : ''}`
    : 'Edit story saves locally. The game should be closed before applying changes.'
  const importLabel = present ? 'Change key file…' : 'Import key file…'
  const importClass = present ? 'btn sm' : 'btn sm primary'
  let body: string
  if (!saveKey && !saveKeyError) {
    body = '<div class="empty-state">Checking save key status…</div>'
  } else if (!present) {
    body = `<div class="empty-state save-editor-key-needed">
      <strong>Save key needed.</strong>
      <p>The Save Editor reads <code>gta6_save_tool.py</code> from a local file to decrypt and re-encrypt story saves. Sub-Box only reads that file — it is never executed. Import your copy of the key file to edit a slot.</p>
    </div>`
  } else {
    const slots = (saveStudio?.slots ?? []).filter(isEditableSaveSlot)
    const selectedContainer = slots.find(row => row.container === saveEditorContainer)?.container ?? slots[0]?.container ?? ''
    const pickerLocked = saveEditorDetailBusy || saveEditorApplyBusy
    const pickerHtml = slots.length
      ? `<div class="save-editor-picker">
          <div class="select-wrap save-editor-slot-select">
            <select class="select-native" data-save-editor-slot aria-label="Save slot to edit"${pickerLocked ? ' disabled' : ''}>
              ${slots
                .map(row => {
                  const title = row.title?.trim() || row.slot || 'Untitled save'
                  const kind = saveSlotKindLabel(row.kind)
                  return `<option value="${esc(row.container)}"${row.container === selectedContainer ? ' selected' : ''}>${esc(title)} · ${esc(row.slot)} · ${esc(kind)} · ${esc(formatBuildTime(row.savedAt))}</option>`
                })
                .join('')}
            </select>
            <span class="select-chevron">${icons.chevron}</span>
          </div>
          <button type="button" class="btn sm primary" data-action="save-editor-load-slot"${pickerLocked ? ' disabled' : ''}>${saveEditorDetailBusy ? icons.refresh : icons.download}<span>${saveEditorDetailBusy ? 'Loading…' : 'Load slot'}</span></button>
        </div>`
      : '<div class="empty-state">No manual saves or autosaves were found to edit.</div>'
    let detailHtml = ''
    if (saveEditorDetailBusy) {
      detailHtml = '<div class="empty-state">Reading decrypted slot fields…</div>'
    } else if (saveEditorDetailError) {
      detailHtml = renderModsCallout('Could not load this slot.', esc(saveEditorDetailError))
    } else if (saveEditorDetail) {
      detailHtml = renderSaveEditorDetail(saveEditorDetail)
    } else if (slots.length) {
      detailHtml = '<div class="empty-state">Pick a manual save or autosave above, then press Load slot to inspect and edit its fields.</div>'
    }
    body = `${pickerHtml}${detailHtml}`
  }
  return `
    <section class="runtimes-header-bar save-editor-head" aria-label="Save Editor">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Save Editor</span>
          <span class="readiness-pill"><span class="dot ${pillDot}"></span><span>${pillLabel}</span></span>
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text" title="${esc(keySource)}">${esc(keySource)}</span></div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="${importClass}" data-action="save-editor-import-key"${keyBusy ? ' disabled' : ''}>${icons.upload}<span>${importLabel}</span></button>
        <button type="button" class="btn sm" data-action="save-editor-key-recheck"${keyBusy ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
      </div>
    </section>
    ${saveKeyError ? `<div class="callout cache-warnings save-editor-error" role="alert"><div class="callout-body"><span class="callout-icon">${icons.info}</span><div class="callout-text">${esc(saveKeyError)}</div></div></div>` : ''}
    <section class="card save-editor-card" aria-label="Save Editor">${body}</section>`
}

async function refreshSaveKeyStatus(rerender = true): Promise<void> {
  const request = ++saveKeyRequest
  try {
    const next = await invoke<SaveKeyStatus>('save_editor_key_status')
    if (request !== saveKeyRequest) return
    saveKey = next
    saveKeyError = undefined
  } catch (error) {
    if (request !== saveKeyRequest) return
    saveKeyError = String(error)
  }
  if (rerender && tab === 'Saves') renderPane()
}

async function loadSaveEditorSlot(container: string): Promise<void> {
  if (!container || saveEditorDetailBusy || saveEditorApplyBusy) return
  const request = ++saveEditorDetailRequest
  saveEditorDetailBusy = true
  saveEditorDetailError = undefined
  saveEditorDetail = undefined
  saveEditorEdits = {}
  saveEditorConfirm = false
  saveEditorApplyError = undefined
  saveEditorWritten = undefined
  if (tab === 'Saves') renderPane()
  updateChrome()
  try {
    const detail = await invoke<SaveSlotDetail>('save_slot_detail', { config, container })
    if (request !== saveEditorDetailRequest) return
    saveEditorDetail = detail
    saveEditorDetailError = undefined
    saveEditorEdits = {}
  } catch (error) {
    if (request !== saveEditorDetailRequest) return
    saveEditorDetail = undefined
    saveEditorDetailError = String(error)
  } finally {
    if (request === saveEditorDetailRequest) {
      saveEditorDetailBusy = false
      if (tab === 'Saves') renderPane()
      updateChrome()
    }
  }
}

function syncSaveEditorEditDom(): void {
  const pending = el('save-editor-pending')
  if (pending) pending.innerHTML = renderSaveEditorPending()
  const detail = saveEditorDetail
  for (const row of document.querySelectorAll<HTMLElement>('.save-editor-field')) {
    const id = row.dataset.fieldId ?? ''
    const edited = Object.prototype.hasOwnProperty.call(saveEditorEdits, id)
    row.classList.toggle('is-edited', edited)
    const field = detail?.fields.find(item => item.id === id)
    const input = row.querySelector<HTMLInputElement>('input[data-save-edit-id]')
    if (input && field?.kind === 'number') {
      if (edited && parseSaveEditorNumber(saveEditorEdits[id]) === null) input.setAttribute('aria-invalid', 'true')
      else input.removeAttribute('aria-invalid')
    }
  }
}

function setSaveEditorEdit(field: EditableField, value: unknown): void {
  if (saveEditorApplyBusy) return
  const next = { ...saveEditorEdits }
  if (saveFieldDraftEqual(field, value)) delete next[field.id]
  else next[field.id] = value
  saveEditorEdits = next
  saveEditorConfirm = false
  saveEditorApplyError = undefined
  syncSaveEditorEditDom()
}

function renderSaveStudio(): string {
  const studio = saveStudio
  const slots = studio?.slots ?? []
  const busy = backupBusy || isBusyProcess() || runtimeBusy
  const hasLive = backupState
    ? Boolean(backupState.savesExists && backupState.currentFiles > 0)
    : Boolean(studio?.savesExists && slots.length > 0)
  const dir = studio?.savesDir ?? backupState?.savesDir ?? ''
  const summary = saveStudioError
    ? 'Saves unavailable'
    : !studio
      ? 'Reading save slots…'
      : slots.length
        ? `${slots.length} slot${slots.length === 1 ? '' : 's'}`
        : 'No live saves'
  const warnings = [...(studio?.warnings ?? [])]
  const errorHtml = saveStudioError
    ? renderModsCallout('Could not read save slots.', esc(saveStudioError))
    : ''

  let overview: string
  if (saveStudioError) {
    overview = '<div class="empty-state">No save slots loaded.</div>'
  } else if (!studio) {
    overview = '<div class="empty-state">Reading save slots…</div>'
  } else if (!studio.savesExists) {
    overview = `<div class="empty-state">No live saves folder found${studio.savesDir ? ` at ${esc(studio.savesDir)}` : ''}. Start the game and create a save, or import a save profile below.</div>`
  } else if (slots.length === 0) {
    overview = '<div class="empty-state">The saves folder exists but no save slots were found yet.</div>'
  } else {
    overview = slots.map(renderSaveSlotRow).join('')
  }

  return `
    <div class="runtimes-stack save-studio">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Save Studio</span>
            <span class="readiness-pill"><span class="dot ${studioErrorDot(saveStudioError, studio, slots.length)}"></span><span>${summary}</span></span>
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text" title="${esc(dir)}">${dir ? `Saves folder: ${esc(dir)}` : 'Data Directory not set'}</span>
          </div>
        </div>
        <div class="runtimes-top-actions">
          <input class="input backup-label-input" id="backup-label" data-backup-label="true" placeholder="Label (optional)" value="${esc(backupLabel)}" maxlength="80" aria-label="Checkpoint or export label">
          <button type="button" class="btn sm primary" data-action="saves-backup-create"${busy || !hasLive ? ' disabled' : ''}>${icons.download}<span>Backup now</span></button>
          <button type="button" class="btn sm" data-action="saves-export"${busy || !hasLive ? ' disabled' : ''} title="Export live saves as a .zip save-profile archive">Export profile</button>
          <button type="button" class="btn sm" data-action="saves-import"${busy ? ' disabled' : ''} title="Import a save-profile archive as a new checkpoint">Import profile…</button>
          <button type="button" class="btn sm" data-action="saves-studio-refresh"${backupBusy ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
        </div>
      </section>
      ${errorHtml}
      ${
        warnings.length
          ? `<div class="callout cache-warnings" role="note"><div class="callout-body"><span class="callout-icon">${icons.info}</span><div class="callout-text"><ul class="cache-warn-list">${warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul></div></div></div>`
          : ''
      }
      <section class="card" aria-label="Save slots">${overview}</section>
      ${renderSaveEditorCard()}
      ${renderSaveBackups({ embedded: true })}
    </div>`
}

function studioErrorDot(error: string | undefined, studio: SaveSlotsState | undefined, slotCount: number): string {
  if (error) return 'warn'
  if (!studio) return 'hollow'
  return studio.savesExists && slotCount > 0 ? 'ok' : 'warn'
}

/* ============================================================================
 * Main View Renderer
 * ============================================================================ */

function renderPane(): void {
  const canvas = el('canvas')
  const pane = el('pane')
  if (!canvas || !pane) return

  canvas.classList.toggle('is-console', tab === 'Console')
  pane.setAttribute('aria-labelledby', 'tab-' + tab)

  switch (tab) {
    case 'Play':
      pane.innerHTML = renderPlay()
      break
    case 'Builds':
      pane.innerHTML = renderBuilds()
      break
    case 'Setup':
      pane.innerHTML = renderSetup()
      break
    case 'Settings':
      pane.innerHTML = renderSettings()
      drawSettingsTabContent()
      break
    case 'Runtimes':
      pane.innerHTML = renderRuntimes()
      drawRuntimeProgress()
      break
    case 'Cache':
      pane.innerHTML = renderCache()
      break
    case 'Mods':
      pane.innerHTML = renderMods()
      break
    case 'Saves':
      pane.innerHTML = renderSaveStudio()
      break
    case 'Console':
      pane.innerHTML = renderConsole()
      appendConsoleLines(logLines, true)
      wireConsoleScroll()
      break
  }

  updateChrome()
}

function wireConsoleScroll(): void {
  const output = el('log-console')
  if (!output) return
  output.addEventListener('scroll', () => {
    const atBottom = output.scrollHeight - output.scrollTop - output.clientHeight < 36
    const jump = el('jump-latest')
    if (!atBottom && autoScroll) {
      autoScroll = false
      const btn = el('toggle-autoscroll')
      if (btn) btn.setAttribute('aria-pressed', 'false')
      if (jump) jump.hidden = false
    } else if (atBottom && !autoScroll) {
      if (jump) jump.hidden = true
    }
  })
}

/* ============================================================================
 * Backend Data Sync & IPC Actions
 * ============================================================================ */

async function refreshReady(): Promise<void> {
  const allKeys: (keyof Paths)[] = ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings', 'shaderReplace']
  const requiredKeys: (keyof Paths)[] = ['gameDir', 'larpExe', 'dataDir', 'cacheDir']
  const snapshot = allKeys.map(k => config.paths[k])

  const results = await Promise.allSettled(
    allKeys.map((key, i) => invoke<void>('check_path', { key, path: snapshot[i] })),
  )

  if (allKeys.some((k, i) => config.paths[k] !== snapshot[i])) return

  const wasReady = ready
  allKeys.forEach((key, i) => {
    const field = pathFields.find(f => f.key === key)!
    const raw = snapshot[i]
    const res = results[i]
    if (res.status === 'fulfilled') {
      if (field.optional && !raw) {
        pathStates[key] = { state: 'optional', detail: key === 'shaderReplace' ? 'Auto' : 'Optional' }
      } else {
        pathStates[key] = { state: 'ok', detail: field.optional ? 'Active' : 'Ready' }
      }
    } else {
      const reason = String(res.reason ?? 'Invalid path')
      pathStates[key] = {
        state: raw ? 'error' : 'missing',
        detail: raw ? reason : 'Not set',
      }
    }
  })

  ready = requiredKeys.every(k => pathStates[k].state === 'ok')
  if (tab === 'Play' && (wasReady !== ready || !ready)) {
    renderPane()
  } else if (tab === 'Play') {
    updateFactsBar()
    updateChrome()
  } else if (tab === 'Settings' && (settingsTab === 'game' || settingsTab === 'advanced')) {
    drawSettingsTabContent()
    updateChrome()
  } else {
    updateChrome()
  }
}

async function refreshSettings(report = false): Promise<void> {
  if (savingCount > 0 || Object.keys(pendingSettingWrites).length > 0 || !config.paths.dataDir) return
  const request = ++settingsRequest
  const dataDir = config.paths.dataDir
  const [snapshot, backup] = await Promise.allSettled([
    invoke<Values>('load_settings', { dataDir }),
    invoke<boolean>('has_settings_backup', { dataDir }),
  ])
  if (request !== settingsRequest || dataDir !== config.paths.dataDir) return
  const changed = snapshot.status === 'fulfilled' && JSON.stringify(snapshot.value) !== JSON.stringify(values)
  const backupChanged = backup.status === 'fulfilled' && backup.value !== hasSettingsBackup
  if (snapshot.status === 'fulfilled') values = snapshot.value
  if (backup.status === 'fulfilled') hasSettingsBackup = backup.value
  if (changed || (backupChanged && tab === 'Settings' && settingsTab === 'graphics')) {
    refreshSettingsViewPreservingFocus()
  }
  if (report) {
    if (snapshot.status === 'rejected') setNotice(snapshot.reason, true)
    else if (backup.status === 'rejected') setNotice(backup.reason, true)
    else setNotice('Reloaded settings.ini from disk.')
  }
}

async function changePath(key: keyof Paths | 'mfgUnlocker', value: string): Promise<void> {
  const previous = key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]
  if (value === previous) return
  const input = el<HTMLInputElement>('path-' + key)
  try {
    await invoke<void>('check_path', { key, path: value })
    if (key === 'dataDir') await flushSettingWrites()
    if (key === 'mfgUnlocker') config.launch.mfgUnlocker = value
    else config.paths[key] = value
    if (input) input.value = input.title = value
    setNotice()
    await saveConfig(key === 'mfgUnlocker' ? 'Custom MFG DLL' : pathFields.find(f => f.key === key)?.label)

    if (key === 'dataDir') {
      settingsRequest++
      values = {}
      hasSettingsBackup = false
      await refreshSettings()
      if (previous) {
        setNotice(`Data folder changed. Existing saves in "${previous}" were not moved — use PC Setup → Import Saves if you want to copy them here.`)
      }
      void refreshBackupState(false)
      void refreshSaveStudio(false)
    }
    if (key === 'bindings' || key === 'gameDir') {
      bindingsState = undefined
      await refreshBindings()
    }
    if (key === 'larpExe') {
      packages = []
      runtimesChecked = false
      runtimeRequest++
      void refreshBuilds(false)
      void refreshRuntimes(tab === 'Runtimes')
      modList = undefined
      modsError = undefined
      modReplace = undefined
      modsRequest++
      if (tab === 'Mods') void refreshMods()
    }
    if (tab === 'Settings') drawSettingsTabContent()
    await refreshReady()
  } catch (error) {
    if (input && (key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]) === previous) {
      input.value = previous
    }
    setNotice(error, true)
  }
}

async function pickPath(key: keyof Paths | 'mfgUnlocker'): Promise<void> {
  const field = pathFields.find(f => f.key === key)
  const ext = key === 'mfgUnlocker' ? 'dll' : field?.ext
  const current = key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]
  const chosen = await open({
    title: 'Select ' + (field?.label ?? 'MFG-Unlocker DLL'),
    directory: !ext,
    multiple: false,
    defaultPath: current || undefined,
    filters: ext ? [{ name: ext.toUpperCase() + ' files', extensions: [ext] }] : undefined,
  })
  if (typeof chosen === 'string') await changePath(key, chosen)
}

async function launchProcess(kind: ProcessKind): Promise<void> {
  if (isBusyProcess() || runtimeBusy) return
  if (kind === 'play' && !ready) return
  starting = true
  resetLiveMetrics(kind)
  updateChrome()
  setNotice()

  try {
    await flushSettingWrites()
    await Promise.all([configQueue, settingsQueue])
    await invoke<void>('start_process', { config, kind, changes: {} })
  } catch (error) {
    telemetry.startedAt = null
    setNotice(error, true)
  } finally {
    starting = false
    updateChrome()
  }
}

async function stopProcess(): Promise<void> {
  if (stopping || !process?.active) return
  stopping = true
  updateChrome()
  try {
    await invoke<void>('stop_process')
  } catch (error) {
    stopping = false
    setNotice(error, true)
    updateChrome()
  }
}

async function refreshRuntimes(rerender = true): Promise<void> {
  const request = ++runtimeRequest
  runtimeLoading = true
  if (rerender && tab === 'Runtimes') renderPane()
  try {
    const next = await invoke<Package[]>('runtime_status', {
      larpExe: config.paths.larpExe,
      shaderReplace: config.paths.shaderReplace || null,
    })
    if (request === runtimeRequest) {
      packages = next
      runtimesChecked = true
    }
  } catch (error) {
    if (request === runtimeRequest && rerender) setNotice(error, true)
  } finally {
    if (request === runtimeRequest) {
      runtimeLoading = false
      if (tab === 'Runtimes') renderPane()
      else if (tab === 'Play') {
        updateQuickGraphics()
        updateFactsBar()
      } else if (tab === 'Settings' && settingsTab === 'upscaling') {
        drawSettingsTabContent()
        updateChrome()
      } else {
        updateChrome()
      }
    }
  }
}

function packageTitle(id: string): string {
  return packages.find(pkg => pkg.id === id)?.title ?? id
}

async function installRuntimeIds(ids: string[]): Promise<void> {
  if (runtimeBusy || isBusyProcess() || !config.paths.larpExe || !ids.length) return
  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  setNotice()
  updateChrome()
  const titles = ids.map(id => packageTitle(id))

  try {
    const larpExe = config.paths.larpExe
    const shaderReplace = config.paths.shaderReplace || null
    for (const id of ids) {
      runtimeProgress = { id, message: `Installing ${packageTitle(id)}…`, bytes: 0, total: null }
      updateChrome()
      drawRuntimeProgress()
      packages = await invoke<Package[]>('install_runtimes', { larpExe, shaderReplace, id })
    }
    runtimesChecked = true
    const label = titles.length === 1 ? titles[0] : titles.join(' + ')
    setNotice(`Installed and verified ${label}.`)
  } catch (error) {
    setNotice(error, true)
    await refreshRuntimes(false)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else if (tab === 'Settings') {
      drawSettingsTabContent()
      updateChrome()
    } else {
      updateChrome()
    }
  }
}

async function runRuntimeAction(act: string, id?: string): Promise<void> {
  if (runtimeBusy || isBusyProcess() || !config.paths.larpExe) return
  let files: string[] = []
  if (act === 'import') {
    const selection = await open({
      title: 'Import runtime files (or a ZIP)',
      multiple: true,
      filters: [{ name: 'Runtime files or ZIP archives', extensions: ['dll', 'zip', 'nupkg', 'txt', 'md'] }],
    })
    files = Array.isArray(selection) ? selection : selection ? [selection] : []
    if (!files.length || runtimeBusy || isBusyProcess()) return
  }

  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  runtimeProgress = {
    id: id ?? (act === 'all' ? '' : act),
    message: 'Preparing…',
    bytes: 0,
    total: null,
  }
  updateChrome()
  drawRuntimeProgress()
  setNotice()

  try {
    const larpExe = config.paths.larpExe
    const shaderReplace = config.paths.shaderReplace || null
    packages =
      act === 'import'
        ? await invoke<Package[]>('import_runtime', { larpExe, shaderReplace, id, files })
        : await invoke<Package[]>('install_runtimes', {
            larpExe,
            shaderReplace,
            id: act === 'all' ? null : act,
          })
    runtimesChecked = true
    const after = id ? packages.find(pkg => pkg.id === id) : undefined
    if (act === 'import' && after) {
      const missing = [...after.missing, ...after.mismatched]
      setNotice(
        missing.length
          ? `Imported verified files for ${after.title}. Still missing/mismatched: ${missing.join(', ')}.`
          : `Imported and verified ${after.title}.`,
      )
    } else if (act !== 'all' && after) {
      setNotice(`Installed and verified ${after.title}.`)
    } else {
      setNotice('Finished installing missing runtime packages (licences included; optional components were skipped).')
    }
  } catch (error) {
    setNotice(error, true)
    await refreshRuntimes(false)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else if (tab === 'Settings') {
      drawSettingsTabContent()
      updateChrome()
    } else {
      updateChrome()
    }
  }
}

async function scanRuntimeSources(extraPath?: string): Promise<void> {
  if (scanBusy || runtimeBusy) return
  scanBusy = true
  scanError = undefined
  if (tab === 'Runtimes') renderPane()
  try {
    scanReport = await invoke<ScanReport>('scan_runtime_sources', {
      extraPaths: extraPath ? [extraPath] : null,
    })
  } catch (error) {
    scanError = String(error)
    setNotice(error, true)
  } finally {
    scanBusy = false
    if (tab === 'Runtimes') renderPane()
    updateChrome()
  }
}

async function importScannedPackage(pkgId: string): Promise<void> {
  if (runtimeBusy || scanBusy || isBusyProcess() || !config.paths.larpExe) return
  const found = scanReport?.packages.find(pkg => pkg.id === pkgId)
  const files = Array.from(new Set((found?.matched ?? []).map(match => match.path)))
  if (!files.length) {
    setNotice('No verified files were detected for this component.', true)
    return
  }
  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  runtimeProgress = { id: pkgId, message: `Importing ${found?.title ?? pkgId}…`, bytes: 0, total: null }
  updateChrome()
  drawRuntimeProgress()
  setNotice()
  try {
    const larpExe = config.paths.larpExe
    const shaderReplace = config.paths.shaderReplace || null
    packages = await invoke<Package[]>('import_runtime', { larpExe, shaderReplace, id: pkgId, files })
    runtimesChecked = true
    const after = packages.find(pkg => pkg.id === pkgId)
    if (after?.status === 'Verified') {
      setNotice(`Imported and verified ${after.title}.`)
    } else if (after) {
      const missing = [...after.missing, ...after.mismatched]
      setNotice(`Imported available verified files for ${after.title}. Still missing: ${missing.join(', ')}.`)
    }
  } catch (error) {
    setNotice(error, true)
    await refreshRuntimes(false)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else {
      updateChrome()
    }
  }
}

async function importAllDetected(): Promise<void> {
  if (runtimeBusy || scanBusy || isBusyProcess() || !config.paths.larpExe) return
  const targets = (scanReport?.packages ?? []).filter(
    pkg => pkg.matchedCount > 0 && packages.find(installed => installed.id === pkg.id)?.status !== 'Verified',
  )
  if (!targets.length) {
    setNotice('No detected components need importing.')
    return
  }
  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  setNotice()
  updateChrome()
  const imported: string[] = []
  const failed: string[] = []
  try {
    const larpExe = config.paths.larpExe
    const shaderReplace = config.paths.shaderReplace || null
    for (const target of targets) {
      const files = Array.from(new Set(target.matched.map(match => match.path)))
      if (!files.length) continue
      runtimeProgress = { id: target.id, message: `Importing ${target.title}…`, bytes: 0, total: null }
      if (tab === 'Runtimes') renderPane()
      drawRuntimeProgress()
      try {
        packages = await invoke<Package[]>('import_runtime', {
          larpExe,
          shaderReplace,
          id: target.id,
          files,
        })
        imported.push(target.title)
      } catch (error) {
        failed.push(`${target.title}: ${String(error)}`)
      }
    }
    runtimesChecked = true
    const summary = `Imported verified local files for ${imported.length} component(s).`
    setNotice(failed.length ? `${summary} Issues: ${failed.join(' · ')}` : summary, failed.length > 0)
  } catch (error) {
    setNotice(error, true)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    await refreshRuntimes(false)
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else {
      updateChrome()
    }
  }
}

async function importShaderPack(): Promise<void> {
  if (runtimeBusy || isBusyProcess() || !config.paths.larpExe) return
  const selection = await open({
    title: 'Choose a built shader-replace folder or runtime folder',
    directory: true,
    multiple: false,
  })
  if (typeof selection !== 'string') return
  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  runtimeProgress = { id: 'shader-pack', message: 'Importing shader pack…', bytes: 0, total: null }
  setNotice()
  updateChrome()
  drawRuntimeProgress()
  try {
    const report = await invoke<ShaderPackImportReport>('import_shader_pack', {
      larpExe: config.paths.larpExe,
      shaderReplace: config.paths.shaderReplace || null,
      sourceDir: selection,
    })
    await refreshRuntimes(false)
    const bits = [`Imported ${report.imported} shader file${report.imported === 1 ? '' : 's'}`]
    if (report.alreadyPresent) bits.push(`${report.alreadyPresent} already present`)
    if (report.skippedForeign) bits.push(`${report.skippedForeign} extra file${report.skippedForeign === 1 ? '' : 's'} left untouched`)
    bits.push(`${report.present}/${report.total} shipped shaders present`)
    if (report.missing) bits.push(`${report.missing} still missing`)
    if (report.foreign) bits.push(`${report.foreign} foreign in destination`)
    setNotice(bits.join(' · ') + '. Nothing was deleted.')
  } catch (error) {
    setNotice(error, true)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else {
      updateChrome()
    }
  }
}

async function openRuntimeFolderDialog(pkgId: string): Promise<void> {
  const root = larpRootDir()
  if (!root) return
  const pkg = packages.find(p => p.id === pkgId)
  const targetDir = pkg?.path || (pkg ? runtimeFolderFor(pkg) : '') || root
  try {
    await open({
      title: pkg ? `${pkg.title} — ${targetDir}` : `Runtime Directory — ${targetDir}`,
      directory: true,
      multiple: false,
      defaultPath: targetDir,
    })
  } catch {
    await open({
      title: `Runtime Directory — ${root}`,
      directory: true,
      multiple: false,
      defaultPath: root,
    })
  }
}

/* ============================================================================
 * Settings Mutation & Presets
 * ============================================================================ */

function setLaunchOptionValue(key: keyof LaunchOptions, value: string | boolean | number | null): void {
  Object.assign(config.launch, { [key]: value })
  if (key === 'console') dropNativeOnSeriesS()
  const field = launchFields.find(f => f.key === key)
  const label = key === 'resolution' ? 'Resolution' : field?.label ?? key
  const valStr = key === 'subrenderWorkers' && value === 0 ? 'Auto' : typeof value === 'boolean' ? (value ? 'On' : 'Off') : value == null ? 'Default' : formatChoiceLabel(String(value))
  void saveConfig(`${label}: ${valStr}`).catch(() => undefined)
  refreshSettingsViewPreservingFocus()
}

function handleLaunchInput(target: HTMLInputElement | HTMLSelectElement, key: keyof LaunchOptions): void {
  if (!target.reportValidity()) return
  const field = launchFields.find(f => f.key === key)
  let value: string | boolean | number | null = target.value
  if (key === 'mipBias') {
    value = target.value.trim() || 'stable'
    if (
      !field?.choices?.some(([mode]) => mode === value) &&
      (!/^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(value) || !Number.isFinite(Math.fround(Number(value))))
    ) {
      setNotice('Choose stable, auto-soft, auto, off or a finite numeric offset.', true)
      return
    }
  } else if (target instanceof HTMLInputElement) {
    if (target.type === 'checkbox') value = target.checked
    else if (target.type === 'number') value = target.value === '' ? null : target.valueAsNumber
  } else if (key === 'subrenderWorkers') {
    value = Number(target.value)
  } else if (target.value === '') {
    value = null
  }
  if (
    typeof value === 'number' &&
    (!Number.isFinite(value) || (field?.control === 'integer' && !Number.isSafeInteger(value)))
  ) {
    setNotice(`Enter a valid number for ${field?.label ?? key}.`, true)
    return
  }
  setLaunchOptionValue(key, value)
}

async function replaceSettings(command: 'apply_ps5_pro_preset' | 'restore_settings_backup'): Promise<void> {
  if (ps5PresetDisabled()) return
  const dataDir = config.paths.dataDir
  const applying = command === 'apply_ps5_pro_preset'
  const focusId = document.querySelector<HTMLButtonElement>('.ps5-pro-preset button:focus')?.id
  ps5PresetBusy = true
  updateChrome()
  void flushSettingWrites()
  await queueSettingsWrite(async previousSaved => {
    if (!previousSaved) return
    values = await invoke<Values>(command, { dataDir })
    hasSettingsBackup = applying
    setNotice(
      applying
        ? 'PS5 Pro Preset applied (previous settings backed up to settings-old.ini)'
        : 'Previous settings.ini restored',
    )
  })
  ps5PresetBusy = false
  updateChrome()
  refreshSettingsViewPreservingFocus()
  if (focusId && document.activeElement === document.body) {
    ;(el(focusId) ?? el('apply-ps5-pro-preset'))?.focus({ preventScroll: true })
  }
}

const PRESET_SETTING_KEYS = [
  'upscaler',
  'upscaler_mode',
  'upscaler_sharpening',
  'frame_generation',
  'frame_generator',
  'ray_reconstruction',
  'reflex',
  'texture_detail',
  'rain_fix',
  'draw_scale',
  'crowd_density',
  'traffic_density',
]

function presetSelectHtml(attr: 'launch' | 'setting', field: string, current: string, options: [string, string][]): string {
  const dataAttr = attr === 'launch' ? `data-preset-launch="${esc(field)}"` : `data-preset-setting="${esc(field)}"`
  return `<div class="select-wrap"><select class="select-native" ${dataAttr}>${options
    .map(([value, label]) => `<option value="${esc(value)}"${current === value ? ' selected' : ''}>${esc(label)}</option>`)
    .join('')}</select><span class="select-chevron">${icons.chevron}</span></div>`
}

function presetToggleHtml(field: keyof PresetLaunch, label: string, checked: boolean): string {
  return `<label class="preset-toggle"><span>${esc(label)}</span><span class="switch"><input type="checkbox" data-preset-launch="${esc(field)}"${checked ? ' checked' : ''}><span class="switch-track"></span></span></label>`
}

function renderPresetEditor(preset: PerformancePreset): string {
  const d = presetDraft && presetDraft.id === preset.id ? presetDraft : preset
  const launch = d.launch
  const dlssPresetOpts: [string, string][] = [
    ['default', 'Default (M)'],
    ['M', 'M'],
    ['L', 'L'],
    ['K', 'K'],
    ['J', 'J'],
    ['E', 'E'],
    ['D', 'D'],
    ['C', 'C'],
    ['B', 'B'],
    ['A', 'A'],
  ]
  const workerOpts: [string, string][] = [['0', 'Auto'], ['5', '5'], ['6', '6'], ['7', '7'], ['8', '8']]
  const int8Opts: [string, string][] = [
    ['off', 'Off (Stock FP16)'],
    ['auto-precision', 'Auto · Precision (INT8)'],
    ['auto-performance', 'Auto · Performance (INT8 2:4)'],
    ['m-int8', 'Preset M · Precision (INT8)'],
    ['m-perf', 'Preset M · Performance (INT8 2:4)'],
    ['l-int8', 'Preset L · Precision (INT8)'],
    ['l-perf', 'Preset L · Performance (INT8 2:4)'],
  ]
  const settingOptions = (key: string): [string, string][] => {
    const def = definitions.get(key)
    const opts: [string, string][] = [['default', 'Runtime default (Auto)']]
    const choices = def?.choices?.length ? def.choices : [d.settings[key] ?? 'default']
    for (const choice of choices) {
      if (choice !== 'default') opts.push([choice, formatChoiceLabel(choice)])
    }
    return opts
  }
  const settingValue = (key: string) => d.settings[key] ?? 'default'
  return `
    <div class="preset-editor" id="preset-editor">
      <div class="preset-editor-head">
        <span class="card-title">Edit preset${d.id === 'custom' ? ' · Custom' : ` · ${esc(d.name)}`}</span>
        <span class="runtime-tag">Real launcher fields and settings.ini keys only</span>
      </div>
      <div class="preset-form-grid">
        <label class="preset-field">Preset name
          <input class="input" type="text" maxlength="60" data-preset-field="name" value="${esc(d.name)}"${d.id === 'custom' ? '' : ' disabled'} title="${d.id === 'custom' ? '' : 'Built-in preset names stay fixed; edit its fields instead.'}">
        </label>
        <label class="preset-field is-wide">Description
          <input class="input" type="text" maxlength="500" data-preset-field="description" value="${esc(d.description)}">
        </label>
      </div>
      <div class="preset-subhead">Launcher launch options</div>
      <div class="preset-form-grid">
        <label class="preset-field">Console profile
          ${presetSelectHtml('launch', 'console', launch.console ?? '', [['series-x', 'Series X'], ['series-s', 'Series S']])}
        </label>
        <label class="preset-field">DLSS render preset
          ${presetSelectHtml('launch', 'dlssPreset', launch.dlssPreset ?? 'default', dlssPresetOpts)}
        </label>
        <label class="preset-field">Subrender workers
          ${presetSelectHtml('launch', 'subrenderWorkers', String(launch.subrenderWorkers ?? 0), workerOpts)}
        </label>
        <label class="preset-field">Texture streaming policy
          ${presetSelectHtml('launch', 'texturePolicy', launch.texturePolicy ?? '', [['', 'Auto (runtime default)'], ['vram', 'vram'], ['full', 'full (experimental)']])}
        </label>
        <label class="preset-field">DLSS INT8 (RTX 20/30)
          ${presetSelectHtml('launch', 'dlssInt8', launch.dlssInt8 ?? 'off', int8Opts)}
        </label>
        <label class="preset-field">VRAM mip cache (MB, empty = Auto)
          <input class="input" type="number" min="1" step="1" data-preset-launch="keptMipsMb" value="${launch.keptMipsMb ?? ''}" placeholder="Auto">
        </label>
        <label class="preset-field">Stream budget (MB, empty = Auto)
          <input class="input" type="number" min="1" step="1" data-preset-launch="streamBudget" value="${launch.streamBudget ?? ''}" placeholder="Auto">
        </label>
        <label class="preset-field">Card VRAM budget (MB, empty = Auto)
          <input class="input" type="number" min="1" step="1" data-preset-launch="cardBudget" value="${launch.cardBudget ?? ''}" placeholder="Auto">
        </label>
      </div>
      <div class="preset-toggle-grid">
        ${presetToggleHtml('perfOverlay', 'FPS overlay on start (F9)', !!launch.perfOverlay)}
        ${presetToggleHtml('useMfgUnlocker', 'MFG-Unlocker (DLSS FG on RTX 20/30/40)', !!launch.useMfgUnlocker)}
        ${presetToggleHtml('asyncCompute', 'Async compute queue', !!launch.asyncCompute)}
        ${presetToggleHtml('lazyPipelines', 'Lazy pipeline compilation', !!launch.lazyPipelines)}
        ${presetToggleHtml('allowTearing', 'Allow tearing (VRR)', !!launch.allowTearing)}
        ${presetToggleHtml('vsync', 'VSync', !!launch.vsync)}
        ${presetToggleHtml('quadPrewarm', 'LOD quad prewarm (experimental)', !!launch.quadPrewarm)}
        ${presetToggleHtml('weatherFix', 'Dynamic Weather Fix (experimental)', !!launch.weatherFix)}
        ${presetToggleHtml('rainFix', 'Rain Fix (opt-in, LARP_RAIN_FIX)', !!launch.rainFix)}
      </div>
      <p class="preset-note">Ray tracing: hardware RT only (Sub-Box has no supported RT-off path). Frame Warp is F10/ini-only in the runtime schema and is not set by presets. Resolution, ultrawide, HDR and display refresh remain display preferences in Quick settings.</p>
      <div class="preset-subhead">Runtime settings.ini</div>
      <div class="preset-form-grid">
        ${PRESET_SETTING_KEYS.map(
          key => `<label class="preset-field">${esc(definitions.get(key)?.label ?? key)}
            ${presetSelectHtml('setting', key, settingValue(key), settingOptions(key))}
          </label>`,
        ).join('')}
      </div>
      <div class="preset-editor-actions">
        <button type="button" class="btn sm primary" data-action="preset-save" data-preset-id="${esc(d.id)}"${presetBusy ? ' disabled' : ''}>${icons.check}<span>Save preset</span></button>
        <button type="button" class="btn sm ghost" data-action="preset-cancel">Cancel</button>
        ${config.presets.overrides[d.id] ? `<button type="button" class="btn sm" data-action="preset-reset" data-preset-id="${esc(d.id)}"${presetBusy ? ' disabled' : ''}>Reset to built-in</button>` : ''}
      </div>
    </div>`
}

function renderPresetsSection(): string {
  if (!presets.length) return ''
  const busy = presetBusy || isBusyProcess() || runtimeBusy
  const activeId = config.presets?.activeId ?? null
  const activeName = activeId ? presets.find(preset => preset.id === activeId)?.name ?? activeId : 'Default profile · Subzki Quality'
  const cards = presets
    .map(preset => {
      const edited = Boolean(config.presets?.overrides?.[preset.id])
      const applied = activeId === preset.id
      const isDefault = activeId === null && preset.id === 'subzki-quality'
      const tags = [
        applied ? '<span class="runtime-tag setup-tag-ok">Last applied</span>' : '',
        isDefault ? '<span class="runtime-tag setup-tag-ok">Default profile</span>' : '',
        edited ? '<span class="runtime-tag">Edited</span>' : '',
        preset.id === 'subzki-experimental' ? '<span class="runtime-tag setup-tag-warn">Experimental</span>' : '',
        preset.id === 'custom' ? '<span class="runtime-tag">User preset</span>' : '',
      ]
        .filter(Boolean)
        .join('')
      return `<article class="preset-item${applied ? ' is-applied' : ''}">
        <div class="preset-head">
          <span class="preset-name">${esc(preset.name)}</span>
          ${tags}
        </div>
        <p class="preset-desc">${esc(preset.description)}</p>
        <div class="preset-actions">
          <button type="button" class="btn sm primary" data-action="preset-apply" data-preset-id="${esc(preset.id)}"${busy ? ' disabled' : ''} title="Apply this preset to the launcher config and settings.ini">${icons.play}<span>Apply</span></button>
          <button type="button" class="btn sm" data-action="preset-edit" data-preset-id="${esc(preset.id)}"${busy ? ' disabled' : ''}>Edit</button>
          ${edited ? `<button type="button" class="btn sm ghost" data-action="preset-reset" data-preset-id="${esc(preset.id)}"${busy ? ' disabled' : ''}>Reset</button>` : ''}
        </div>
      </article>`
    })
    .join('')
  const editing = presetEditing ? presetDraft ?? presets.find(preset => preset.id === presetEditing) ?? null : null
  return `
    <section class="quick-card presets-panel" id="presets-section" aria-label="Performance presets">
      <div class="section-head">
        <h2 class="section-title">Performance presets</h2>
        <span class="preset-active-label">${esc(activeName)}</span>
        <button type="button" class="btn sm" data-action="preset-capture-custom"${busy ? ' disabled' : ''} title="Snapshot the current launcher fields and settings.ini values into Custom">Capture current as Custom</button>
      </div>
      <p class="preset-intro">Editable Subzki profiles wired to real launcher fields and settings.ini keys. Capability gates adapt DLSS-only fields on non-NVIDIA GPUs, enforce the Series S Native/DLAA gate and report every adaptation; no performance is promised.</p>
      <div class="preset-grid">${cards}</div>
      ${editing ? renderPresetEditor(editing) : ''}
    </section>`
}

async function applyPreset(id: string): Promise<void> {
  if (presetBusy || isBusyProcess() || runtimeBusy) return
  presetBusy = true
  updateChrome()
  try {
    const outcome = await invoke<ApplyPresetOutcome>('apply_preset', { config, id })
    config = outcome.config
    presets = outcome.presets
    if (outcome.settingsWritten) values = outcome.settings
    const name = presets.find(preset => preset.id === id)?.name ?? id
    const lines = [`Applied ${name}.`]
    if (outcome.warnings.length) lines.push(...outcome.warnings)
    setNotice(lines.join('\n'), !outcome.settingsWritten)
  } catch (error) {
    setNotice(error, true)
  } finally {
    presetBusy = false
    if (tab === 'Play') renderPane()
    else if (tab === 'Settings') refreshSettingsViewPreservingFocus()
    updateChrome()
  }
}

async function applyBestPreset(): Promise<void> {
  await applyPreset('subzki-quality')
}

async function resetActiveSettingsTab(): Promise<void> {
  if (settingsTab === 'keybinds') {
    capturingBind = null
    savingCount++
    updateSyncPill()
    try {
      const payload = await invoke<BindingsPayload>('reset_bindings', {
        bindingsPath: config.paths.bindings,
        gameDir: config.paths.gameDir,
      })
      bindingsState = payload.bindings
      bindingsPath = payload.path
      bindingsExists = payload.exists
      bindingsError = undefined
      if (!config.paths.bindings && payload.path) {
        config.paths.bindings = payload.path
        await invoke<void>('save_config', { config })
      }
      drawSettingsTabContent()
      flashSaved('Keybinds reset')
    } catch (error) {
      setNotice(error, true)
    } finally {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
    }
    return
  }

  const resetKeys = (keys: string[]) => {
    let launchChanged = false
    for (const key of keys) {
      if (key === 'resolution') {
        config.launch.resolution = boot.defaultLaunch.resolution
        launchChanged = true
        continue
      }
      const def = definitions.get(key)
      if (def && !def.launchOnly) {
        delete values[key]
        pendingSettingWrites[key] = 'default'
      } else if (key in boot.defaultLaunch) {
        Object.assign(config.launch, { [key]: boot.defaultLaunch[key as keyof LaunchOptions] })
        launchChanged = true
      }
    }
    return launchChanged
  }

  let launchChanged = false
  let tabLabel = ''
  if (settingsTab === 'graphics') {
    tabLabel = 'Graphics'
    launchChanged = resetKeys([...graphicsTabFields, ...hdrTuningFields, ...postfxFields, ...worldFields])
  } else if (settingsTab === 'upscaling') {
    tabLabel = 'Upscaling & Frame Gen'
    launchChanged = resetKeys(upscalingTabFields)
  } else if (settingsTab === 'advanced') {
    tabLabel = 'Advanced'
    const allAdv = [
      ...advancedEngineFields,
      ...advancedOverrideFields,
      ...[...definitions.values()].filter(d => d.advanced).map(d => d.key),
    ]
    launchChanged = resetKeys(allAdv)
  }

  drawSettingsTabContent()
  if (launchChanged) await saveConfig(`${tabLabel} reset`)
  await flushSettingWrites(`${tabLabel} reset`)
}

/* ============================================================================
 * PC Setup
 * ============================================================================ */

let setupChecks: SetupCheck[] = []
let setupLoading = false
let setupBusy: string | null = null
let setupResults: Record<string, string> = {}
let saveSources: SaveSource[] | null = null
let savesExtra: string | null = null
let vodkaPreview: VodkaProfilePreview | null = null
let vodkaCustomDir: string | null = null
let vodkaOptions: VodkaImportOptions = {
  saves: true,
  settings: true,
  bindings: true,
  launcherOptions: true,
}
let vodkaOptionsInit = false
let vodkaImporting = false
let vodkaReport: VodkaImportReport | null = null
let vodkaError: string | null = null

async function refreshVodkaPreview(): Promise<void> {
  try {
    const preview = await invoke<VodkaProfilePreview>('inspect_vodka_profile', {
      dataDir: config.paths.dataDir,
      customDir: vodkaCustomDir,
    })
    vodkaPreview = preview
    if (!vodkaOptionsInit || vodkaCustomDir !== null) {
      vodkaOptions = {
        saves: preview.saveFiles > 0,
        settings: preview.hasSettingsIni,
        bindings: preview.hasBindingsIni,
        launcherOptions: preview.hasLauncherConfig,
      }
      vodkaOptionsInit = true
    }
  } catch (error) {
    vodkaError = String(error)
  }
}

/** Mirrors `pcsetup::recommended_preset` (Rust): console and texture detail by VRAM. */
function recommendedPreset(): { console: string; texture: string } | null {
  const gb = (hardware?.vramBytes ?? 0) / 2 ** 30
  if (gb <= 0) return null
  if (gb < 7) return { console: 'series-s', texture: '2 levels down' }
  if (gb < 11) return { console: 'series-s', texture: 'default' }
  return null
}

async function refreshSetup(): Promise<void> {
  if (setupLoading) return
  setupLoading = true
  if (tab === 'Setup') renderPane()
  try {
    const [checks, saves] = await Promise.all([
      invoke<SetupCheck[]>('pc_checks', {
        config,
        console: config.launch.console,
        texture: settingValue('texture_detail'),
      }),
      config.paths.dataDir
        ? invoke<SaveSource[]>('find_saves', { dataDir: config.paths.dataDir, extra: savesExtra })
        : Promise.resolve([] as SaveSource[]),
      refreshVodkaPreview(),
    ])
    setupChecks = checks
    saveSources = saves
  } catch (error) {
    setNotice(error, true)
  } finally {
    setupLoading = false
    if (tab === 'Setup') renderPane()
    updateSetupBadge()
  }
}

function updateSetupBadge(): void {
  const badge = el('nav-badge-setup')
  if (!badge) return
  const problems = setupChecks.filter(c => c.status === 'bad' || c.status === 'warn').length
  badge.hidden = problems === 0
  badge.textContent = String(problems)
}

async function applySetupFix(id: string): Promise<boolean> {
  setupBusy = id
  if (tab === 'Setup') renderPane()
  try {
    if (id === 'preset') {
      const preset = recommendedPreset()
      if (preset) {
        if (config.launch.console !== preset.console) {
          config.launch.console = preset.console
          await saveConfig('Console: Series S')
        }
        dropNativeOnSeriesS()
        if (preset.texture !== 'default' && settingValue('texture_detail') !== preset.texture) {
          saveTitleSetting('texture_detail', preset.texture, 'Texture Detail')
          await flushSettingWrites('Recommended settings')
        }
      }
      setupResults[id] = 'Recommended settings applied.'
    } else if (id === 'gpu') {
      await invoke<void>('open_link', { name: 'larpcity-releases' })
    } else if (id === 'driver') {
      await invoke<void>('open_link', { name: 'nvidia-driver' })
    } else if (id === 'vcredist') {
      await invoke<void>('open_link', { name: 'vcredist-x64' })
    } else {
      setupResults[id] = await invoke<string>('pc_fix', { config, id })
    }
    return true
  } catch (error) {
    setupResults[id] = String(error)
    return false
  } finally {
    setupBusy = null
  }
}

async function applyAllSetupFixes(): Promise<void> {
  // Links (AMD notice, driver page, VC++ download) are not fixes: leave them to their buttons.
  const fixable = setupChecks.filter(c => c.fix && c.id !== 'gpu' && c.id !== 'driver' && c.id !== 'vcredist')
  for (const check of fixable) await applySetupFix(check.id)
  await refreshSetup()
  const reboot = fixable.some(c => c.reboot)
  setNotice(reboot ? 'Recommended fixes applied. Restart Windows so the pagefile / GPU scheduling changes take effect.' : 'Recommended fixes applied.')
}

function renderSetupRow(check: SetupCheck): string {
  const dot = check.status === 'ok' ? 'ok' : check.status === 'info' ? 'hollow' : 'warn'
  const label = check.status === 'ok' ? 'OK' : check.status === 'bad' ? 'Fix needed' : check.status === 'warn' ? 'Recommended' : 'Info'
  const busy = setupBusy === check.id
  const result = setupResults[check.id]
  const flags = [check.admin ? 'asks for admin' : '', check.reboot ? 'needs a restart' : ''].filter(Boolean).join(' · ')
  return `
    <article class="runtime-row setup-row" data-status="${esc(check.status)}">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${dot}"></span>
          <h2 class="runtime-title">${esc(check.title)}</h2>
          <span class="runtime-tag setup-tag-${esc(check.status)}">${label}</span>
        </div>
        <p class="runtime-detail">${esc(check.detail)}</p>
        ${result ? `<p class="runtime-files-note">${esc(result)}</p>` : ''}
      </div>
      <div class="runtime-actions">
        ${
          check.fix
            ? `<button type="button" class="btn sm ${check.status === 'bad' ? 'primary' : ''}" data-action="setup-fix" data-fix="${esc(check.id)}"${busy || setupBusy ? ' disabled' : ''} title="${esc(flags)}">
                ${busy ? icons.refresh : icons.check}<span>${esc(busy ? 'Applying…' : check.fix)}</span>
              </button>`
            : ''
        }
        ${
          check.id === 'shaders' && check.status !== 'ok'
            ? `<button type="button" class="btn sm ${check.fix ? '' : 'primary'}" data-tab="Runtimes">${icons.runtimes}<span>Open Runtimes</span></button>`
            : ''
        }
        ${flags && check.fix ? `<span class="setup-flags">${esc(flags)}</span>` : ''}
      </div>
    </article>`
}

function renderSandboxSlotCard(): string {
  const s = sandboxSlot
  const detached = Boolean(s?.detached || s?.gameRunning || isBusyProcess() || runtimeBusy)
  const statusDot = s?.exists ? 'ok' : 'warn'
  const statusText = !s
    ? 'Checking SARC0014…'
    : s.exists
      ? `Ready · ${s.fileCount} file${s.fileCount === 1 ? '' : 's'} · ${formatBytes(s.sizeBytes)}${s.lastModified ? ` · updated ${new Date(s.lastModified * 1000).toLocaleString()}` : ''}`
      : 'Not created yet — click Create / Backup to initialize safely'
  const editorHint = s?.saveEditorAvailable
    ? `Local save-garage detected`
    : 'save-garage not found locally (workspaces/mod-vault/save-garage)'
  return `
    <section class="card" aria-label="SARC0014 Sandbox Slot">
      <div class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="dot ${statusDot}"></span>
            <span class="card-title">SARC0014 Sandbox Slot</span>
            ${detached ? '<span class="runtime-tag">Disconnected</span>' : '<span class="runtime-tag">Writable</span>'}
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text">${esc(statusText)}. SARC0000–SARC0013 and SARC0015 are never modified.</span>
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text">${esc(editorHint)}${s?.gameRunning ? ' · Game running (writes locked).' : ''}</span>
          </div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm primary" data-action="saves-sandbox-create"${sandboxBusy || detached ? ' disabled' : ''}>
            ${icons.saves}<span>Create / Backup</span>
          </button>
          <button type="button" class="btn sm" data-action="saves-sandbox-editor"${sandboxBusy ? ' disabled' : ''}>
            ${icons.folder}<span>Open Save Editor</span>
          </button>
          <button type="button" class="btn sm${detached ? ' primary' : ''}" data-action="saves-sandbox-detach"${sandboxBusy || s?.gameRunning ? ' disabled' : ''}>
            <span>${detached ? 'Reconnect writes' : 'Disconnect while playing'}</span>
          </button>
        </div>
      </div>
    </section>`
}

function renderSaves(): string {
  if (!config.paths.dataDir) return ''
  const list = saveSources ?? []
  const rows = list.length
    ? list
        .map(src => {
          const when = src.newest ? new Date(src.newest * 1000).toLocaleString() : 'unknown date'
          return `
            <article class="runtime-row">
              <div class="runtime-info">
                <div class="runtime-title-line">
                  <span class="dot ok"></span>
                  <h2 class="runtime-title">${esc(src.label)}</h2>
                  <span class="runtime-tag">${src.slots} save${src.slots === 1 ? '' : 's'}</span>
                </div>
                <p class="runtime-detail">${esc(src.dataDir)} · newest ${esc(when)}</p>
                ${setupResults['saves:' + src.dataDir] ? `<p class="runtime-files-note">${esc(setupResults['saves:' + src.dataDir])}</p>` : ''}
              </div>
              <div class="runtime-actions">
                <button type="button" class="btn sm primary" data-action="saves-import-source" data-source="${esc(src.dataDir)}"${setupBusy ? ' disabled' : ''}>
                  ${icons.download}<span>Import saves</span>
                </button>
              </div>
            </article>`
        })
        .join('')
    : `<div class="empty-state">${saveSources === null ? 'Looking for LarpCity saves…' : 'No LarpCity saves found automatically. Pick the LarpCity folder (the one with larp.exe or its data folder).'}</div>`
  return `
    <section class="runtimes-header-bar">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Coming from LarpCity?</span>
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text">Bring your story saves over. Your current Sub-Box saves are backed up first, never deleted.</span></div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="saves-browse">${icons.folder}<span>Pick folder</span></button>
      </div>
    </section>
    <section class="card" aria-label="LarpCity saves">${rows}</section>
    ${renderSandboxSlotCard()}`
}

function renderVodkaMigration(): string {
  const p = vodkaPreview
  const hasAny = Boolean(p?.found)
  const savesAvail = Boolean(p && p.saveFiles > 0)
  const settingsAvail = Boolean(p?.hasSettingsIni)
  const bindingsAvail = Boolean(p?.hasBindingsIni)
  const configAvail = Boolean(p?.hasLauncherConfig)

  const canImport =
    hasAny &&
    !vodkaImporting &&
    !setupBusy &&
    ((vodkaOptions.saves && savesAvail) ||
      (vodkaOptions.settings && settingsAvail) ||
      (vodkaOptions.bindings && bindingsAvail) ||
      (vodkaOptions.launcherOptions && configAvail))

  const savesMeta = !p
    ? 'Scanning…'
    : savesAvail
      ? `${p.saveSlots > 0 ? `${p.saveSlots} story slot${p.saveSlots === 1 ? '' : 's'} · ` : ''}${p.saveFiles} file${p.saveFiles === 1 ? '' : 's'} (${formatBytes(p.saveBytes)})`
      : 'No save files detected'
  const settingsMeta = !p
    ? 'Scanning…'
    : settingsAvail
      ? 'settings.ini detected (graphics & engine overrides)'
      : 'No settings.ini detected'
  const bindingsMeta = !p
    ? 'Scanning…'
    : bindingsAvail
      ? `bindings.ini detected`
      : 'No custom bindings.ini detected'
  const launchMeta = !p
    ? 'Scanning…'
    : configAvail
      ? `${p.detectedOptionsSummary || 'launcher-config.json detected'} · keeps the selected runtime & Sub-Box theme`
      : 'No launcher-config.json detected'

  const statusPill = !p
    ? `<span class="readiness-pill"><span class="dot hollow"></span><span>Scanning…</span></span>`
    : p.sameAsCurrent
      ? `<span class="readiness-pill"><span class="dot warn"></span><span>Same as Sub-Box profile</span></span>`
      : p.found
        ? `<span class="readiness-pill"><span class="dot ok"></span><span>${p.autoDetected ? 'VODKA detected' : 'Folder ready'}</span></span>`
        : `<span class="readiness-pill"><span class="dot hollow"></span><span>Not found automatically</span></span>`

  const sourceLine = p?.sourceDir
    ? esc(p.sourceDir)
    : 'Pick your %APPDATA%\\app.skuza.vodka folder to import.'

  const bodyHtml = !p
    ? `<div class="empty-state">Looking for an existing VODKA profile…</div>`
    : p.sameAsCurrent
      ? `<div class="empty-state">The selected folder is already Sub-Box's own profile folder. Pick your VODKA folder instead (typically <code>%APPDATA%\\app.skuza.vodka</code>).</div>`
      : !p.found
        ? `<div class="empty-state">No VODKA profile found at <code>${esc(p.sourceDir || '%APPDATA%\\app.skuza.vodka')}</code>. Use <strong>Pick VODKA folder</strong> to select it manually.</div>`
        : `
          <div class="vodka-opt-grid">
            <label class="vodka-opt-tile${savesAvail ? '' : ' is-disabled'}${vodkaOptions.saves && savesAvail ? ' is-checked' : ''}">
              <input type="checkbox" data-vodka-opt="saves"${vodkaOptions.saves && savesAvail ? ' checked' : ''}${savesAvail && !vodkaImporting ? '' : ' disabled'}>
              <span class="vodka-opt-copy">
                <span class="vodka-opt-title">Game Saves</span>
                <span class="vodka-opt-meta">${esc(savesMeta)}</span>
              </span>
            </label>
            <label class="vodka-opt-tile${settingsAvail ? '' : ' is-disabled'}${vodkaOptions.settings && settingsAvail ? ' is-checked' : ''}">
              <input type="checkbox" data-vodka-opt="settings"${vodkaOptions.settings && settingsAvail ? ' checked' : ''}${settingsAvail && !vodkaImporting ? '' : ' disabled'}>
              <span class="vodka-opt-copy">
                <span class="vodka-opt-title">Graphics &amp; Game Settings</span>
                <span class="vodka-opt-meta">${esc(settingsMeta)}</span>
              </span>
            </label>
            <label class="vodka-opt-tile${bindingsAvail ? '' : ' is-disabled'}${vodkaOptions.bindings && bindingsAvail ? ' is-checked' : ''}">
              <input type="checkbox" data-vodka-opt="bindings"${vodkaOptions.bindings && bindingsAvail ? ' checked' : ''}${bindingsAvail && !vodkaImporting ? '' : ' disabled'}>
              <span class="vodka-opt-copy">
                <span class="vodka-opt-title">Controls / Keybinds</span>
                <span class="vodka-opt-meta">${esc(bindingsMeta)}</span>
              </span>
            </label>
            <label class="vodka-opt-tile${configAvail ? '' : ' is-disabled'}${vodkaOptions.launcherOptions && configAvail ? ' is-checked' : ''}">
              <input type="checkbox" data-vodka-opt="launcherOptions"${vodkaOptions.launcherOptions && configAvail ? ' checked' : ''}${configAvail && !vodkaImporting ? '' : ' disabled'}>
              <span class="vodka-opt-copy">
                <span class="vodka-opt-title">Game Paths &amp; Launch Options</span>
                <span class="vodka-opt-meta">${esc(launchMeta)}</span>
              </span>
            </label>
          </div>
          <div class="vodka-migrate-footer">
            <div class="vodka-safety-pill">
              <span class="dot ok"></span>
              <span>Copy-only · VODKA files are never modified · Automatic backup created before writing</span>
            </div>
            <button type="button" class="btn primary" data-action="vodka-import"${canImport ? '' : ' disabled'}>
              ${vodkaImporting ? icons.refresh : icons.download}
              <span>${vodkaImporting ? 'Importing…' : 'Import Selected from VODKA'}</span>
            </button>
          </div>`

  const feedbackHtml = vodkaError
    ? `<div class="vodka-report-banner is-error"><strong>Import failed:</strong> ${esc(vodkaError)}</div>`
    : vodkaReport
      ? `<div class="vodka-report-banner is-ok">
          <strong>Imported ${vodkaReport.filesCopied} file${vodkaReport.filesCopied === 1 ? '' : 's'} from VODKA</strong>
          <span>${esc(vodkaReport.importedSections.join(' · '))}</span>
          <small>Sub-Box backup saved to: <code>${esc(vodkaReport.backupPath)}</code></small>
        </div>`
      : ''

  return `
    <section class="runtimes-header-bar" id="vodka-migrate-section">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Migrate from VODKA</span>
          ${statusPill}
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text">${sourceLine}</span></div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="vodka-rescan"${vodkaImporting ? ' disabled' : ''}>${icons.refresh}<span>Rescan</span></button>
        <button type="button" class="btn sm" data-action="vodka-browse"${vodkaImporting ? ' disabled' : ''}>${icons.folder}<span>Pick VODKA folder</span></button>
      </div>
    </section>
    <section class="card vodka-migrate-card" aria-label="Migrate from VODKA">
      ${bodyHtml}
      ${feedbackHtml}
    </section>`
}

function renderAboutCard(): string {
  const version = esc(boot?.appVersion ?? '0.1.0')
  return `
    <section class="runtimes-header-bar" id="about-section">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">About Sub-Box</span>
          <span class="runtime-tag">GPL-3.0-or-later</span>
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text">Sub-Box launcher v${version} · part of the Sub-Box / Subzki project. Not affiliated with Rockstar Games or Take-Two Interactive.</span></div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="open-link" data-link="upstream-tequila" title="Upstream Tequila launcher source (GPL-3.0)">${icons.info}<span>Tequila source</span></button>
        <button type="button" class="btn sm" data-action="open-link" data-link="upstream-vodka" title="Upstream VODKA project">${icons.info}<span>VODKA upstream</span></button>
      </div>
    </section>
    <section class="card" aria-label="Licence and attribution">
      <article class="runtime-row">
        <div class="runtime-info">
          <div class="runtime-title-line">
            <span class="dot ok"></span>
            <h2 class="runtime-title">Licence &amp; attribution</h2>
          </div>
          <p class="runtime-detail">Sub-Box is free software under the GNU General Public License v3.0 or later. It is derived from the Tequila launcher (recompdev/tequila, GPL-3.0), built on VODKA / larp community work. Upstream copyright and licence notices are kept in LICENSE and UPSTREAM-README.md. No game files are included.</p>
        </div>
      </article>
    </section>`
}

function renderSetup(): string {
  const problems = setupChecks.filter(c => c.status === 'bad' || c.status === 'warn')
  const fixable = setupChecks.filter(c => c.fix && c.id !== 'gpu' && c.id !== 'driver' && c.id !== 'vcredist')
  const needsAdmin = fixable.some(c => c.admin)
  const list = setupChecks.length
    ? setupChecks.map(renderSetupRow).join('')
    : `<div class="empty-state">${setupLoading ? 'Checking your PC…' : 'Press Recheck to check your PC.'}</div>`
  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">PC Setup</span>
            <span class="readiness-pill">
              <span class="dot ${problems.length ? 'warn' : setupChecks.length ? 'ok' : 'hollow'}"></span>
              <span>${setupLoading ? 'Checking…' : problems.length ? `${problems.length} to look at` : setupChecks.length ? 'All good' : 'Not checked'}</span>
            </span>
          </div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">${needsAdmin ? 'Some fixes ask for administrator approval once. ' : ''}Nothing changes until you press a button.</span></div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="setup-recheck"${setupLoading ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
          <button type="button" class="btn primary" data-action="setup-apply-all"${!fixable.length || setupBusy || setupLoading ? ' disabled' : ''}>
            ${icons.check}<span>${fixable.length ? `Apply all recommended (${fixable.length})` : 'Nothing to fix'}</span>
          </button>
        </div>
      </section>
      <section class="card" aria-label="PC checks">${list}</section>
      ${renderAdapterDriversCard()}
      ${renderVodkaMigration()}
      ${renderSaves()}
      ${renderSaveBackups()}
      ${renderAboutCard()}
    </div>`
}

function selectTab(next: Tab, focus = false): void {
  if (tab !== next) {
    tab = next
    if (notice && !notice.error) setNotice()
    renderPane()
    const canvas = el('canvas')
    if (canvas) canvas.scrollTop = 0
    if (tab === 'Settings' || tab === 'Play') void refreshSettings()
    if (tab === 'Runtimes' && !runtimeBusy) void refreshRuntimes()
    if (tab === 'Builds') {
      if (!buildsBusy) void refreshBuilds()
      void refreshBuildSnapshots(false)
    }
    if (tab === 'Cache' && !cacheBusy) void refreshCache()
    if (tab === 'Setup') {
      void refreshSetup()
      void refreshBackupState(false)
    }
    if (tab === 'Mods') {
      modReplace = undefined
      void refreshMods()
    }
    if (tab === 'Saves') {
      void refreshSaveStudio()
      void refreshBackupState(false)
      void refreshSaveKeyStatus()
    }
  }
  if (focus) el('tab-' + next)?.focus()
}

/* ============================================================================
 * Named Actions
 * ============================================================================ */

async function runAction(name: string, triggerBtn?: HTMLButtonElement): Promise<void> {
  switch (name) {
    case 'dismiss-notice':
      setNotice()
      break
    case 'builds-refresh':
      await refreshBuilds()
      break
    case 'builds-import-zip':
    case 'builds-import-folder': {
      if (buildsBusy || isBusyProcess() || runtimeBusy) break
      const isZip = name === 'builds-import-zip'
      const chosen = await open({
        title: isZip ? 'Import a Subzki runtime build ZIP' : 'Add a local build folder',
        directory: !isZip,
        multiple: false,
        filters: isZip ? [{ name: 'ZIP archives', extensions: ['zip'] }] : undefined,
      })
      if (typeof chosen !== 'string') break
      buildsBusy = true
      buildsError = undefined
      if (tab === 'Builds') renderPane()
      try {
        buildState = await invoke<BuildState>('import_build', { config, source: chosen, name: null })
        setNotice(isZip ? 'Build archive imported and verified. Activate it to use it.' : 'Build folder registered. Activate it to use it.')
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
      } finally {
        buildsBusy = false
        if (tab === 'Builds') renderPane()
        else if (tab === 'Play') updateFactsBar()
        updateChrome()
      }
      break
    }
    case 'builds-activate': {
      const id = triggerBtn?.dataset.buildId ?? ''
      if (!id || buildsBusy || isBusyProcess() || runtimeBusy) break
      buildsBusy = true
      buildsError = undefined
      if (tab === 'Builds') renderPane()
      try {
        const outcome = await invoke<ActivateOutcome>('activate_build', { config, id })
        config = outcome.config
        buildState = outcome.state
        const name = outcome.state.builds.find(build => build.id === id)?.name ?? 'build'
        buildsBusy = false
        await afterBuildSwitch(`Activated ${name}.`)
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
        buildsBusy = false
        if (tab === 'Builds') renderPane()
      }
      break
    }
    case 'builds-rollback': {
      if (buildsBusy || isBusyProcess() || runtimeBusy) break
      buildsBusy = true
      buildsError = undefined
      if (tab === 'Builds') renderPane()
      try {
        const outcome = await invoke<ActivateOutcome>('rollback_build', { config })
        config = outcome.config
        buildState = outcome.state
        const name = outcome.state.builds.find(build => build.active)?.name ?? 'the previous build'
        buildsBusy = false
        await afterBuildSwitch(`Rolled back to ${name}.`)
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
        buildsBusy = false
        if (tab === 'Builds') renderPane()
      }
      break
    }
    case 'builds-snapshot-save': {
      const id = triggerBtn?.dataset.buildId ?? ''
      if (!id || buildsBusy || isBusyProcess() || runtimeBusy) break
      buildsBusy = true
      buildsError = undefined
      if (tab === 'Builds') renderPane()
      try {
        const info = await invoke<BuildSnapshotInfo>('capture_build_snapshot', { config, buildId: id })
        buildSnapshots = { ...buildSnapshots, [info.buildId]: info }
        setNotice(`Saved configuration snapshot for ${info.buildName} (${info.settingsCount} settings.ini override(s)).`)
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
      } finally {
        buildsBusy = false
        if (tab === 'Builds') renderPane()
        updateChrome()
      }
      break
    }
    case 'builds-snapshot-restore': {
      const id = triggerBtn?.dataset.buildId ?? ''
      if (!id || buildsBusy || isBusyProcess() || runtimeBusy) break
      buildsBusy = true
      buildsError = undefined
      if (tab === 'Builds') renderPane()
      try {
        const outcome = await invoke<RestoreSnapshotOutcome>('restore_build_snapshot', { config, buildId: id })
        config = outcome.config
        if (outcome.settingsWritten) values = outcome.settings
        else void refreshSettings()
        const lines = [`Restored configuration snapshot for ${outcome.buildName}.`]
        if (outcome.warnings.length) lines.push(...outcome.warnings)
        setNotice(lines.join('\n'), !outcome.settingsWritten && outcome.warnings.some(w => w.includes('was not restored')))
        await refreshReady()
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
      } finally {
        buildsBusy = false
        if (tab === 'Builds') renderPane()
        else updateChrome()
      }
      break
    }
    case 'builds-forget': {
      const id = triggerBtn?.dataset.buildId ?? ''
      if (!id || buildsBusy || isBusyProcess() || runtimeBusy) break
      buildsBusy = true
      buildsError = undefined
      try {
        buildState = await invoke<BuildState>('forget_build', { config, id })
        setNotice('Registration removed. Build files were not deleted.')
      } catch (error) {
        buildsError = String(error)
        setNotice(error, true)
      } finally {
        buildsBusy = false
        if (tab === 'Builds') renderPane()
        else if (tab === 'Play') updateFactsBar()
        updateChrome()
      }
      break
    }
    case 'cache-refresh':
      await refreshCache()
      break
    case 'cache-verify-compat':
      await verifyCacheCompat()
      break
    case 'refresh-capabilities':
      await refreshCapabilities()
      break
    case 'profile-create': {
      const name = window.prompt('New profile name (max 40 chars):')
      if (!name?.trim()) break
      profileBusy = true
      try {
        profileState = await createProfile(name.trim(), config)
        setNotice(`Saved profile "${name.trim()}"`)
      } catch (error) {
        setNotice(error, true)
      } finally {
        profileBusy = false
        if (tab === 'Settings') renderPane()
      }
      break
    }
    case 'profile-rename': {
      const active = profileState.profiles.find(p => p.id === profileState.activeId)
      if (!active) break
      const name = window.prompt('Rename profile:', active.name)
      if (!name?.trim() || name.trim() === active.name) break
      profileBusy = true
      try {
        profileState = await renameProfile(active.id, name.trim())
        setNotice(`Renamed profile to "${name.trim()}"`)
      } catch (error) {
        setNotice(error, true)
      } finally {
        profileBusy = false
        if (tab === 'Settings') renderPane()
      }
      break
    }
    case 'profile-delete': {
      const active = profileState.profiles.find(p => p.id === profileState.activeId)
      if (!active) break
      if (!window.confirm(`Delete profile "${active.name}"?`)) break
      profileBusy = true
      try {
        profileState = await deleteProfile(active.id)
        setNotice(`Deleted profile "${active.name}"`)
      } catch (error) {
        setNotice(error, true)
      } finally {
        profileBusy = false
        if (tab === 'Settings') renderPane()
      }
      break
    }
    case 'profile-export': {
      const active = profileState.profiles.find(p => p.id === profileState.activeId)
      if (!active) break
      try {
        const json = await exportProfile(active.id)
        if (navigator.clipboard?.writeText) {
          await navigator.clipboard.writeText(json)
          setNotice(`Exported "${active.name}" JSON to clipboard (${json.length} bytes, local paths & DLC stripped).`)
        } else {
          setNotice(`Exported "${active.name}" JSON (${json.length} bytes).`)
        }
      } catch (error) {
        setNotice(error, true)
      }
      break
    }
    case 'profile-import': {
      try {
        const picked = await open({
          multiple: false,
          filters: [{ name: 'Sub-Box profile JSON', extensions: ['json'] }],
        })
        if (typeof picked !== 'string' || !picked) break
        profileBusy = true
        profileState = await importProfileFromPath(picked)
        setNotice('Imported profile (256 KiB cap verified; local paths & DLC isolated).')
      } catch (error) {
        setNotice(error, true)
      } finally {
        profileBusy = false
        if (tab === 'Settings') renderPane()
      }
      break
    }
    case 'cache-select-clearable':
      if (!cacheInventory) break
      cacheSelected = cacheInventory.categories.filter(cat => cat.clearable && cat.exists).map(cat => cat.id)
      cacheConfirm = false
      if (tab === 'Cache') renderPane()
      break
    case 'cache-select-none':
      cacheSelected = []
      cacheConfirm = false
      if (tab === 'Cache') renderPane()
      break
    case 'cache-clear-prompt':
      if (!cacheSelected.length || cacheBusy) break
      cacheConfirm = true
      if (tab === 'Cache') renderPane()
      break
    case 'cache-clear-cancel':
      cacheConfirm = false
      if (tab === 'Cache') renderPane()
      break
    case 'cache-clear-confirm': {
      if (!cacheSelected.length || cacheBusy) break
      cacheBusy = true
      cacheConfirm = false
      updateChrome()
      if (tab === 'Cache') renderPane()
      try {
        const outcome = await invoke<ClearCacheOutcome>('clear_cache', {
          config,
          request: { categories: cacheSelected, confirm: true },
        })
        cacheInventory = outcome.inventory
        cacheError = undefined
        const labels = outcome.cleared.map(item => item.label).join(', ')
        cacheSelected = []
        const errors = outcome.cleared.flatMap(item => item.errors)
        const message = `Cleared ${labels || 'cache'}: freed ${formatBytes(outcome.freedBytes)} (${outcome.filesRemoved} file(s)).`
        setNotice(errors.length ? `${message}\nSome files could not be removed:\n${errors.join('\n')}` : message, errors.length > 0)
      } catch (error) {
        cacheError = String(error)
        setNotice(error, true)
      } finally {
        cacheBusy = false
        if (tab === 'Cache') renderPane()
        updateChrome()
      }
      break
    }
    case 'cache-open-folder':
      try {
        await invoke<void>('open_cache_folder', { config })
      } catch (error) {
        setNotice(error, true)
      }
      break
    case 'cache-copy-dir':
      if (cacheInventory?.cacheDir) {
        await navigator.clipboard.writeText(cacheInventory.cacheDir)
        setNotice('Copied shader cache directory path.')
      }
      break
    case 'saves-backup-refresh':
      await Promise.all([refreshBackupState(false), refreshSaveStudio(false)])
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      break
    case 'saves-studio-refresh':
      await Promise.all([refreshSaveStudio(false), refreshBackupState(false)])
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      break
    case 'save-editor-key-recheck':
      await refreshSaveKeyStatus()
      break
    case 'save-editor-import-key': {
      if (saveKeyBusy) break
      const chosen = await open({
        title: 'Import save key file',
        multiple: false,
        filters: [{ name: 'Save key file', extensions: ['py', 'json'] }],
      })
      if (typeof chosen !== 'string') break
      saveKeyBusy = true
      saveKeyError = undefined
      if (tab === 'Saves') renderPane()
      updateChrome()
      try {
        const status = await invoke<SaveKeyStatus>('save_editor_import_keys', { path: chosen })
        saveKey = status
        saveKeyError = undefined
        setNotice(status.present ? 'Save key file imported.' : 'Save key file was not accepted; check the file and try again.', !status.present)
      } catch (error) {
        saveKeyError = String(error)
        setNotice(error, true)
      } finally {
        saveKeyBusy = false
        if (tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'save-editor-load-slot': {
      const slots = (saveStudio?.slots ?? []).filter(isEditableSaveSlot)
      const container = slots.find(row => row.container === saveEditorContainer)?.container ?? slots[0]?.container ?? ''
      if (!container) break
      saveEditorContainer = container
      await loadSaveEditorSlot(container)
      break
    }
    case 'save-editor-apply-prompt': {
      if (!saveEditorDetail || saveEditorApplyBusy) break
      const changed = saveEditorChangedFields()
      if (!changed.length || saveEditorInvalidFields(changed).length) break
      saveEditorConfirm = true
      saveEditorApplyError = undefined
      if (tab === 'Saves') renderPane()
      break
    }
    case 'save-editor-apply-cancel':
      saveEditorConfirm = false
      if (tab === 'Saves') renderPane()
      break
    case 'save-editor-discard-edits':
      if (saveEditorApplyBusy) break
      saveEditorEdits = {}
      saveEditorConfirm = false
      saveEditorApplyError = undefined
      if (tab === 'Saves') renderPane()
      break
    case 'save-editor-apply-confirm': {
      const detail = saveEditorDetail
      if (!detail || saveEditorApplyBusy) break
      if (isBusyProcess() || runtimeBusy) {
        setNotice('Stop the game before writing save edits.', true)
        break
      }
      const changed = saveEditorChangedFields()
      if (!changed.length || saveEditorInvalidFields(changed).length) break
      const edits: SaveEdit[] = []
      for (const field of changed) {
        if (field.kind === 'number') {
          const parsed = parseSaveEditorNumber(saveEditorEdits[field.id])
          if (parsed === null) break
          edits.push({ id: field.id, value: parsed })
        } else if (field.kind === 'bool') {
          edits.push({ id: field.id, value: saveBoolValue(saveEditorEdits[field.id]) })
        } else {
          edits.push({ id: field.id, value: String(saveEditorEdits[field.id] ?? '') })
        }
      }
      if (edits.length !== changed.length) break
      const labels = new Map(detail.fields.map(field => [field.id, field.label || field.id]))
      saveEditorApplyBusy = true
      saveEditorConfirm = false
      saveEditorApplyError = undefined
      updateChrome()
      if (tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<ApplyOutcome>('save_slot_apply', {
          config,
          container: detail.container,
          edits,
        })
        saveEditorDetail = {
          ...detail,
          container: outcome.container,
          slot: outcome.slot,
          savedAt: outcome.savedAt,
          fields: outcome.fields,
          error: null,
        }
        saveEditorContainer = outcome.container
        saveEditorEdits = {}
        saveEditorConfirm = false
        saveEditorApplyError = undefined
        saveEditorWritten = {
          version: outcome.writtenVersion,
          changed: outcome.changed.map(id => labels.get(id) ?? id),
        }
        setNotice(`Wrote save version ${outcome.writtenVersion} (${outcome.changed.length} field${outcome.changed.length === 1 ? '' : 's'} changed).`)
        await Promise.all([refreshSaveStudio(false), refreshBackupState(false)])
      } catch (error) {
        saveEditorApplyError = String(error)
        setNotice(error, true)
      } finally {
        saveEditorApplyBusy = false
        if (tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'saves-backup-create': {
      if (backupBusy || isBusyProcess() || runtimeBusy) break
      backupBusy = true
      backupError = undefined
      updateChrome()
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<CheckpointOutcome>('create_save_checkpoint', {
          config,
          label: backupLabel.trim() || null,
        })
        backupState = outcome.state
        backupLabel = ''
        setNotice(`Saved checkpoint "${outcome.checkpoint.label}" (${outcome.checkpoint.files} file(s), ${formatBytes(outcome.checkpoint.bytes)}).`)
      } catch (error) {
        backupError = String(error)
        setNotice(error, true)
      } finally {
        backupBusy = false
        if (tab === 'Setup' || tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'saves-export': {
      if (backupBusy || isBusyProcess() || runtimeBusy) break
      backupBusy = true
      backupError = undefined
      updateChrome()
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<ExportSaveOutcome>('export_save_profile', {
          config,
          label: backupLabel.trim() || null,
        })
        backupState = outcome.state
        setNotice(`Exported ${outcome.files} file(s) (${formatBytes(outcome.bytes)}) to ${outcome.path}. SHA-256 ${outcome.sha256}`)
      } catch (error) {
        backupError = String(error)
        setNotice(error, true)
      } finally {
        backupBusy = false
        if (tab === 'Setup' || tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'saves-isolation-check': {
      if (saveIsolationBusy) break
      saveIsolationBusy = true
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      try {
        saveIsolationAudit = await invoke<SaveIsolationAudit>('audit_save_isolation', { config })
        setNotice(saveIsolationAudit.summary, !saveIsolationAudit.isolated)
      } catch (error) {
        setNotice(error, true)
      } finally {
        saveIsolationBusy = false
        if (tab === 'Setup' || tab === 'Saves') renderPane()
      }
      break
    }
    case 'saves-sandbox-create': {
      if (sandboxBusy) break
      if (sandboxSlot?.detached || sandboxSlot?.gameRunning || isBusyProcess() || runtimeBusy) {
        setNotice('Disconnect while playing is active or game is running; save writes are locked.', true)
        break
      }
      sandboxBusy = true
      if (tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<SandboxSlotOutcome>('create_sandbox_slot', { config })
        sandboxSlot = outcome.sandbox
        backupState = outcome.state
        setNotice(
          outcome.checkpoint
            ? `Backed up saves (${outcome.checkpoint.id}) and initialized SARC0014 sandbox slot.`
            : 'SARC0014 sandbox slot is ready (existing saves unchanged since last checkpoint).',
        )
      } catch (error) {
        setNotice(error, true)
      } finally {
        sandboxBusy = false
        if (tab === 'Saves') renderPane()
      }
      break
    }
    case 'saves-sandbox-editor': {
      if (sandboxBusy) break
      try {
        const editorPath = await invoke<string>('open_save_editor')
        setNotice(`Opened save-garage at ${editorPath}.`)
      } catch (error) {
        setNotice(error, true)
      }
      break
    }
    case 'saves-sandbox-detach': {
      if (sandboxBusy) break
      sandboxBusy = true
      const nextDetached = !sandboxSlot?.detached
      try {
        await invoke<boolean>('set_save_editor_detached', { detached: nextDetached })
        sandboxSlot = await invoke<SandboxSlotStatus>('sandbox_slot_state', { config })
        setNotice(
          nextDetached
            ? 'Save editor disconnected while playing; save writes are locked.'
            : 'Save editor reconnected for SARC0014 sandbox writes.',
        )
      } catch (error) {
        setNotice(error, true)
      } finally {
        sandboxBusy = false
        if (tab === 'Saves') renderPane()
      }
      break
    }
    case 'saves-import': {
      if (backupBusy || isBusyProcess() || runtimeBusy) break
      const chosen = await open({
        title: 'Import a Sub-Box save profile (.zip)',
        multiple: false,
        filters: [{ name: 'Save profile ZIP', extensions: ['zip'] }],
      })
      if (typeof chosen !== 'string') break
      backupBusy = true
      backupError = undefined
      updateChrome()
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<ImportSaveOutcome>('import_save_profile', { config, source: chosen })
        backupState = outcome.state
        setNotice(`Imported save profile as checkpoint "${outcome.checkpoint.label}" (${outcome.checkpoint.files} file(s), ${formatBytes(outcome.checkpoint.bytes)}). It is not applied until you Restore it; current saves are backed up first.`)
      } catch (error) {
        backupError = String(error)
        setNotice(error, true)
      } finally {
        backupBusy = false
        if (tab === 'Setup' || tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'saves-restore-prompt':
      backupConfirm = triggerBtn?.dataset.checkpointId ?? null
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      break
    case 'saves-restore-cancel':
      backupConfirm = null
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      break
    case 'saves-restore-confirm': {
      const id = backupConfirm
      if (!id || backupBusy) break
      if (isBusyProcess() || runtimeBusy) {
        setNotice('Stop the game before restoring saves.', true)
        break
      }
      backupBusy = true
      backupError = undefined
      updateChrome()
      if (tab === 'Setup' || tab === 'Saves') renderPane()
      try {
        const outcome = await invoke<RestoreSaveOutcome>('restore_save_checkpoint', { config, id })
        backupState = outcome.state
        backupConfirm = null
        const safety = outcome.preRestoreCheckpointId
          ? ` Current saves were backed up as checkpoint ${outcome.preRestoreCheckpointId}${outcome.previousSavesBackup ? ` and moved to ${outcome.previousSavesBackup}` : ''}.`
          : ''
        setNotice(`Restored "${outcome.label}" (${outcome.files} file(s), ${formatBytes(outcome.bytes)}).${safety}`)
        void refreshSaveStudio()
      } catch (error) {
        backupError = String(error)
        setNotice(error, true)
      } finally {
        backupBusy = false
        if (tab === 'Setup' || tab === 'Saves') renderPane()
        updateChrome()
      }
      break
    }
    case 'mods-add':
      await pickMod()
      break
    case 'mods-replace':
      if (modReplace) await addMod(modReplace, true)
      break
    case 'mods-replace-cancel':
      modReplace = undefined
      renderPane()
      break
    case 'mods-folder':
      await invoke('open_mods_folder', { config })
      break
    case 'mods-refresh':
      await refreshMods()
      break
    case 'mods-all-off':
      await changeMods('set_mods_off', { off: true })
      break
    case 'mods-all-on':
      await changeMods('set_mods_off', { off: false })
      break
    case 'notice-open-setup':
      selectTab('Setup')
      break
    case 'notice-open-graphics':
      settingsTab = 'graphics'
      selectTab('Settings')
      break
    case 'hero-play':
    case 'topbar-launch':
      if (process?.active) await stopProcess()
      else await launchProcess('play')
      break
    case 'stop-process':
      await stopProcess()
      break
    case 'rail-status':
      if (process?.active || process?.failed) selectTab('Console')
      else selectTab('Play')
      break
    case 'open-palette':
      setPaletteOpen(!paletteOpen)
      break
    case 'close-palette':
      setPaletteOpen(false)
      break
    case 'win-min':
      await getCurrentWindow().minimize()
      break
    case 'win-max':
      await getCurrentWindow().toggleMaximize()
      await syncWindowMaxState()
      break
    case 'win-close':
      await getCurrentWindow().close()
      break
    case 'palette-reset': {
      const activePreset = detectActivePreset(config.theme)
      const custom = hasCustomTokenOverrides(config.theme)
      config.theme = custom ? buildThemeForPreset(activePreset) : buildThemeForPreset('subbox')
      applyThemeToDocument(config.theme)
      drawPaletteDrawer()
      updatePaletteTrigger()
      await saveConfig()
      break
    }
    case 'palette-copy': {
      const css = formatCssTokensSnippet(config.theme)
      await navigator.clipboard.writeText(css)
      if (triggerBtn) {
        const prev = triggerBtn.innerHTML
        triggerBtn.innerHTML = `${icons.check}<span>Copied</span>`
        window.clearTimeout(copyFeedbackTimer)
        copyFeedbackTimer = window.setTimeout(() => {
          triggerBtn.innerHTML = prev
        }, 1600)
      }
      break
    }
    case 'clear-search': {
      search = ''
      const inp = el<HTMLInputElement>('setting-search')
      if (inp) {
        inp.value = ''
        inp.focus()
      }
      drawSettingsTabContent()
      break
    }
    case 'apply-best-preset':
      await applyBestPreset()
      break
    case 'apply-ps5-pro-preset':
      await replaceSettings('apply_ps5_pro_preset')
      break
    case 'restore-settings-backup':
      await replaceSettings('restore_settings_backup')
      break
    case 'install-dlss-fg': {
      const stack = dlssFgStackState()
      const toInstall = stack.missingIds.length ? stack.missingIds : ['streamline', 'mfg']
      await installRuntimeIds(toInstall)
      if (isNvidiaGpu()) {
        await applyBestPreset()
      }
      break
    }
    case 'preset-apply': {
      const id = triggerBtn?.dataset.presetId ?? ''
      if (id) await applyPreset(id)
      break
    }
    case 'preset-edit': {
      const id = triggerBtn?.dataset.presetId ?? ''
      const found = presets.find(preset => preset.id === id)
      if (!found) break
      presetEditing = id
      presetDraft = JSON.parse(JSON.stringify(found)) as PerformancePreset
      if (tab === 'Play') renderPane()
      break
    }
    case 'preset-cancel':
      presetEditing = null
      presetDraft = null
      if (tab === 'Play') renderPane()
      break
    case 'preset-save': {
      if (!presetDraft || presetBusy) break
      presetBusy = true
      updateChrome()
      try {
        const savedName = presetDraft.name || 'preset'
        const update = await invoke<PresetUpdate>('save_preset', { config, preset: presetDraft })
        config = update.config
        presets = update.presets
        presetEditing = null
        presetDraft = null
        setNotice(`Saved preset "${savedName}". Apply it to write its fields to the launcher and settings.ini.`)
      } catch (error) {
        setNotice(error, true)
      } finally {
        presetBusy = false
        if (tab === 'Play') renderPane()
        updateChrome()
      }
      break
    }
    case 'preset-reset': {
      const id = triggerBtn?.dataset.presetId ?? ''
      if (!id || presetBusy) break
      presetBusy = true
      updateChrome()
      try {
        const update = await invoke<PresetUpdate>('reset_preset', { config, id })
        config = update.config
        presets = update.presets
        if (presetEditing === id) {
          presetEditing = null
          presetDraft = null
        }
        setNotice('Preset reset to its built-in values.')
      } catch (error) {
        setNotice(error, true)
      } finally {
        presetBusy = false
        if (tab === 'Play') renderPane()
        updateChrome()
      }
      break
    }
    case 'preset-capture-custom': {
      if (presetBusy || isBusyProcess() || runtimeBusy) break
      presetBusy = true
      updateChrome()
      try {
        const update = await invoke<PresetUpdate>('capture_custom_preset', { config })
        config = update.config
        presets = update.presets
        const custom = presets.find(preset => preset.id === 'custom')
        if (custom) {
          presetEditing = 'custom'
          presetDraft = JSON.parse(JSON.stringify(custom)) as PerformancePreset
        }
        setNotice('Captured the current launcher fields and settings.ini values into Custom.')
      } catch (error) {
        setNotice(error, true)
      } finally {
        presetBusy = false
        if (tab === 'Play') renderPane()
        updateChrome()
      }
      break
    }
    case 'reload-settings':
      await refreshSettings(true)
      break
    case 'reload-bindings':
      capturingBind = null
      await refreshBindings(true)
      break
    case 'reset-tab':
      await resetActiveSettingsTab()
      break
    case 'refresh-runtimes':
      await refreshRuntimes()
      break
    case 'scan-runtimes':
      await scanRuntimeSources()
      break
    case 'scan-runtimes-folder': {
      if (scanBusy || runtimeBusy || isBusyProcess()) break
      const chosen = await open({
        title: 'Scan a runtime folder',
        directory: true,
        multiple: false,
      })
      if (typeof chosen === 'string') await scanRuntimeSources(chosen)
      break
    }
    case 'scan-runtimes-zip': {
      if (scanBusy || runtimeBusy || isBusyProcess()) break
      const chosen = await open({
        title: 'Scan a runtime ZIP archive',
        multiple: false,
        filters: [{ name: 'ZIP archives', extensions: ['zip', 'nupkg'] }],
      })
      if (typeof chosen === 'string') await scanRuntimeSources(chosen)
      break
    }
    case 'import-scanned-package': {
      const id = triggerBtn?.dataset.packageId ?? ''
      if (id) await importScannedPackage(id)
      break
    }
    case 'import-all-scanned':
      await importAllDetected()
      break
    case 'import-shader-pack':
      await importShaderPack()
      break
    case 'copy-runtime-dir': {
      const dir = larpRootDir()
      if (!dir) break
      await navigator.clipboard.writeText(dir)
      setNotice('Copied runtime directory path.')
      break
    }
    case 'toggle-autoscroll': {
      autoScroll = !autoScroll
      if (triggerBtn) triggerBtn.setAttribute('aria-pressed', String(autoScroll))
      if (autoScroll) {
        const output = el('log-console')
        if (output) output.scrollTop = output.scrollHeight
        const jump = el('jump-latest')
        if (jump) jump.hidden = true
      }
      break
    }
    case 'jump-latest': {
      autoScroll = true
      const toggleBtn = el('toggle-autoscroll')
      if (toggleBtn) toggleBtn.setAttribute('aria-pressed', 'true')
      const output = el('log-console')
      if (output) output.scrollTop = output.scrollHeight
      const jump = el('jump-latest')
      if (jump) jump.hidden = true
      break
    }
    case 'copy-logs': {
      const visible = filteredLogs()
      if (!visible.length) break
      await navigator.clipboard.writeText(visible.map(formatPlainLog).join(''))
      if (triggerBtn) {
        const prev = triggerBtn.innerHTML
        triggerBtn.innerHTML = `${icons.check}<span>Copied</span>`
        window.setTimeout(() => {
          triggerBtn.innerHTML = prev
        }, 1400)
      }
      break
    }
    case 'clear-logs':
      logLines = []
      updateConsoleFilterCounts()
      appendConsoleLines([], true)
      setNotice()
      break
    case 'open-logs':
      await invoke<void>('open_logs')
      break
    case 'open-link':
      await invoke<void>('open_link', { name: triggerBtn?.dataset.link ?? '' })
      break
    case 'setup-recheck':
      setupResults = {}
      await refreshSetup()
      break
    case 'setup-fix': {
      const id = triggerBtn?.dataset.fix ?? ''
      if (id) {
        await applySetupFix(id)
        await refreshSetup()
      }
      break
    }
    case 'setup-apply-all':
      await applyAllSetupFixes()
      break
    case 'saves-browse': {
      const chosen = await open({ title: 'Select your LarpCity folder', directory: true, multiple: false })
      if (typeof chosen === 'string') {
        savesExtra = chosen
        await refreshSetup()
        if (!(saveSources ?? []).length) setNotice('No saves found in that folder (looked for data\\7952987A\\saves).', true)
      }
      break
    }
    case 'saves-import-source': {
      const source = triggerBtn?.dataset.source ?? ''
      if (source && config.paths.dataDir) {
        setupBusy = 'saves'
        renderPane()
        try {
          setupResults['saves:' + source] = await invoke<string>('import_saves', { source, dataDir: config.paths.dataDir })
        } catch (error) {
          setupResults['saves:' + source] = String(error)
        } finally {
          setupBusy = null
          renderPane()
        }
      }
      break
    }
    case 'open-vodka-migrate':
      selectTab('Setup')
      window.setTimeout(() => {
        el('vodka-migrate-section')?.scrollIntoView({ behavior: 'smooth', block: 'start' })
      }, 60)
      break
    case 'vodka-rescan':
      vodkaError = null
      vodkaReport = null
      await refreshVodkaPreview()
      if (tab === 'Setup') renderPane()
      break
    case 'vodka-browse': {
      const chosen = await open({ title: 'Select your VODKA profile folder (e.g. app.skuza.vodka)', directory: true, multiple: false })
      if (typeof chosen === 'string') {
        vodkaCustomDir = chosen
        vodkaError = null
        vodkaReport = null
        await refreshVodkaPreview()
        if (tab === 'Setup') renderPane()
      }
      break
    }
    case 'vodka-import': {
      if (!vodkaPreview?.found || vodkaImporting) break
      vodkaImporting = true
      vodkaError = null
      vodkaReport = null
      renderPane()
      try {
        const report = await invoke<VodkaImportReport>('import_from_vodka', {
          config,
          sourceDir: vodkaPreview.sourceDir,
          options: vodkaOptions,
        })
        config = report.config
        vodkaReport = report
        await Promise.all([refreshSettings(), refreshBindings(), refreshReady()])
        updateChrome()
        setNotice(
          `Imported from VODKA (${report.filesCopied} file${report.filesCopied === 1 ? '' : 's'}). Backup saved in ${report.backupPath}.`,
        )
      } catch (error) {
        vodkaError = String(error)
        setNotice(error, true)
      } finally {
        vodkaImporting = false
        if (tab === 'Setup') renderPane()
      }
      break
    }
    case 'check-update':
      await checkForUpdates(true)
      break
    case 'install-update':
      await installUpdate()
      break
    case 'dismiss-update':
      updateDismissed = true
      drawUpdateUi()
      break
  }
}

/* ============================================================================
 * Auto-Updater (GitHub Releases, git.gtahub.st mirror)
 * ============================================================================ */

function drawUpdateUi(): void {
  const version = boot?.appVersion || '0.2.0'
  const railBtn = el<HTMLButtonElement>('rail-update-btn')
  if (railBtn) {
    railBtn.disabled = updateChecking || updateInstalling
    railBtn.classList.toggle('has-update', Boolean(updateInfo?.updateAvailable))
    if (updateInstalling) {
      railBtn.innerHTML = `<span class="dot live"></span><span class="rail-update-label">Updating…</span>`
    } else if (updateChecking) {
      railBtn.innerHTML = `<span class="rail-update-ver">v${esc(version)}</span><span class="rail-update-label">…</span>`
    } else if (updateInfo?.updateAvailable) {
      railBtn.innerHTML = `<span class="dot live"></span><span class="rail-update-label">Update v${esc(updateInfo.latestVersion)}</span>`
      railBtn.title = `Sub-Box v${updateInfo.latestVersion} is available — click to install`
    } else {
      railBtn.innerHTML = `<span class="rail-update-ver">v${esc(version)}</span>`
      railBtn.title = `Sub-Box v${version} — click to check for updates`
    }
  }

  const banner = el('update-banner')
  if (!banner) return
  const show = updateInstalling || (Boolean(updateInfo?.updateAvailable) && !updateDismissed)
  banner.hidden = !show
  if (!show) return

  if (updateInstalling) {
    const p = updateProgress
    const msg = p?.message || 'Preparing update…'
    const hasTotal = p?.total != null && p.total > 0
    const pct = hasTotal ? Math.min(100, Math.round((p!.bytes / p!.total!) * 100)) : null
    const detail =
      p?.stage === 'downloading' && hasTotal
        ? `${formatBytes(p.bytes)} / ${formatBytes(p.total!)} (${pct}%)`
        : p?.stage === 'downloading' && p.bytes > 0
          ? formatBytes(p.bytes)
          : ''
    banner.innerHTML = `
      <div class="update-banner-head">
        <div class="update-banner-copy">
          <strong>${esc(msg)}</strong>
          ${detail ? `<small>${esc(detail)}</small>` : ''}
        </div>
      </div>
      <div class="update-banner-track${pct == null ? ' indeterminate' : ''}">
        <div class="update-banner-fill" style="width:${pct ?? 35}%"></div>
      </div>`
    return
  }

  if (updateInfo?.updateAvailable) {
    const sizeText = updateInfo.assetSize ? ` · ${formatBytes(updateInfo.assetSize)}` : ''
    const busy = isBusyProcess() || runtimeBusy
    banner.innerHTML = `
      <div class="update-banner-head">
        <div class="update-banner-copy">
          <strong>Sub-Box v${esc(updateInfo.latestVersion)} is available</strong>
          <small>Installed v${esc(updateInfo.currentVersion)}${esc(sizeText)} · Verified with SHA-256 from ${esc(updateInfo.source ?? 'GitHub')}</small>
        </div>
        <div class="update-banner-actions">
          <button type="button" class="btn sm ghost" data-action="dismiss-update">Later</button>
          <button type="button" class="btn sm primary" data-action="install-update"${busy ? ' disabled' : ''}>
            <span>Update &amp; Restart</span>
          </button>
        </div>
      </div>`
  }
}

async function checkForUpdates(manual: boolean): Promise<void> {
  if (updateChecking || updateInstalling) return
  if (manual && updateInfo?.updateAvailable && updateDismissed) {
    updateDismissed = false
    drawUpdateUi()
    return
  }
  updateChecking = true
  drawUpdateUi()
  try {
    const info = await invoke<UpdateInfo>('check_update')
    updateInfo = info
    if (info.updateAvailable) {
      updateDismissed = false
    } else if (manual) {
      setNotice(
        info.source === 'Local'
          ? 'No Sub-Box update channel is configured for this build.'
          : `Sub-Box v${info.currentVersion} is up to date.`,
      )
    }
  } catch (error) {
    if (manual) setNotice(error, true)
  } finally {
    updateChecking = false
    drawUpdateUi()
  }
}

async function installUpdate(): Promise<void> {
  if (updateInstalling) return
  if (isBusyProcess()) {
    setNotice('Stop Sub-Box before installing an update.', true)
    return
  }
  if (runtimeBusy) {
    setNotice('Wait for runtime installation to finish before updating.', true)
    return
  }
  updateInstalling = true
  updateDismissed = false
  updateProgress = { stage: 'checking', message: 'Starting update…', bytes: 0, total: null }
  updateChrome()
  try {
    await invoke<UpdateInfo>('install_update', { larpExe: config.paths.larpExe })
  } catch (error) {
    updateInstalling = false
    updateProgress = undefined
    setNotice(error, true)
    updateChrome()
  }
}

/* ============================================================================
 * Event Delegation & Keyboard Navigation
 * ============================================================================ */

function wireEvents(): void {
  app.addEventListener('click', async event => {
    const target = event.target as HTMLElement

    if (target.id === 'drawer-backdrop') {
      setPaletteOpen(false)
      return
    }

    const button = target.closest<HTMLButtonElement>('button')
    if (!button) return

    try {
      if (button.dataset.uiScale) {
        writeUiScale(button.dataset.uiScale)
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-ui-scale]')) {
          b.setAttribute('aria-pressed', String(b.dataset.uiScale === button.dataset.uiScale))
        }
        await applyUiScale()
        return
      } else if (button.dataset.kbCancel) {
        capturingBind = null
        drawSettingsTabContent()
        return
      } else if (button.dataset.kbBindEsc) {
        commitCapturedKey('Esc')
        return
      } else if (button.dataset.kbCapture) {
        const action = button.dataset.kbCapture
        const index = button.dataset.kbIndex !== undefined ? Number.parseInt(button.dataset.kbIndex, 10) : null
        capturingBind = { action, index: Number.isNaN(index as number) ? null : index }
        drawSettingsTabContent()
        return
      } else if (button.dataset.kbRemove && button.dataset.kbIndex !== undefined && bindingsState) {
        const action = button.dataset.kbRemove
        const idx = Number.parseInt(button.dataset.kbIndex, 10)
        const list = [...(bindingsState.keys[action] ?? [])]
        if (idx >= 0 && idx < list.length) {
          list.splice(idx, 1)
          bindingsState.keys[action] = list
          drawSettingsTabContent()
          void persistBindings('Keybind removed')
        }
        return
      } else if (button.dataset.kbSprint && bindingsState) {
        bindingsState.sprintMode = button.dataset.kbSprint as SprintMode
        drawSettingsTabContent()
        void persistBindings('Sprint mode saved')
        return
      } else if (button.dataset.kbPrompts && bindingsState) {
        bindingsState.prompts = button.dataset.kbPrompts as PromptStyle
        drawSettingsTabContent()
        void persistBindings('Button prompts saved')
        return
      } else if (button.dataset.kbAutocenter && bindingsState) {
        bindingsState.vehicleAutoCenter = button.dataset.kbAutocenter as AutoCenterMode
        drawSettingsTabContent()
        void persistBindings('Vehicle auto-center saved')
        return
      } else if (button.dataset.scrollPresets) {
        el('presets-section')?.scrollIntoView({ behavior: 'smooth', block: 'start' })
      } else if (button.dataset.jumpSettings) {
        capturingBind = null
        settingsTab = button.dataset.jumpSettings as SettingsTab
        selectTab('Settings')
      } else if (button.dataset.tab) {
        capturingBind = null
        selectTab(button.dataset.tab as Tab)
      } else if (button.dataset.settingsTab) {
        capturingBind = null
        settingsTab = button.dataset.settingsTab as SettingsTab
        drawSettingsTabContent()
        const canvas = el('canvas')
        if (canvas) canvas.scrollTop = 0
      } else if (button.dataset.action) {
        await runAction(button.dataset.action, button)
      } else if (button.dataset.modMove) {
        const position = Number(button.dataset.modPosition)
        await changeMods('move_mod', { name: button.dataset.modMove, position })
      } else if (button.dataset.modRemove) {
        const name = button.dataset.modRemove
        if (await changeMods('remove_mod', { name })) {
          setNotice(`Removed ${name}. The file was moved to mods\\removed.`)
        }
      } else if (button.dataset.pick) {
        await pickPath(button.dataset.pick as keyof Paths | 'mfgUnlocker')
      } else if (button.dataset.clearPath) {
        await changePath(button.dataset.clearPath as keyof Paths | 'mfgUnlocker', '')
      } else if (button.dataset.process) {
        await launchProcess(button.dataset.process as ProcessKind)
      } else if (button.dataset.runtime) {
        await runRuntimeAction(button.dataset.runtime, button.dataset.package)
      } else if (button.dataset.openRuntimeFolder !== undefined) {
        await openRuntimeFolderDialog(button.dataset.openRuntimeFolder)
      } else if (button.dataset.segKind && button.dataset.segKey && button.dataset.segValue !== undefined) {
        const kind = button.dataset.segKind
        const key = button.dataset.segKey
        const val = button.dataset.segValue
        if (kind === 'setting') {
          saveTitleSetting(key, val)
          refreshSettingsViewPreservingFocus()
        } else {
          setLaunchOptionValue(key as keyof LaunchOptions, val)
        }
      } else if (button.dataset.revertKind && button.dataset.revertKey) {
        const kind = button.dataset.revertKind
        const key = button.dataset.revertKey
        if (kind === 'setting') {
          saveTitleSetting(key, 'default')
          refreshSettingsViewPreservingFocus()
        } else if (key === 'mfgUnlocker') {
          await changePath('mfgUnlocker', '')
        } else {
          const defVal = boot.defaultLaunch[key as keyof LaunchOptions]
          setLaunchOptionValue(key as keyof LaunchOptions, defVal)
        }
      } else if (button.dataset.logFilter) {
        logFilter = button.dataset.logFilter as LogFilter
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-log-filter]')) {
          b.setAttribute('aria-pressed', String(b.dataset.logFilter === logFilter))
        }
        appendConsoleLines(logLines, true)
      } else if (button.dataset.preset) {
        const nextPreset = button.dataset.preset as PresetId
        config.theme = buildThemeForPreset(nextPreset)
        applyThemeToDocument(config.theme)
        drawPaletteDrawer()
        updatePaletteTrigger()
        await saveConfig()
      }
    } catch (error) {
      setNotice(error, true)
    }
  })

  app.addEventListener('change', event => {
    const target = event.target as HTMLInputElement | HTMLSelectElement
    if (target.id === 'profile-select') {
      const nextId = target.value
      if (nextId && nextId !== profileState.activeId && !profileBusy) {
        profileBusy = true
        void selectProfile(nextId, config)
          .then(async result => {
            config = result.config
            profileState = await listProfiles()
            setNotice(`Switched to profile "${result.name}" (local paths & DLC preserved).`)
          })
          .catch(error => setNotice(error, true))
          .finally(() => {
            profileBusy = false
            if (tab === 'Settings') renderPane()
          })
      }
      return
    }
    if (target.dataset.path) {
      void changePath(target.dataset.path as keyof Paths | 'mfgUnlocker', target.value.trim())
    } else if (target.dataset.modToggle) {
      const enabled = (target as HTMLInputElement).checked
      void changeMods('set_mod_enabled', { name: target.dataset.modToggle, enabled })
    } else if (target.dataset.setting) {
      saveTitleSetting(target.dataset.setting, target.value)
      refreshSettingsViewPreservingFocus()
    } else if (target.dataset.option) {
      handleLaunchInput(target, target.dataset.option as keyof LaunchOptions)
    } else if (target.dataset.vodkaOpt) {
      const key = target.dataset.vodkaOpt as keyof VodkaImportOptions
      vodkaOptions = { ...vodkaOptions, [key]: (target as HTMLInputElement).checked }
      if (tab === 'Setup') renderPane()
    } else if (target.dataset.kbBool && bindingsState) {
      const key = target.dataset.kbBool as
        | 'nativeAim'
        | 'invertY'
        | 'menuMouse'
        | 'keyboardDriving'
        | 'nativeActions'
        | 'wheelWeaponSwitch'
      bindingsState[key] = (target as HTMLInputElement).checked
      void persistBindings('Saved')
    } else if (target.dataset.kbNum && bindingsState) {
      const key = target.dataset.kbNum as 'aimSensitivity' | 'sensitivity'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] =
          key === 'aimSensitivity'
            ? Math.min(0.05, Math.max(0.00005, parsed))
            : Math.min(5, Math.max(0.005, parsed))
        drawSettingsTabContent()
        void persistBindings('Sensitivity saved')
      } else {
        target.value = String(bindingsState[key])
      }
    } else if (target.dataset.swatchHex) {
      const token = target.dataset.swatchHex
      if (!isValidHex(target.value)) {
        const resolved = resolveEffectiveTokens(config.theme)
        target.value = resolved[token]
        target.removeAttribute('aria-invalid')
      }
    } else if (target.dataset.presetField && presetDraft) {
      if (target.dataset.presetField === 'name') presetDraft.name = target.value
      else if (target.dataset.presetField === 'description') presetDraft.description = target.value
    } else if (target.dataset.presetLaunch && presetDraft) {
      const key = target.dataset.presetLaunch as keyof PresetLaunch
      const input = target as HTMLInputElement | HTMLSelectElement
      if (input instanceof HTMLInputElement && input.type === 'checkbox') {
        ;(presetDraft.launch as unknown as Record<string, unknown>)[key] = input.checked
      } else if (key === 'subrenderWorkers') {
        presetDraft.launch.subrenderWorkers = Number(input.value)
      } else if (key === 'keptMipsMb' || key === 'streamBudget' || key === 'cardBudget') {
        const raw = input.value.trim()
        const parsed = raw === '' ? null : Number(raw)
        presetDraft.launch[key] = parsed != null && Number.isFinite(parsed) ? parsed : null
      } else if (key === 'texturePolicy') {
        presetDraft.launch.texturePolicy = input.value === '' ? null : input.value
      } else if (key === 'console' || key === 'dlssPreset' || key === 'rt' || key === 'dlssInt8') {
        presetDraft.launch[key] = input.value
      }
    } else if (target.dataset.presetSetting && presetDraft) {
      presetDraft.settings[target.dataset.presetSetting] = target.value
    } else if (target.dataset.cacheToggle) {
      const id = target.dataset.cacheToggle
      if ((target as HTMLInputElement).checked) {
        if (!cacheSelected.includes(id)) cacheSelected = [...cacheSelected, id]
      } else {
        cacheSelected = cacheSelected.filter(value => value !== id)
      }
      cacheConfirm = false
      if (tab === 'Cache') renderPane()
    } else if (target.dataset.saveEditorSlot !== undefined) {
      const next = target.value
      if (next !== saveEditorContainer) {
        saveEditorContainer = next
        saveEditorDetail = undefined
        saveEditorDetailError = undefined
        saveEditorEdits = {}
        saveEditorConfirm = false
        saveEditorApplyError = undefined
        saveEditorWritten = undefined
        if (tab === 'Saves') renderPane()
      }
    }
  })

  app.addEventListener('input', event => {
    const target = event.target as HTMLInputElement

    if (target.dataset.backupLabel) {
      backupLabel = target.value
      return
    }
    if (target.dataset.saveEditId !== undefined) {
      const id = target.dataset.saveEditId
      const field = saveEditorDetail?.fields.find(item => item.id === id)
      if (field && !saveEditorApplyBusy) {
        setSaveEditorEdit(field, target.dataset.saveEditKind === 'bool' ? target.checked : target.value)
      }
      return
    }
    if (target.id === 'setting-search') {
      if (!search.trim()) untestedOpen = !!el<HTMLDetailsElement>('advanced-disclosure')?.open
      search = target.value
      const caret = target.selectionStart
      drawSettingsTabContent()
      const nextInp = el<HTMLInputElement>('setting-search')
      if (nextInp) {
        nextInp.focus()
        if (caret != null) nextInp.setSelectionRange(caret, caret)
      }
    } else if (target.dataset.slider) {
      const key = target.dataset.slider
      const idx = Number.parseInt(target.value, 10)
      if (key === 'upscaler_sharpening') {
        const steps = ['off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1']
        saveTitleSetting(key, steps[idx] ?? 'default', undefined, 180)
        syncSliderInPlace(key)
      } else if (key === 'gamma') {
        saveTitleSetting(key, String(idx), undefined, 180)
        syncSliderInPlace(key)
      }
    } else if (target.dataset.kbRange && bindingsState) {
      const key = target.dataset.kbRange as 'aimSensitivity' | 'sensitivity'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] = parsed
        const min = Number.parseFloat(target.min)
        const max = Number.parseFloat(target.max)
        const pct = Math.max(0, Math.min(100, ((parsed - min) / (max - min)) * 100))
        target.style.setProperty('--fill', `${pct}%`)
        const numInput = document.querySelector<HTMLInputElement>(`input[data-kb-num="${key}"]`)
        if (numInput) numInput.value = String(parsed)
        scheduleBindingsSave('Sensitivity saved')
      }
    } else if (target.dataset.swatchPicker) {
      const key = target.dataset.swatchPicker
      const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
      applyTokenColorChange(key, target.value, isCore)
    } else if (target.dataset.kbBool && bindingsState) {
      const key = target.dataset.kbBool as
        | 'nativeAim'
        | 'invertY'
        | 'menuMouse'
        | 'keyboardDriving'
        | 'nativeActions'
        | 'wheelWeaponSwitch'
      bindingsState[key] = (target as HTMLInputElement).checked
      void persistBindings('Saved')
    } else if (target.dataset.kbNum && bindingsState) {
      const key = target.dataset.kbNum as 'aimSensitivity' | 'sensitivity'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] =
          key === 'aimSensitivity'
            ? Math.min(0.05, Math.max(0.00005, parsed))
            : Math.min(5, Math.max(0.005, parsed))
        drawSettingsTabContent()
        void persistBindings('Sensitivity saved')
      } else {
        target.value = String(bindingsState[key])
      }
    } else if (target.dataset.swatchHex) {
      const key = target.dataset.swatchHex
      if (isValidHex(target.value)) {
        const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
        applyTokenColorChange(key, target.value, isCore)
      } else {
        target.setAttribute('aria-invalid', 'true')
      }
    }
  })

  app.addEventListener(
    'toggle',
    event => {
      const target = event.target as HTMLElement
      if (target.id === 'palette-tokens-disclosure') {
        tokensOpen = (target as HTMLDetailsElement).open
      } else if (target.id === 'advanced-disclosure') {
        untestedOpen = (target as HTMLDetailsElement).open
      } else if (target.id === 'kb-look-disclosure') {
        lookKeysOpen = (target as HTMLDetailsElement).open
      }
    },
    true,
  )

  document.addEventListener(
    'keydown',
    event => {
      if (capturingBind) {
        event.preventDefault()
        event.stopPropagation()
        if (event.key === 'Escape') {
          capturingBind = null
          drawSettingsTabContent()
          return
        }
        const token = domKeyToToken(event)
        if (token) commitCapturedKey(token)
        return
      }
      if (event.key === 'Escape' && paletteOpen) {
        event.preventDefault()
        setPaletteOpen(false)
        return
      }

    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault()
      settingsTab = 'advanced'
      if (tab !== 'Settings') selectTab('Settings')
      else drawSettingsTabContent()
      el<HTMLInputElement>('setting-search')?.focus()
      return
    }

    if (!(event.target instanceof HTMLElement) || !event.target.closest('.rail-nav[role="tablist"]')) return
    const tabIds = TABS.map(t => t.id)
    const index = tabIds.indexOf(tab)
    switch (event.key) {
      case 'ArrowUp':
      case 'ArrowLeft':
        selectTab(tabIds[(index + tabIds.length - 1) % tabIds.length], true)
        break
      case 'ArrowDown':
      case 'ArrowRight':
        selectTab(tabIds[(index + 1) % tabIds.length], true)
        break
      case 'Home':
        selectTab(tabIds[0], true)
        break
      case 'End':
        selectTab(tabIds[tabIds.length - 1], true)
        break
      default:
        return
    }
    event.preventDefault()
  }, true)

  document.addEventListener(
    'mousedown',
    event => {
      if (!capturingBind) return
      const target = event.target as HTMLElement | null
      if (target?.closest('[data-kb-cancel], [data-kb-bind-esc]')) return
      event.preventDefault()
      event.stopPropagation()
      const token = mouseButtonToToken(event.button)
      if (token) commitCapturedKey(token)
    },
    true,
  )

  document.addEventListener(
    'contextmenu',
    event => {
      if (capturingBind) {
        event.preventDefault()
      }
    },
    true,
  )

  document.addEventListener(
    'wheel',
    event => {
      if (!capturingBind || event.deltaY === 0) return
      event.preventDefault()
      event.stopPropagation()
      commitCapturedKey(event.deltaY < 0 ? 'WheelUp' : 'WheelDown')
    },
    { capture: true, passive: false },
  )

  window.addEventListener('focus', () => {
    void refreshSettings()
  })

  window.setInterval(() => {
    if (!document.hidden && (tab === 'Settings' || tab === 'Play')) {
      void refreshSettings()
    }
  }, 2500)

  window.setInterval(() => {
    if (!process?.active || !telemetry.startedAt) return
    updateTopbarLiveChip()
    updateHeroLiveReadout()
    updateShaderDrawer()
    const statusText = el('rail-status-text')
    if (statusText && process.kind === 'play') {
      statusText.textContent = `Running · ${formatDuration(Date.now() - telemetry.startedAt)}`
    }
  }, 1000)
}

/* ============================================================================
 * Shell Bootstrap
 * ============================================================================ */

/* ============================================================================
 * UI Scale: the whole page zooms with the window (like a console launcher), so a
 * maximized window on a big screen gets bigger type and controls instead of empty
 * space. Design size 1040x700 = 100 %. A fixed scale can be picked in Appearance.
 * ============================================================================ */

const UI_SCALE_KEY = 'subbox.uiScale'
const UI_SCALE_CHOICES: [string, string][] = [
  ['auto', 'Auto'],
  ['0.9', '90%'],
  ['1', '100%'],
  ['1.15', '115%'],
  ['1.3', '130%'],
]
let appliedZoom = 0

function readUiScale(): string {
  try {
    const value = localStorage.getItem(UI_SCALE_KEY)
    return value && UI_SCALE_CHOICES.some(([v]) => v === value) ? value : 'auto'
  } catch {
    return 'auto'
  }
}

function writeUiScale(value: string): void {
  try {
    localStorage.setItem(UI_SCALE_KEY, value)
  } catch {
    // storage unavailable: the choice lasts for this session only
  }
}

async function autoUiZoom(): Promise<number> {
  try {
    const win = getCurrentWindow()
    const [size, factor] = await Promise.all([win.innerSize(), win.scaleFactor()])
    const fit = Math.min(size.width / factor / 1040, size.height / factor / 700)
    return Math.min(1.5, Math.max(0.85, Math.round(fit * 20) / 20))
  } catch {
    return 1
  }
}

async function applyUiScale(): Promise<void> {
  const pref = readUiScale()
  const zoom = pref === 'auto' ? await autoUiZoom() : Number(pref)
  if (!Number.isFinite(zoom) || Math.abs(zoom - appliedZoom) < 0.001) return
  appliedZoom = zoom
  try {
    await getCurrentWebview().setZoom(zoom)
  } catch {
    // outside Tauri (vite dev in a browser): CSS zoom is close enough
    document.documentElement.style.zoom = String(zoom)
  }
}

function renderUiScaleControl(): string {
  const current = readUiScale()
  return `<div class="segmented" role="radiogroup" aria-label="Interface size">${UI_SCALE_CHOICES.map(
    ([value, label]) =>
      `<button type="button" class="seg-btn" data-ui-scale="${value}" aria-pressed="${value === current}">${label}</button>`,
  ).join('')}</div>`
}

async function syncWindowMaxState(): Promise<void> {
  try {
    const maximized = await getCurrentWindow().isMaximized()
    const frame = el('app-frame')
    if (frame) frame.classList.toggle('is-maximized', maximized)
    const btn = el<HTMLButtonElement>('win-max-btn')
    if (btn) {
      btn.innerHTML = maximized ? icons.winRestore : icons.winMax
      btn.setAttribute('aria-label', maximized ? 'Restore window' : 'Maximize window')
      btn.title = maximized ? 'Restore' : 'Maximize'
    }
  } catch {
    // Ignore when running outside Tauri window context
  }
}

function mountShell(): void {
  app.innerHTML = `
    <div class="app-frame teq-shell" id="app-frame" data-tab="${tab}">
      <header class="top-nav" data-tauri-drag-region>
        <div class="top-nav-brand" data-tauri-drag-region>
          <button type="button" class="brand-home" data-tab="Play" title="Sub-Box — Home" aria-label="Sub-Box — Home">
            <img class="brand-logo-img" src="${subBoxMarkUrl}" alt="" draggable="false" />
          </button>
          <span class="brand-pill" data-tauri-drag-region>SUBZKI RUNTIME</span>
        </div>

        <nav class="top-tabs" role="tablist" aria-orientation="horizontal" aria-label="Primary views">
          ${TABS.map(
            item => `
            <button type="button" class="top-tab" id="tab-${item.id}" role="tab" title="${esc(item.label)}"
              data-tab="${item.id}" aria-controls="pane" aria-selected="${item.id === tab}">
              ${item.icon}
              <span class="nav-label">${item.label}</span>
              <span class="nav-meta">
                ${item.id === 'Runtimes' ? '<span class="nav-pill" id="nav-badge-runtimes" hidden>0</span>' : ''}
                ${item.id === 'Setup' ? '<span class="nav-pill" id="nav-badge-setup" hidden>0</span>' : ''}
                ${item.id === 'Console' ? '<span class="dot live" id="nav-dot-console" hidden></span>' : ''}
              </span>
            </button>`,
          ).join('')}
        </nav>

        <div class="top-nav-right">
          <button type="button" class="top-ver-btn" id="rail-update-btn" data-action="check-update" title="Check for Sub-Box updates">
            <span class="rail-update-ver">v${boot?.appVersion ?? '0.1.0'}</span>
          </button>
          <div class="win-controls" aria-label="Window controls">
            <button type="button" class="win-btn" data-action="win-min" title="Minimize" aria-label="Minimize window">${icons.winMin}</button>
            <button type="button" class="win-btn" id="win-max-btn" data-action="win-max" title="Maximize" aria-label="Maximize window">${icons.winMax}</button>
            <button type="button" class="win-btn close" data-action="win-close" title="Close" aria-label="Close window">${icons.winClose}</button>
          </div>
        </div>
      </header>

      <div class="workspace">
        <main class="canvas" id="canvas">
          <div class="canvas-inner">
            <section class="teq-hero" id="teq-hero" aria-label="Sub-Box dashboard">
              <div class="teq-hero-bg" aria-hidden="true"></div>
              <div class="teq-hero-scrim" aria-hidden="true"></div>
              <div class="teq-hero-content">
                <div class="teq-hero-left">
                  <div class="teq-hero-brand">
                    <img class="teq-hero-logo" src="${subBoxMarkUrl}" alt="" draggable="false" />
                    <span class="teq-hero-fallback">Sub-Box</span>
                    <span class="teq-hero-chip">SUBZKI RUNTIME · NATIVE D3D12</span>
                  </div>
                  <div class="teq-hero-copy">
                    <h1 class="page-title" id="topbar-title">Play</h1>
                    <p class="page-meta" id="topbar-meta"></p>
                  </div>
                  <button type="button" class="hero-status-pill" data-action="rail-status" title="Open Console / Show details">
                    <span class="dot" id="rail-status-dot"></span>
                    <span class="rail-status-text" id="rail-status-text" aria-live="polite">Initializing…</span>
                    <span class="live-chip" id="topbar-live-chip" hidden>
                      <span class="dot live"></span>
                      <span class="live-chip-label" id="topbar-live-label"></span>
                    </span>
                  </button>
                </div>
                <div class="teq-hero-actions">
                  <button type="button" class="btn primary btn-launch teq-play-cta" id="topbar-launch" data-action="topbar-launch">
                    ${icons.play}<span>Play</span>
                  </button>
                  <button type="button" class="btn teq-shaders-btn" data-process="shaders" title="Translate and cache the game's shaders ahead of play">
                    ${icons.shaders}<span>Prepare Shaders</span>
                  </button>
                </div>
              </div>
            </section>

            <div class="update-banner" id="update-banner" role="region" aria-label="Sub-Box update" hidden></div>
            <div class="notice" id="notice" role="status" hidden></div>
            <div id="pane" role="tabpanel"></div>
          </div>
        </main>
      </div>
    </div>

    <div class="drawer-backdrop" id="drawer-backdrop"></div>
    <aside class="palette-drawer" id="palette-drawer" role="dialog" aria-label="Palette Studio" aria-hidden="true">
      <div class="drawer-head">
        <span class="drawer-head-title">${icons.palette}<span>Palette Studio</span></span>
        <button type="button" class="btn sm icon-only ghost" data-action="close-palette" aria-label="Close Palette Studio">${icons.close}</button>
      </div>
      <div class="drawer-body" id="palette-drawer-body"></div>
      <div class="drawer-foot">
        <button type="button" class="btn sm" id="palette-reset-btn" data-action="palette-reset">Reset</button>
        <button type="button" class="btn sm primary" data-action="palette-copy">${icons.copy}<span>Copy CSS Tokens</span></button>
      </div>
    </aside>`
}

async function main(): Promise<void> {
  mountShell()
  boot = await invoke<Bootstrap>('bootstrap')
  config = boot.config
  definitions = new Map(boot.definitions.map(def => [def.key, def]))
  presets = boot.presets ?? []

  await Promise.all([
    listen<ProcessStatus>('process-status', ({ payload }) => {
      const wasActive = !!process?.active
      const previousKind = process?.kind
      process = payload
      if (process.active && (!wasActive || process.kind !== previousKind)) resetLiveMetrics(process.kind)
      if (!process.active) {
        stopping = false
        telemetry.startedAt = null
        if (process.failed && process.message) {
          const refined = refineFailureNotice(process.message)
          setNotice(refined.text, true, refined.actions)
        } else {
          setNotice(process.message, process.failed)
        }
        if (process.kind === 'play') void refreshSettings()
        if (process.message) {
          boot.lastSession = {
            kind: process.kind,
            message: process.message,
            failed: !!process.failed,
            finishedAt: Math.floor(Date.now() / 1000),
          }
          if (tab === 'Play') updateFactsBar()
        }
        if (tab === 'Cache') void refreshCache(false)
        if (tab === 'Setup') void refreshBackupState(false)
        if (tab === 'Saves') {
          void refreshBackupState(false)
          void refreshSaveStudio(false)
        }
      }
      updateChrome()
    }),
    listen<LogLine[]>('process-log', ({ payload }) => {
      const ts = formatTimestamp()
      const currentKind = process?.kind
      const stamped: StoredLogLine[] = payload.map(line => {
        ingestLogMetrics(line)
        const looksShader =
          currentKind === 'shaders' ||
          /^(?:PROGRESS |programs\s+\d+|containers\s+\d+|DXIL\s+|replaced\s+\d+)/i.test(line.text.trim())
        return {
          ...line,
          category: looksShader ? 'shaders' : 'game',
          timestamp: ts,
        }
      })
      logLines.push(...stamped)
      if (logLines.length > MAX_LOG_LINES) {
        logLines.splice(0, logLines.length - MAX_LOG_LINES)
      }
      updateConsoleFilterCounts()
      if (tab === 'Console') appendConsoleLines(stamped)
    }),
    listen<RuntimeProgress>('runtime-progress', ({ payload }) => {
      runtimeProgress = payload
      updateTopbarLiveChip()
      if (tab === 'Runtimes') drawRuntimeProgress()
    }),
    listen<UpdateProgress>('update-progress', ({ payload }) => {
      updateProgress = payload
      drawUpdateUi()
    }),
  ])

  applyThemeToDocument(config.theme)
  wireEvents()
  renderPane()
  void syncWindowMaxState()
  void applyUiScale()
  window.addEventListener('resize', () => {
    void syncWindowMaxState()
    void applyUiScale()
  })

  if (boot.notice) {
    setNotice(boot.notice + '\n' + boot.configPath, true)
  }

  void refreshReady()
  void refreshBuilds(false)
  void refreshBuildSnapshots(false)
  void refreshBackupState(false)
  void refreshSaveStudio(false)
  void refreshSettings()
  void refreshBindings()
  if (config.paths.larpExe) {
    void refreshRuntimes(false)
  }
  drawUpdateUi()
  window.setTimeout(() => {
    void checkForUpdates(false)
  }, 1200)

  // First start: open PC Setup once so new users see the recommended fixes.
  let setupSeen = true
  try {
    setupSeen = localStorage.getItem('subbox.setupSeen') === '1'
    localStorage.setItem('subbox.setupSeen', '1')
  } catch {
    // No storage: skip the first-run jump.
  }
  if (!setupSeen) selectTab('Setup')
  else void refreshSetup()

  void invoke<Hardware>('hardware_info')
    .then(result => {
      hardware = result
      if (tab === 'Play') {
        updateFactsBar()
        updateQuickGraphics()
      } else if (tab === 'Settings' && settingsTab === 'upscaling') {
        drawSettingsTabContent()
      } else if (tab === 'Setup') {
        renderPane()
      }
      const meta = el('topbar-meta')
      if (meta && tab === 'Play') meta.textContent = getTopbarSubtitle()
    })
    .catch(error => setNotice(error, true))
  void refreshProfiles(false)
  void refreshCapabilities(false)
}

void main().catch(error => setNotice(error, true))
