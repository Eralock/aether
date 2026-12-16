import { memo } from "react";
import {
  Activity,
  Cpu,
  Eye,
  Gamepad2,
  MemoryStick,
  Mic,
  MicOff,
  Thermometer,
  Wifi,
} from "lucide-react";
import { useAppStore } from "../stores/appStore";
import {
  selectCpu,
  selectGpu,
  selectMemory,
  selectNetwork,
  useTelemetryStore,
} from "../stores/telemetryStore";

const GB = 1024 ** 3;

function metricColor(val: number | null | undefined, warn: number, hot: number): string {
  if (val == null) return "text-(--text-muted)";
  if (val >= hot) return "text-rose-400";
  if (val >= warn) return "text-amber-400";
  return "text-(--text)";
}

const CpuPill = memo(function CpuPill() {
  const cpu = useTelemetryStore(selectCpu);
  const pct = cpu ? Math.round(cpu.globalPercent) : null;
  return (
    <span className="inline-flex items-center gap-1.5" title="Charge processeur">
      <Cpu size={12} className="text-(--accent)" aria-hidden="true" />
      <span className="text-(--text-muted)">CPU</span>
      <span className={`num font-semibold ${metricColor(pct, 75, 90)}`}>
        {pct != null ? `${pct}%` : "--"}
      </span>
    </span>
  );
});

const GpuPill = memo(function GpuPill() {
  const gpu = useTelemetryStore(selectGpu);
  const temp = gpu?.temperatureC ?? null;
  const load = gpu?.loadPercent != null ? Math.round(gpu.loadPercent) : null;
  return (
    <span className="inline-flex items-center gap-1.5" title={gpu?.name ?? "Carte graphique"}>
      <Thermometer size={12} className="text-(--accent)" aria-hidden="true" />
      <span className="text-(--text-muted)">GPU</span>
      <span className={`num font-semibold ${metricColor(temp, 72, 85)}`}>
        {temp != null ? `${temp}°C` : load != null ? `${load}%` : "--"}
      </span>
      {temp != null && load != null && (
        <span className="num hidden text-(--text-muted) lg:inline">{load}%</span>
      )}
    </span>
  );
});

const RamPill = memo(function RamPill() {
  const mem = useTelemetryStore(selectMemory);
  const pct = mem ? Math.round(mem.usedPercent) : null;
  return (
    <span className="inline-flex items-center gap-1.5" title="Mémoire vive utilisée">
      <MemoryStick size={12} className="text-(--accent)" aria-hidden="true" />
      <span className="text-(--text-muted)">RAM</span>
      <span className={`num font-semibold ${metricColor(pct, 75, 88)}`}>
        {mem ? `${(mem.usedBytes / GB).toFixed(1)}/${(mem.totalBytes / GB).toFixed(0)} Go` : "--"}
      </span>
    </span>
  );
});

const PingPill = memo(function PingPill() {
  const net = useTelemetryStore(selectNetwork);
  const ms = net?.pingMs ?? null;
  return (
    <span className="inline-flex items-center gap-1.5" title="Latence réseau">
      <Wifi size={12} className="text-(--accent)" aria-hidden="true" />
      <span className="text-(--text-muted)">Ping</span>
      <span
        className={`num font-semibold ${
          ms == null
            ? "text-(--text-muted)"
            : ms >= 100
              ? "text-rose-400"
              : ms >= 55
                ? "text-amber-400"
                : "text-emerald-400"
        }`}
      >
        {ms != null ? `${ms} ms` : "Offline"}
      </span>
    </span>
  );
});

/** Barre de statut basse compacte façon client Steam — 1 ligne temps réel isolée. */
export function StatusBar() {
  const activeGames = useAppStore((s) => s.activeAutoSwitchGames);
  const configuredGamesCount = useAppStore((s) => s.settings.gamer.autoSwitchGames.length);
  const audio = useAppStore((s) => s.audio);
  const toggleMic = useAppStore((s) => s.toggleMic);
  const hudVisible = useAppStore((s) => s.flags?.hudVisible ?? s.settings.hud.enabled);
  const saveHudConfig = useAppStore((s) => s.saveHudConfig);
  const setActiveTab = useAppStore((s) => s.setActiveTab);

  const micMuted = audio?.micMuted ?? null;

  return (
    <footer
      aria-label="Barre de statut temps réel"
      className="flex h-8 shrink-0 items-center justify-between gap-3 border-t border-(--chrome-border) bg-(--chrome-bg) px-3.5 text-[11px]"
    >
      {/* Gauche : métriques live 1 Hz (chaque pilule est isolée) */}
      <div className="flex min-w-0 items-center gap-3 overflow-hidden">
        <span className="inline-flex items-center gap-1.5 text-(--accent)">
          <Activity size={12} aria-hidden="true" />
          <span className="hidden font-semibold tracking-wider uppercase sm:inline">Live</span>
        </span>
        <span className="h-3 w-px bg-(--chrome-border)" aria-hidden="true" />
        <CpuPill />
        <span className="h-3 w-px bg-(--chrome-border)" aria-hidden="true" />
        <GpuPill />
        <span className="h-3 w-px bg-(--chrome-border)" aria-hidden="true" />
        <RamPill />
        <span className="h-3 w-px bg-(--chrome-border)" aria-hidden="true" />
        <PingPill />
      </div>

      {/* Droite : Auto-Switch, Audio rapide, HUD */}
      <div className="flex shrink-0 items-center gap-2.5">
        <button
          type="button"
          onClick={() => setActiveTab("gamer")}
          className={`hidden items-center gap-1.5 rounded px-1.5 py-0.5 transition-colors hover:bg-(--pill-bg) md:inline-flex ${
            activeGames.length > 0 ? "text-emerald-400" : "text-(--text-muted)"
          }`}
          title="Auto-Switch Jeux"
        >
          <Gamepad2 size={12} aria-hidden="true" />
          <span className="max-w-36 truncate">
            {activeGames.length > 0
              ? `En jeu : ${activeGames[0]}`
              : configuredGamesCount > 0
                ? `Auto-Switch (${configuredGamesCount})`
                : "Auto-Switch OFF"}
          </span>
        </button>

        <span className="hidden h-3 w-px bg-(--chrome-border) md:inline-block" aria-hidden="true" />

        <button
          type="button"
          onClick={() => void toggleMic()}
          disabled={micMuted === null}
          title={audio?.defaultOutputName ? `Sortie : ${audio.defaultOutputName}` : "Audio Windows"}
          className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-(--pill-bg) disabled:opacity-50 ${
            micMuted ? "text-rose-400" : "text-(--text-muted) hover:text-(--text)"
          }`}
        >
          {micMuted ? <MicOff size={12} aria-hidden="true" /> : <Mic size={12} aria-hidden="true" />}
          <span className="hidden sm:inline">
            {micMuted === null ? "Micro N/A" : micMuted ? "Micro muet" : "Micro actif"}
          </span>
        </button>

        <span className="h-3 w-px bg-(--chrome-border)" aria-hidden="true" />

        <button
          type="button"
          onClick={() => void saveHudConfig({ enabled: !hudVisible })}
          title="Afficher / masquer l'overlay HUD"
          className={`inline-flex items-center gap-1.5 rounded px-2 py-0.5 font-medium transition-colors ${
            hudVisible
              ? "bg-(--accent-soft) text-(--accent)"
              : "text-(--text-muted) hover:bg-(--pill-bg) hover:text-(--text)"
          }`}
        >
          <Eye size={12} aria-hidden="true" />
          <span>HUD {hudVisible ? "ON" : "OFF"}</span>
        </button>
      </div>
    </footer>
  );
}
