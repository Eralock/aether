import { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ClipboardList,
  Download,
  FolderOpen,
  Globe,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Rocket,
  RotateCcw,
  Search,
  Settings2,
  Shield,
  Sparkles,
  TerminalSquare,
  Timer,
  Trash2,
  X,
} from "lucide-react";
import {
  APP_VERSION,
  launchTarget,
  sendFocusNotification,
  type LaunchTarget,
} from "../lib/tauri";
import { useAppStore } from "../stores/appStore";
import { RadialGauge } from "./BentoTelemetry";
import { ThemeGallery } from "./ThemePicker";

const FOCUS_PRESETS = [15, 25, 45, 60] as const;

function formatClock(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(totalSeconds));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

function formatTimeShort(epochMs: number): string {
  if (!epochMs) return "--:--";
  const d = new Date(epochMs);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function describeTarget(target: LaunchTarget): string {
  if (target.kind === "url") return target.url;
  return target.path;
}

function ToggleSwitch({
  checked,
  disabled,
  label,
  onChange,
}: {
  checked: boolean;
  disabled?: boolean;
  label: string;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors disabled:opacity-50 ${
        checked
          ? "border-(--accent) bg-(--accent)"
          : "border-(--card-border) bg-(--pill-bg)"
      }`}
    >
      <span
        className="inline-block h-3.5 w-3.5 rounded-full bg-white shadow-sm transition-transform duration-150"
        style={{ transform: checked ? "translateX(17px)" : "translateX(2px)" }}
      />
    </button>
  );
}

function FocusPomodoroCard() {
  const focusMinutes = useAppStore((s) => s.settings.normal.focusMinutes);
  const focusTools = useAppStore((s) => s.settings.normal.focusTools);
  const saveNormalSettings = useAppStore((s) => s.saveNormalSettings);

  const totalSec = Math.max(60, focusMinutes * 60);
  const [remainingSec, setRemainingSec] = useState(totalSec);
  const [running, setRunning] = useState(false);
  const [completed, setCompleted] = useState(false);
  const endTimeRef = useRef<number | null>(null);
  const prevFocusMinutesRef = useRef(focusMinutes);

  const [newKind, setNewKind] = useState<LaunchTarget["kind"]>("url");
  const [newValue, setNewValue] = useState("");
  const [toolFeedback, setToolFeedback] = useState<string | null>(null);
  const [launchingTools, setLaunchingTools] = useState(false);

  useEffect(() => {
    if (prevFocusMinutesRef.current === focusMinutes) return;
    prevFocusMinutesRef.current = focusMinutes;
    if (!running && endTimeRef.current === null) {
      setCompleted(false);
      setRemainingSec(Math.max(60, focusMinutes * 60));
    }
  }, [focusMinutes, running]);

  // Boucle Zero-Overhead : 1 tick/s visible ; 1 seul timer de fin si masqué dans le Tray.
  useEffect(() => {
    if (!running || endTimeRef.current === null) return;

    let intervalId: number | null = null;
    let hiddenTimeoutId: number | null = null;

    const finishSession = () => {
      endTimeRef.current = null;
      setRunning(false);
      setRemainingSec(0);
      setCompleted(true);
      void sendFocusNotification(
        "Aether — Session Focus terminée",
        `Votre bloc de ${focusMinutes} min est terminé. Prenez une courte pause.`,
      ).catch(() => undefined);
    };

    const syncNow = () => {
      const target = endTimeRef.current;
      if (target === null) return;
      const left = Math.ceil((target - Date.now()) / 1000);
      if (left <= 0) {
        finishSession();
      } else {
        setRemainingSec(left);
      }
    };

    const schedule = () => {
      if (intervalId !== null) {
        window.clearInterval(intervalId);
        intervalId = null;
      }
      if (hiddenTimeoutId !== null) {
        window.clearTimeout(hiddenTimeoutId);
        hiddenTimeoutId = null;
      }
      const target = endTimeRef.current;
      if (target === null) return;

      if (document.hidden) {
        const delayMs = Math.max(0, target - Date.now());
        hiddenTimeoutId = window.setTimeout(finishSession, delayMs);
      } else {
        syncNow();
        intervalId = window.setInterval(syncNow, 1000);
      }
    };

    schedule();
    document.addEventListener("visibilitychange", schedule);
    return () => {
      document.removeEventListener("visibilitychange", schedule);
      if (intervalId !== null) window.clearInterval(intervalId);
      if (hiddenTimeoutId !== null) window.clearTimeout(hiddenTimeoutId);
    };
  }, [running, focusMinutes]);

  const handleStartPause = () => {
    setCompleted(false);
    if (running) {
      if (endTimeRef.current !== null) {
        const left = Math.max(1, Math.ceil((endTimeRef.current - Date.now()) / 1000));
        setRemainingSec(left);
      }
      endTimeRef.current = null;
      setRunning(false);
    } else {
      const baseSec = remainingSec > 0 ? remainingSec : totalSec;
      endTimeRef.current = Date.now() + baseSec * 1000;
      setRemainingSec(baseSec);
      setRunning(true);
    }
  };

  const handleReset = () => {
    endTimeRef.current = null;
    setRunning(false);
    setCompleted(false);
    setRemainingSec(totalSec);
  };

  const handleSelectMinutes = (mins: number) => {
    const clamped = Math.max(1, Math.min(180, Math.round(mins)));
    void saveNormalSettings({ focusMinutes: clamped });
    if (!running) {
      endTimeRef.current = null;
      setCompleted(false);
      setRemainingSec(clamped * 60);
    }
  };

  const handleAddTool = () => {
    const trimmed = newValue.trim();
    if (!trimmed) return;
    const item: LaunchTarget =
      newKind === "url"
        ? { kind: "url", url: trimmed }
        : newKind === "folder"
          ? { kind: "folder", path: trimmed }
          : { kind: "app", path: trimmed, args: [] };
    void saveNormalSettings({ focusTools: [...focusTools, item] });
    setNewValue("");
  };

  const handleRemoveTool = (index: number) => {
    const next = focusTools.filter((_, idx) => idx !== index);
    void saveNormalSettings({ focusTools: next });
  };

  const handleLaunchFocusTools = async () => {
    if (launchingTools || focusTools.length === 0) return;
    setLaunchingTools(true);
    setToolFeedback(null);
    let ok = 0;
    const errors: string[] = [];
    for (const target of focusTools) {
      try {
        await launchTarget(target);
        ok += 1;
      } catch (err) {
        errors.push(String(err));
      }
    }
    setLaunchingTools(false);
    setToolFeedback(
      errors.length === 0
        ? `${ok} outil${ok > 1 ? "s" : ""} lancé${ok > 1 ? "s" : ""}.`
        : `${ok} lancé(s), ${errors.length} erreur(s) : ${errors[0]}`,
    );
  };

  const progress = Math.max(0, Math.min(1, 1 - remainingSec / totalSec));

  return (
    <section className="aether-card flex flex-col justify-between gap-3.5 p-4">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Timer className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Mode Focus</h2>
        </div>
        <div className="flex items-center gap-1">
          {FOCUS_PRESETS.map((mins) => (
            <button
              key={mins}
              type="button"
              disabled={running}
              onClick={() => handleSelectMinutes(mins)}
              className={`num cursor-pointer rounded-md px-2 py-0.5 text-[11px] font-semibold transition-colors disabled:opacity-45 ${
                focusMinutes === mins
                  ? "bg-(--accent) text-(--accent-fg)"
                  : "bg-(--pill-bg) text-(--text-muted) hover:text-(--text)"
              }`}
            >
              {mins}m
            </button>
          ))}
        </div>
      </div>

      {/* Anneau SVG + Contrôles */}
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-3.5">
          <RadialGauge
            value={progress * 100}
            size={84}
            strokeWidth={6}
            color={completed ? "#34d399" : "var(--accent)"}
            label={formatClock(remainingSec)}
            sublabel={running ? "ACTIF" : completed ? "FINI" : `${focusMinutes} MIN`}
          />
          <div>
            <p className="text-xs font-semibold text-(--text)">
              {completed
                ? "Session terminée"
                : running
                  ? "Concentration en cours"
                  : "Prêt à démarrer"}
            </p>
            <p className="mt-0.5 text-[11px] text-(--text-muted)">
              {completed
                ? "Prenez une courte pause."
                : "Notification Windows en fin de cycle"}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={handleStartPause}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-(--accent) px-3.5 py-2 text-xs font-bold text-(--accent-fg) transition-opacity hover:opacity-92"
          >
            {running ? <Pause className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />}
            {running ? "Pause" : "Démarrer"}
          </motion.button>
          <motion.button
            type="button"
            whileTap={{ scale: 0.95 }}
            onClick={handleReset}
            title="Réinitialiser"
            aria-label="Réinitialiser le minuteur"
            className="inline-flex cursor-pointer items-center justify-center rounded-lg border border-(--card-border) bg-(--pill-bg) p-2 text-(--text-muted) transition-colors hover:border-(--card-hover-border) hover:text-(--text)"
          >
            <RotateCcw className="h-3.5 w-3.5" />
          </motion.button>
        </div>
      </div>

      {/* Outils Focus (1-clic) */}
      <div className="border-t border-(--card-border) pt-3">
        <div className="mb-2 flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-(--text-muted)">
            Outils Focus ({focusTools.length})
          </span>
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={focusTools.length === 0 || launchingTools}
            onClick={() => void handleLaunchFocusTools()}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] font-semibold transition-colors hover:border-(--card-hover-border) disabled:opacity-45"
          >
            <Rocket className="h-3 w-3 text-(--accent)" />
            {launchingTools ? "Lancement…" : "Lancer 1-clic"}
          </motion.button>
        </div>

        {focusTools.length > 0 && (
          <ul className="mb-2 flex max-h-24 flex-col gap-1 overflow-auto pr-1">
            {focusTools.map((tool, idx) => (
              <li
                key={`${tool.kind}-${describeTarget(tool)}-${idx}`}
                className="flex items-center justify-between gap-2 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-[11px]"
              >
                <span className="flex min-w-0 items-center gap-1.5 truncate">
                  {tool.kind === "url" ? (
                    <Globe className="h-3 w-3 shrink-0 text-(--accent)" />
                  ) : tool.kind === "folder" ? (
                    <FolderOpen className="h-3 w-3 shrink-0 text-(--accent)" />
                  ) : (
                    <TerminalSquare className="h-3 w-3 shrink-0 text-(--accent)" />
                  )}
                  <span className="truncate">{describeTarget(tool)}</span>
                </span>
                <button
                  type="button"
                  onClick={() => handleRemoveTool(idx)}
                  aria-label="Retirer l'outil"
                  className="shrink-0 cursor-pointer text-(--text-muted) hover:text-rose-400"
                >
                  <X className="h-3 w-3" />
                </button>
              </li>
            ))}
          </ul>
        )}

        <div className="flex items-center gap-1.5">
          <select
            aria-label="Type d'outil Focus"
            value={newKind}
            onChange={(e) => setNewKind(e.target.value as LaunchTarget["kind"])}
            className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2 py-1.5 text-[11px] outline-none"
          >
            <option value="url">URL</option>
            <option value="app">App</option>
            <option value="folder">Dossier</option>
          </select>
          <input
            type="text"
            value={newValue}
            onChange={(e) => setNewValue(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleAddTool();
            }}
            placeholder={
              newKind === "url"
                ? "https://docs.rs"
                : newKind === "folder"
                  ? "C:\\Users\\...\\Projets"
                  : "C:\\...\\app.exe"
            }
            className="min-w-0 flex-1 rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-[11px] outline-none focus:border-(--accent)"
          />
          <button
            type="button"
            onClick={handleAddTool}
            aria-label="Ajouter un outil Focus"
            className="inline-flex cursor-pointer items-center justify-center rounded-lg border border-(--card-border) bg-(--pill-bg) p-1.5 text-(--text-muted) hover:border-(--card-hover-border) hover:text-(--text)"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        {toolFeedback && <p className="mt-1.5 text-[11px] text-(--text-muted)">{toolFeedback}</p>}
      </div>
    </section>
  );
}

function ClipboardHistoryCard() {
  const entries = useAppStore((s) => s.clipboardEntries);
  const clipboardEnabled = useAppStore((s) => s.settings.normal.clipboardEnabled);
  const clipboardMax = useAppStore((s) => s.settings.normal.clipboardMax);
  const clipboardError = useAppStore((s) => s.clipboardError);
  const refreshClipboard = useAppStore((s) => s.refreshClipboard);
  const clearClipboard = useAppStore((s) => s.clearClipboard);
  const copyClip = useAppStore((s) => s.copyClip);
  const saveNormalSettings = useAppStore((s) => s.saveNormalSettings);

  const [query, setQuery] = useState("");
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const copiedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    const onVisibility = () => {
      if (!document.hidden) {
        void refreshClipboard();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, [refreshClipboard]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return entries;
    return entries.filter((item) => item.text.toLowerCase().includes(needle));
  }, [entries, query]);

  const handleCopy = async (id: string) => {
    const ok = await copyClip(id);
    if (!ok) return;
    if (copiedTimerRef.current !== null) {
      window.clearTimeout(copiedTimerRef.current);
    }
    setCopiedId(id);
    copiedTimerRef.current = window.setTimeout(() => {
      copiedTimerRef.current = null;
      setCopiedId((curr) => (curr === id ? null : curr));
    }, 1200);
  };

  return (
    <section className="aether-card flex flex-col gap-3 p-4">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <ClipboardList className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Presse-papiers</h2>
          <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2 py-0.5 text-[10px] text-(--text-muted)">
            {entries.length}/{clipboardMax}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={entries.length === 0}
            onClick={() => void clearClipboard()}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] text-(--text-muted) transition-colors hover:border-(--card-hover-border) hover:text-(--text) disabled:opacity-40"
          >
            <Trash2 className="h-3 w-3" />
            Vider
          </button>
          <ToggleSwitch
            checked={clipboardEnabled}
            label="Activer l'historique presse-papiers"
            onChange={(next) => void saveNormalSettings({ clipboardEnabled: next })}
          />
        </div>
      </div>

      <div className="flex items-center justify-between gap-2 text-[11px] text-(--text-muted)">
        <span className="inline-flex items-center gap-1">
          <Shield className="h-3 w-3 text-emerald-400" aria-hidden="true" />
          Stocké en mémoire uniquement (0 écriture disque)
        </span>
        <span>{clipboardEnabled ? "Écoute active" : "En pause"}</span>
      </div>

      <div className="relative flex items-center">
        <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-(--text-muted)" />
        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Filtrer l'historique…"
          className="w-full rounded-lg border border-(--card-border) bg-(--card-bg-solid) py-1.5 pr-2.5 pl-8 text-xs outline-none focus:border-(--accent)"
        />
      </div>

      {clipboardError && <p className="text-[11px] text-rose-400">{clipboardError}</p>}

      {filtered.length === 0 ? (
        <p className="py-6 text-center text-xs text-(--text-muted)">
          {entries.length === 0
            ? clipboardEnabled
              ? "Copiez du texte pour alimenter l'historique RAM."
              : "Historique en pause."
            : "Aucune entrée ne correspond au filtre."}
        </p>
      ) : (
        <ul className="flex max-h-48 flex-col gap-1.5 overflow-auto pr-1">
          {filtered.map((item) => {
            const isCopied = copiedId === item.id;
            return (
              <li key={item.id}>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.99 }}
                  onClick={() => void handleCopy(item.id)}
                  className="flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2 text-left transition-colors hover:border-(--card-hover-border)"
                >
                  <span className="min-w-0 flex-1 truncate text-xs text-(--text)">
                    {item.preview}
                  </span>
                  <span className="num flex shrink-0 items-center gap-1.5 text-[10px] text-(--text-muted)">
                    {isCopied ? (
                      <span className="inline-flex items-center gap-0.5 font-semibold text-emerald-400">
                        <Check className="h-3 w-3" />
                        Copié
                      </span>
                    ) : (
                      <>
                        <span>{item.charCount} c.</span>
                        <span>{formatTimeShort(item.capturedAtMs)}</span>
                      </>
                    )}
                  </span>
                </motion.button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function GeneralSettingsBar() {
  const startWithWindows = useAppStore((s) => s.settings.startWithWindows);
  const startMinimized = useAppStore((s) => s.settings.startMinimized);
  const autostartBusy = useAppStore((s) => s.autostartBusy);
  const autostartError = useAppStore((s) => s.autostartError);
  const saveAutostartSettings = useAppStore((s) => s.saveAutostartSettings);

  return (
    <section className="aether-card flex flex-col gap-2 px-4 py-3.5 md:col-span-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Settings2 className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <span className="text-xs font-semibold">Démarrage & System Tray</span>
        </div>

        <div className="flex flex-wrap items-center gap-5">
          <label className="flex items-center gap-2 text-xs">
            <span className="text-(--text-muted)">Lancer avec Windows</span>
            <ToggleSwitch
              checked={startWithWindows}
              disabled={autostartBusy}
              label="Lancer avec Windows"
              onChange={(next) => void saveAutostartSettings({ startWithWindows: next })}
            />
          </label>

          <label className="flex items-center gap-2 text-xs">
            <span className="text-(--text-muted)">Démarrer réduit dans le Tray</span>
            <ToggleSwitch
              checked={startMinimized}
              disabled={autostartBusy}
              label="Démarrer réduit dans le Tray"
              onChange={(next) => void saveAutostartSettings({ startMinimized: next })}
            />
          </label>
        </div>
      </div>

      {autostartError && <p className="text-[11px] text-rose-400">{autostartError}</p>}
    </section>
  );
}

function formatMegabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} Mo`;
}

function UpdaterCard() {
  const updateStatus = useAppStore((s) => s.updateStatus);
  const updateResult = useAppStore((s) => s.updateResult);
  const updateProgress = useAppStore((s) => s.updateProgress);
  const updateError = useAppStore((s) => s.updateError);
  const checkUpdates = useAppStore((s) => s.checkUpdates);
  const downloadAndInstallUpdate = useAppStore((s) => s.downloadAndInstallUpdate);

  const currentVersion = updateResult?.currentVersion ?? APP_VERSION;
  const checking = updateStatus === "checking";
  const installingFlow =
    updateStatus === "downloading" ||
    updateStatus === "installing" ||
    updateStatus === "restarting";
  const progressRatio = Math.max(0, Math.min(1, (updateProgress?.percent ?? 0) / 100));

  const phaseLabel =
    updateStatus === "downloading"
      ? "Téléchargement en cours…"
      : updateStatus === "installing"
        ? "Vérification Ed25519 et installation…"
        : "Redémarrage d'Aether…";

  return (
    <section className="aether-card flex flex-col gap-3 px-4 py-3.5 md:col-span-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <span className="text-xs font-semibold">Mises à jour Aether</span>
          <span className="num rounded-md border border-(--card-border) bg-(--pill-bg) px-1.5 py-0.5 text-[10px] font-medium text-(--text-muted)">
            v{currentVersion}
          </span>
        </div>

        <div className="flex items-center gap-2">
          {updateStatus === "available" && (
            <motion.button
              type="button"
              whileTap={{ scale: 0.97 }}
              onClick={() => void downloadAndInstallUpdate()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-(--accent) px-3 py-1.5 text-xs font-semibold text-(--accent-fg) transition-opacity hover:opacity-90"
            >
              <Download className="h-3.5 w-3.5" aria-hidden="true" />
              Télécharger et installer
            </motion.button>
          )}

          <motion.button
            type="button"
            whileTap={{ scale: 0.97 }}
            disabled={checking || installingFlow}
            onClick={() => void checkUpdates()}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-1.5 text-xs font-medium text-(--text) transition-colors hover:border-(--card-hover-border) disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${checking ? "animate-spin" : ""}`}
              aria-hidden="true"
            />
            {checking ? "Vérification…" : "Vérifier les mises à jour"}
          </motion.button>
        </div>
      </div>

      {updateStatus === "idle" && (
        <p className="text-[11px] text-(--text-muted)">
          Aucune vérification automatique au démarrage (Zero-Overhead). Cliquez sur « Vérifier les
          mises à jour » pour rechercher une nouvelle version signée Ed25519.
        </p>
      )}

      {updateStatus === "up-to-date" && (
        <div className="flex items-center gap-2 rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
          <CheckCircle2 className="h-4 w-4 shrink-0" aria-hidden="true" />
          <span>À jour (v{currentVersion}) — vous disposez de la dernière version publiée.</span>
        </div>
      )}

      {updateStatus === "unconfigured" && (
        <div className="flex items-start gap-2 rounded-lg border border-amber-500/25 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-200">
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>
            {updateResult?.notes ??
              "Dépôt de mises à jour non encore publié ou endpoint placeholder dans tauri.conf.json."}
          </span>
        </div>
      )}

      {updateStatus === "available" && updateResult && (
        <div className="flex flex-col gap-1.5 rounded-lg border border-(--accent) bg-(--accent-soft) px-3 py-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs font-semibold text-(--text)">
            <span>Mise à jour v{updateResult.latestVersion} disponible</span>
            {updateResult.date && (
              <span className="num text-[10px] font-normal text-(--text-muted)">
                {updateResult.date}
              </span>
            )}
          </div>
          {updateResult.notes && (
            <p className="max-h-28 overflow-auto text-[11px] whitespace-pre-wrap text-(--text-muted)">
              {updateResult.notes}
            </p>
          )}
        </div>
      )}

      {installingFlow && (
        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className="font-medium text-(--text)">{phaseLabel}</span>
            <span className="num text-(--text-muted)">
              {updateProgress
                ? updateProgress.totalBytes
                  ? `${formatMegabytes(updateProgress.downloadedBytes)} / ${formatMegabytes(updateProgress.totalBytes)} (${Math.round(updateProgress.percent)}%)`
                  : `${formatMegabytes(updateProgress.downloadedBytes)}`
                : "0%"}
            </span>
          </div>
          <div className="h-2 w-full overflow-hidden rounded-full bg-(--pill-bg)">
            <div
              className="h-full w-full origin-left rounded-full bg-(--accent) transition-transform duration-150"
              style={{ transform: `scaleX(${progressRatio})` }}
            />
          </div>
        </div>
      )}

      {updateStatus === "error" && updateError && (
        <div className="flex items-start gap-2 rounded-lg border border-rose-500/25 bg-rose-500/10 px-3 py-2 text-[11px] text-rose-300">
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>{updateError}</span>
        </div>
      )}
    </section>
  );
}

export function NormalTools() {
  return (
    <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
      <FocusPomodoroCard />
      <ClipboardHistoryCard />
      <ThemeGallery />
      <GeneralSettingsBar />
      <UpdaterCard />
    </div>
  );
}
