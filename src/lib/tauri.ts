import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { load, type Store } from "@tauri-apps/plugin-store";
import { DEFAULT_THEME_ID, type ThemeId } from "./themes";

export type { ThemeId };
export type UiMode = "normal" | "gamer";
export type Backdrop = "mica" | "acrylic" | "none";

export interface RuntimeFlags {
  uiMode: UiMode;
  mainVisible: boolean;
  hudVisible: boolean;
  backdrop: Backdrop;
}

export interface HotkeyBinding {
  id: string;
  combo: string;
  action: string;
}

export interface HotkeySyncStatus {
  id: string;
  combo: string;
  normalized: string;
  registered: boolean;
  error: string | null;
}

export type LaunchTarget =
  | { kind: "app"; path: string; args?: string[] }
  | { kind: "folder"; path: string }
  | { kind: "url"; url: string };

export interface LaunchPack {
  id: string;
  name: string;
  items: LaunchTarget[];
  audioDeviceId: string | null;
  hotkey: string | null;
}

export interface PackRunReport {
  packId: string;
  packName: string;
  launched: number;
  audioSwitched: boolean;
  errors: string[];
}

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AudioState {
  devices: AudioDevice[];
  defaultOutputId: string | null;
  defaultOutputName: string | null;
  micMuted: boolean | null;
  micName: string | null;
}

export interface AudioOsdPayload {
  kind: "mic" | "output";
  muted: boolean | null;
  label: string;
}

export type HudMetric = "cpu" | "gpu" | "ram" | "net" | "ping" | "clock";
export type HudLayout = "bar" | "panel" | "compact";
export type HudAnchor =
  | "top-center"
  | "top-left"
  | "top-right"
  | "bottom-center"
  | "bottom-left"
  | "bottom-right";

export interface HudConfig {
  enabled: boolean;
  layout: HudLayout;
  anchor: HudAnchor;
  x: number;
  y: number;
  opacity: number;
  scale: number;
  themeId: ThemeId;
  metrics: HudMetric[];
}

export interface AutoSwitchGame {
  exe: string;
  enableHud: boolean;
  runBoost: boolean;
}

export interface BoostConfig {
  boostPowerPlan: string;
  closeApps: string[];
  purgeRam?: boolean;
}

export interface BoostReport {
  powerPlanChanged: boolean;
  activePowerGuid: string | null;
  previousPowerGuid: string | null;
  powerNote: string | null;
  closedApps: string[];
  skippedApps: string[];
  freedMb: number;
  trimmedCount: number;
}

export interface PowerRestoreReport {
  restored: boolean;
  previousGuid: string | null;
  message: string;
}

export interface StartupEntry {
  name: string;
  command: string;
  enabled: boolean;
}

export interface AutoSwitchEvent {
  active: boolean;
  games: string[];
  uiMode: UiMode;
  hudVisible: boolean;
  powerRestored: boolean;
  boostReport: BoostReport | null;
}

export interface GamerStatus {
  previousPowerGuid: string | null;
  activeGames: string[];
}

export interface GamerConfigUpdate {
  boostPowerPlan: string;
  closeApps: string[];
  autoSwitchGames: AutoSwitchGame[];
}

export interface NormalSettings {
  focusMinutes: number;
  focusTools: LaunchTarget[];
  clipboardEnabled: boolean;
  clipboardMax: number;
}

export interface Settings {
  schemaVersion: 1;
  uiMode: UiMode;
  themeId: ThemeId;
  startWithWindows: boolean;
  startMinimized: boolean;
  hud: HudConfig;
  hotkeys: HotkeyBinding[];
  launchPacks: LaunchPack[];
  gamer: {
    boostPowerPlan: string;
    closeApps: string[];
    autoSwitchGames: AutoSwitchGame[];
    previousPowerGuid: string | null;
  };
  normal: NormalSettings;
}

