import { memo, useId, useState, type ReactNode } from "react";
import { motion } from "motion/react";
import {
  Cpu,
  Eye,
  Gamepad2,
  HardDrive,
  MemoryStick,
  Rocket,
  ShieldCheck,
  Sparkles,
  Timer,
  Wifi,
  Zap,
} from "lucide-react";
import { purgeRam, type PurgeResult, type UiMode } from "../lib/tauri";
import { useAppStore } from "../stores/appStore";
import {
  selectCpu,
  selectDiskIo,
  selectDisks,
  selectGpu,
  selectHealth,
  selectMemory,
  selectNetwork,
  selectSeries,
  useTelemetryStore,
  type Series,
} from "../stores/telemetryStore";

// ── Formatage ────────────────────────────────────────────────────────────────
const GB = 1024 ** 3;
const MB = 1024 ** 2;
const fmtGb = (bytes: number) => `${(bytes / GB).toFixed(1)} Go`;
const fmtPct = (value: number | null | undefined) =>
  value === null || value === undefined ? "—" : `${Math.round(value)}%`;
function fmtRate(bps: number): string {
  if (bps >= MB) return `${(bps / MB).toFixed(1)} Mo/s`;
  if (bps >= 1024) return `${(bps / 1024).toFixed(0)} Ko/s`;
  return `${Math.round(bps)} o/s`;
}
const fmtPing = (ms: number | null | undefined) =>
  ms === null || ms === undefined ? "Hors-ligne" : `${ms} ms`;

function tempTone(temp: number | null): string {
  if (temp === null) return "text-(--text-muted)";
  if (temp < 70) return "text-emerald-400";
  if (temp < 85) return "text-amber-400";
  return "text-rose-400";
}

function scoreColorHex(score: number): string {
  if (score >= 85) return "#34d399";
  if (score >= 60) return "#fbbf24";
  return "#fb7185";
}

function loadColorHex(percent: number): string {
  if (percent >= 88) return "#fb7185";
  if (percent >= 68) return "#fbbf24";
  return "var(--accent)";
}

// Sélecteurs d'historique stables (créés une seule fois).
const cpuSeries = selectSeries("cpu");
const ramSeries = selectSeries("ram");
const gpuSeries = selectSeries("gpu");
const pingSeries = selectSeries("ping");

// ── Primitives SVG animées (GPU-friendly) ────────────────────────────────────
export const RadialGauge = memo(function RadialGauge({
  value,
  size = 76,
  strokeWidth = 6,
  color = "var(--accent)",
  label,
  sublabel,
}: {
  value: number;
  size?: number;
  strokeWidth?: number;
  color?: string;
  label: string;
  sublabel?: string;
}) {
  const clamped = Math.min(100, Math.max(0, Number.isFinite(value) ? value : 0));
  const r = (size - strokeWidth) / 2;
  const circumference = 2 * Math.PI * r;
  const dashOffset = circumference * (1 - clamped / 100);

  return (
    <div className="relative inline-grid shrink-0 place-items-center" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke="var(--card-border)"
          strokeWidth={strokeWidth}
        />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={color}
          strokeWidth={strokeWidth}
          strokeLinecap="round"
          strokeDasharray={circumference}
          strokeDashoffset={dashOffset}
          transform={`rotate(-90 ${size / 2} ${size / 2})`}
          style={{
            transition: "stroke-dashoffset 220ms cubic-bezier(0.2, 0.8, 0.2, 1), stroke 180ms ease",
          }}
        />
      </svg>
      <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center leading-none">
        <span className="num text-base font-bold text-(--text)">{label}</span>
        {sublabel && (
          <span className="mt-0.5 text-[9px] font-semibold tracking-wider text-(--text-muted) uppercase">
            {sublabel}
          </span>
        )}
      </div>
    </div>
  );
});

