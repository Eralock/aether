export type ThemeId = "steam-deep" | "obsidian-oled" | "frost-clean" | "crimson-esport";

export interface HudThemePalette {
  bgRgb: string;
  panelRgb: string;
  border: string;
  divider: string;
  track: string;
  text: string;
  muted: string;
  accent: string;
  accentSoft: string;
  isDark: boolean;
}

export interface ThemeMeta {
  id: ThemeId;
  name: string;
  shortName: string;
  tagline: string;
  isDark: boolean;
  preview: {
    bg: string;
    chrome: string;
    card: string;
    border: string;
    accent: string;
    accentSecondary: string;
    text: string;
  };
  hud: HudThemePalette;
}

export const THEMES: readonly [ThemeMeta, ...ThemeMeta[]] = [
  {
    id: "steam-deep",
    name: "Steam Moderne",
    shortName: "Steam",
    tagline: "Bleu nuit profond, ardoise lumineuse et accents bleu électrique.",
    isDark: true,
    preview: {
      bg: "#171a21",
      chrome: "#11161f",
      card: "#213245",
      border: "rgba(102, 192, 244, 0.25)",
      accent: "#66c0f4",
      accentSecondary: "#1a9fff",
      text: "#e6f1fa",
    },
    hud: {
      bgRgb: "23, 28, 38",
      panelRgb: "27, 40, 56",
      border: "rgba(102, 192, 244, 0.34)",
      divider: "rgba(102, 192, 244, 0.18)",
      track: "rgba(102, 192, 244, 0.16)",
      text: "#eaf4fc",
      muted: "#95a7b8",
      accent: "#66c0f4",
      accentSoft: "rgba(102, 192, 244, 0.2)",
      isDark: true,
    },
  },
  {
    id: "obsidian-oled",
    name: "Obsidian OLED",
    shortName: "OLED",
    tagline: "Noir absolu #09090B, bordures 1px nettes, cyan & émeraude chirurgicaux.",
    isDark: true,
    preview: {
      bg: "#09090b",
      chrome: "#050507",
      card: "#111116",
      border: "#27272e",
      accent: "#22d3ee",
      accentSecondary: "#34d399",
      text: "#f4f4f5",
    },
    hud: {
      bgRgb: "9, 9, 11",
      panelRgb: "14, 14, 18",
      border: "rgba(34, 211, 238, 0.28)",
      divider: "rgba(63, 63, 70, 0.65)",
      track: "rgba(255, 255, 255, 0.1)",
      text: "#f4f4f5",
      muted: "#92929e",
      accent: "#22d3ee",
      accentSoft: "rgba(34, 211, 238, 0.18)",
      isDark: true,
    },
  },
  {
    id: "frost-clean",
    name: "Frost Studio",
    shortName: "Frost",
    tagline: "Ardoise claire Windows 11 moderne, surfaces épurées, indigo & menthe.",
    isDark: false,
    preview: {
      bg: "#edf2f8",
      chrome: "#f8fafd",
      card: "#ffffff",
      border: "rgba(15, 23, 42, 0.12)",
      accent: "#4f46e5",
      accentSecondary: "#10b981",
      text: "#0f172a",
    },
    hud: {
      bgRgb: "244, 247, 252",
      panelRgb: "255, 255, 255",
      border: "rgba(79, 70, 229, 0.28)",
      divider: "rgba(15, 23, 42, 0.12)",
      track: "rgba(15, 23, 42, 0.1)",
      text: "#0f172a",
      muted: "#526076",
      accent: "#4f46e5",
      accentSoft: "rgba(79, 70, 229, 0.14)",
      isDark: false,
    },
  },
  {
    id: "crimson-esport",
    name: "Crimson Esport",
    shortName: "Crimson",
    tagline: "Carbone sombre #0d0b10, accents rouge & corail typés compétition.",
    isDark: true,
    preview: {
      bg: "#0d0b10",
      chrome: "#0a080d",
      card: "#19121e",
      border: "rgba(244, 63, 94, 0.3)",
      accent: "#fb7185",
      accentSecondary: "#f43f5e",
      text: "#f8eef2",
    },
    hud: {
      bgRgb: "13, 11, 16",
      panelRgb: "23, 16, 28",
      border: "rgba(244, 63, 94, 0.38)",
      divider: "rgba(244, 63, 94, 0.2)",
      track: "rgba(244, 63, 94, 0.16)",
      text: "#faf0f4",
      muted: "#a896a3",
      accent: "#fb7185",
      accentSoft: "rgba(244, 63, 94, 0.22)",
      isDark: true,
    },
  },
] as const;

export const DEFAULT_THEME_ID: ThemeId = "steam-deep";

export function isValidThemeId(value: unknown): value is ThemeId {
  return (
    value === "steam-deep" ||
    value === "obsidian-oled" ||
    value === "frost-clean" ||
    value === "crimson-esport"
  );
}

export function getThemeMeta(id: ThemeId | string | undefined): ThemeMeta {
  const found = THEMES.find((t) => t.id === id);
  return found ?? THEMES[0];
}
