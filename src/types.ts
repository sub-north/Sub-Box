export type Values = Record<string, string>
export type Tab = 'Play' | 'Builds' | 'Setup' | 'Settings' | 'Runtimes' | 'Cache' | 'Mods' | 'Saves' | 'Console'

/** A .dll or .asi in the mods folder, as `src-tauri/src/mods.rs` sends it. */
export interface ModRow {
  name: string
  path: string
  kind: 'dll' | 'asi'
  size: number
  enabled: boolean
  /** 1-based load position; null while disabled. */
  position: number | null
}

export interface ModList {
  dir: string
  allOff: boolean
  envOff: boolean
  /** Set when the mods folder is inside the game folder, which is never written to. */
  gameFolder: string | null
  mods: ModRow[]
}
export type ProcessKind = 'play' | 'shaders' | 'profile'
export type SettingsTab = 'graphics' | 'upscaling' | 'keybinds' | 'game' | 'advanced'
export type SprintMode = 'click' | 'hold' | 'tap' | 'holda'
export type PromptStyle = 'auto' | 'keys' | 'xbox' | 'playstation'
export type AutoCenterMode = 'auto' | 'off' | 'on'
export type LogFilter = 'all' | 'game' | 'shaders'
export type PresetId = 'subbox' | 'obsidian' | 'paper' | 'zinc' | 'chalk' | 'ink'
export type BackendPresetId = 'subbox' | 'sunset' | 'ember' | 'obsidian' | 'paper' | 'zinc' | 'chalk'

export interface Paths {
  gameDir: string
  larpExe: string
  dataDir: string
  cacheDir: string
  bindings: string
  shaderReplace: string
}

export interface LaunchOptions {
  console: string
  resolution: string
  skipIntro: boolean
  streamBudget: number | null
  cardBudget: number | null
  keptMipsMb: number | null
  texturePolicy: string | null
  quadPrewarm: boolean
  rainBarriers: string | null
  ultimateEdition: boolean
  viceCityPack: boolean
  dlssPreset: string
  dlssInt8: string
  rt: string
  mipBias: string
  prepareMode: 'fast' | 'balanced' | 'full'
  subrenderWorkers: number
  lazyPipelines: boolean
  perfOverlay: boolean
  ultrawide: boolean
  allowTearing: boolean
  vsync: boolean
  asyncCompute: boolean
  heapDirect: boolean
  objectDirect: boolean
  weatherFix: boolean
  rainFix: boolean
  prepareShadersBeforePlay: boolean
  dsTriggers: boolean
  dsTriggerStrength: string
  dsLightbar: string
  dsHaptics: boolean
  dstorageCacheGb: number | null
  useMfgUnlocker: boolean
  mfgUnlocker: string
}

export interface Theme {
  preset: string
  colors: Values
}

export interface Config {
  paths: Paths
  launch: LaunchOptions
  theme: Theme
  presets: PresetsConfig
}

/** Editable performance preset launch fields (backend `PresetLaunch`). */
export interface PresetLaunch {
  console: string | null
  dlssPreset: string | null
  rt: string | null
  perfOverlay: boolean | null
  vsync: boolean | null
  allowTearing: boolean | null
  subrenderWorkers: number | null
  asyncCompute: boolean | null
  lazyPipelines: boolean | null
  keptMipsMb: number | null
  streamBudget: number | null
  cardBudget: number | null
  texturePolicy: string | null
  quadPrewarm: boolean | null
  weatherFix: boolean | null
  rainFix: boolean | null
  dlssInt8: string | null
  useMfgUnlocker: boolean | null
}

export interface PerformancePreset {
  id: string
  name: string
  description: string
  launch: PresetLaunch
  settings: Record<string, string>
}

export interface PresetsConfig {
  overrides: Record<string, PerformancePreset>
  activeId: string | null
}

export interface ApplyPresetOutcome {
  presets: PerformancePreset[]
  config: Config
  appliedId: string
  settings: Values
  warnings: string[]
  settingsWritten: boolean
}

export interface PresetUpdate {
  presets: PerformancePreset[]
  config: Config
}

export interface Definition {
  key: string
  label: string
  description: string
  choices: string[]
  defaultDetail: string | null
  advanced: boolean
  launchOnly: boolean
}

