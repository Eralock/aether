import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Palette } from "lucide-react";
import { getThemeMeta, THEMES, type ThemeId, type ThemeMeta } from "../lib/themes";
import { useAppStore } from "../stores/appStore";

const POPOVER_MOTION = { duration: 0.14, ease: [0.2, 0.8, 0.2, 1] } as const;

function ThemeSwatchCard({
  theme,
  active,
  compact = false,
  onSelect,
}: {
  theme: ThemeMeta;
  active: boolean;
  compact?: boolean;
  onSelect: (id: ThemeId) => void;
}) {
  const p = theme.preview;
  return (
    <motion.button
      type="button"
      whileTap={{ scale: 0.97 }}
      onClick={() => onSelect(theme.id)}
      aria-pressed={active}
      className={`group flex flex-col gap-2 rounded-xl border p-2 text-left transition-colors ${
        active
          ? "border-(--accent) bg-(--accent-soft)"
          : "border-(--card-border) bg-(--pill-bg) hover:border-(--card-hover-border)"
      }`}
    >
      {/* Vignette miniature de l'interface */}
      <div
        className={`relative w-full overflow-hidden rounded-lg border ${compact ? "h-14" : "h-20"}`}
        style={{ background: p.bg, borderColor: p.border }}
      >
        {/* Mini barre titre */}
        <div
          className="flex h-3.5 items-center justify-between px-1.5"
          style={{ background: p.chrome, borderBottom: `1px solid ${p.border}` }}
        >
          <div className="flex items-center gap-1">
            <span className="h-1.5 w-1.5 rounded-full" style={{ background: p.accent }} />
            <span className="h-1 w-6 rounded-full opacity-75" style={{ background: p.text }} />
          </div>
          <div className="flex gap-0.5">
            <span className="h-1 w-2.5 rounded-full" style={{ background: p.accent }} />
            <span className="h-1 w-2 rounded-full opacity-40" style={{ background: p.text }} />
          </div>
        </div>
        {/* Mini grille Bento */}
        <div className="grid grid-cols-3 gap-1 p-1.5">
          <div
            className="col-span-2 flex flex-col justify-between rounded p-1"
            style={{ background: p.card, border: `1px solid ${p.border}`, height: compact ? 28 : 42 }}
          >
            <span className="h-1 w-8 rounded-full opacity-50" style={{ background: p.text }} />
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/20">
              <div
                className="h-full w-3/4 rounded-full"
                style={{ background: `linear-gradient(90deg, ${p.accent}, ${p.accentSecondary})` }}
              />
            </div>
          </div>
          <div
            className="flex flex-col justify-between rounded p-1"
            style={{ background: p.card, border: `1px solid ${p.border}`, height: compact ? 28 : 42 }}
          >
            <span className="h-2.5 w-2.5 rounded-full" style={{ background: p.accent }} />
            <span className="h-1 w-5 rounded-full opacity-45" style={{ background: p.text }} />
          </div>
        </div>
        {active && (
          <span
            className="absolute right-1.5 bottom-1.5 grid h-4 w-4 place-items-center rounded-full shadow-sm"
            style={{ background: p.accent, color: theme.isDark ? "#071018" : "#ffffff" }}
          >
            <Check size={10} strokeWidth={3} />
          </span>
        )}
      </div>

      <div className="min-w-0">
        <div className="flex items-center justify-between gap-1.5">
          <span className="truncate text-xs font-semibold text-(--text)">{theme.name}</span>
          <span
            className="h-2 w-2 shrink-0 rounded-full"
            style={{ background: p.accent }}
            aria-hidden="true"
          />
        </div>
        {!compact && (
          <p className="mt-0.5 line-clamp-2 text-[11px] leading-snug text-(--text-muted)">
            {theme.tagline}
          </p>
        )}
      </div>
    </motion.button>
  );
}

/** Sélecteur compact dans la barre supérieure avec popover à vignettes. */
export function ThemePickerButton() {
  const themeId = useAppStore((s) => s.settings.themeId);
  const setTheme = useAppStore((s) => s.setTheme);
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const current = getThemeMeta(themeId);

  return (
    <div ref={containerRef} className="relative">
      <motion.button
        type="button"
        whileTap={{ scale: 0.96 }}
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-label={`Changer le thème visuel (${current.name})`}
        title={`Thème : ${current.name}`}
        className={`flex h-7 items-center gap-1.5 rounded-lg border px-2 text-[11px] font-medium transition-colors ${
          open
            ? "border-(--accent) bg-(--accent-soft) text-(--text)"
            : "border-(--card-border) bg-(--pill-bg) text-(--text-muted) hover:border-(--card-hover-border) hover:text-(--text)"
        }`}
      >
        <span
          className="h-2.5 w-2.5 rounded-full ring-1 ring-white/20"
          style={{ background: current.preview.accent }}
          aria-hidden="true"
        />
        <Palette size={12} aria-hidden="true" />
        <span className="hidden xl:inline">{current.shortName}</span>
      </motion.button>

      <AnimatePresence>
        {open && (
          <motion.div
            role="dialog"
            aria-label="Sélecteur de thème Aether"
            initial={{ opacity: 0, y: -6, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={POPOVER_MOTION}
            className="absolute top-9 right-0 z-50 w-76 rounded-xl border border-(--card-hover-border) bg-(--card-bg-solid) p-3 shadow-2xl"
          >
            <div className="mb-2.5 flex items-center justify-between">
              <div>
                <p className="text-xs font-semibold text-(--text)">Style visuel</p>
                <p className="text-[10px] text-(--text-muted)">
                  Synchronisé automatiquement avec le HUD
                </p>
              </div>
              <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2 py-0.5 text-[10px] text-(--accent)">
                4 thèmes
              </span>
            </div>

            <div className="grid grid-cols-2 gap-2">
              {THEMES.map((theme) => (
                <ThemeSwatchCard
                  key={theme.id}
                  theme={theme}
                  active={theme.id === themeId}
                  compact
                  onSelect={(id) => {
                    void setTheme(id);
                    setOpen(false);
                  }}
                />
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** Galerie complète des 4 thèmes pour l'onglet Outils. */
export function ThemeGallery() {
  const themeId = useAppStore((s) => s.settings.themeId);
  const setTheme = useAppStore((s) => s.setTheme);

  return (
    <section className="aether-card flex flex-col gap-3 p-4 md:col-span-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Palette className="h-4 w-4 text-(--accent)" aria-hidden="true" />
          <div>
            <h2 className="text-sm font-semibold">Apparence & Thèmes</h2>
            <p className="text-[11px] text-(--text-muted)">
              Changement instantané en 1 clic · Persisté dans settings.json et synchronisé au HUD
            </p>
          </div>
        </div>
        <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2.5 py-0.5 text-[10px] text-(--accent)">
          Actif : {getThemeMeta(themeId).name}
        </span>
      </div>

      <div className="grid grid-cols-2 gap-2.5 lg:grid-cols-4">
        {THEMES.map((theme) => (
          <ThemeSwatchCard
            key={theme.id}
            theme={theme}
            active={theme.id === themeId}
            onSelect={(id) => void setTheme(id)}
          />
        ))}
      </div>
    </section>
  );
}
