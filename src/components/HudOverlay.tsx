import { useEffect, useId, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DEFAULT_THEME_ID, getThemeMeta, type HudThemePalette, type ThemeId } from "../lib/themes";

type HudMetric = "cpu" | "gpu" | "ram" | "net" | "ping" | "clock";
type HudLayout = "bar" | "panel" | "compact";
type HudAnchor =
  | "top-center"
  | "top-left"
  | "top-right"
  | "bottom-center"
  | "bottom-left"
  | "bottom-right";

interface HudConfigPayload {
  enabled: boolean;
  layout?: HudLayout;
  anchor?: HudAnchor;
  x: number;
  y: number;
  opacity: number;
  scale?: number;
  themeId?: ThemeId;
  metrics: HudMetric[];
}

interface TelemetryTickPayload {
  timestampMs?: number;
  cpu: { globalPercent: number };
  memory: { usedBytes: number; totalBytes: number; usedPercent: number };
  network: { rxBps: number; txBps: number; pingMs: number | null };
  gpu: {
    name?: string;
    loadPercent: number | null;
    temperatureC: number | null;
    vramUsedBytes?: number | null;
    vramTotalBytes?: number;
  } | null;
}

const DEFAULT_HUD: HudConfigPayload = {
  enabled: true,
  layout: "bar",
  anchor: "top-center",
  x: 16,
  y: 16,
  opacity: 0.9,
  scale: 1.0,
  themeId: DEFAULT_THEME_ID,
  metrics: ["cpu", "gpu", "ram", "net", "ping", "clock"],
};

const HISTORY_LEN = 30;
const GB = 1024 ** 3;
const MB = 1024 ** 2;

function pushSeries(prev: (number | null)[], nextVal: number | null): (number | null)[] {
  const arr = prev.length >= HISTORY_LEN ? prev.slice(1) : prev.slice();
  arr.push(nextVal);
  return arr;
}

function loadColor(percent: number | null | undefined, accent: string, muted: string): string {
  if (percent == null) return muted;
  if (percent >= 88) return "#fb7185";
  if (percent >= 68) return "#fbbf24";
  return accent;
}

function tempColor(temp: number | null | undefined, muted: string): string {
  if (temp == null) return muted;
  if (temp >= 85) return "#fb7185";
  if (temp >= 72) return "#fbbf24";
  return "#34d399";
}

function pingColor(ms: number | null | undefined, muted: string): string {
  if (ms == null) return muted;
  if (ms >= 100) return "#fb7185";
  if (ms >= 55) return "#fbbf24";
  return "#34d399";
}

function fmtRateCompact(bps: number): string {
  if (bps >= MB) return `${(bps / MB).toFixed(1)}M`;
  if (bps >= 1024) return `${Math.round(bps / 1024)}K`;
  return `${Math.round(bps)}B`;
}