/** Sparkline SVG avec dégradé sous la courbe ; `null` crée une coupure propre. */
export const Sparkline = memo(function Sparkline({
  series,
  max,
  stroke,
  height = 44,
}: {
  series: Series;
  max?: number;
  stroke: string;
  height?: number;
}) {
  const gradId = useId();
  const W = 160;
  const H = 40;
  const peak = max ?? Math.max(1, ...series.map((v) => v ?? 0)) * 1.2;
  const step = W / Math.max(series.length - 1, 1);

  const segments: { line: string; area: string }[] = [];
  let line = "";
  let firstX: string | null = null;
  let lastX: string | null = null;

  const flush = () => {
    if (line && firstX !== null && lastX !== null) {
      segments.push({
        line,
        area: `${line} L${lastX} ${H} L${firstX} ${H} Z`,
      });
    }
    line = "";
    firstX = null;
    lastX = null;
  };

  series.forEach((v, i) => {
    if (v === null || !Number.isFinite(v)) {
      flush();
      return;
    }
    const x = (i * step).toFixed(1);
    const y = (H - (Math.min(v, peak) / peak) * (H - 4) - 2).toFixed(1);
    if (firstX === null) {
      firstX = x;
      line = `M${x} ${y}`;
    } else {
      line += ` L${x} ${y}`;
    }
    lastX = x;
  });
  flush();

  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="none"
      className="w-full"
      style={{ height }}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={stroke} stopOpacity="0.34" />
          <stop offset="100%" stopColor={stroke} stopOpacity="0.0" />
        </linearGradient>
      </defs>
      {segments.map((seg, idx) => (
        <g key={idx}>
          <path d={seg.area} fill={`url(#${gradId})`} />
          <path
            d={seg.line}
            fill="none"
            stroke={stroke}
            strokeWidth="1.75"
            strokeLinejoin="round"
            vectorEffect="non-scaling-stroke"
          />
        </g>
      ))}
    </svg>
  );
});

function Card({
  title,
  icon,
  badge,
  span = "",
  children,
}: {
  title: string;
  icon?: ReactNode;
  badge?: ReactNode;
  span?: string;
  children: ReactNode;
}) {
  return (
    <section className={`aether-card aether-card-hover flex min-w-0 flex-col gap-2.5 p-4 ${span}`}>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          {icon}
          <h2 className="text-[11px] font-bold tracking-[0.08em] text-(--text-muted) uppercase">
            {title}
          </h2>
        </div>
        {badge}
      </div>
      {children}
    </section>
  );
}

function Row({ label, value, className = "" }: { label: string; value: string; className?: string }) {
  return (
    <div className="flex items-baseline justify-between gap-2 text-xs">
      <span className="text-(--text-muted)">{label}</span>
      <span className={`num font-medium ${className}`}>{value}</span>
    </div>
  );
}

function Bar({ percent, tone = "bg-(--accent)" }: { percent: number; tone?: string }) {
  const ratio = Math.min(Math.max(percent, 0), 100) / 100;
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-full bg-(--pill-bg)">
      <div
        className={`h-full w-full origin-left rounded-full transition-transform duration-150 ${tone}`}
        style={{ transform: `scaleX(${ratio})` }}
      />
    </div>
  );
}

function Pending() {
  return <p className="py-2 text-xs text-(--text-muted)">Mesure en cours…</p>;
}

// ── Hero Banner Accueil (façon bibliothèque Steam, adapté Normal / Gamer) ────
function NormalHeroGauges() {
  const health = useTelemetryStore(selectHealth);
  const score = health?.score ?? 0;
  return (
    <div className="flex items-center gap-4">
      <RadialGauge
        value={score}
        size={88}
        strokeWidth={7}
        color={health ? scoreColorHex(score) : "var(--accent)"}
        label={health ? String(score) : "--"}
        sublabel="/ 100"
      />
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-(--accent)/35 bg-(--accent-soft) px-2 py-0.5 text-[10px] font-semibold tracking-wider text-(--accent) uppercase">
            Mode Normal
          </span>
          <span className="inline-flex items-center gap-1 text-[11px] text-emerald-400">
            <ShieldCheck size={12} aria-hidden="true" />
            Anti-cheat safe · 0 UAC
          </span>
        </div>
        <h1 className="mt-1.5 text-lg font-bold tracking-tight text-(--text)">
          {health ? health.label : "Analyse du système en cours…"}
        </h1>
        <p className="mt-0.5 max-w-xl text-xs text-(--text-muted)">
          {health
            ? health.hint
            : "Télémétrie user-mode active à 1 Hz (0 Hz dès réduction dans la zone de notification)."}
        </p>
      </div>
    </div>
  );
}