export const DEFAULT_SETTINGS: Settings = {
  schemaVersion: 1,
  uiMode: "normal",
  themeId: DEFAULT_THEME_ID,
  startWithWindows: false,
  startMinimized: true,
  hud: {
    enabled: false,
    layout: "bar",
    anchor: "top-center",
    x: 16,
    y: 16,
    opacity: 0.9,
    scale: 1.0,
    themeId: DEFAULT_THEME_ID,
    metrics: ["cpu", "gpu", "ram", "net", "ping", "clock"],
  },
  hotkeys: [{ id: "palette", combo: "Ctrl+Alt+Space", action: "toggle_palette" }],
  launchPacks: [{ id: "fps", name: "Session FPS", items: [], audioDeviceId: null, hotkey: null }],
  gamer: {
    boostPowerPlan: "high_performance",
    closeApps: ["chrome.exe", "slack.exe"],
    autoSwitchGames: [{ exe: "valorant.exe", enableHud: true, runBoost: true }],
    previousPowerGuid: null,
  },
  normal: { focusMinutes: 25, focusTools: [], clipboardEnabled: true, clipboardMax: 25 },
};

const SETTINGS_FILE = "settings.json";
type SettingsKey = keyof Settings;

/** Charge `settings.json`, complète les clés manquantes par les defaults et sauvegarde. */
export async function loadSettings(): Promise<Settings> {
  const store: Store = await load(SETTINGS_FILE, { defaults: {}, autoSave: false });
  const merged: Record<string, unknown> = {};
  let dirty = false;
  for (const key of Object.keys(DEFAULT_SETTINGS) as SettingsKey[]) {
    const existing = await store.get<unknown>(key);
    if (existing === undefined || existing === null) {
      await store.set(key, DEFAULT_SETTINGS[key]);
      merged[key] = DEFAULT_SETTINGS[key];
      dirty = true;
    } else {
      merged[key] = existing;
    }
  }
  if (dirty) await store.save();
  return merged as unknown as Settings;
}

/** Persiste une clé spécifique dans `settings.json`. */
export async function saveSettingsKey<K extends SettingsKey>(
  key: K,
  value: Settings[K],
): Promise<void> {
  const store: Store = await load(SETTINGS_FILE, { defaults: {}, autoSave: false });
  await store.set(key, value);
  await store.save();
}

export const setUiMode = (mode: UiMode): Promise<RuntimeFlags> =>
  invoke<RuntimeFlags>("set_ui_mode", { mode });

export const getRuntimeFlags = (): Promise<RuntimeFlags> =>
  invoke<RuntimeFlags>("get_runtime_flags");

export const setWindowVisibility = (target: "main" | "hud", visible: boolean): Promise<void> =>
  invoke<void>("set_window_visibility", { target, visible });

export const minimizeWindow = (): Promise<void> => getCurrentWindow().minimize();

export const toggleMaximizeWindow = (): Promise<void> => getCurrentWindow().toggleMaximize();

export const isWindowMaximized = (): Promise<boolean> => getCurrentWindow().isMaximized();

export const onModeChanged = (handler: (flags: RuntimeFlags) => void): Promise<UnlistenFn> =>
  listen<RuntimeFlags>("mode:changed", (event) => handler(event.payload));

// ── Télémétrie (Jalon 2) ────────────────────────────────────────────────────

export type HealthStatus =
  | "smooth"
  | "moderate"
  | "strained"
  | "cpuSaturated"
  | "ramSaturated"
  | "highTemperature"
  | "diskAlmostFull";

export interface HealthReport {
  score: number;
  status: HealthStatus;
  label: string;
  hint: string;
}

export interface DiskStats {
  name: string;
  mount: string;
  totalBytes: number;
  freeBytes: number;
  readBps: number;
  writeBps: number;
}

