import { useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  Eye,
  Gamepad2,
  LayoutGrid,
  Monitor,
  Palette,
  Plus,
  Power,
  RefreshCw,
  Rocket,
  RotateCcw,
  ShieldCheck,
  X,
  Zap,
} from "lucide-react";
import type { HudAnchor, HudLayout, HudMetric } from "../lib/tauri";
import { getThemeMeta } from "../lib/themes";
import { useAppStore } from "../stores/appStore";

const ALL_HUD_METRICS: { id: HudMetric; label: string }[] = [
  { id: "cpu", label: "CPU" },
  { id: "gpu", label: "GPU" },
  { id: "ram", label: "RAM" },
  { id: "net", label: "Réseau" },
  { id: "ping", label: "Ping" },
  { id: "clock", label: "Heure" },
];

const HUD_LAYOUTS: { id: HudLayout; label: string; desc: string }[] = [
  { id: "bar", label: "Bandeau", desc: "Barre Steam haut/bas" },
  { id: "panel", label: "Panneau", desc: "Détaillé + sparklines" },
  { id: "compact", label: "Compact", desc: "Mini-HUD coin" },
];

const HUD_ANCHORS: { id: HudAnchor; label: string }[] = [
  { id: "top-left", label: "Haut gauche" },
  { id: "top-center", label: "Haut centre" },
  { id: "top-right", label: "Haut droite" },
  { id: "bottom-left", label: "Bas gauche" },
  { id: "bottom-center", label: "Bas centre" },
  { id: "bottom-right", label: "Bas droite" },
];

const POWER_PLANS: { value: string; label: string }[] = [
  { value: "high_performance", label: "Performances élevées" },
  { value: "ultimate_performance", label: "Performances optimales" },
  { value: "none", label: "Ne pas modifier" },
];

