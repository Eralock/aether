import { useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  Command,
  Copy,
  Cpu,
  Download,
  Gamepad2,
  Home,
  Keyboard,
  Minus,
  RefreshCw,
  Snowflake,
  Square,
  Wrench,
  X,
} from "lucide-react";
import {
  isWindowMaximized,
  minimizeWindow,
  setWindowVisibility,
  toggleMaximizeWindow,
  type UiMode,
} from "../lib/tauri";
import { useAppStore, type ActiveTab } from "../stores/appStore";
import { ThemePickerButton } from "./ThemePicker";

const SPRING_PILL = { type: "spring", stiffness: 420, damping: 32 } as const;

const NAV_TABS: { id: ActiveTab; label: string; shortLabel: string; Icon: typeof Home }[] = [
  { id: "home", label: "Accueil", shortLabel: "Accueil", Icon: Home },
  { id: "system", label: "Système & RAM", shortLabel: "Système", Icon: Cpu },
  { id: "shortcuts", label: "Raccourcis", shortLabel: "Raccourcis", Icon: Keyboard },
  { id: "gamer", label: "Gamer & HUD", shortLabel: "Gamer", Icon: Gamepad2 },
  { id: "tools", label: "Outils", shortLabel: "Outils", Icon: Wrench },
];

const MODES: { id: UiMode; label: string; Icon: typeof Snowflake }[] = [
  { id: "normal", label: "Normal", Icon: Snowflake },
  { id: "gamer", label: "Gamer", Icon: Gamepad2 },
];

function AetherLogo() {
  return (
    <svg
      width="22"
      height="22"
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className="shrink-0"
    >
      <rect
        x="1.5"
        y="1.5"
        width="21"
        height="21"
        rx="6"
        fill="var(--accent-soft)"
        stroke="var(--accent)"
        strokeWidth="1.4"
      />
      <path
        d="M12 5.5L17.6 17.5H14.9L13.6 14.5H10.4L9.1 17.5H6.4L12 5.5ZM12 9.4L11 12.2H13L12 9.4Z"
        fill="var(--accent)"
      />
    </svg>
  );
}

const winBtn =
  "grid h-7 w-8 place-items-center rounded-md text-(--text-muted) transition-colors hover:bg-(--pill-bg) hover:text-(--text)";

