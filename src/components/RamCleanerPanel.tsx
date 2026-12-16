import { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Cpu, ShieldCheck, Sparkles, Trash2, X } from "lucide-react";
import {
  cleanTempFiles,
  closeProcess,
  purgeRam,
  scanTempFiles,
  type CleanResult,
  type PurgeResult,
  type TempScan,
  type UiMode,
} from "../lib/tauri";
import { selectMemory, selectTopProcesses, useTelemetryStore } from "../stores/telemetryStore";
import { RadialGauge } from "./BentoTelemetry";

const MB = 1024 ** 2;
const GB = 1024 ** 3;
const KB = 1024;

function fmtBytes(bytes: number): string {
  if (bytes >= GB) return `${(bytes / GB).toFixed(2)} Go`;
  if (bytes >= MB) return `${(bytes / MB).toFixed(1)} Mo`;
  if (bytes >= KB) return `${Math.round(bytes / KB)} Ko`;
  return `${bytes} o`;
}

function fmtMbValue(mb: number): string {
  return Number.isInteger(mb) ? `${mb}` : mb.toFixed(1);
}

function LiveRamBadge() {
  const mem = useTelemetryStore(selectMemory);
  const pct = mem ? Math.round(mem.usedPercent) : 0;
  return (
    <div className="flex items-center gap-3">
      <RadialGauge
        value={pct}
        size={68}
        strokeWidth={6}
        color={pct >= 85 ? "#fb7185" : pct >= 70 ? "#fbbf24" : "var(--accent)"}
        label={mem ? `${pct}%` : "--"}
        sublabel="RAM"
      />
      <div className="min-w-0 text-xs">
        <p className="num font-semibold text-(--text)">
          {mem ? `${(mem.usedBytes / GB).toFixed(1)} / ${(mem.totalBytes / GB).toFixed(1)} Go` : "Mesure…"}
        </p>
        <p className="mt-0.5 text-[11px] text-(--text-muted)">
          {mem ? `${(mem.availableBytes / GB).toFixed(1)} Go disponibles` : "En attente"}
        </p>
      </div>
    </div>
  );
}