export interface Bootstrap {
  appVersion: string
  config: Config
  configPath: string
  defaultLaunch: LaunchOptions
  definitions: Definition[]
  notice: string | null
  lastSession: LastSession | null
  presets: PerformancePreset[]
}

export interface LastSession {
  kind: ProcessKind
  message: string
  failed: boolean
  finishedAt: number
}

/** A registered runtime build, as `src-tauri/src/builds.rs` sends it. */
export interface BuildRecord {
  id: string
  name: string
  exePath: string
  rootDir: string
  exeSha256: string
  archiveSha256: string | null
  source: string
  managed: boolean
  importedAt: number
}

export interface BuildView extends BuildRecord {
  integrity: 'verified' | 'changed' | 'missing' | string
  active: boolean
  previous: boolean
}

export interface BuildHistoryEntry {
  at: number
  action: string
  buildId: string | null
  name: string
  detail: string
}

export interface BuildState {
  builds: BuildView[]
  activeId: string | null
  previousId: string | null
  configuredExe: string
  configuredRegistered: boolean
  buildsDir: string
  history: BuildHistoryEntry[]
}

export interface ActivateOutcome {
  state: BuildState
  config: Config
}

export interface UpdateInfo {
  currentVersion: string
  latestVersion: string
  updateAvailable: boolean
  releaseName: string
  releaseUrl: string
  notes: string
  assetUrl: string | null
  assetSize: number | null
  checksumsUrl: string | null
  source?: string
}

export interface UpdateProgress {
  stage: string
  message: string
  bytes: number
  total: number | null
}

export interface AdapterInfo {
  index: number
  name: string
  vendorId: number
  vendor: 'NVIDIA' | 'AMD' | 'Intel' | 'Other' | string
  vramBytes: number
  driverVersion: string | null
  nvidiaVersion: string | null
}

export interface Hardware {
  gpu: string | null
  vramBytes: number | null
  logicalCores: number
  os: string
  adapters?: AdapterInfo[]
}

export interface ProcessStatus {
  kind: ProcessKind
  active: boolean
  message: string
  done: number | null
  total: number | null
  failed: boolean
}

export interface LogLine {
  source: string
  text: string
}

export interface StoredLogLine extends LogLine {
  category: 'game' | 'shaders'
  timestamp: string
}

export interface ComponentLink {
  key: string
  label: string
  url: string
}

export interface Package {
  id: string
  title: string
  detail: string
  category: string
  folder: string
  status: 'Verified' | 'Installed' | 'Missing' | 'Detected' | 'Bundled' | 'Partial'
  missing: string[]
  mismatched: string[]
  action: 'download' | 'local' | 'manual' | 'info' | string
  optional: boolean
  licence: string
  redistribution: string
  links: ComponentLink[]
  note: string | null
  location: string
  path: string
  foundPath: string | null
  foundSha256: string | null
  present: number | null
  total: number | null
  foreign: number | null
  fingerprint: string | null
  safety?: PackageSafetyMeta
}

export interface ScanRoot {
  label: string
  path: string
  filesScanned: number
  kind: 'folder' | 'zip' | string
}

export interface ScanMatch {
  member: string
  path: string
  root: string
}

export interface ScannedOtherVersion {
  packageId: string
  fileName: string
  path: string
  sha256: string
  note: string
}

export interface ScannedPackage {
  id: string
  title: string
  matched: ScanMatch[]
  matchedCount: number
  memberCount: number
  missing: string[]
  otherVersions: ScannedOtherVersion[]
  roots: string[]
}

export interface ScanReport {
  roots: ScanRoot[]
  packages: ScannedPackage[]
}

export interface ShaderPackImportReport {
  imported: number
  alreadyPresent: number
  skippedForeign: number
  present: number
  total: number
  foreign: number
  missing: number
  dir: string
}

export interface RuntimeProgress {
  id: string
  message: string
  bytes: number
  total: number | null
}

export interface PathCheckState {
  state: 'ok' | 'missing' | 'optional' | 'error'
  detail: string
}

export interface ShaderStats {
  translated: number | null
  total: number | null
  cached: number | null
  pipelines: number | null
}

export interface LiveTelemetry {
  startedAt: number | null
  fps: number | null
  frameMs: number | null
}

export interface Bindings {
  sensitivity: number
  nativeAim: boolean
  aimSensitivity: number
  invertY: boolean
  menuMouse: boolean
  prompts: PromptStyle
  keyboardDriving: boolean
  vehicleAutoCenter: AutoCenterMode
  nativeActions: boolean
  wheelWeaponSwitch: boolean
  sprintMode: SprintMode
  keys: Record<string, string[]>
}