export interface GpuStats {
  source: "nvml" | "dxgi";
  name: string;
  loadPercent: number | null;
  vramUsedBytes: number | null;
  vramTotalBytes: number;
  temperatureC: number | null;
  fanPercent: number | null;
  clockMhz: number | null;
}

export interface ProcessInfo {
  pid: number;
  name: string;
  memoryBytes: number;
  protected: boolean;
}

export interface TelemetrySnapshot {
  timestampMs: number;
  cpu: { globalPercent: number; perCore: number[] };
  memory: {
    usedBytes: number;
    availableBytes: number;
    cachedBytes: number | null;
    totalBytes: number;
    usedPercent: number;
  };
  disks: DiskStats[];
  diskIo: { readBps: number; writeBps: number };
  network: { rxBps: number; txBps: number; pingMs: number | null };
  gpu: GpuStats | null;
  health: HealthReport;
  topProcesses: ProcessInfo[];
}

export const getTelemetrySnapshot = (): Promise<TelemetrySnapshot> =>
  invoke<TelemetrySnapshot>("get_telemetry_snapshot");

/** `telemetry:tick` : 1 Hz si `main` ou `hud` visible, aucun événement sinon. */
export const onTelemetryTick = (handler: (snapshot: TelemetrySnapshot) => void): Promise<UnlistenFn> =>
  listen<TelemetrySnapshot>("telemetry:tick", (event) => handler(event.payload));

// ── Purge RAM, Processus & %TEMP% (Jalon 3) ──────────────────────────────────

export interface PurgeResult {
  freedMb: number;
  freedBytes: number;
  trimmedCount: number;
  skippedProtected: number;
}

export interface TempEntry {
  path: string;
  name: string;
  sizeBytes: number;
}

export interface TempScan {
  count: number;
  totalBytes: number;
  truncated: boolean;
  entries: TempEntry[];
}

export interface CleanResult {
  deleted: number;
  skipped: number;
  freedBytes: number;
}

export const purgeRam = (): Promise<PurgeResult> => invoke<PurgeResult>("purge_ram");

export const closeProcess = (pid: number): Promise<void> =>
  invoke<void>("close_process", { pid });

export const scanTempFiles = (): Promise<TempScan> => invoke<TempScan>("scan_temp_files");

export const cleanTempFiles = (paths: string[]): Promise<CleanResult> =>
  invoke<CleanResult>("clean_temp_files", { paths });

// ── Raccourcis globaux, Packs & Audio (Jalon 4) ──────────────────────────────

export const syncHotkeys = (bindings: HotkeyBinding[]): Promise<HotkeySyncStatus[]> =>
  invoke<HotkeySyncStatus[]>("sync_hotkeys", { bindings });

export const launchTarget = (target: LaunchTarget): Promise<void> =>
  invoke<void>("launch_target", { target });

export const runLaunchPack = (packId: string): Promise<PackRunReport> =>
  invoke<PackRunReport>("run_launch_pack", { packId });

export const listAudioDevices = (): Promise<AudioDevice[]> =>
  invoke<AudioDevice[]>("list_audio_devices");

export const getAudioState = (): Promise<AudioState> =>
  invoke<AudioState>("get_audio_state");

export const toggleMicMute = (): Promise<boolean> => invoke<boolean>("toggle_mic_mute");

export const setDefaultAudioOutput = (deviceId: string): Promise<void> =>
  invoke<void>("set_default_audio_output", { deviceId });

export const onPaletteToggle = (handler: () => void): Promise<UnlistenFn> =>
  listen<void>("palette:toggle", () => handler());

export const onAudioOsd = (handler: (payload: AudioOsdPayload) => void): Promise<UnlistenFn> =>
  listen<AudioOsdPayload>("audio:osd", (event) => handler(event.payload));

// ── Automatisation Gamer, HUD & Démarrage Windows (Jalon 5) ─────────────────

export const configureHud = (config: HudConfig): Promise<RuntimeFlags> =>
  invoke<RuntimeFlags>("configure_hud", { config });

