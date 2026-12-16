import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Mic, MicOff, RefreshCw, Volume2 } from "lucide-react";
import { useAppStore } from "../stores/appStore";

const OSD_MOTION = { duration: 0.14, ease: [0.2, 0.8, 0.2, 1] } as const;

/** Toast OSD discret déclenché par l'événement `audio:osd` (animations GPU-only). */
export function AudioOsdToast() {
  const lastOsd = useAppStore((s) => s.lastOsd);
  const [visibleSeq, setVisibleSeq] = useState<number | null>(null);

  useEffect(() => {
    if (!lastOsd) return;
    setVisibleSeq(lastOsd.seq);
    const timer = window.setTimeout(() => {
      setVisibleSeq((cur) => (cur === lastOsd.seq ? null : cur));
    }, 2200);
    return () => window.clearTimeout(timer);
  }, [lastOsd]);

  const show = lastOsd !== null && visibleSeq === lastOsd.seq;

  return (
    <div className="pointer-events-none fixed right-4 bottom-11 z-50">
      <AnimatePresence>
        {show && lastOsd && (
          <motion.div
            key={lastOsd.seq}
            initial={{ opacity: 0, y: 8, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.96 }}
            transition={OSD_MOTION}
            role="status"
            aria-live="polite"
            className="flex items-center gap-2.5 rounded-xl border border-(--card-hover-border) bg-(--card-bg-solid) px-3.5 py-2.5 text-xs shadow-2xl"
          >
            {lastOsd.kind === "mic" ? (
              lastOsd.muted ? (
                <MicOff size={15} className="shrink-0 text-rose-400" />
              ) : (
                <Mic size={15} className="shrink-0 text-emerald-400" />
              )
            ) : (
              <Volume2 size={15} className="shrink-0 text-(--accent)" />
            )}
            <div className="min-w-0">
              <div className="font-semibold text-(--text)">
                {lastOsd.kind === "mic"
                  ? lastOsd.muted
                    ? "Micro coupé"
                    : "Micro actif"
                  : "Sortie audio"}
              </div>
              <div className="max-w-[220px] truncate text-[11px] text-(--text-muted)">
                {lastOsd.label}
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export function AudioWidget() {
  const audio = useAppStore((s) => s.audio);
  const loading = useAppStore((s) => s.audioLoading);
  const error = useAppStore((s) => s.audioError);
  const refreshAudio = useAppStore((s) => s.refreshAudio);
  const toggleMic = useAppStore((s) => s.toggleMic);
  const selectAudioOutput = useAppStore((s) => s.selectAudioOutput);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [micBusy, setMicBusy] = useState(false);

  const handleSelect = async (id: string) => {
    setBusyId(id);
    try {
      await selectAudioOutput(id);
    } finally {
      setBusyId(null);
    }
  };

  const handleToggleMic = async () => {
    setMicBusy(true);
    try {
      await toggleMic();
    } finally {
      setMicBusy(false);
    }
  };

  const muted = audio?.micMuted ?? null;

  return (
    <section
      aria-label="Contrôle audio Windows"
      className="aether-card flex h-full flex-col gap-3 p-4"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Volume2 size={15} className="text-(--accent)" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Audio & Micro</h2>
        </div>
        <motion.button
          type="button"
          whileTap={{ scale: 0.96 }}
          onClick={() => void refreshAudio()}
          disabled={loading}
          aria-label="Actualiser les périphériques audio"
          className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] text-(--text-muted) transition-colors hover:border-(--card-hover-border) hover:text-(--text) disabled:opacity-50"
        >
          <RefreshCw size={12} className={loading ? "animate-spin" : ""} />
          Actualiser
        </motion.button>
      </div>

      {/* Bouton Mute Micro */}
      <motion.button
        type="button"
        whileTap={{ scale: 0.98 }}
        onClick={() => void handleToggleMic()}
        disabled={micBusy || muted === null}
        className={`flex cursor-pointer items-center justify-between gap-2 rounded-lg border px-3 py-2 text-left text-xs font-medium transition-colors disabled:opacity-50 ${
          muted
            ? "border-rose-500/45 bg-rose-500/12 text-rose-400"
            : "border-(--card-border) bg-(--pill-bg) text-(--text) hover:border-(--card-hover-border)"
        }`}
      >
        <span className="flex min-w-0 items-center gap-2">
          {muted ? (
            <MicOff size={15} className="shrink-0" />
          ) : (
            <Mic size={15} className="shrink-0 text-emerald-400" />
          )}
          <span className="truncate">{audio?.micName ?? "Aucun microphone détecté"}</span>
        </span>
        <span className="num shrink-0 rounded-full border border-current/30 px-2 py-0.5 text-[10px] font-semibold uppercase">
          {muted === null ? "N/A" : muted ? "Muet" : "Actif"}
        </span>
      </motion.button>

      {/* Sélecteur rapide de sortie audio */}
      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-(--text-muted)">Sortie par défaut</span>
        {audio && audio.devices.length > 0 ? (
          <div className="flex max-h-36 flex-col gap-1 overflow-y-auto pr-0.5">
            {audio.devices.map((dev) => {
              const active = dev.isDefault;
              return (
                <motion.button
                  key={dev.id}
                  type="button"
                  whileTap={{ scale: 0.98 }}
                  disabled={busyId !== null}
                  onClick={() => void handleSelect(dev.id)}
                  className={`flex cursor-pointer items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left text-xs transition-colors ${
                    active
                      ? "border-(--accent)/55 bg-(--accent-soft) font-semibold text-(--text)"
                      : "border-(--card-border) bg-transparent text-(--text-muted) hover:bg-(--pill-bg) hover:text-(--text)"
                  }`}
                >
                  <span className="truncate">{dev.name}</span>
                  {active && <Check size={13} className="shrink-0 text-(--accent)" />}
                </motion.button>
              );
            })}
          </div>
        ) : (
          <p className="text-xs text-(--text-muted)">
            {loading ? "Chargement des sorties..." : "Aucune sortie audio active."}
          </p>
        )}
      </div>

      {error && (
        <p
          role="alert"
          className="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-400"
        >
          {error}
        </p>
      )}
    </section>
  );
}
