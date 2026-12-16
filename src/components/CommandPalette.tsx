import { useEffect, useState } from "react";
import { Command } from "cmdk";
import { AnimatePresence, motion } from "motion/react";
import {
  Cpu,
  Eye,
  Gamepad2,
  Home,
  Keyboard,
  Mic,
  MicOff,
  Palette,
  Play,
  Rocket,
  Search,
  Snowflake,
  Volume2,
  Wrench,
  X,
} from "lucide-react";
import { purgeRam, runLaunchPack } from "../lib/tauri";
import { THEMES } from "../lib/themes";
import { useAppStore, type ActiveTab } from "../stores/appStore";

const PALETTE_MOTION = { duration: 0.12, ease: [0.2, 0.8, 0.2, 1] } as const;

const itemCls =
  "flex cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-xs text-(--text) outline-none transition-colors data-[selected=true]:bg-(--pill-active)";

const groupHeadingCls =
  "[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[10px] [&_[cmdk-group-heading]]:font-bold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-(--text-muted)";

const NAV_COMMANDS: { id: ActiveTab; label: string; keywords: string; Icon: typeof Home }[] = [
  { id: "home", label: "Aller à Accueil", keywords: "accueil home dashboard", Icon: Home },
  { id: "system", label: "Aller à Système & RAM", keywords: "systeme ram temp processus demarrage", Icon: Cpu },
  { id: "shortcuts", label: "Aller à Raccourcis & Packs", keywords: "raccourcis hotkeys packs", Icon: Keyboard },
  { id: "gamer", label: "Aller à Gamer & HUD", keywords: "gamer hud overlay boost autoswitch", Icon: Gamepad2 },
  { id: "tools", label: "Aller à Outils & Thèmes", keywords: "outils focus pomodoro presse-papiers themes", Icon: Wrench },
];