function GamerHeroGauges() {
  const cpu = useTelemetryStore(selectCpu);
  const gpu = useTelemetryStore(selectGpu);
  const activeGames = useAppStore((s) => s.activeAutoSwitchGames);
  const cpuPct = cpu ? Math.round(cpu.globalPercent) : 0;
  const gpuPct = gpu?.loadPercent != null ? Math.round(gpu.loadPercent) : 0;

  return (
    <div className="flex items-center gap-4">
      <div className="flex items-center gap-2.5">
        <RadialGauge
          value={cpuPct}
          size={78}
          strokeWidth={6}
          color={loadColorHex(cpuPct)}
          label={cpu ? `${cpuPct}%` : "--"}
          sublabel="CPU"
        />
        <RadialGauge
          value={gpuPct}
          size={78}
          strokeWidth={6}
          color={gpu?.loadPercent != null ? loadColorHex(gpuPct) : "var(--accent)"}
          label={gpu?.loadPercent != null ? `${gpuPct}%` : "--"}
          sublabel={gpu?.temperatureC != null ? `${gpu.temperatureC}°C` : "GPU"}
        />
      </div>
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <span className="rounded-full border border-(--accent)/40 bg-(--accent-soft) px-2 py-0.5 text-[10px] font-semibold tracking-wider text-(--accent) uppercase">
            Mode Gamer
          </span>
          {activeGames.length > 0 ? (
            <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/40 bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-400">
              <Gamepad2 size={11} aria-hidden="true" />
              En jeu : {activeGames.join(", ")}
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 text-[11px] text-(--text-muted)">
              <ShieldCheck size={12} className="text-emerald-400" aria-hidden="true" />
              Prêt pour la session · Overlay sans injection
            </span>
          )}
        </div>
        <h1 className="mt-1.5 text-lg font-bold tracking-tight text-(--text)">
          Tableau de bord Performance
        </h1>
        <p className="mt-0.5 max-w-xl text-xs text-(--text-muted)">
          {gpu?.name
            ? `${gpu.name} · Préparez votre session en 1 clic (Boost Pré-Game, Purge RAM & HUD).`
            : "Préparez votre session en 1 clic : Boost Pré-Game, Purge RAM et Overlay HUD."}
        </p>
      </div>
    </div>
  );
}

