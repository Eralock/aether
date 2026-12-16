import { create } from "zustand";
import {
  checkForUpdates,
  clearClipboardHistory,
  configureHud,
  copyClipItem,
  DEFAULT_SETTINGS,
  getAudioState,
  getAutostartSettings,
  getClipboardHistory,
  getGamerStatus,
  getRuntimeFlags,
  installUpdate,
  listStartupApps,
  loadSettings,
  onAudioOsd,
  onClipboardUpdated,
  onGamerAutoSwitch,
  onModeChanged,
  onPaletteToggle,
  onUpdaterProgress,
  restorePowerPlan,
  runPregameBoost,
  saveGamerConfig,
  saveSettingsKey,
  setAutostartSettings,
  setDefaultAudioOutput,
  setStartupApp,
  setUiMode,
  syncGamerConfig,
  syncHotkeys,
  toggleMicMute,
  updateNormalSettings,
  type AudioOsdPayload,
  type AudioState,
  type AutostartSettings,
  type BoostReport,
  type ClipEntry,
  type HotkeyBinding,
  type HotkeySyncStatus,
  type HudConfig,
  type LaunchPack,
  type NormalSettings,
  type RuntimeFlags,
  type Settings,
  type StartupEntry,
  type ThemeId,
  type UiMode,
  type UpdateCheckResult,
  type UpdateProgress,
} from "../lib/tauri";
import { DEFAULT_THEME_ID, isValidThemeId } from "../lib/themes";

export type ActiveTab = "home" | "system" | "shortcuts" | "gamer" | "tools";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "unconfigured"
  | "downloading"
  | "installing"
  | "restarting"
  | "error";

export interface AudioOsdEvent extends AudioOsdPayload {
  seq: number;
}

interface AppStore {
  ready: boolean;
  error: string | null;
  activeTab: ActiveTab;
  settings: Settings;
  flags: RuntimeFlags | null;
  paletteOpen: boolean;
  hotkeyStatuses: Record<string, HotkeySyncStatus>;
  audio: AudioState | null;
  audioLoading: boolean;
  audioError: string | null;
  lastOsd: AudioOsdEvent | null;
  // Jalon 5 — Automatisation Gamer, HUD & Démarrage Windows
  boostBusy: boolean;
  lastBoostReport: BoostReport | null;
  boostError: string | null;
  powerBusy: boolean;
  powerMessage: string | null;
  activeAutoSwitchGames: string[];
  startupApps: StartupEntry[];
  startupLoading: boolean;
  startupLoaded: boolean;
  startupError: string | null;
  startupToggling: string | null;
  // Jalon 6 — Outils Mode Normal, Presse-papiers RAM & Autostart
  clipboardEntries: ClipEntry[];
  clipboardError: string | null;
  autostartBusy: boolean;
  autostartError: string | null;
  // Jalon 8 — Auto-Updater Tauri v2
  updateStatus: UpdateStatus;
  updateResult: UpdateCheckResult | null;
  updateProgress: UpdateProgress | null;
  updateError: string | null;
  init: () => Promise<void>;
  setActiveTab: (tab: ActiveTab) => void;
  setTheme: (themeId: ThemeId) => Promise<void>;
  setMode: (mode: UiMode) => Promise<void>;
  toggleMode: () => Promise<void>;
  setPaletteOpen: (open: boolean) => void;
  togglePalette: () => void;
  saveHotkeys: (hotkeys: HotkeyBinding[]) => Promise<HotkeySyncStatus[]>;
  saveLaunchPacks: (packs: LaunchPack[]) => Promise<HotkeySyncStatus[]>;
  refreshAudio: () => Promise<void>;
  toggleMic: () => Promise<void>;
  selectAudioOutput: (deviceId: string) => Promise<void>;
  saveGamerSettings: (patch: Partial<Settings["gamer"]>) => Promise<void>;
  saveHudConfig: (patch: Partial<HudConfig>) => Promise<void>;
  triggerPregameBoost: () => Promise<void>;
  restorePower: () => Promise<void>;
  refreshStartupApps: () => Promise<void>;
  toggleStartupApp: (name: string, enabled: boolean) => Promise<void>;
  refreshClipboard: () => Promise<void>;
  clearClipboard: () => Promise<void>;
  copyClip: (id: string) => Promise<boolean>;
  saveNormalSettings: (patch: Partial<NormalSettings>) => Promise<void>;
  saveAutostartSettings: (patch: Partial<AutostartSettings>) => Promise<void>;
  checkUpdates: () => Promise<void>;
  downloadAndInstallUpdate: () => Promise<void>;
}

let initialized = false;
let osdSeq = 0;