export function CommandPalette() {
  const open = useAppStore((s) => s.paletteOpen);
  const setOpen = useAppStore((s) => s.setPaletteOpen);
  const mode = useAppStore((s) => s.flags?.uiMode ?? s.settings.uiMode);
  const themeId = useAppStore((s) => s.settings.themeId);
  const hudVisible = useAppStore((s) => s.flags?.hudVisible ?? s.settings.hud.enabled);
  const setMode = useAppStore((s) => s.setMode);
  const setTheme = useAppStore((s) => s.setTheme);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const saveHudConfig = useAppStore((s) => s.saveHudConfig);
  const triggerPregameBoost = useAppStore((s) => s.triggerPregameBoost);
  const packs = useAppStore((s) => s.settings.launchPacks);
  const audio = useAppStore((s) => s.audio);
  const toggleMic = useAppStore((s) => s.toggleMic);
  const selectAudioOutput = useAppStore((s) => s.selectAudioOutput);
  const refreshAudio = useAppStore((s) => s.refreshAudio);

  const [feedback, setFeedback] = useState<string | null>(null);
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    setFeedback(null);
    void refreshAudio();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, refreshAudio, setOpen]);

  const runAction = async (fn: () => Promise<string | void> | void, closeAfter = true) => {
    try {
      const msg = await fn();
      if (closeAfter) {
        setOpen(false);
      } else if (msg) {
        setFeedback(msg);
      }
    } catch (err) {
      setFeedback(String(err));
    }
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="palette-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={PALETTE_MOTION}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setOpen(false);
          }}
          className="fixed inset-0 z-50 flex items-start justify-center bg-black/55 px-4 pt-16"
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.97, y: -6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: -6 }}
            transition={PALETTE_MOTION}
            className="w-full max-w-lg overflow-hidden rounded-xl border border-(--card-hover-border) bg-(--card-bg-solid) shadow-2xl"
          >
            <Command label="Palette de commandes Aether" loop>
              <div className="flex items-center gap-2 border-b border-(--card-border) px-3.5 py-3">
                <Search size={15} className="shrink-0 text-(--accent)" />
                <Command.Input
                  autoFocus
                  value={query}
                  onValueChange={setQuery}
                  placeholder="Rechercher : ram, boost, hud, thème, audio, onglet, pack…"
                  className="w-full bg-transparent text-xs text-(--text) outline-none placeholder:text-(--text-muted)"
                />
                <button
                  type="button"
                  onClick={() => setOpen(false)}
                  aria-label="Fermer la palette"
                  className="cursor-pointer rounded p-1 text-(--text-muted) hover:bg-(--pill-bg) hover:text-(--text)"
                >
                  <X size={14} />
                </button>
              </div>

              <Command.List className="max-h-80 overflow-y-auto p-2">
                <Command.Empty className="py-6 text-center text-xs text-(--text-muted)">
                  Aucune commande correspondante.
                </Command.Empty>

                <Command.Group heading="Actions rapides" className={groupHeadingCls}>
                  <Command.Item
                    value="ram purge nettoyer memoire alleger"
                    onSelect={() =>
                      void runAction(async () => {
                        const res = await purgeRam();
                        return `RAM libérée : ${res.freedMb} Mo (${res.trimmedCount} processus)`;
                      }, false)
                    }
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      <Cpu size={14} className="text-(--accent)" />
                      Purger la RAM
                    </span>
                    <span className="num text-[10px] text-(--text-muted)">purge_ram</span>
                  </Command.Item>

                  <Command.Item
                    value="boost pregame gamer performance"
                    onSelect={() =>
                      void runAction(async () => {
                        await triggerPregameBoost();
                        setActiveTab("gamer");
                      })
                    }
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      <Rocket size={14} className="text-(--accent)" />
                      Lancer Boost Pré-Game
                    </span>
                    <span className="num text-[10px] text-(--text-muted)">boost</span>
                  </Command.Item>

                  <Command.Item
                    value="hud overlay afficher masquer toggle"
                    onSelect={() => void runAction(() => saveHudConfig({ enabled: !hudVisible }))}
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      <Eye size={14} className="text-(--accent)" />
                      {hudVisible ? "Masquer l'overlay HUD" : "Afficher l'overlay HUD"}
                    </span>
                    <span className="num text-[10px] text-(--accent)">
                      {hudVisible ? "ON" : "OFF"}
                    </span>
                  </Command.Item>

                  <Command.Item
                    value="gamer mode jeu"
                    onSelect={() => void runAction(() => setMode("gamer"))}
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      <Gamepad2 size={14} className="text-(--accent)" />
                      Passer en mode Gamer
                    </span>
                    {mode === "gamer" && (
                      <span className="num text-[10px] text-(--accent)">Actif</span>
                    )}
                  </Command.Item>

                  <Command.Item
                    value="normal mode bureau"
                    onSelect={() => void runAction(() => setMode("normal"))}
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      <Snowflake size={14} className="text-(--accent)" />
                      Passer en mode Normal
                    </span>
                    {mode === "normal" && (
                      <span className="num text-[10px] text-(--accent)">Actif</span>
                    )}
                  </Command.Item>
                </Command.Group>

                <Command.Group heading="Navigation" className={`mt-1 ${groupHeadingCls}`}>
                  {NAV_COMMANDS.map(({ id, label, keywords, Icon }) => (
                    <Command.Item
                      key={id}
                      value={`nav onglet ${label} ${keywords}`}
                      onSelect={() => void runAction(() => setActiveTab(id))}
                      className={itemCls}
                    >
                      <span className="flex items-center gap-2">
                        <Icon size={14} className="text-(--accent)" />
                        {label}
                      </span>
                    </Command.Item>
                  ))}
                </Command.Group>

                <Command.Group heading="Thèmes visuels" className={`mt-1 ${groupHeadingCls}`}>
                  {THEMES.map((theme) => (
                    <Command.Item
                      key={theme.id}
                      value={`theme style apparence ${theme.name} ${theme.id}`}
                      onSelect={() => void runAction(() => setTheme(theme.id))}
                      className={itemCls}
                    >
                      <span className="flex items-center gap-2">
                        <Palette size={14} style={{ color: theme.preview.accent }} />
                        Thème : {theme.name}
                      </span>
                      {themeId === theme.id && (
                        <span className="num text-[10px] text-(--accent)">Actif</span>
                      )}
                    </Command.Item>
                  ))}
                </Command.Group>

                <Command.Group heading="Audio" className={`mt-1 ${groupHeadingCls}`}>
                  <Command.Item
                    value="audio micro mute couper activer"
                    onSelect={() => void runAction(() => toggleMic())}
                    className={itemCls}
                  >
                    <span className="flex items-center gap-2">
                      {audio?.micMuted ? (
                        <MicOff size={14} className="text-rose-400" />
                      ) : (
                        <Mic size={14} className="text-emerald-400" />
                      )}
                      Basculer Mute Micro ({audio?.micMuted ? "Muet" : "Actif"})
                    </span>
                    <span className="num text-[10px] text-(--text-muted)">audio</span>
                  </Command.Item>

                  {(audio?.devices ?? []).map((dev) => (
                    <Command.Item
                      key={dev.id}
                      value={`audio sortie output ${dev.name}`}
                      onSelect={() => void runAction(() => selectAudioOutput(dev.id))}
                      className={itemCls}
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        <Volume2 size={14} className="shrink-0 text-(--accent)" />
                        <span className="truncate">Sortie : {dev.name}</span>
                      </span>
                      {dev.isDefault && (
                        <span className="num shrink-0 text-[10px] text-(--accent)">Défaut</span>
                      )}
                    </Command.Item>
                  ))}
                </Command.Group>

                {packs.length > 0 && (
                  <Command.Group heading="Packs de lancement" className={`mt-1 ${groupHeadingCls}`}>
                    {packs.map((pack) => (
                      <Command.Item
                        key={pack.id}
                        value={`pack lancer ${pack.name}`}
                        onSelect={() =>
                          void runAction(async () => {
                            const rep = await runLaunchPack(pack.id);
                            if (rep.errors.length > 0) {
                              return `${rep.packName} : ${rep.launched} lancé(s), erreur : ${rep.errors[0]}`;
                            }
                            return `${rep.packName} : ${rep.launched} cible(s) lancée(s)`;
                          }, false)
                        }
                        className={itemCls}
                      >
                        <span className="flex items-center gap-2">
                          <Play size={14} className="text-(--accent)" />
                          Pack : {pack.name}
                        </span>
                        <span className="num text-[10px] text-(--text-muted)">
                          {pack.items.length} cible(s)
                        </span>
                      </Command.Item>
                    ))}
                  </Command.Group>
                )}
              </Command.List>

              {feedback && (
                <div className="border-t border-(--card-border) bg-(--pill-bg) px-3.5 py-2 text-[11px] text-(--text)">
                  {feedback}
                </div>
              )}

              <div className="flex items-center justify-between border-t border-(--card-border) px-3.5 py-2 text-[10px] text-(--text-muted)">
                <span>↑↓ Naviguer · ↵ Exécuter · Échap Fermer</span>
                <span className="num">Ctrl+Alt+Space</span>
              </div>
            </Command>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