export function HomeHero({ mode }: { mode: UiMode }) {
  const boostBusy = useAppStore((s) => s.boostBusy);
  const triggerPregameBoost = useAppStore((s) => s.triggerPregameBoost);
  const lastBoostReport = useAppStore((s) => s.lastBoostReport);
  const hudVisible = useAppStore((s) => s.flags?.hudVisible ?? s.settings.hud.enabled);
  const saveHudConfig = useAppStore((s) => s.saveHudConfig);
  const setActiveTab = useAppStore((s) => s.setActiveTab);

  const [purging, setPurging] = useState(false);
  const [quickPurge, setQuickPurge] = useState<PurgeResult | null>(null);

  const handleQuickPurge = async () => {
    if (purging) return;
    setPurging(true);
    try {
      setQuickPurge(await purgeRam());
    } finally {
      setPurging(false);
    }
  };

  return (
    <section className="aether-card relative overflow-hidden p-4 sm:p-5">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -top-16 -right-12 h-48 w-72 rounded-full opacity-25 blur-3xl"
        style={{ background: "var(--accent)" }}
      />
      <div className="relative flex flex-col justify-between gap-4 lg:flex-row lg:items-center">
        {mode === "gamer" ? <GamerHeroGauges /> : <NormalHeroGauges />}

        {/* Actions primaires bien visibles */}
        <div className="flex flex-wrap items-center gap-2">
          {mode === "gamer" ? (
            <>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                disabled={boostBusy}
                onClick={() => void triggerPregameBoost()}
                className="inline-flex cursor-pointer items-center gap-2 rounded-lg bg-(--accent) px-4 py-2 text-xs font-bold text-(--accent-fg) shadow-sm transition-opacity hover:opacity-92 disabled:opacity-55"
              >
                <Rocket size={14} aria-hidden="true" />
                {boostBusy ? "Boost en cours…" : "Boost Pré-Game"}
              </motion.button>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                disabled={purging}
                onClick={() => void handleQuickPurge()}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-(--card-hover-border) bg-(--pill-bg) px-3 py-2 text-xs font-semibold text-(--text) transition-colors hover:bg-(--pill-active) disabled:opacity-55"
              >
                <Sparkles size={14} className="text-(--accent)" aria-hidden="true" />
                {purging ? "Purge…" : "Purge RAM"}
              </motion.button>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                onClick={() => void saveHudConfig({ enabled: !hudVisible })}
                className={`inline-flex cursor-pointer items-center gap-1.5 rounded-lg border px-3 py-2 text-xs font-semibold transition-colors ${
                  hudVisible
                    ? "border-(--accent) bg-(--accent-soft) text-(--accent)"
                    : "border-(--card-border) bg-(--pill-bg) text-(--text-muted) hover:text-(--text)"
                }`}
              >
                <Eye size={14} aria-hidden="true" />
                HUD {hudVisible ? "ON" : "OFF"}
              </motion.button>
            </>
          ) : (
            <>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                disabled={purging}
                onClick={() => void handleQuickPurge()}
                className="inline-flex cursor-pointer items-center gap-2 rounded-lg bg-(--accent) px-4 py-2 text-xs font-bold text-(--accent-fg) shadow-sm transition-opacity hover:opacity-92 disabled:opacity-55"
              >
                <Sparkles size={14} aria-hidden="true" />
                {purging ? "Allègement…" : "Alléger mon PC"}
              </motion.button>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                onClick={() => setActiveTab("tools")}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2 text-xs font-semibold text-(--text) transition-colors hover:border-(--card-hover-border) hover:bg-(--pill-active)"
              >
                <Timer size={14} className="text-(--accent)" aria-hidden="true" />
                Mode Focus
              </motion.button>
              <motion.button
                type="button"
                whileTap={{ scale: 0.97 }}
                onClick={() => setActiveTab("system")}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2 text-xs font-medium text-(--text-muted) transition-colors hover:text-(--text)"
              >
                <Zap size={14} className="text-(--accent)" aria-hidden="true" />
                %TEMP% & Processus
              </motion.button>
            </>
          )}
        </div>
      </div>

      {/* Feedback discret post-action */}
      {(quickPurge || (mode === "gamer" && lastBoostReport)) && (
        <div className="relative mt-3 flex flex-wrap items-center gap-2 border-t border-(--card-border) pt-2.5 text-[11px]">
          {quickPurge && (
            <span className="num inline-flex items-center gap-1.5 rounded-full border border-emerald-500/35 bg-emerald-500/10 px-2.5 py-0.5 text-emerald-400">
              <Sparkles size={11} aria-hidden="true" />
              {quickPurge.freedMb.toFixed(1)} Mo libérés · {quickPurge.trimmedCount} processus allégés
            </span>
          )}
          {mode === "gamer" && lastBoostReport && (
            <span className="num inline-flex items-center gap-1.5 rounded-full border border-(--accent)/35 bg-(--accent-soft) px-2.5 py-0.5 text-(--accent)">
              <Rocket size={11} aria-hidden="true" />
              Dernier boost : {lastBoostReport.freedMb.toFixed(1)} Mo · {lastBoostReport.closedApps.length} app(s) fermée(s)
            </span>
          )}
        </div>
      )}
    </section>
  );
}