function collectAllBindings(hotkeys: HotkeyBinding[], packs: LaunchPack[]): HotkeyBinding[] {
  const combined: HotkeyBinding[] = [...hotkeys];
  for (const pack of packs) {
    const combo = pack.hotkey?.trim();
    if (combo) {
      combined.push({ id: `pack:${pack.id}`, combo, action: `pack:${pack.id}` });
    }
  }
  return combined;
}

function indexStatuses(statuses: HotkeySyncStatus[]): Record<string, HotkeySyncStatus> {
  const map: Record<string, HotkeySyncStatus> = {};
  for (const st of statuses) {
    map[st.id] = st;
  }
  return map;
}

export const useAppStore = create<AppStore>((set, get) => ({
  ready: false,
  error: null,
  activeTab: "home",
  settings: DEFAULT_SETTINGS,
  flags: null,
  paletteOpen: false,
  hotkeyStatuses: {},
  audio: null,
  audioLoading: false,
  audioError: null,
  lastOsd: null,
  boostBusy: false,
  lastBoostReport: null,
  boostError: null,
  powerBusy: false,
  powerMessage: null,
  activeAutoSwitchGames: [],
  startupApps: [],
  startupLoading: false,
  startupLoaded: false,
  startupError: null,
  startupToggling: null,
  clipboardEntries: [],
  clipboardError: null,
  autostartBusy: false,
  autostartError: null,
  updateStatus: "idle",
  updateResult: null,
  updateProgress: null,
  updateError: null,

  init: async () => {
    if (initialized) return;
    initialized = true;
    try {
      const [settings, flags, gamerStatus, autostart, clipboardEntries] = await Promise.all([
        loadSettings(),
        getRuntimeFlags(),
        getGamerStatus().catch(() => ({ previousPowerGuid: null, activeGames: [] as string[] })),
        getAutostartSettings().catch(() => null),
        getClipboardHistory().catch(() => [] as ClipEntry[]),
      ]);
      const normalMerged: NormalSettings = {
        ...DEFAULT_SETTINGS.normal,
        ...settings.normal,
        focusTools: Array.isArray(settings.normal?.focusTools) ? settings.normal.focusTools : [],
      };
      const resolvedTheme: ThemeId = isValidThemeId(settings.themeId)
        ? settings.themeId
        : DEFAULT_THEME_ID;
      set({
        settings: {
          ...settings,
          uiMode: flags.uiMode,
          themeId: resolvedTheme,
          startWithWindows: autostart?.startWithWindows ?? settings.startWithWindows,
          startMinimized: autostart?.startMinimized ?? settings.startMinimized,
          gamer: {
            ...DEFAULT_SETTINGS.gamer,
            ...settings.gamer,
            previousPowerGuid: gamerStatus.previousPowerGuid,
          },
          hud: {
            ...DEFAULT_SETTINGS.hud,
            ...settings.hud,
            themeId: resolvedTheme,
          },
          normal: normalMerged,
        },
        flags,
        activeAutoSwitchGames: gamerStatus.activeGames,
        clipboardEntries,
        ready: true,
      });

      await Promise.all([
        onModeChanged((next) =>
          set((s) => ({ flags: next, settings: { ...s.settings, uiMode: next.uiMode } })),
        ),
        onPaletteToggle(() => set((s) => ({ paletteOpen: !s.paletteOpen }))),
        onAudioOsd((payload) => {
          osdSeq += 1;
          set((s) => ({
            lastOsd: { ...payload, seq: osdSeq },
            audio:
              s.audio && payload.kind === "mic" && payload.muted !== null
                ? { ...s.audio, micMuted: payload.muted }
                : s.audio,
          }));
          if (payload.kind === "output") {
            void get().refreshAudio();
          }
        }),
        onGamerAutoSwitch((payload) => {
          set((s) => ({
            activeAutoSwitchGames: payload.games,
            lastBoostReport: payload.boostReport ?? s.lastBoostReport,
            powerMessage: payload.powerRestored
              ? "Plan d'alimentation restauré automatiquement."
              : s.powerMessage,
            flags: s.flags
              ? { ...s.flags, uiMode: payload.uiMode, hudVisible: payload.hudVisible }
              : s.flags,
            settings: { ...s.settings, uiMode: payload.uiMode },
          }));
          void getGamerStatus()
            .then((status) =>
              set((s) => ({
                activeAutoSwitchGames: status.activeGames,
                settings: {
                  ...s.settings,
                  gamer: { ...s.settings.gamer, previousPowerGuid: status.previousPowerGuid },
                },
              })),
            )
            .catch(() => undefined);
        }),
        onClipboardUpdated((entry) => {
          set((s) => {
            const max = Math.max(1, s.settings.normal.clipboardMax || 25);
            const deduped = s.clipboardEntries.filter((item) => item.id !== entry.id);
            return {
              clipboardEntries: [entry, ...deduped].slice(0, max),
            };
          });
        }),
        onUpdaterProgress((progress) => {
          set({
            updateProgress: progress,
            updateStatus: progress.phase,
          });
        }),
      ]);

      // Synchronise raccourcis, audio et watcher de jeux après chargement des defaults.
      const bindings = collectAllBindings(settings.hotkeys, settings.launchPacks);
      const [statuses] = await Promise.all([
        syncHotkeys(bindings).catch(() => [] as HotkeySyncStatus[]),
        syncGamerConfig().catch(() => undefined),
        get().refreshAudio(),
      ]);
      if (statuses.length > 0) {
        set({ hotkeyStatuses: indexStatuses(statuses) });
      }
    } catch (err) {
      set({ error: String(err), ready: true });
    }
  },

  setActiveTab: (activeTab) => set({ activeTab }),

  setTheme: async (themeId) => {
    if (!isValidThemeId(themeId)) return;
    const prevHud = get().settings.hud;
    const hudVisible = get().flags?.hudVisible ?? prevHud.enabled;
    const nextHud: HudConfig = { ...prevHud, enabled: hudVisible, themeId };
    set((s) => ({
      settings: {
        ...s.settings,
        themeId,
        hud: nextHud,
      },
    }));
    try {
      await saveSettingsKey("themeId", themeId);
      const flags = await configureHud(nextHud);
      set({ flags });
    } catch (err) {
      set({ error: String(err) });
    }
  },

  setMode: async (mode) => {
    if (get().flags?.uiMode === mode) return;
    try {
      const flags = await setUiMode(mode); // Rust persiste `uiMode` et émet `mode:changed`.
      set((s) => ({ flags, settings: { ...s.settings, uiMode: flags.uiMode } }));
    } catch (err) {
      set({ error: String(err) });
    }
  },

  toggleMode: async () => {
    const current = get().flags?.uiMode ?? "normal";
    await get().setMode(current === "normal" ? "gamer" : "normal");
  },

  setPaletteOpen: (open) => set({ paletteOpen: open }),
  togglePalette: () => set((s) => ({ paletteOpen: !s.paletteOpen })),

  saveHotkeys: async (hotkeys) => {
    await saveSettingsKey("hotkeys", hotkeys);
    set((s) => ({ settings: { ...s.settings, hotkeys } }));
    const statuses = await syncHotkeys(collectAllBindings(hotkeys, get().settings.launchPacks));
    set({ hotkeyStatuses: indexStatuses(statuses) });
    return statuses;
  },

  saveLaunchPacks: async (launchPacks) => {
    await saveSettingsKey("launchPacks", launchPacks);
    set((s) => ({ settings: { ...s.settings, launchPacks } }));
    const statuses = await syncHotkeys(collectAllBindings(get().settings.hotkeys, launchPacks));
    set({ hotkeyStatuses: indexStatuses(statuses) });
    return statuses;
  },

  refreshAudio: async () => {
    set({ audioLoading: true, audioError: null });
    try {
      const audio = await getAudioState();
      set({ audio, audioLoading: false });
    } catch (err) {
      set({ audioError: String(err), audioLoading: false });
    }
  },

  toggleMic: async () => {
    set({ audioError: null });
    try {
      const muted = await toggleMicMute();
      set((s) => (s.audio ? { audio: { ...s.audio, micMuted: muted } } : {}));
    } catch (err) {
      set({ audioError: String(err) });
    }
  },

  selectAudioOutput: async (deviceId) => {
    set({ audioError: null });
    try {
      await setDefaultAudioOutput(deviceId);
      await get().refreshAudio();
    } catch (err) {
      set({ audioError: String(err) });
    }
  },

  saveGamerSettings: async (patch) => {
    const merged = { ...get().settings.gamer, ...patch };
    const status = await saveGamerConfig({
      boostPowerPlan: merged.boostPowerPlan,
      closeApps: merged.closeApps,
      autoSwitchGames: merged.autoSwitchGames,
    });
    set((s) => ({
      activeAutoSwitchGames: status.activeGames,
      settings: {
        ...s.settings,
        gamer: {
          ...merged,
          previousPowerGuid: status.previousPowerGuid,
        },
      },
    }));
  },

  saveHudConfig: async (patch) => {
    const current = get().settings;
    const nextHud: HudConfig = {
      ...DEFAULT_SETTINGS.hud,
      ...current.hud,
      ...patch,
      themeId: patch.themeId ?? current.themeId,
    };
    try {
      const flags = await configureHud(nextHud);
      set((s) => ({
        flags,
        settings: { ...s.settings, hud: nextHud },
      }));
    } catch (err) {
      set({ boostError: String(err) });
    }
  },

  triggerPregameBoost: async () => {
    if (get().boostBusy) return;
    set({ boostBusy: true, boostError: null, powerMessage: null });
    try {
      const { boostPowerPlan, closeApps } = get().settings.gamer;
      const report = await runPregameBoost({
        boostPowerPlan,
        closeApps,
        purgeRam: true,
      });
      set((s) => ({
        boostBusy: false,
        lastBoostReport: report,
        settings: {
          ...s.settings,
          gamer: {
            ...s.settings.gamer,
            previousPowerGuid: report.previousPowerGuid,
          },
        },
      }));
    } catch (err) {
      set({ boostBusy: false, boostError: String(err) });
    }
  },

  restorePower: async () => {
    if (get().powerBusy) return;
    set({ powerBusy: true, boostError: null, powerMessage: null });
    try {
      const report = await restorePowerPlan();
      set((s) => ({
        powerBusy: false,
        powerMessage: report.message,
        settings: {
          ...s.settings,
          gamer: {
            ...s.settings.gamer,
            previousPowerGuid: report.restored ? null : s.settings.gamer.previousPowerGuid,
          },
        },
      }));
    } catch (err) {
      set({ powerBusy: false, boostError: String(err) });
    }
  },

  refreshStartupApps: async () => {
    set({ startupLoading: true, startupError: null });
    try {
      const startupApps = await listStartupApps();
      set({ startupApps, startupLoading: false, startupLoaded: true });
    } catch (err) {
      set({ startupError: String(err), startupLoading: false, startupLoaded: true });
    }
  },

  toggleStartupApp: async (name, enabled) => {
    if (get().startupToggling) return;
    set({ startupToggling: name, startupError: null });
    try {
      await setStartupApp(name, enabled);
      set((s) => ({
        startupToggling: null,
        startupApps: s.startupApps.map((entry) =>
          entry.name === name ? { ...entry, enabled } : entry,
        ),
      }));
    } catch (err) {
      set({ startupToggling: null, startupError: String(err) });
    }
  },

  refreshClipboard: async () => {
    set({ clipboardError: null });
    try {
      const clipboardEntries = await getClipboardHistory();
      set({ clipboardEntries });
    } catch (err) {
      set({ clipboardError: String(err) });
    }
  },

  clearClipboard: async () => {
    set({ clipboardError: null });
    try {
      await clearClipboardHistory();
      set({ clipboardEntries: [] });
    } catch (err) {
      set({ clipboardError: String(err) });
    }
  },

  copyClip: async (id) => {
    set({ clipboardError: null });
    try {
      await copyClipItem(id);
      return true;
    } catch (err) {
      set({ clipboardError: String(err) });
      return false;
    }
  },

  saveNormalSettings: async (patch) => {
    set({ clipboardError: null });
    const merged: NormalSettings = { ...get().settings.normal, ...patch };
    try {
      const saved = await updateNormalSettings(merged);
      set((s) => ({
        settings: { ...s.settings, normal: saved },
        clipboardEntries: s.clipboardEntries.slice(0, saved.clipboardMax),
      }));
    } catch (err) {
      set({ clipboardError: String(err) });
    }
  },

  saveAutostartSettings: async (patch) => {
    if (get().autostartBusy) return;
    set({ autostartBusy: true, autostartError: null });
    const nextStartWithWindows = patch.startWithWindows ?? get().settings.startWithWindows;
    const nextStartMinimized = patch.startMinimized ?? get().settings.startMinimized;
    try {
      const saved = await setAutostartSettings(nextStartWithWindows, nextStartMinimized);
      set((s) => ({
        autostartBusy: false,
        settings: {
          ...s.settings,
          startWithWindows: saved.startWithWindows,
          startMinimized: saved.startMinimized,
        },
      }));
    } catch (err) {
      set({ autostartBusy: false, autostartError: String(err) });
    }
  },

  checkUpdates: async () => {
    const status = get().updateStatus;
    if (
      status === "checking" ||
      status === "downloading" ||
      status === "installing" ||
      status === "restarting"
    ) {
      return;
    }
    set({ updateStatus: "checking", updateError: null, updateProgress: null });
    try {
      const result = await checkForUpdates();
      if (!result.configured) {
        set({ updateStatus: "unconfigured", updateResult: result, updateError: null });
      } else if (result.available) {
        set({ updateStatus: "available", updateResult: result, updateError: null });
      } else {
        set({ updateStatus: "up-to-date", updateResult: result, updateError: null });
      }
    } catch (err) {
      set({ updateStatus: "error", updateError: String(err) });
    }
  },

  downloadAndInstallUpdate: async () => {
    const status = get().updateStatus;
    if (status === "downloading" || status === "installing" || status === "restarting") {
      return;
    }
    set({
      updateStatus: "downloading",
      updateError: null,
      updateProgress: {
        downloadedBytes: 0,
        totalBytes: null,
        percent: 0,
        phase: "downloading",
      },
    });
    try {
      await installUpdate();
    } catch (err) {
      set({ updateStatus: "error", updateError: String(err) });
    }
  },
}));