export interface BindingsPayload {
  path: string
  exists: boolean
  bindings: Bindings
}

export interface SetupCheck {
  id: string
  title: string
  status: 'ok' | 'warn' | 'bad' | 'info'
  detail: string
  fix?: string | null
  admin: boolean
  reboot: boolean
}

export interface SaveSource {
  dataDir: string
  label: string
  slots: number
  newest: number
}

export interface VodkaImportOptions {
  saves: boolean
  settings: boolean
  bindings: boolean
  launcherOptions: boolean
}

export interface VodkaProfilePreview {
  found: boolean
  autoDetected: boolean
  sourceDir: string
  dataDir: string
  sameAsCurrent: boolean
  saveSlots: number
  saveFiles: number
  saveBytes: number
  hasSettingsIni: boolean
  hasBindingsIni: boolean
  bindingsPath: string | null
  hasLauncherConfig: boolean
  detectedGameDir: string | null
  detectedCacheDir: string | null
  detectedOptionsSummary: string
}

export interface VodkaImportReport {
  filesCopied: number
  backupPath: string
  importedSections: string[]
  config: Config
}


/* Shader / cache inventory (src-tauri/src/cache.rs) */
export interface CacheCategory {
  id: string
  label: string
  description: string
  paths: string[]
  exists: boolean
  clearable: boolean
  sizeBytes: number
  files: number
  newest: number | null
  oldest: number | null
  detail: string
}

export interface CacheManifestInfo {
  path: string
  fileName: string
  sizeBytes: number
  entries: number | null
  state: string
  modified: number | null
}

export interface CachePipelineIndexInfo {
  path: string
  fileName: string
  sizeBytes: number
  tagOk: boolean | null
  modified: number | null
}

export interface CacheIdentity {
  runtimeExe: string
  runtimePresent: boolean
  exeSha256: string | null
  buildId: string | null
  buildName: string | null
  shaderReplaceDir: string | null
  shaderReplaceFingerprint: string | null
  d3d12coreSha256: string | null
  launcherFingerprint: string | null
  fingerprintNote: string
}

export interface CacheAssociation {
  exeSha256: string
  launcherFingerprint: string
  runtimeExe: string
  buildId: string | null
  buildName: string | null
  shaderReplaceFingerprint: string | null
  d3d12coreSha256: string | null
  stampedAt: number
}

export interface CacheInventory {
  cacheDir: string
  cacheDirExists: boolean
  totalSizeBytes: number
  totalFiles: number
  newest: number | null
  oldest: number | null
  categories: CacheCategory[]
  manifests: CacheManifestInfo[]
  legacyManifests: CacheManifestInfo[]
  pipelineIndex: CachePipelineIndexInfo[]
  tempFiles: string[]
  readiness: 'ready' | 'partial' | 'interrupted' | 'missing' | string
  readinessDetail: string
  identity: CacheIdentity
  association: CacheAssociation | null
  associationStatus: 'match' | 'mismatch' | 'none' | 'identity-unavailable' | string
  warnings: string[]
}

export interface ClearedCacheCategory {
  id: string
  label: string
  freedBytes: number
  filesRemoved: number
  paths: string[]
  errors: string[]
}

export interface ClearCacheOutcome {
  cleared: ClearedCacheCategory[]
  freedBytes: number
  filesRemoved: number
  inventory: CacheInventory
}

/* Save checkpoints / backups (src-tauri/src/saves.rs) */
export interface SaveCheckpoint {
  id: string
  label: string
  kind: string
  createdAt: number
  files: number
  bytes: number
  slots: number
  dataDir: string
  savesDir: string
  signature: string | null
  archiveSha256: string | null
  note: string | null
}

export interface SaveExportFile {
  name: string
  path: string
  sizeBytes: number
  modified: number | null
}

export interface SaveState {
  dataDir: string
  savesDir: string
  savesExists: boolean
  currentFiles: number
  currentBytes: number
  currentSlots: number
  checkpoints: SaveCheckpoint[]
  exports: SaveExportFile[]
  checkpointsDir: string
  exportsDir: string
  warnings: string[]
}

export interface CheckpointOutcome {
  checkpoint: SaveCheckpoint
  state: SaveState
}