// ── Cartes Télémétrie isolées (sélecteurs granulaires) ──────────────────────
function CpuCard({ detailed }: { detailed: boolean }) {
  const cpu = useTelemetryStore(selectCpu);
  const series = useTelemetryStore(cpuSeries);
  const pct = cpu ? Math.round(cpu.globalPercent) : 0;

  return (
    <Card
      title="Processeur"
      icon={<Cpu size={14} className="text-(--accent)" aria-hidden="true" />}
      badge={
        cpu && (
          <span className="num text-[10px] text-(--text-muted)">
            {cpu.perCore.length} cœurs
          </span>
        )
      }
      span={detailed ? "col-span-2" : ""}
    >
      {cpu ? (
        <>
          <div className="flex items-center justify-between gap-3">
            <div>
              <p className="num text-2xl font-bold text-(--text)">{fmtPct(cpu.globalPercent)}</p>
              <p className="text-[11px] text-(--text-muted)">Charge globale</p>
            </div>
            <div className="w-2/3 max-w-[220px]">
              <Sparkline series={series} max={100} stroke="#38bdf8" height={38} />
            </div>
          </div>
          {detailed ? (
            <div className="flex h-8 items-end gap-0.5 pt-1" aria-label="Charge par cœur">
              {cpu.perCore.map((load, i) => (
                <div
                  key={i}
                  className="flex h-full flex-1 items-end overflow-hidden rounded-xs bg-(--pill-bg)"
                >
                  <div
                    title={`Cœur ${i + 1} : ${Math.round(load)}%`}
                    className="h-full w-full origin-bottom bg-(--accent) transition-transform duration-150"
                    style={{ transform: `scaleY(${Math.min(Math.max(load, 2), 100) / 100})` }}
                  />
                </div>
              ))}
            </div>
          ) : (
            <Bar percent={pct} />
          )}
        </>
      ) : (
        <Pending />
      )}
    </Card>
  );
}

function GpuCard() {
  const gpu = useTelemetryStore(selectGpu);
  const series = useTelemetryStore(gpuSeries);

  if (gpu === null) {
    return (
      <Card title="GPU" icon={<Zap size={14} className="text-(--accent)" aria-hidden="true" />}>
        <p className="text-xs text-(--text-muted)">Aucun GPU matériel détecté.</p>
      </Card>
    );
  }

  return (
    <Card
      title="GPU"
      icon={<Zap size={14} className="text-(--accent)" aria-hidden="true" />}
      badge={
        gpu && (
          <span className={`num text-xs font-bold ${tempTone(gpu.temperatureC)}`}>
            {gpu.temperatureC === null ? "— °C" : `${gpu.temperatureC}°C`}
          </span>
        )
      }
    >
      {gpu ? (
        <>
          <p className="truncate text-[11px] font-medium text-(--text-muted)" title={gpu.name}>
            {gpu.name}
          </p>
          <div className="flex items-center justify-between gap-2">
            <p className="num text-2xl font-bold text-(--text)">{fmtPct(gpu.loadPercent)}</p>
            {gpu.source === "nvml" && (
              <div className="w-3/5">
                <Sparkline series={series} max={100} stroke="#4ade80" height={34} />
              </div>
            )}
          </div>
          <Row
            label="VRAM"
            value={
              gpu.vramUsedBytes === null
                ? `— / ${fmtGb(gpu.vramTotalBytes)}`
                : `${fmtGb(gpu.vramUsedBytes)} / ${fmtGb(gpu.vramTotalBytes)}`
            }
          />
          {gpu.source === "nvml" ? (
            <div className="flex items-center justify-between text-[11px] text-(--text-muted)">
              <span>Ventilo : <strong className="num text-(--text)">{fmtPct(gpu.fanPercent)}</strong></span>
              <span className="num">{gpu.clockMhz === null ? "—" : `${gpu.clockMhz} MHz`}</span>
            </div>
          ) : (
            <p className="text-[10px] text-(--text-muted)">
              Mode DXGI : température & charge limitées par le pilote.
            </p>
          )}
        </>
      ) : (
        <Pending />
      )}
    </Card>
  );
}