export function Titlebar() {
  const activeTab = useAppStore((s) => s.activeTab);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const mode = useAppStore((s) => s.flags?.uiMode ?? s.settings.uiMode);
  const setMode = useAppStore((s) => s.setMode);
  const togglePalette = useAppStore((s) => s.togglePalette);
  const updateStatus = useAppStore((s) => s.updateStatus);
  const updateResult = useAppStore((s) => s.updateResult);
  const checkUpdates = useAppStore((s) => s.checkUpdates);
  const [maximized, setMaximized] = useState(false);

  const updateBusy =
    updateStatus === "checking" ||
    updateStatus === "downloading" ||
    updateStatus === "installing" ||
    updateStatus === "restarting";
  const updateAvailable = updateStatus === "available";

  useEffect(() => {
    const syncMax = () => {
      void isWindowMaximized()
        .then(setMaximized)
        .catch(() => undefined);
    };
    syncMax();
    window.addEventListener("resize", syncMax);
    return () => window.removeEventListener("resize", syncMax);
  }, []);

  const handleToggleMax = async () => {
    try {
      await toggleMaximizeWindow();
      setMaximized(await isWindowMaximized());
    } catch {
      // ignore if window state unavailable
    }
  };

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).hasAttribute("data-tauri-drag-region")) {
          void handleToggleMax();
        }
      }}
      className="flex h-13 shrink-0 items-center gap-2 border-b border-(--chrome-border) bg-(--chrome-bg) px-3"
    >
      {/* Logo Aether */}
      <div data-tauri-drag-region className="flex shrink-0 items-center gap-2 pr-1">
        <AetherLogo />
        <span
          data-tauri-drag-region
          className="text-xs font-bold tracking-[0.14em] text-(--text) uppercase"
        >
          Aether
        </span>
      </div>

      <span className="h-5 w-px shrink-0 bg-(--chrome-border)" aria-hidden="true" />

      {/* Navigation principale façon Steam */}
      <nav aria-label="Navigation principale" className="flex items-center gap-0.5">
        {NAV_TABS.map(({ id, label, shortLabel, Icon }) => {
          const active = activeTab === id;
          return (
            <motion.button
              key={id}
              type="button"
              whileTap={{ scale: 0.97 }}
              onClick={() => setActiveTab(id)}
              aria-current={active ? "page" : undefined}
              className={`relative flex h-13 items-center gap-1.5 px-2.5 text-xs font-semibold tracking-wide transition-colors lg:px-3 ${
                active ? "text-(--accent)" : "text-(--text-muted) hover:text-(--text)"
              }`}
            >
              <Icon size={14} aria-hidden="true" className="shrink-0" />
              <span className="hidden whitespace-nowrap lg:inline">{label}</span>
              <span className="whitespace-nowrap lg:hidden">{shortLabel}</span>
              {active && (
                <motion.span
                  layoutId="nav-active-bar"
                  transition={SPRING_PILL}
                  className="pointer-events-none absolute right-2 bottom-0 left-2 h-[2.5px] rounded-t-full bg-(--accent)"
                  style={{ boxShadow: "0 -2px 10px var(--accent-glow)" }}
                />
              )}
            </motion.button>
          );
        })}
      </nav>

      {/* Zone de drag extensible */}
      <div data-tauri-drag-region className="min-w-4 flex-1 self-stretch" />

      {/* Palette de commandes */}
      <motion.button
        type="button"
        whileTap={{ scale: 0.96 }}
        onClick={togglePalette}
        aria-label="Ouvrir la palette de commandes (Ctrl+Alt+Space)"
        title="Palette de commandes (Ctrl+Alt+Space)"
        className="flex h-7 items-center gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2 text-[11px] text-(--text-muted) transition-colors hover:border-(--card-hover-border) hover:text-(--text)"
      >
        <Command size={12} aria-hidden="true" />
        <span className="num hidden text-[10px] opacity-80 xl:inline">Ctrl+Alt+Space</span>
      </motion.button>

      {/* Bouton discret de mise à jour avec badge lumineux si disponible */}
      <motion.button
        type="button"
        whileTap={{ scale: 0.96 }}
        disabled={updateBusy}
        onClick={() => {
          if (updateAvailable) {
            setActiveTab("tools");
          } else {
            void checkUpdates();
          }
        }}
        aria-label={
          updateAvailable
            ? `Mise à jour v${updateResult?.latestVersion ?? ""} disponible`
            : "Vérifier les mises à jour"
        }
        title={
          updateAvailable
            ? `Mise à jour v${updateResult?.latestVersion ?? ""} disponible — ouvrir Outils`
            : updateBusy
              ? "Vérification / mise à jour en cours…"
              : "Vérifier les mises à jour"
        }
        className={`relative grid h-7 w-7 shrink-0 place-items-center rounded-lg border transition-colors disabled:opacity-60 ${
          updateAvailable
            ? "border-(--accent) bg-(--accent-soft) text-(--accent)"
            : "border-(--card-border) bg-(--pill-bg) text-(--text-muted) hover:border-(--card-hover-border) hover:text-(--text)"
        }`}
      >
        {updateAvailable ? (
          <Download size={13} aria-hidden="true" />
        ) : (
          <RefreshCw size={12} aria-hidden="true" className={updateBusy ? "animate-spin" : ""} />
        )}
        {updateAvailable && (
          <span
            aria-hidden="true"
            className="absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full bg-emerald-400"
            style={{ boxShadow: "0 0 8px rgba(52, 211, 153, 0.9)" }}
          />
        )}
      </motion.button>

      {/* Sélecteur de thème dédié */}
      <ThemePickerButton />

      {/* Switch rapide Normal / Gamer */}
      <div
        role="tablist"
        aria-label="Mode comportemental"
        className="relative flex h-7 shrink-0 items-center rounded-lg border border-(--card-border) bg-(--pill-bg) p-0.5"
      >
        {MODES.map(({ id, label, Icon }) => {
          const active = mode === id;
          return (
            <motion.button
              key={id}
              type="button"
              role="tab"
              whileTap={{ scale: 0.97 }}
              aria-selected={active}
              onClick={() => void setMode(id)}
              className={`relative z-10 flex h-full items-center gap-1 rounded-md px-2 text-[11px] font-semibold transition-colors ${
                active ? "text-(--accent-fg)" : "text-(--text-muted) hover:text-(--text)"
              }`}
            >
              {active && (
                <motion.span
                  layoutId="mode-pill"
                  transition={SPRING_PILL}
                  className="absolute inset-0 -z-10 rounded-md bg-(--accent)"
                />
              )}
              <Icon size={12} aria-hidden="true" />
              <span className="hidden sm:inline">{label}</span>
            </motion.button>
          );
        })}
      </div>

      <span className="h-4 w-px shrink-0 bg-(--chrome-border)" aria-hidden="true" />

      {/* Contrôles fenêtre */}
      <div className="flex shrink-0 items-center gap-0.5">
        <button
          type="button"
          className={winBtn}
          aria-label="Réduire"
          title="Réduire"
          onClick={() => void minimizeWindow()}
        >
          <Minus size={14} />
        </button>
        <button
          type="button"
          className={winBtn}
          aria-label={maximized ? "Restaurer la fenêtre" : "Agrandir la fenêtre"}
          title={maximized ? "Restaurer" : "Agrandir"}
          onClick={() => void handleToggleMax()}
        >
          {maximized ? <Copy size={12} /> : <Square size={12} />}
        </button>
        <button
          type="button"
          className="grid h-7 w-8 place-items-center rounded-md text-(--text-muted) transition-colors hover:bg-rose-500/20 hover:text-rose-400"
          aria-label="Fermer vers la zone de notification"
          title="Réduire dans la zone de notification"
          onClick={() => void setWindowVisibility("main", false)}
        >
          <X size={15} />
        </button>
      </div>
    </header>
  );
}