export interface RestoreSaveOutcome {
  checkpointId: string
  label: string
  files: number
  bytes: number
  preRestoreCheckpointId: string | null
  previousSavesBackup: string | null
  state: SaveState
}

export interface ExportSaveOutcome {
  path: string
  files: number
  bytes: number
  sha256: string
  label: string
  state: SaveState
}

export interface ImportSaveOutcome {
  checkpoint: SaveCheckpoint
  archiveSha256: string
  state: SaveState
}

export interface SandboxSlotStatus {
  slot: string
  path: string
  exists: boolean
  fileCount: number
  sizeBytes: number
  lastModified: number | null
  saveEditorAvailable: boolean
  saveEditorPath: string | null
  detached: boolean
  gameRunning: boolean
}

export interface SandboxSlotOutcome {
  checkpoint: SaveCheckpoint | null
  sandbox: SandboxSlotStatus
  state: SaveState
}

/* Save Studio: live save slots and native Save Editor (src-tauri/src/save_studio.rs) */
export type SaveSlotKind = 'manual' | 'autosave' | 'player' | 'settings' | 'other'

export interface SaveSlotRow {
  container: string
  slot: string
  kind: SaveSlotKind
  title: string
  savedAt: number
  completion: number
  version: number
  headerChecksumOk: boolean
  encrypted: boolean
  size: number
}

export interface SaveSlotsState {
  slots: SaveSlotRow[]
  savesDir: string
  savesExists: boolean
  warnings: string[]
}

export interface SaveKeyStatus {
  present: boolean
  source: string | null
  fingerprint: string | null
}

export interface EditableField {
  id: string
  label: string
  group: string
  kind: 'number' | 'bool' | 'text'
  value: unknown
  hint: string
}

export interface SaveSlotDetail {
  container: string
  slot: string
  title: string
  savedAt: number
  completion: number
  decrypted: boolean
  error: string | null
  fields: EditableField[]
}

export interface SaveEdit {
  id: string
  value: unknown
}

export interface ApplyOutcome {
  container: string
  slot: string
  savedAt: number
  writtenVersion: number
  fields: EditableField[]
  changed: string[]
}


/* Per-build configuration snapshots (src-tauri/src/snapshots.rs) */
export interface BuildSnapshotInfo {
  buildId: string
  buildName: string
  capturedAt: number
  settingsCount: number
  path: string
}

export interface RestoreSnapshotOutcome {
  config: Config
  settings: Values
  settingsWritten: boolean
  warnings: string[]
  buildName: string
}

/* Runtime capability manifest & drift check (src-tauri/src/capabilities.rs) */
export interface DriftFinding {
  severity: 'info' | 'warn' | string
  code: string
  message: string
  remediation: string
}

export interface RuntimeCapabilityManifest {
  runtimePresent: boolean
  exeName: string | null
  runtimeFamily: string
  buildId: string | null
  buildName: string | null
  supportedPrepareModes: string[]
  managedEnvVars: string[]
  supportedSettingsKeys: string[]
  gpuUploadHeapCapable: boolean | null
  rebarNote: string
  status: 'aligned' | 'drift' | 'missing' | string
  driftFindings: DriftFinding[]
}

/* Shader cache compatibility manifest (src-tauri/src/cache.rs) */
export type CacheCompatStatus = 'compatible' | 'rebuildRecommended' | 'unknown'

export interface CacheCompatManifest {
  status: CacheCompatStatus
  runtimeExeSha256: string | null
  d3d12coreSha256: string | null
  shaderReplaceFingerprint: string | null
  launcherFingerprint: string | null
  stampedFingerprint: string | null
  translatorPsoNote: string
  cachePresent: boolean
  tempFilesFound: number
  recommendation: string
}

/* Read-only save isolation audit (src-tauri/src/saves.rs) */
export interface ForeignSaveLocation {
  id: string
  label: string
  path: string
  exists: boolean
  fileCount: number
  overlapsDataDir: boolean
}

export interface SaveIsolationAudit {
  dataDir: string
  isolated: boolean
  summary: string
  findings: ForeignSaveLocation[]
}

/* Dependency safety metadata (src-tauri/src/runtimes.rs & updater.rs) */
export interface PackageSafetyMeta {
  termsKey: string
  brokenVersions: string[]
  supersededVersions: string[]
  clearOnVersionChange: boolean
}