function normalizeInputExe(raw: string): string {
  const cleaned = raw.trim().replace(/^["']|["']$/g, "");
  if (!cleaned) return "";
  const base = cleaned.split(/[\\/]/).pop() ?? cleaned;
  const lower = base.toLowerCase();
  return lower.endsWith(".exe") ? lower : `${lower}.exe`;
}

/** Liste des applications au démarrage Windows (`HKCU\Run` + `StartupApproved`, 0 UAC). */
export function StartupAppsPanel({ compact = false }: { compact?: boolean }) {
  const startupApps = useAppStore((s) => s.startupApps);
  const startupLoading = useAppStore((s) => s.startupLoading);
  const startupLoaded = useAppStore((s) => s.startupLoaded);
  const startupError = useAppStore((s) => s.startupError);
  const startupToggling = useAppStore((s) => s.startupToggling);
  const refreshStartupApps = useAppStore((s) => s.refreshStartupApps);
  const toggleStartupApp = useAppStore((s) => s.toggleStartupApp);

  useEffect(() => {
    if (!startupLoaded && !startupLoading) {
      void refreshStartupApps();
    }
  }, [startupLoaded, startupLoading, refreshStartupApps]);

  const activeCount = startupApps.filter((a) => a.enabled).length;

  return (
    <section className="aether-card p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Power className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <div>
            <h2 className="text-sm font-semibold">Démarrage Windows</h2>
            <p className="text-[11px] text-(--text-muted)">
              HKCU\Run · ON/OFF non destructif (StartupApproved, 0 UAC)
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2.5 py-0.5 text-[11px] text-(--text-muted)">
            {activeCount}/{startupApps.length} actives
          </span>
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={() => void refreshStartupApps()}
            disabled={startupLoading}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-xs transition-colors hover:border-(--card-hover-border) disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${startupLoading ? "animate-spin" : ""}`} />
            Actualiser
          </motion.button>
        </div>
      </div>

      {startupError && (
        <p
          role="alert"
          className="mt-2.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-400"
        >
          {startupError}
        </p>
      )}

      {startupLoading && startupApps.length === 0 ? (
        <p className="mt-3 text-xs text-(--text-muted)">Lecture du registre utilisateur…</p>
      ) : startupApps.length === 0 ? (
        <p className="mt-3 text-xs text-(--text-muted)">
          Aucune entrée utilisateur détectée dans HKCU\Run.
        </p>
      ) : (
        <ul
          className={`mt-3 space-y-1.5 overflow-auto pr-1 ${
            compact ? "max-h-44" : "max-h-64"
          }`}
        >
          {startupApps.map((entry) => {
            const busy = startupToggling === entry.name;
            return (
              <li
                key={entry.name}
                className="flex items-center justify-between gap-3 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2"
              >
                <div className="min-w-0 flex-1">
                  <div className="truncate text-xs font-semibold text-(--text)">{entry.name}</div>
                  <div className="truncate text-[11px] text-(--text-muted)" title={entry.command}>
                    {entry.command}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={entry.enabled}
                  disabled={busy}
                  onClick={() => void toggleStartupApp(entry.name, !entry.enabled)}
                  className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors disabled:opacity-50 ${
                    entry.enabled
                      ? "border-(--accent) bg-(--accent-soft)"
                      : "border-(--card-border) bg-(--card-bg-solid)"
                  }`}
                >
                  <span
                    className={`inline-block h-3.5 w-3.5 rounded-full transition-transform duration-150 ${
                      entry.enabled
                        ? "translate-x-4 bg-(--accent)"
                        : "translate-x-0.5 bg-(--text-muted)"
                    }`}
                  />
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function LayoutPreview({ layout }: { layout: HudLayout }) {
  if (layout === "bar") {
    return (
      <div className="flex h-7 w-full items-start justify-center rounded border border-(--card-border) bg-(--card-bg-solid) p-1">
        <span className="h-1.5 w-4/5 rounded-full bg-(--accent)" />
      </div>
    );
  }
  if (layout === "panel") {
    return (
      <div className="flex h-7 w-full items-start justify-end rounded border border-(--card-border) bg-(--card-bg-solid) p-1">
        <div className="flex h-5 w-6 flex-col gap-0.5 rounded-xs border border-(--accent)/60 bg-(--accent-soft) p-0.5">
          <span className="h-1 w-full rounded-full bg-(--accent)" />
          <span className="h-1 w-3/4 rounded-full bg-(--accent)/70" />
        </div>
      </div>
    );
  }
  return (
    <div className="flex h-7 w-full items-start justify-start rounded border border-(--card-border) bg-(--card-bg-solid) p-1">
      <span className="h-3 w-5 rounded-xs border border-(--accent)/60 bg-(--accent-soft)" />
    </div>
  );
}

/** Onglet Gamer & HUD : Boost Pré-Game, Overlay HUD Complet configurable et Auto-Switch Jeux. */
export function GamerAutomation() {
  const gamer = useAppStore((s) => s.settings.gamer);
  const hud = useAppStore((s) => s.settings.hud);
  const themeId = useAppStore((s) => s.settings.themeId);
  const hudVisible = useAppStore((s) => s.flags?.hudVisible ?? s.settings.hud.enabled);
  const boostBusy = useAppStore((s) => s.boostBusy);
  const lastBoostReport = useAppStore((s) => s.lastBoostReport);
  const boostError = useAppStore((s) => s.boostError);
  const powerBusy = useAppStore((s) => s.powerBusy);
  const powerMessage = useAppStore((s) => s.powerMessage);
  const activeAutoSwitchGames = useAppStore((s) => s.activeAutoSwitchGames);

  const saveGamerSettings = useAppStore((s) => s.saveGamerSettings);
  const saveHudConfig = useAppStore((s) => s.saveHudConfig);
  const triggerPregameBoost = useAppStore((s) => s.triggerPregameBoost);
  const restorePower = useAppStore((s) => s.restorePower);

  const [newCloseApp, setNewCloseApp] = useState("");
  const [newGameExe, setNewGameExe] = useState("");
  const [newGameHud, setNewGameHud] = useState(true);
  const [newGameBoost, setNewGameBoost] = useState(true);

  const themeMeta = getThemeMeta(themeId);

  const handleAddCloseApp = async (e: React.FormEvent) => {
    e.preventDefault();
    const exe = normalizeInputExe(newCloseApp);
    if (!exe) return;
    if (gamer.closeApps.some((item) => item.toLowerCase() === exe)) {
      setNewCloseApp("");
      return;
    }
    await saveGamerSettings({ closeApps: [...gamer.closeApps, exe] });
    setNewCloseApp("");
  };

  const handleRemoveCloseApp = async (target: string) => {
    await saveGamerSettings({
      closeApps: gamer.closeApps.filter((item) => item !== target),
    });
  };

  const handleAddGame = async (e: React.FormEvent) => {
    e.preventDefault();
    const exe = normalizeInputExe(newGameExe);
    if (!exe) return;
    if (gamer.autoSwitchGames.some((g) => g.exe.toLowerCase() === exe)) {
      setNewGameExe("");
      return;
    }
    await saveGamerSettings({
      autoSwitchGames: [
        ...gamer.autoSwitchGames,
        { exe, enableHud: newGameHud, runBoost: newGameBoost },
      ],
    });
    setNewGameExe("");
  };

  const handleToggleGameOption = async (
    exe: string,
    field: "enableHud" | "runBoost",
  ) => {
    await saveGamerSettings({
      autoSwitchGames: gamer.autoSwitchGames.map((g) =>
        g.exe === exe ? { ...g, [field]: !g[field] } : g,
      ),
    });
  };

  const handleRemoveGame = async (exe: string) => {
    await saveGamerSettings({
      autoSwitchGames: gamer.autoSwitchGames.filter((g) => g.exe !== exe),
    });
  };

  const handleToggleHudMetric = async (metric: HudMetric) => {
    const exists = hud.metrics.includes(metric);
    if (exists && hud.metrics.length <= 1) return;
    const next = exists
      ? hud.metrics.filter((m) => m !== metric)
      : [...hud.metrics, metric];
    await saveHudConfig({ metrics: next, enabled: hudVisible });
  };

  const scale = Number.isFinite(hud.scale) ? hud.scale : 1.0;

  return (
    <div className="flex flex-col gap-3.5">
      {/* ── Ligne principale : HUD Complet + Boost Pré-Game ── */}
      <div className="grid grid-cols-1 gap-3.5 xl:grid-cols-12">
        {/* Carte 1 : Configuration HUD Complet (7 cols) */}
        <section className="aether-card flex flex-col justify-between gap-4 p-4 xl:col-span-7">
          <div className="flex flex-col gap-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Eye className="h-4 w-4 text-(--accent)" aria-hidden="true" />
                <div>
                  <h2 className="text-sm font-semibold">Overlay HUD Gaming Complet</h2>
                  <p className="text-[11px] text-(--text-muted)">
                    Click-through · Always-on-top · 0 injection DLL · Sans vol de focus
                  </p>
                </div>
              </div>
              <motion.button
                type="button"
                role="switch"
                whileTap={{ scale: 0.96 }}
                aria-checked={hudVisible}
                onClick={() => void saveHudConfig({ enabled: !hudVisible })}
                className={`inline-flex cursor-pointer items-center gap-2 rounded-full border px-3.5 py-1.5 text-xs font-bold transition-colors ${
                  hudVisible
                    ? "border-(--accent) bg-(--accent) text-(--accent-fg)"
                    : "border-(--card-border) bg-(--pill-bg) text-(--text-muted) hover:border-(--card-hover-border) hover:text-(--text)"
                }`}
              >
                <span
                  className={`h-2 w-2 rounded-full ${
                    hudVisible ? "bg-(--accent-fg)" : "bg-(--text-muted)"
                  }`}
                />
                {hudVisible ? "HUD ACTIF" : "HUD MASQUÉ"}
              </motion.button>
            </div>

            {/* 3 Modes de disposition */}
            <div>
              <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-semibold text-(--text-muted)">
                <LayoutGrid size={12} aria-hidden="true" />
                Mode de disposition
              </div>
              <div className="grid grid-cols-3 gap-2">
                {HUD_LAYOUTS.map((opt) => {
                  const selected = (hud.layout ?? "bar") === opt.id;
                  return (
                    <motion.button
                      key={opt.id}
                      type="button"
                      whileTap={{ scale: 0.97 }}
                      onClick={() => void saveHudConfig({ layout: opt.id, enabled: hudVisible })}
                      className={`flex cursor-pointer flex-col gap-1.5 rounded-xl border p-2.5 text-left transition-colors ${
                        selected
                          ? "border-(--accent) bg-(--accent-soft)"
                          : "border-(--card-border) bg-(--pill-bg) hover:border-(--card-hover-border)"
                      }`}
                    >
                      <LayoutPreview layout={opt.id} />
                      <div>
                        <p className="text-xs font-semibold text-(--text)">{opt.label}</p>
                        <p className="text-[10px] text-(--text-muted)">{opt.desc}</p>
                      </div>
                    </motion.button>
                  );
                })}
              </div>
            </div>

            {/* Ancrage écran (grille 3x2) + Sliders Opacité & Échelle */}
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div>
                <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-semibold text-(--text-muted)">
                  <Monitor size={12} aria-hidden="true" />
                  Ancrage sur le moniteur actif
                </div>
                <div className="grid grid-cols-3 gap-1.5 rounded-xl border border-(--card-border) bg-(--pill-bg) p-2">
                  {HUD_ANCHORS.map((anchor) => {
                    const selected = (hud.anchor ?? "top-center") === anchor.id;
                    return (
                      <motion.button
                        key={anchor.id}
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        onClick={() =>
                          void saveHudConfig({ anchor: anchor.id, enabled: hudVisible })
                        }
                        className={`cursor-pointer rounded-lg border px-2 py-2 text-center text-[10px] font-semibold transition-colors ${
                          selected
                            ? "border-(--accent) bg-(--accent) text-(--accent-fg)"
                            : "border-(--card-border) bg-(--card-bg-solid) text-(--text-muted) hover:border-(--card-hover-border) hover:text-(--text)"
                        }`}
                      >
                        {anchor.label}
                      </motion.button>
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-col justify-between gap-3">
                <div>
                  <div className="flex items-center justify-between text-[11px] text-(--text-muted)">
                    <span>Opacité du fond</span>
                    <span className="num font-semibold text-(--text)">
                      {Math.round(hud.opacity * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={30}
                    max={100}
                    step={5}
                    value={Math.round(hud.opacity * 100)}
                    onChange={(e) => {
                      const pct = Number.parseInt(e.target.value, 10);
                      if (Number.isFinite(pct)) {
                        void saveHudConfig({ opacity: pct / 100, enabled: hudVisible });
                      }
                    }}
                    className="mt-1.5 w-full accent-(--accent)"
                  />
                </div>

                <div>
                  <div className="flex items-center justify-between text-[11px] text-(--text-muted)">
                    <span>Échelle d&apos;affichage</span>
                    <span className="num font-semibold text-(--text)">
                      {Math.round(scale * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={85}
                    max={125}
                    step={5}
                    value={Math.round(scale * 100)}
                    onChange={(e) => {
                      const pct = Number.parseInt(e.target.value, 10);
                      if (Number.isFinite(pct)) {
                        void saveHudConfig({ scale: pct / 100, enabled: hudVisible });
                      }
                    }}
                    className="mt-1.5 w-full accent-(--accent)"
                  />
                </div>
              </div>
            </div>

            {/* Métriques + Sync thème */}
            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-(--card-border) pt-3">
              <div>
                <span className="text-[11px] font-semibold text-(--text-muted)">
                  Métriques affichées
                </span>
                <div className="mt-1.5 flex flex-wrap gap-1.5">
                  {ALL_HUD_METRICS.map((metric) => {
                    const selected = hud.metrics.includes(metric.id);
                    return (
                      <motion.button
                        key={metric.id}
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        onClick={() => void handleToggleHudMetric(metric.id)}
                        className={`cursor-pointer rounded-lg border px-2.5 py-1 text-xs font-semibold transition-colors ${
                          selected
                            ? "border-(--accent)/65 bg-(--accent-soft) text-(--accent)"
                            : "border-(--card-border) bg-(--pill-bg) text-(--text-muted) hover:text-(--text)"
                        }`}
                      >
                        {metric.label}
                      </motion.button>
                    );
                  })}
                </div>
              </div>

              <div className="inline-flex items-center gap-1.5 rounded-full border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] text-(--text-muted)">
                <Palette size={12} className="text-(--accent)" aria-hidden="true" />
                <span>Thème synchronisé :</span>
                <strong className="text-(--text)">{themeMeta.name}</strong>
              </div>
            </div>
          </div>

          <p className="text-[11px] text-(--text-muted)">
            La télémétrie reste à 1 Hz tant que le HUD est affiché (même fenêtre principale masquée),
            et repasse automatiquement à 0 Hz dès que les deux fenêtres sont cachées.
          </p>
        </section>

        {/* Carte 2 : Boost Pré-Game & Plan d'alimentation (5 cols) */}
        <section className="aether-card flex flex-col justify-between p-4 xl:col-span-5">
          <div>
            <div className="flex items-start justify-between gap-2">
              <div className="flex items-center gap-2">
                <Rocket className="h-4 w-4 text-(--accent)" aria-hidden="true" />
                <div>
                  <h2 className="text-sm font-semibold">Boost Pré-Game</h2>
                  <p className="text-[11px] text-(--text-muted)">
                    Plan d&apos;alimentation · Fermeture WM_CLOSE · Purge RAM
                  </p>
                </div>
              </div>
              <select
                aria-label="Plan d'alimentation cible"
                value={gamer.boostPowerPlan}
                onChange={(e) => void saveGamerSettings({ boostPowerPlan: e.target.value })}
                className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2 py-1 text-[11px] text-(--text) outline-none focus:border-(--accent)"
              >
                {POWER_PLANS.map((plan) => (
                  <option key={plan.value} value={plan.value}>
                    {plan.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="mt-3.5 flex flex-wrap items-center gap-2">
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                disabled={boostBusy}
                onClick={() => void triggerPregameBoost()}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-(--accent) px-3.5 py-2 text-xs font-bold text-(--accent-fg) transition-opacity hover:opacity-92 disabled:opacity-50"
              >
                <Zap className="h-3.5 w-3.5" />
                {boostBusy ? "Boost en cours…" : "Lancer Boost Pré-Game"}
              </motion.button>

              {gamer.previousPowerGuid && (
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  disabled={powerBusy}
                  onClick={() => void restorePower()}
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-amber-500/45 bg-amber-500/12 px-3 py-2 text-xs font-semibold text-amber-400 transition-opacity hover:opacity-90 disabled:opacity-50"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  {powerBusy ? "Restauration…" : "Restaurer le plan"}
                </motion.button>
              )}
            </div>

            {boostError && (
              <p
                role="alert"
                className="mt-2.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-400"
              >
                {boostError}
              </p>
            )}

            {powerMessage && <p className="mt-2 text-xs text-emerald-400">{powerMessage}</p>}

            {lastBoostReport && (
              <div className="mt-3 rounded-lg border border-(--card-border) bg-(--pill-bg) p-2.5 text-xs">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <span>
                    RAM libérée :{" "}
                    <strong className="num text-(--accent)">
                      {lastBoostReport.freedMb.toFixed(1)} Mo
                    </strong>
                  </span>
                  <span>
                    Plan :{" "}
                    <strong>{lastBoostReport.powerPlanChanged ? "Activé" : "Inchangé"}</strong>
                  </span>
                  <span>
                    Fermées : <strong className="num">{lastBoostReport.closedApps.length}</strong>
                  </span>
                </div>
                {lastBoostReport.powerNote && (
                  <p className="mt-1 text-[11px] text-(--text-muted)">
                    {lastBoostReport.powerNote}
                  </p>
                )}
                {lastBoostReport.closedApps.length > 0 && (
                  <p className="mt-1 text-[11px] text-emerald-400">
                    Fermées : {lastBoostReport.closedApps.join(", ")}
                  </p>
                )}
                {lastBoostReport.skippedApps.length > 0 && (
                  <p className="mt-1 text-[11px] text-amber-400">
                    Ignorées : {lastBoostReport.skippedApps.join(", ")}
                  </p>
                )}
              </div>
            )}
          </div>

          {/* Apps à fermer avant une partie */}
          <div className="mt-4 border-t border-(--card-border) pt-3">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-semibold text-(--text-muted)">
                Apps à fermer avant une partie (WM_CLOSE)
              </span>
              <span className="num text-[11px] text-(--text-muted)">
                {gamer.closeApps.length}
              </span>
            </div>
            <div className="mt-2 flex flex-wrap gap-1.5">
              {gamer.closeApps.map((app) => (
                <span
                  key={app}
                  className="num inline-flex items-center gap-1 rounded-full border border-(--card-border) bg-(--pill-bg) px-2.5 py-0.5 text-[11px]"
                >
                  {app}
                  <button
                    type="button"
                    aria-label={`Retirer ${app}`}
                    onClick={() => void handleRemoveCloseApp(app)}
                    className="cursor-pointer text-(--text-muted) hover:text-rose-400"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </span>
              ))}
              {gamer.closeApps.length === 0 && (
                <span className="text-[11px] text-(--text-muted)">
                  Aucune application configurée.
                </span>
              )}
            </div>
            <form onSubmit={(e) => void handleAddCloseApp(e)} className="mt-2.5 flex gap-1.5">
              <input
                type="text"
                value={newCloseApp}
                onChange={(e) => setNewCloseApp(e.target.value)}
                placeholder="ex. chrome.exe, discord.exe"
                className="min-w-0 flex-1 rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs outline-none focus:border-(--accent)"
              />
              <motion.button
                type="submit"
                whileTap={{ scale: 0.96 }}
                className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-xs font-medium hover:border-(--card-hover-border)"
              >
                <Plus className="h-3.5 w-3.5" />
                Ajouter
              </motion.button>
            </form>
          </div>
        </section>
      </div>

      {/* ── Carte 3 : Détection automatique de jeux (100 % Anti-Cheat Safe) ── */}
      <section className="aether-card p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Gamepad2 className="h-4 w-4 text-(--accent)" aria-hidden="true" />
            <div>
              <h2 className="text-sm font-semibold">Auto-Switch Jeux</h2>
              <p className="text-[11px] text-(--text-muted)">
                Snapshot ToolHelp32 toutes les 4 s · 0 OpenProcess · Sommeil complet si liste vide
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            {activeAutoSwitchGames.length > 0 ? (
              <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-400">
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                En jeu : {activeAutoSwitchGames.join(", ")}
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 rounded-full border border-(--card-border) bg-(--pill-bg) px-2.5 py-0.5 text-[11px] text-(--text-muted)">
                <ShieldCheck className="h-3 w-3 text-emerald-400" />
                Anti-cheat safe
              </span>
            )}
          </div>
        </div>

        <div className="mt-3 grid grid-cols-1 gap-2 md:grid-cols-2">
          {gamer.autoSwitchGames.map((game) => (
            <div
              key={game.exe}
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2"
            >
              <span className="num text-xs font-semibold text-(--text)">{game.exe}</span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => void handleToggleGameOption(game.exe, "enableHud")}
                  className={`cursor-pointer rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors ${
                    game.enableHud
                      ? "border-(--accent)/60 bg-(--accent-soft) text-(--accent)"
                      : "border-(--card-border) text-(--text-muted)"
                  }`}
                >
                  HUD {game.enableHud ? "ON" : "OFF"}
                </button>
                <button
                  type="button"
                  onClick={() => void handleToggleGameOption(game.exe, "runBoost")}
                  className={`cursor-pointer rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors ${
                    game.runBoost
                      ? "border-(--accent)/60 bg-(--accent-soft) text-(--accent)"
                      : "border-(--card-border) text-(--text-muted)"
                  }`}
                >
                  Boost {game.runBoost ? "ON" : "OFF"}
                </button>
                <button
                  type="button"
                  aria-label={`Supprimer ${game.exe}`}
                  onClick={() => void handleRemoveGame(game.exe)}
                  className="cursor-pointer rounded-md p-1 text-(--text-muted) hover:text-rose-400"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          ))}
          {gamer.autoSwitchGames.length === 0 && (
            <p className="text-xs text-(--text-muted)">
              Liste vide — le watcher est en sommeil complet (0 snapshot).
            </p>
          )}
        </div>

        <form onSubmit={(e) => void handleAddGame(e)} className="mt-3 flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={newGameExe}
            onChange={(e) => setNewGameExe(e.target.value)}
            placeholder="ex. valorant.exe, cs2.exe, cyberpunk2077.exe"
            className="min-w-[180px] flex-1 rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs outline-none focus:border-(--accent)"
          />
          <label className="inline-flex items-center gap-1.5 text-xs text-(--text-muted)">
            <input
              type="checkbox"
              checked={newGameHud}
              onChange={(e) => setNewGameHud(e.target.checked)}
              className="accent-(--accent)"
            />
            HUD
          </label>
          <label className="inline-flex items-center gap-1.5 text-xs text-(--text-muted)">
            <input
              type="checkbox"
              checked={newGameBoost}
              onChange={(e) => setNewGameBoost(e.target.checked)}
              className="accent-(--accent)"
            />
            Boost
          </label>
          <motion.button
            type="submit"
            whileTap={{ scale: 0.96 }}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-(--accent) px-3 py-1.5 text-xs font-bold text-(--accent-fg) transition-opacity hover:opacity-92"
          >
            <Plus className="h-3.5 w-3.5" />
            Surveiller
          </motion.button>
        </form>
      </section>
    </div>
  );
}