function RamCard() {
  const mem = useTelemetryStore(selectMemory);
  const series = useTelemetryStore(ramSeries);

  return (
    <Card
      title="Mémoire RAM"
      icon={<MemoryStick size={14} className="text-(--accent)" aria-hidden="true" />}
      badge={
        mem && (
          <span className="num text-[11px] text-(--text-muted)">
            {fmtGb(mem.totalBytes)}
          </span>
        )
      }
    >
      {mem ? (
        <>
          <div className="flex items-center justify-between gap-2">
            <p className="num text-2xl font-bold text-(--text)">{fmtPct(mem.usedPercent)}</p>
            <div className="w-3/5">
              <Sparkline series={series} max={100} stroke="#a78bfa" height={34} />
            </div>
          </div>
          <Bar percent={mem.usedPercent} tone="bg-violet-400" />
          <Row label="Utilisée" value={`${fmtGb(mem.usedBytes)} / ${fmtGb(mem.totalBytes)}`} />
          <Row
            label="Libre · Cache"
            value={`${fmtGb(mem.availableBytes)} · ${mem.cachedBytes === null ? "—" : fmtGb(mem.cachedBytes)}`}
          />
        </>
      ) : (
        <Pending />
      )}
    </Card>
  );
}

function DiskCard() {
  const disks = useTelemetryStore(selectDisks);
  const io = useTelemetryStore(selectDiskIo);

  return (
    <Card
      title="Stockage"
      icon={<HardDrive size={14} className="text-(--accent)" aria-hidden="true" />}
      badge={
        io && (
          <span className="num text-[10px] text-(--text-muted)">
            R {fmtRate(io.readBps)}
          </span>
        )
      }
    >
      {disks && io ? (
        <>
          <div className="flex flex-col gap-2">
            {disks.slice(0, 3).map((d) => {
              const used = d.totalBytes > 0 ? ((d.totalBytes - d.freeBytes) / d.totalBytes) * 100 : 0;
              return (
                <div key={d.mount} className="flex flex-col gap-1">
                  <Row label={d.mount} value={`${fmtGb(d.freeBytes)} libres`} />
                  <Bar percent={used} tone={used > 90 ? "bg-rose-500" : "bg-(--accent)"} />
                </div>
              );
            })}
          </div>
          <div className="mt-auto border-t border-(--card-border) pt-1.5">
            <Row label="Écriture I/O" value={fmtRate(io.writeBps)} />
          </div>
        </>
      ) : (
        <Pending />
      )}
    </Card>
  );
}

function NetworkCard() {
  const net = useTelemetryStore(selectNetwork);
  const series = useTelemetryStore(pingSeries);

  return (
    <Card
      title="Réseau & Ping"
      icon={<Wifi size={14} className="text-(--accent)" aria-hidden="true" />}
      badge={
        net && (
          <span
            className={`num rounded-full px-2 py-0.5 text-[10px] font-semibold ${
              net.pingMs === null
                ? "bg-rose-500/15 text-rose-400"
                : net.pingMs >= 100
                  ? "bg-rose-500/15 text-rose-400"
                  : net.pingMs >= 55
                    ? "bg-amber-500/15 text-amber-400"
                    : "bg-emerald-500/15 text-emerald-400"
            }`}
          >
            {fmtPing(net.pingMs)}
          </span>
        )
      }
    >
      {net ? (
        <>
          <Sparkline series={series} stroke="#fbbf24" height={38} />
          <Row label="↓ Réception" value={fmtRate(net.rxBps)} />
          <Row label="↑ Envoi" value={fmtRate(net.txBps)} />
        </>
      ) : (
        <Pending />
      )}
    </Card>
  );
}

/** Grille télémétrie Bento équilibrée (820×560 -> plein écran). */
export function BentoTelemetry({ mode }: { mode: UiMode }) {
  return (
    <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2 xl:grid-cols-4">
      <CpuCard detailed={mode === "gamer"} />
      <GpuCard />
      <RamCard />
      <NetworkCard />
      <DiskCard />
    </div>
  );
}
