import { useEffect, useRef, useState } from "react";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { AudioOsdToast, AudioWidget } from "./components/AudioWidget";
import { BentoTelemetry, HomeHero } from "./components/BentoTelemetry";
import { CommandPalette } from "./components/CommandPalette";
import { GamerAutomation, StartupAppsPanel } from "./components/GamerAutomation";
import { NormalTools } from "./components/NormalTools";
import { RamCleanerPanel } from "./components/RamCleanerPanel";
import { QuickPacksStrip, ShortcutsPacks } from "./components/ShortcutsPacks";
import { StatusBar } from "./components/StatusBar";
import { Titlebar } from "./components/Titlebar";
import { useAppStore } from "./stores/appStore";
import { useTelemetryStore } from "./stores/telemetryStore";

const TAB_TRANSITION = { duration: 0.15, ease: [0.2, 0.8, 0.2, 1] } as const;

export default function App() {
  const init = useAppStore((s) => s.init);
  const initTelemetry = useTelemetryStore((s) => s.init);
  const ready = useAppStore((s) => s.ready);
  const error = useAppStore((s) => s.error);
  const activeTab = useAppStore((s) => s.activeTab);
  const mode = useAppStore((s) => s.flags?.uiMode ?? s.settings.uiMode);
  const themeId = useAppStore((s) => s.settings.themeId);
  const backdrop = useAppStore((s) => s.flags?.backdrop ?? "none");
  const [hidden, setHidden] = useState(() => document.hidden);
  const scrollRef = useRef<HTMLElement>(null);

  useEffect(() => {
    void init();
    void initTelemetry(); // Écoute `telemetry:tick` (1 Hz visible, 0 Hz masqué).
  }, [init, initTelemetry]);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.mode = mode;
    root.dataset.theme = themeId;
    root.dataset.backdrop = backdrop;
  }, [mode, themeId, backdrop]);

  // Zero-Overhead UI : pause toutes les animations CSS & Motion dès que la fenêtre est dans le Tray.
  useEffect(() => {
    const sync = () => {
      const isHidden = document.hidden;
      document.documentElement.dataset.hidden = String(isHidden);
      setHidden(isHidden);
    };
    sync();
    document.addEventListener("visibilitychange", sync);
    return () => document.removeEventListener("visibilitychange", sync);
  }, []);

  // Remise en haut propre sans saut visuel lors d'un changement d'onglet.
  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  return (
    <MotionConfig reducedMotion={hidden ? "always" : "user"}>
      <div className="aether-shell flex h-full flex-col overflow-hidden">
        <Titlebar />

        <main ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto px-4 py-4">
          <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-3.5">
            {error && (
              <p
                role="alert"
                className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-400"
              >
                {error}
              </p>
            )}

            {ready && (
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={activeTab}
                  initial={{ opacity: 0, x: 10 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: -6 }}
                  transition={TAB_TRANSITION}
                  className="flex flex-col gap-3.5"
                >
                  {activeTab === "home" && (
                    <>
                      <HomeHero mode={mode} />
                      <BentoTelemetry mode={mode} />
                      <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-12">
                        <div className="lg:col-span-5">
                          <AudioWidget />
                        </div>
                        <div className="lg:col-span-7">
                          <QuickPacksStrip />
                        </div>
                      </div>
                    </>
                  )}

                  {activeTab === "system" && (
                    <>
                      <RamCleanerPanel mode={mode} />
                      <StartupAppsPanel />
                    </>
                  )}

                  {activeTab === "shortcuts" && (
                    <>
                      <ShortcutsPacks />
                      <AudioWidget />
                    </>
                  )}

                  {activeTab === "gamer" && <GamerAutomation />}

                  {activeTab === "tools" && <NormalTools />}
                </motion.div>
              </AnimatePresence>
            )}
          </div>
        </main>

        <StatusBar />
        <CommandPalette />
        <AudioOsdToast />
      </div>
    </MotionConfig>
  );
}