function fmtClock(ms?: number): string {
  const d = ms ? new Date(ms) : new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function MiniSpark({
  series,
  color,
  max,
  width,
  height,
}: {
  series: (number | null)[];
  color: string;
  max?: number;
  width: number;
  height: number;
}) {
  const gradId = useId();
  const peak = max ?? Math.max(10, ...series.map((v) => v ?? 0)) * 1.25;
  const step = width / Math.max(series.length - 1, 1);

  let line = "";
  let firstX: string | null = null;
  let lastX: string | null = null;
  const segs: { line: string; area: string }[] = [];

  const flush = () => {
    if (line && firstX !== null && lastX !== null) {
      segs.push({ line, area: `${line} L${lastX} ${height} L${firstX} ${height} Z` });
    }
    line = "";
    firstX = null;
    lastX = null;
  };

  series.forEach((v, i) => {
    if (v == null || !Number.isFinite(v)) {
      flush();
      return;
    }
    const x = (i * step).toFixed(1);
    const y = (height - (Math.min(v, peak) / peak) * (height - 2) - 1).toFixed(1);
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
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.35" />
          <stop offset="100%" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      {segs.map((seg, idx) => (
        <g key={idx}>
          <path d={seg.area} fill={`url(#${gradId})`} />
          <path d={seg.line} fill="none" stroke={color} strokeWidth="1.5" strokeLinejoin="round" />
        </g>
      ))}
    </svg>
  );
}

function MeterBar({ ratio, color, track, height }: { ratio: number; color: string; track: string; height: number }) {
  const clamped = Math.min(1, Math.max(0, ratio));
  return (
    <div
      style={{
        width: "100%",
        height: `${height}px`,
        borderRadius: "9999px",
        backgroundColor: track,
        overflow: "hidden",
      }}
    >
      <div
        style={{
          width: "100%",
          height: "100%",
          transformOrigin: "left center",
          transform: `scaleX(${clamped})`,
          backgroundColor: color,
          transition: "transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1)",
        }}
      />
    </div>
  );
}

export function HudOverlay() {
  const [config, setConfig] = useState<HudConfigPayload>(DEFAULT_HUD);
  const [tick, setTick] = useState<TelemetryTickPayload | null>(null);
  const [history, setHistory] = useState<{
    cpu: (number | null)[];
    gpu: (number | null)[];
    ping: (number | null)[];
  }>(() => ({
    cpu: Array<number | null>(HISTORY_LEN).fill(null),
    gpu: Array<number | null>(HISTORY_LEN).fill(null),
    ping: Array<number | null>(HISTORY_LEN).fill(null),
  }));

  useEffect(() => {
    let active = true;
    const unlisteners: (() => void)[] = [];

    void invoke<HudConfigPayload>("get_hud_config")
      .then((loaded) => {
        if (active) setConfig(loaded);
      })
      .catch((err) => {
        console.error("[aether-hud] get_hud_config échoué :", err);
      });

    void listen<HudConfigPayload>("hud:config", (event) => {
      if (active) setConfig(event.payload);
    }).then((fn) => {
      if (active) unlisteners.push(fn);
      else fn();
    });

    void listen<TelemetryTickPayload>("telemetry:tick", (event) => {
      if (active && !document.hidden) {
        const snap = event.payload;
        setTick(snap);
        setHistory((prev) => ({
          cpu: pushSeries(prev.cpu, snap.cpu.globalPercent),
          gpu: pushSeries(prev.gpu, snap.gpu?.loadPercent ?? null),
          ping: pushSeries(prev.ping, snap.network.pingMs),
        }));
      }
    }).then((fn) => {
      if (active) unlisteners.push(fn);
      else fn();
    });

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, []);

  const opacity = Math.min(1, Math.max(0.25, Number.isFinite(config.opacity) ? config.opacity : 0.9));
  const scale = Math.min(1.25, Math.max(0.85, Number.isFinite(config.scale ?? 1) ? (config.scale ?? 1) : 1));
  const layout: HudLayout = config.layout ?? "bar";
  const metrics = config.metrics.length > 0 ? config.metrics : DEFAULT_HUD.metrics;
  const has = (m: HudMetric) => metrics.includes(m);
  const palette: HudThemePalette = getThemeMeta(config.themeId ?? DEFAULT_THEME_ID).hud;

  const s = (px: number) => Math.round(px * scale * 10) / 10;

  const cpuPct = tick ? Math.round(tick.cpu.globalPercent) : null;
  const gpuPct = tick?.gpu?.loadPercent != null ? Math.round(tick.gpu.loadPercent) : null;
  const gpuTemp = tick?.gpu?.temperatureC ?? null;
  const vramUsedGb =
    tick?.gpu?.vramUsedBytes != null ? (tick.gpu.vramUsedBytes / GB).toFixed(1) : null;
  const vramTotalGb =
    tick?.gpu?.vramTotalBytes != null && tick.gpu.vramTotalBytes > 0
      ? (tick.gpu.vramTotalBytes / GB).toFixed(0)
      : null;
  const ramPct = tick ? Math.round(tick.memory.usedPercent) : null;
  const ramUsedGb = tick ? (tick.memory.usedBytes / GB).toFixed(1) : null;
  const ramTotalGb = tick ? (tick.memory.totalBytes / GB).toFixed(0) : null;
  const rx = tick ? fmtRateCompact(tick.network.rxBps) : "--";
  const tx = tick ? fmtRateCompact(tick.network.txBps) : "--";
  const pingMs = tick?.network.pingMs ?? null;
  const clockStr = fmtClock(tick?.timestampMs);

  const baseStyle: React.CSSProperties = {
    fontFamily: '"Cascadia Mono", Consolas, ui-monospace, monospace',
    fontVariantNumeric: "tabular-nums",
    color: palette.text,
    pointerEvents: "none",
    userSelect: "none",
    boxSizing: "border-box",
  };

  // ── 1. MODE BAR (Bandeau Complet Haut/Bas façon Steam Performance Bar) ─────
  if (layout === "bar") {
    const anchor = config.anchor ?? "top-center";
    const justifyContent = anchor.endsWith("left")
      ? "flex-start"
      : anchor.endsWith("right")
        ? "flex-end"
        : "center";
    const dividerStyle: React.CSSProperties = {
      width: "1px",
      height: `${s(16)}px`,
      backgroundColor: palette.divider,
      flexShrink: 0,
    };
    const labelStyle: React.CSSProperties = {
      fontSize: `${s(9.5)}px`,
      color: palette.muted,
      letterSpacing: "0.06em",
      fontWeight: 600,
    };
    const valStyle: React.CSSProperties = {
      fontSize: `${s(12)}px`,
      fontWeight: 700,
      whiteSpace: "nowrap",
    };

    const segments: React.ReactNode[] = [];
    if (has("cpu")) {
      segments.push(
        <div key="cpu" style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
          <span style={labelStyle}>CPU</span>
          <span style={{ ...valStyle, color: loadColor(cpuPct, palette.accent, palette.muted) }}>
            {cpuPct != null ? `${cpuPct}%` : "--"}
          </span>
        </div>,
      );
    }
    if (has("gpu")) {
      segments.push(
        <div key="gpu" style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
          <span style={labelStyle}>GPU</span>
          <span style={{ ...valStyle, color: loadColor(gpuPct, palette.accent, palette.muted) }}>
            {gpuPct != null ? `${gpuPct}%` : "--"}
          </span>
          {gpuTemp != null && (
            <span style={{ ...valStyle, color: tempColor(gpuTemp, palette.muted) }}>
              {gpuTemp}°C
            </span>
          )}
          {vramUsedGb && vramTotalGb && (
            <span style={{ fontSize: `${s(10)}px`, color: palette.muted, whiteSpace: "nowrap" }}>
              {vramUsedGb}/{vramTotalGb}G
            </span>
          )}
        </div>,
      );
    }
    if (has("ram")) {
      segments.push(
        <div key="ram" style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
          <span style={labelStyle}>RAM</span>
          <span style={{ ...valStyle, color: loadColor(ramPct, palette.accent, palette.muted) }}>
            {ramUsedGb && ramTotalGb ? `${ramUsedGb}/${ramTotalGb}G` : "--"}
          </span>
        </div>,
      );
    }
    if (has("net")) {
      segments.push(
        <div key="net" style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
          <span style={labelStyle}>NET</span>
          <span style={{ fontSize: `${s(11)}px`, fontWeight: 600, color: palette.text, whiteSpace: "nowrap" }}>
            ↓{rx} ↑{tx}
          </span>
        </div>,
      );
    }
    if (has("ping")) {
      segments.push(
        <div key="ping" style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
          <span style={labelStyle}>PING</span>
          <span style={{ ...valStyle, color: pingColor(pingMs, palette.muted) }}>
            {pingMs != null ? `${pingMs}ms` : "--"}
          </span>
        </div>,
      );
    }
    if (has("clock")) {
      segments.push(
        <div key="clock" style={{ display: "flex", alignItems: "center", gap: `${s(4)}px` }}>
          <span style={{ ...valStyle, color: palette.text }}>{clockStr}</span>
        </div>,
      );
    }

    return (
      <div
        style={{
          ...baseStyle,
          width: "100%",
          height: "100%",
          display: "flex",
          alignItems: "center",
          justifyContent,
        }}
      >
        <div
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: `${s(11)}px`,
            padding: `${s(7)}px ${s(14)}px`,
            borderRadius: `${s(10)}px`,
            backgroundColor: `rgba(${palette.bgRgb}, ${opacity.toFixed(2)})`,
            border: `1px solid ${palette.border}`,
            maxWidth: "100%",
            overflow: "hidden",
          }}
        >
          {/* Indicateur Aether */}
          <div style={{ display: "flex", alignItems: "center", gap: `${s(6)}px`, flexShrink: 0 }}>
            <span
              style={{
                width: `${s(6)}px`,
                height: `${s(6)}px`,
                borderRadius: "9999px",
                backgroundColor: tick ? palette.accent : palette.muted,
              }}
            />
            <span
              style={{
                fontSize: `${s(9.5)}px`,
                fontWeight: 700,
                letterSpacing: "0.12em",
                color: palette.accent,
              }}
            >
              AETHER
            </span>
          </div>

          {segments.map((seg, idx) => (
            <div key={idx} style={{ display: "flex", alignItems: "center", gap: `${s(11)}px` }}>
              <span style={dividerStyle} />
              {seg}
            </div>
          ))}
        </div>
      </div>
    );
  }

  // ── 2. MODE PANEL (HUD Complet Détaillé avec sparklines & barres) ──────────
  if (layout === "panel") {
    const sparkW = Math.round(s(92));
    const sparkH = Math.round(s(24));

    return (
      <div
        style={{
          ...baseStyle,
          width: "100%",
          height: "100%",
          display: "flex",
          flexDirection: "column",
          justifyContent: "space-between",
          gap: `${s(8)}px`,
          padding: `${s(11)}px ${s(13)}px`,
          borderRadius: `${s(12)}px`,
          backgroundColor: `rgba(${palette.bgRgb}, ${opacity.toFixed(2)})`,
          border: `1px solid ${palette.border}`,
        }}
      >
        {/* Header */}
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            borderBottom: `1px solid ${palette.divider}`,
            paddingBottom: `${s(6)}px`,
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: `${s(6)}px` }}>
            <span
              style={{
                width: `${s(6)}px`,
                height: `${s(6)}px`,
                borderRadius: "9999px",
                backgroundColor: tick ? palette.accent : palette.muted,
              }}
            />
            <span
              style={{
                fontSize: `${s(10)}px`,
                fontWeight: 700,
                letterSpacing: "0.12em",
                color: palette.accent,
              }}
            >
              AETHER HUD
            </span>
          </div>
          {has("clock") && (
            <span style={{ fontSize: `${s(10.5)}px`, fontWeight: 600, color: palette.muted }}>
              {clockStr}
            </span>
          )}
        </div>

        {/* CPU + Sparkline */}
        {has("cpu") && (
          <div style={{ display: "flex", flexDirection: "column", gap: `${s(4)}px` }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: `${s(8)}px` }}>
              <div>
                <div style={{ fontSize: `${s(9.5)}px`, color: palette.muted }}>PROCESSEUR</div>
                <div
                  style={{
                    fontSize: `${s(16)}px`,
                    fontWeight: 700,
                    color: loadColor(cpuPct, palette.accent, palette.muted),
                  }}
                >
                  {cpuPct != null ? `${cpuPct}%` : "--"}
                </div>
              </div>
              <MiniSpark series={history.cpu} max={100} color={palette.accent} width={sparkW} height={sparkH} />
            </div>
            <MeterBar
              ratio={(cpuPct ?? 0) / 100}
              color={loadColor(cpuPct, palette.accent, palette.muted)}
              track={palette.track}
              height={s(4)}
            />
          </div>
        )}

        {/* GPU + Température + VRAM + Sparkline */}
        {has("gpu") && (
          <div style={{ display: "flex", flexDirection: "column", gap: `${s(4)}px` }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: `${s(8)}px` }}>
              <div>
                <div style={{ fontSize: `${s(9.5)}px`, color: palette.muted }}>
                  GPU {vramUsedGb && vramTotalGb ? `· ${vramUsedGb}/${vramTotalGb} Go` : ""}
                </div>
                <div style={{ display: "flex", alignItems: "baseline", gap: `${s(8)}px` }}>
                  <span
                    style={{
                      fontSize: `${s(16)}px`,
                      fontWeight: 700,
                      color: loadColor(gpuPct, "#4ade80", palette.muted),
                    }}
                  >
                    {gpuPct != null ? `${gpuPct}%` : "--"}
                  </span>
                  <span
                    style={{
                      fontSize: `${s(12.5)}px`,
                      fontWeight: 700,
                      color: tempColor(gpuTemp, palette.muted),
                    }}
                  >
                    {gpuTemp != null ? `${gpuTemp}°C` : "—"}
                  </span>
                </div>
              </div>
              <MiniSpark series={history.gpu} max={100} color="#4ade80" width={sparkW} height={sparkH} />
            </div>
            <MeterBar
              ratio={(gpuPct ?? 0) / 100}
              color={tempColor(gpuTemp, palette.accent)}
              track={palette.track}
              height={s(4)}
            />
          </div>
        )}

        {/* RAM */}
        {has("ram") && (
          <div style={{ display: "flex", flexDirection: "column", gap: `${s(4)}px` }}>
            <div style={{ display: "flex", alignItems: "baseline", justifyContent: "space-between" }}>
              <span style={{ fontSize: `${s(10)}px`, color: palette.muted }}>RAM</span>
              <span style={{ fontSize: `${s(11.5)}px`, fontWeight: 700, color: palette.text }}>
                {ramUsedGb && ramTotalGb ? `${ramUsedGb} / ${ramTotalGb} Go` : "--"}{" "}
                <span style={{ color: loadColor(ramPct, "#a78bfa", palette.muted) }}>
                  ({ramPct != null ? `${ramPct}%` : "--"})
                </span>
              </span>
            </div>
            <MeterBar
              ratio={(ramPct ?? 0) / 100}
              color="#a78bfa"
              track={palette.track}
              height={s(4)}
            />
          </div>
        )}

        {/* Réseau & Ping + Sparkline */}
        {(has("net") || has("ping")) && (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: `${s(8)}px`,
              borderTop: `1px solid ${palette.divider}`,
              paddingTop: `${s(6)}px`,
            }}
          >
            <div style={{ display: "flex", flexDirection: "column", gap: `${s(2)}px` }}>
              {has("ping") && (
                <div style={{ fontSize: `${s(13)}px`, fontWeight: 700, color: pingColor(pingMs, palette.muted) }}>
                  {pingMs != null ? `${pingMs} ms` : "Offline"}
                </div>
              )}
              {has("net") && (
                <div style={{ fontSize: `${s(10)}px`, color: palette.muted }}>
                  ↓ {rx}/s · ↑ {tx}/s
                </div>
              )}
            </div>
            {has("ping") && (
              <MiniSpark series={history.ping} color="#fbbf24" width={sparkW} height={sparkH} />
            )}
          </div>
        )}
      </div>
    );
  }

  // ── 3. MODE COMPACT (Mini-HUD Coin discret) ────────────────────────────────
  const compactItems: { key: HudMetric; label: string; value: string; sub?: string; color: string }[] = [];
  if (has("cpu")) {
    compactItems.push({
      key: "cpu",
      label: "CPU",
      value: cpuPct != null ? `${cpuPct}%` : "--",
      color: loadColor(cpuPct, palette.accent, palette.muted),
    });
  }
  if (has("gpu")) {
    compactItems.push({
      key: "gpu",
      label: "GPU",
      value: gpuPct != null ? `${gpuPct}%` : "--",
      sub: gpuTemp != null ? `${gpuTemp}°` : undefined,
      color: loadColor(gpuPct, palette.accent, palette.muted),
    });
  }
  if (has("ram")) {
    compactItems.push({
      key: "ram",
      label: "RAM",
      value: ramPct != null ? `${ramPct}%` : "--",
      color: loadColor(ramPct, "#a78bfa", palette.muted),
    });
  }
  if (has("ping")) {
    compactItems.push({
      key: "ping",
      label: "PING",
      value: pingMs != null ? `${pingMs}ms` : "--",
      color: pingColor(pingMs, palette.muted),
    });
  }
  if (has("net")) {
    compactItems.push({
      key: "net",
      label: "NET",
      value: `↓${rx}`,
      color: palette.text,
    });
  }
  if (has("clock")) {
    compactItems.push({
      key: "clock",
      label: "HEURE",
      value: clockStr,
      color: palette.text,
    });
  }

  return (
    <div
      style={{
        ...baseStyle,
        width: "100%",
        height: "100%",
        display: "flex",
        flexDirection: "column",
        justifyContent: "space-between",
        gap: `${s(6)}px`,
        padding: `${s(9)}px ${s(11)}px`,
        borderRadius: `${s(10)}px`,
        backgroundColor: `rgba(${palette.bgRgb}, ${opacity.toFixed(2)})`,
        border: `1px solid ${palette.border}`,
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          fontSize: `${s(9)}px`,
          letterSpacing: "0.1em",
          color: palette.accent,
          fontWeight: 700,
        }}
      >
        <span>AETHER HUD</span>
        <span
          style={{
            width: `${s(6)}px`,
            height: `${s(6)}px`,
            borderRadius: "9999px",
            backgroundColor: tick ? palette.accent : palette.muted,
          }}
        />
      </div>

      <div
        style={{
          display: "grid",
          gridTemplateColumns: compactItems.length <= 2 ? `repeat(${compactItems.length}, minmax(0, 1fr))` : "repeat(2, minmax(0, 1fr))",
          gap: `${s(5)}px ${s(12)}px`,
        }}
      >
        {compactItems.map((item) => (
          <div
            key={item.key}
            style={{
              display: "flex",
              alignItems: "baseline",
              justifyContent: "space-between",
              gap: `${s(6)}px`,
            }}
          >
            <span style={{ fontSize: `${s(9.5)}px`, color: palette.muted }}>{item.label}</span>
            <span
              style={{
                fontSize: `${s(12.5)}px`,
                fontWeight: 700,
                color: item.color,
                whiteSpace: "nowrap",
              }}
            >
              {item.value}
              {item.sub && (
                <span
                  style={{
                    marginLeft: `${s(3)}px`,
                    fontSize: `${s(10)}px`,
                    color: tempColor(gpuTemp, palette.muted),
                    fontWeight: 600,
                  }}
                >
                  {item.sub}
                </span>
              )}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}