export const getHudConfig = (): Promise<HudConfig> =>
  invoke<HudConfig>("get_hud_config");

export const setHudClickthrough = (enabled: boolean): Promise<void> =>
  invoke<void>("set_hud_clickthrough", { enabled });

export const runPregameBoost = (cfg: BoostConfig): Promise<BoostReport> =>
  invoke<BoostReport>("run_pregame_boost", { cfg });

export const restorePowerPlan = (): Promise<PowerRestoreReport> =>
  invoke<PowerRestoreReport>("restore_power_plan");

export const listStartupApps = (): Promise<StartupEntry[]> =>
  invoke<StartupEntry[]>("list_startup_apps");

export const setStartupApp = (name: string, enabled: boolean): Promise<void> =>
  invoke<void>("set_startup_app", { name, enabled });

export const syncGamerConfig = (): Promise<void> => invoke<void>("sync_gamer_config");

export const saveGamerConfig = (config: GamerConfigUpdate): Promise<GamerStatus> =>
  invoke<GamerStatus>("save_gamer_config", { config });

export const getGamerStatus = (): Promise<GamerStatus> =>
  invoke<GamerStatus>("get_gamer_status");

export const onGamerAutoSwitch = (
  handler: (payload: AutoSwitchEvent) => void,
): Promise<UnlistenFn> =>
  listen<AutoSwitchEvent>("gamer:autoswitch", (event) => handler(event.payload));

// ── Outils Mode Normal, Presse-papiers RAM & Autostart (Jalon 6) ────────────

export interface ClipEntry {
  id: string;
  text: string;
  preview: string;
  charCount: number;
  byteLen: number;
  capturedAtMs: number;
}

export interface AutostartSettings {
  startWithWindows: boolean;
  startMinimized: boolean;
}

export const getClipboardHistory = (): Promise<ClipEntry[]> =>
  invoke<ClipEntry[]>("get_clipboard_history");

export const clearClipboardHistory = (): Promise<void> =>
  invoke<void>("clear_clipboard_history");

export const copyClipItem = (id: string): Promise<void> =>
  invoke<void>("copy_clip_item", { id });

export const updateNormalSettings = (config: NormalSettings): Promise<NormalSettings> =>
  invoke<NormalSettings>("update_normal_settings", { config });

export const sendFocusNotification = (title: string, body: string): Promise<void> =>
  invoke<void>("send_focus_notification", { title, body });

export const getAutostartSettings = (): Promise<AutostartSettings> =>
  invoke<AutostartSettings>("get_autostart_settings");

export const setAutostartSettings = (
  startWithWindows: boolean,
  startMinimized: boolean,
): Promise<AutostartSettings> =>
  invoke<AutostartSettings>("set_autostart_settings", {
    startWithWindows,
    startMinimized,
  });

export const onClipboardUpdated = (handler: (entry: ClipEntry) => void): Promise<UnlistenFn> =>
  listen<ClipEntry>("clipboard:updated", (event) => handler(event.payload));

// ── Auto-Updater Tauri v2 (Jalon 8) ─────────────────────────────────────────

export const APP_VERSION = "0.2.0";

export interface UpdateCheckResult {
  available: boolean;
  currentVersion: string;
  latestVersion: string | null;
  notes: string | null;
  date: string | null;
  configured: boolean;
}

export type UpdatePhase = "downloading" | "installing" | "restarting";

export interface UpdateProgress {
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number;
  phase: UpdatePhase;
}

export const checkForUpdates = (): Promise<UpdateCheckResult> =>
  invoke<UpdateCheckResult>("check_for_updates");

export const installUpdate = (): Promise<void> => invoke<void>("install_update");

export const onUpdaterProgress = (
  handler: (payload: UpdateProgress) => void,
): Promise<UnlistenFn> =>
  listen<UpdateProgress>("updater:progress", (event) => handler(event.payload));