// ── Top 5 processus gourmands (abonné isolément au store télémétrie) ─────────
function TopProcessesCard() {
  const processes = useTelemetryStore(selectTopProcesses);
  const [closingPid, setClosingPid] = useState<number | null>(null);
  const [feedback, setFeedback] = useState<{ tone: "ok" | "err"; text: string } | null>(null);

  async function handleClose(pid: number, name: string) {
    setClosingPid(pid);
    setFeedback(null);
    try {
      await closeProcess(pid);
      setFeedback({ tone: "ok", text: `Fermeture demandée à ${name} (PID ${pid}).` });
    } catch (err) {
      setFeedback({ tone: "err", text: String(err) });
    } finally {
      setClosingPid(null);
    }
  }

  const maxMem = Math.max(1, ...(processes ?? []).map((p) => p.memoryBytes));

  return (
    <section className="aether-card flex min-w-0 flex-col gap-3 p-4 lg:col-span-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Cpu size={15} className="text-(--accent)" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Top 5 processus par RAM</h2>
        </div>
        <span className="rounded-full border border-(--card-border) bg-(--pill-bg) px-2 py-0.5 text-[10px] text-(--text-muted)">
          Fermeture polie WM_CLOSE
        </span>
      </div>

      {!processes || processes.length === 0 ? (
        <p className="text-xs text-(--text-muted)">Mesure des processus en cours…</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {processes.map((proc) => {
            const ratio = Math.min(1, proc.memoryBytes / maxMem);
            return (
              <li
                key={proc.pid}
                className="flex flex-col gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2 text-xs"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-semibold text-(--text)" title={proc.name}>
                      {proc.name}
                    </p>
                    <p className="num text-[10px] text-(--text-muted)">PID {proc.pid}</p>
                  </div>
                  <span className="num shrink-0 font-bold text-(--text)">
                    {fmtBytes(proc.memoryBytes)}
                  </span>
                  {proc.protected ? (
                    <span
                      title="Processus système, anti-cheat ou jeu protégé"
                      className="inline-flex shrink-0 items-center gap-1 rounded-full border border-emerald-500/35 bg-emerald-500/12 px-2 py-0.5 text-[10px] font-semibold text-emerald-400"
                    >
                      <ShieldCheck className="h-3 w-3" aria-hidden="true" />
                      Protégé
                    </span>
                  ) : (
                    <motion.button
                      type="button"
                      whileTap={{ scale: 0.96 }}
                      disabled={closingPid === proc.pid}
                      onClick={() => void handleClose(proc.pid, proc.name)}
                      className="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md border border-(--card-border) bg-(--card-bg-solid) px-2 py-1 text-[11px] font-medium text-(--text-muted) transition-colors hover:border-rose-500/50 hover:text-rose-400 disabled:cursor-wait disabled:opacity-50"
                    >
                      <X className="h-3 w-3" aria-hidden="true" />
                      {closingPid === proc.pid ? "…" : "Fermer"}
                    </motion.button>
                  )}
                </div>
                <div className="h-1 w-full overflow-hidden rounded-full bg-(--card-border)">
                  <div
                    className="h-full w-full origin-left rounded-full bg-(--accent) transition-transform duration-150"
                    style={{ transform: `scaleX(${ratio})` }}
                  />
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {feedback && (
        <p
          role={feedback.tone === "err" ? "alert" : "status"}
          className={`text-[11px] ${feedback.tone === "err" ? "text-rose-400" : "text-emerald-400"}`}
        >
          {feedback.text}
        </p>
      )}
    </section>
  );
}

// ── Panneau principal Système & RAM : Purge RAM + %TEMP% + Top 5 ────────────
export function RamCleanerPanel({ mode }: { mode: UiMode }) {
  const [purging, setPurging] = useState(false);
  const [sweepKey, setSweepKey] = useState(0);
  const [purgeResult, setPurgeResult] = useState<PurgeResult | null>(null);
  const [purgeError, setPurgeError] = useState<string | null>(null);

  const [scanning, setScanning] = useState(false);
  const [scan, setScan] = useState<TempScan | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [cleanResult, setCleanResult] = useState<CleanResult | null>(null);
  const [tempError, setTempError] = useState<string | null>(null);

  async function runPurge() {
    setPurging(true);
    setSweepKey((k) => k + 1);
    setPurgeError(null);
    try {
      const res = await purgeRam();
      setPurgeResult(res);
    } catch (err) {
      setPurgeError(String(err));
    } finally {
      setPurging(false);
    }
  }

  async function runScan() {
    setScanning(true);
    setTempError(null);
    setCleanResult(null);
    setConfirming(false);
    try {
      const res = await scanTempFiles();
      setScan(res);
    } catch (err) {
      setTempError(String(err));
    } finally {
      setScanning(false);
    }
  }

  /** Mode Normal : purge la RAM puis prépare l'aperçu %TEMP% (jamais de suppression silencieuse). */
  async function runLightenPc() {
    await Promise.all([runPurge(), runScan()]);
  }

  async function runClean() {
    if (!scan || scan.entries.length === 0) return;
    setCleaning(true);
    setTempError(null);
    try {
      const paths = scan.entries.map((entry) => entry.path);
      const res = await cleanTempFiles(paths);
      setCleanResult(res);
      setScan(null);
      setConfirming(false);
    } catch (err) {
      setTempError(String(err));
    } finally {
      setCleaning(false);
    }
  }

  const busyNormal = purging || scanning;

  return (
    <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-4">
      {/* Carte Purge RAM / Alléger mon PC */}
      <section className="aether-card relative flex min-w-0 flex-col justify-between gap-3.5 overflow-hidden p-4">
        <AnimatePresence>
          {sweepKey > 0 && (
            <motion.div
              key={sweepKey}
              aria-hidden="true"
              initial={{ opacity: 0.32, x: "-100%" }}
              animate={{ opacity: 0, x: "100%" }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.18, ease: [0.2, 0.8, 0.2, 1] }}
              className="pointer-events-none absolute inset-0 bg-linear-to-r from-transparent via-emerald-400 to-transparent"
            />
          )}
        </AnimatePresence>

        <div className="relative flex flex-col gap-3">
          <div>
            <h2 className="text-sm font-semibold text-(--text)">
              {mode === "normal" ? "Alléger mon PC" : "Purge RAM"}
            </h2>
            <p className="mt-0.5 text-[11px] text-(--text-muted)">
              {mode === "normal"
                ? "Libère la mémoire inactive et analyse %TEMP%."
                : "EmptyWorkingSet user-mode · liste blanche anti-cheat."}
            </p>
          </div>
          <LiveRamBadge />
        </div>

        <div className="relative flex flex-col gap-2">
          <motion.button
            type="button"
            whileTap={{ scale: 0.97 }}
            disabled={mode === "normal" ? busyNormal : purging}
            onClick={() => void (mode === "normal" ? runLightenPc() : runPurge())}
            className="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg bg-(--accent) px-3.5 py-2 text-xs font-bold text-(--accent-fg) transition-opacity hover:opacity-92 disabled:cursor-wait disabled:opacity-55"
          >
            <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
            {purging
              ? "Purge en cours…"
              : mode === "normal"
                ? "Alléger mon PC"
                : "Purger la RAM"}
          </motion.button>

          {purgeResult && (
            <motion.div
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.15 }}
              className="flex flex-wrap items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/12 px-2.5 py-1.5 text-xs text-emerald-400"
            >
              <span className="num font-bold">{fmtMbValue(purgeResult.freedMb)} Mo libérés</span>
              <span className="num text-[11px] opacity-90">
                · {purgeResult.trimmedCount} processus
              </span>
              <span className="num text-[10px] opacity-75">
                ({purgeResult.skippedProtected} protégés)
              </span>
            </motion.div>
          )}

          {purgeError && (
            <p role="alert" className="text-[11px] text-rose-400">
              {purgeError}
            </p>
          )}
        </div>
      </section>

      {/* Carte Nettoyeur %TEMP% */}
      <section className="aether-card flex min-w-0 flex-col justify-between gap-3 p-4">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold text-(--text)">Fichiers %TEMP%</h2>
            <p className="text-[11px] text-(--text-muted)">Aperçu avant suppression</p>
          </div>
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={scanning || cleaning}
            onClick={() => void runScan()}
            className="cursor-pointer rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] font-semibold text-(--text) transition-colors hover:border-(--card-hover-border) disabled:cursor-wait disabled:opacity-50"
          >
            {scanning ? "Analyse…" : "Analyser"}
          </motion.button>
        </div>

        {scan ? (
          <div className="flex flex-col gap-2">
            <p className="num text-xs text-(--text)">
              <span className="font-bold">{scan.count}</span> fichiers ·{" "}
              <span className="font-bold text-(--accent)">{fmtBytes(scan.totalBytes)}</span>
            </p>

            {scan.entries.length > 0 ? (
              <>
                <ul className="max-h-28 space-y-1 overflow-auto rounded-lg border border-(--card-border) bg-(--pill-bg) p-2 text-[11px]">
                  {scan.entries.slice(0, 8).map((entry) => (
                    <li key={entry.path} className="flex items-baseline justify-between gap-2">
                      <span className="truncate text-(--text-muted)" title={entry.path}>
                        {entry.name}
                      </span>
                      <span className="num shrink-0 text-(--text)">
                        {fmtBytes(entry.sizeBytes)}
                      </span>
                    </li>
                  ))}
                  {scan.entries.length > 8 && (
                    <li className="num text-[10px] text-(--text-muted)">
                      + {scan.entries.length - 8} autres fichiers…
                    </li>
                  )}
                </ul>

                {!confirming ? (
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.97 }}
                    onClick={() => setConfirming(true)}
                    className="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/12 px-2.5 py-1.5 text-xs font-semibold text-amber-400 transition-opacity hover:opacity-90"
                  >
                    <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                    Nettoyer ({fmtBytes(scan.totalBytes)})
                  </motion.button>
                ) : (
                  <div className="flex items-center gap-1.5">
                    <motion.button
                      type="button"
                      whileTap={{ scale: 0.97 }}
                      disabled={cleaning}
                      onClick={() => void runClean()}
                      className="flex-1 cursor-pointer rounded-lg bg-rose-500 px-2.5 py-1.5 text-[11px] font-bold text-white transition-opacity disabled:opacity-50"
                    >
                      {cleaning ? "Nettoyage…" : "Confirmer"}
                    </motion.button>
                    <button
                      type="button"
                      disabled={cleaning}
                      onClick={() => setConfirming(false)}
                      className="cursor-pointer rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-[11px] text-(--text-muted) hover:text-(--text)"
                    >
                      Annuler
                    </button>
                  </div>
                )}
              </>
            ) : (
              <p className="text-xs text-emerald-400">Aucun fichier temporaire à nettoyer.</p>
            )}
          </div>
        ) : (
          <p className="text-xs text-(--text-muted)">
            Cliquez sur Analyser pour inspecter les fichiers temporaires sans suppression automatique.
          </p>
        )}

        {cleanResult && (
          <motion.p
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.15 }}
            className="num rounded-lg border border-emerald-500/35 bg-emerald-500/12 px-2.5 py-1.5 text-[11px] text-emerald-400"
          >
            {cleanResult.deleted} supprimés · {fmtBytes(cleanResult.freedBytes)} libérés
            {cleanResult.skipped > 0 ? ` · ${cleanResult.skipped} ignorés` : ""}
          </motion.p>
        )}

        {tempError && (
          <p role="alert" className="text-[11px] text-rose-400">
            {tempError}
          </p>
        )}
      </section>

      {/* Top 5 processus gourmands */}
      <TopProcessesCard />
    </div>
  );
}
