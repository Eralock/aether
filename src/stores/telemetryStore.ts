import { create } from "zustand";
import {
  getTelemetrySnapshot,
  onTelemetryTick,
  type TelemetrySnapshot,
} from "../lib/tauri";

export const HISTORY_SIZE = 60;

/** Historique d'une métrique ; `null` = trou (ex. ping hors-ligne). */
export type Series = readonly (number | null)[];

export type SeriesKey = "cpu" | "ram" | "gpu" | "ping";

interface TelemetryStore {
  snapshot: TelemetrySnapshot | null;
  history: Record<SeriesKey, Series>;
  error: string | null;
  init: () => Promise<void>;
  push: (snapshot: TelemetrySnapshot) => void;
}

const EMPTY: Series = Object.freeze(Array<number | null>(HISTORY_SIZE).fill(null));

/** Ring-buffer immuable de taille fixe : retire le plus ancien, ajoute à la fin. */
function append(series: Series, value: number | null): Series {
  const next = series.length >= HISTORY_SIZE ? series.slice(1) : series.slice();
  next.push(value);
  return next;
}

let initialized = false;

export const useTelemetryStore = create<TelemetryStore>((set, get) => ({
  snapshot: null,
  history: { cpu: EMPTY, ram: EMPTY, gpu: EMPTY, ping: EMPTY },
  error: null,
  push: (snapshot) =>
    set((s) => ({
      snapshot,
      history: {
        cpu: append(s.history.cpu, snapshot.cpu.globalPercent),
        ram: append(s.history.ram, snapshot.memory.usedPercent),
        gpu: append(s.history.gpu, snapshot.gpu?.loadPercent ?? null),
        ping: append(s.history.ping, snapshot.network.pingMs),
      },
    })),
  init: async () => {
    if (initialized) return;
    initialized = true;
    try {
      await onTelemetryTick((snap) => get().push(snap));
      if (!document.hidden) {
        get().push(await getTelemetrySnapshot());
      }
    } catch (err) {
      set({ error: String(err) });
    }
  },
}));

// ── Sélecteurs granulaires : chaque carte ne s'abonne qu'à sa tranche ──────────
type S = TelemetryStore;
export const selectReady = (s: S) => s.snapshot !== null;
export const selectHealth = (s: S) => s.snapshot?.health;
export const selectCpu = (s: S) => s.snapshot?.cpu;
export const selectMemory = (s: S) => s.snapshot?.memory;
export const selectDisks = (s: S) => s.snapshot?.disks;
export const selectDiskIo = (s: S) => s.snapshot?.diskIo;
export const selectNetwork = (s: S) => s.snapshot?.network;
export const selectGpu = (s: S) => s.snapshot?.gpu;
export const selectTopProcesses = (s: S) => s.snapshot?.topProcesses;
export const selectSeries = (key: SeriesKey) => (s: S) => s.history[key];
