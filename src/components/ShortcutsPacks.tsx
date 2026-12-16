import { useState, type KeyboardEvent } from "react";
import { motion } from "motion/react";
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  FolderOpen,
  Globe,
  Keyboard,
  Layers,
  Play,
  Plus,
  Terminal,
  Trash2,
} from "lucide-react";
import {
  runLaunchPack,
  type AudioDevice,
  type HotkeyBinding,
  type LaunchPack,
  type LaunchTarget,
} from "../lib/tauri";
import { useAppStore } from "../stores/appStore";

const EMPTY_DEVICES: readonly AudioDevice[] = [];

const ACTION_LABELS: Record<string, string> = {
  toggle_palette: "Ouvrir la Command Palette",
  toggle_mode: "Basculer Normal / Gamer",
  toggle_mic_mute: "Basculer Mute Micro",
};

/** Convertit un événement clavier DOM en combinaison normalisée (ex. `Ctrl+Alt+Space`). */
function comboFromKeyEvent(e: KeyboardEvent): string | null {
  const ignored = ["Control", "Alt", "Shift", "Meta", "OS"];
  if (ignored.includes(e.key)) return null;

  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  if (mods.length === 0) return null;

  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1) key = key.toUpperCase();
  return [...mods, key].join("+");
}

function targetSummary(item: LaunchTarget): string {
  switch (item.kind) {
    case "app":
      return item.args && item.args.length > 0 ? `${item.path} (${item.args.join(" ")})` : item.path;
    case "folder":
      return item.path;
    case "url":
      return item.url;
  }
}

/** Bandeau rapide Packs de lancement affiché sur l'onglet Accueil. */
export function QuickPacksStrip() {
  const packs = useAppStore((s) => s.settings.launchPacks);
  const devices = useAppStore((s) => s.audio?.devices ?? EMPTY_DEVICES);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);

  const handleRun = async (packId: string) => {
    setRunningId(packId);
    setFeedback(null);
    try {
      const rep = await runLaunchPack(packId);
      const parts = [`${rep.packName} : ${rep.launched} cible(s) lancée(s)`];
      if (rep.audioSwitched) parts.push("audio basculé");
      const firstErr = rep.errors[0];
      if (firstErr) parts.push(firstErr);
      setFeedback(parts.join(" · "));
    } catch (err) {
      setFeedback(String(err));
    } finally {
      setRunningId(null);
    }
  };

  return (
    <section className="aether-card flex h-full flex-col gap-3 p-4">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Layers size={15} className="text-(--accent)" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Packs de lancement rapides</h2>
        </div>
        <button
          type="button"
          onClick={() => setActiveTab("shortcuts")}
          className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1 text-[11px] font-medium text-(--text-muted) transition-colors hover:border-(--card-hover-border) hover:text-(--text)"
        >
          Gérer
          <ArrowRight size={11} aria-hidden="true" />
        </button>
      </div>

      {packs.length === 0 ? (
        <p className="py-4 text-xs text-(--text-muted)">
          Aucun pack configuré. Créez un pack dans l&apos;onglet Raccourcis pour lancer vos apps et basculer votre sortie audio en 1 clic.
        </p>
      ) : (
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {packs.slice(0, 4).map((pack) => {
            const audioName = devices.find((d) => d.id === pack.audioDeviceId)?.name;
            return (
              <div
                key={pack.id}
                className="flex items-center justify-between gap-2.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2.5"
              >
                <div className="min-w-0">
                  <p className="truncate text-xs font-semibold text-(--text)">{pack.name}</p>
                  <p className="mt-0.5 truncate text-[10px] text-(--text-muted)">
                    {pack.items.length} cible(s)
                    {audioName ? ` · ${audioName}` : ""}
                    {pack.hotkey ? ` · ${pack.hotkey}` : ""}
                  </p>
                </div>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={runningId === pack.id}
                  onClick={() => void handleRun(pack.id)}
                  className="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-lg bg-(--accent) px-2.5 py-1.5 text-[11px] font-bold text-(--accent-fg) transition-opacity hover:opacity-90 disabled:opacity-50"
                >
                  <Play size={11} aria-hidden="true" />
                  {runningId === pack.id ? "…" : "Lancer"}
                </motion.button>
              </div>
            );
          })}
        </div>
      )}

      {feedback && (
        <p className="mt-auto rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-[11px] text-(--text)">
          {feedback}
        </p>
      )}
    </section>
  );
}

export function ShortcutsPacks() {
  const hotkeys = useAppStore((s) => s.settings.hotkeys);
  const packs = useAppStore((s) => s.settings.launchPacks);
  const statuses = useAppStore((s) => s.hotkeyStatuses);
  const devices = useAppStore((s) => s.audio?.devices ?? EMPTY_DEVICES);
  const saveHotkeys = useAppStore((s) => s.saveHotkeys);
  const saveLaunchPacks = useAppStore((s) => s.saveLaunchPacks);

  const [capturingId, setCapturingId] = useState<string | null>(null);
  const [newAction, setNewAction] = useState<string>("toggle_mic_mute");
  const [newCombo, setNewCombo] = useState<string>("");
  const [capturingNew, setCapturingNew] = useState(false);

  const [packName, setPackName] = useState("");
  const [packAudioId, setPackAudioId] = useState<string>("");
  const [packHotkey, setPackHotkey] = useState<string>("");
  const [capturingPackKey, setCapturingPackKey] = useState(false);
  const [itemKind, setItemKind] = useState<LaunchTarget["kind"]>("url");
  const [itemValue, setItemValue] = useState("");
  const [draftItems, setDraftItems] = useState<LaunchTarget[]>([]);
  const [packMessage, setPackMessage] = useState<string | null>(null);
  const [runningPackId, setRunningPackId] = useState<string | null>(null);

  const handleCaptureExisting = async (binding: HotkeyBinding, e: KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      setCapturingId(null);
      return;
    }
    const combo = comboFromKeyEvent(e);
    if (!combo) return;
    setCapturingId(null);
    const updated = hotkeys.map((h) => (h.id === binding.id ? { ...h, combo } : h));
    await saveHotkeys(updated);
  };

  const handleAddHotkey = async () => {
    if (!newCombo.trim()) return;
    const id = `hk_${Date.now()}`;
    await saveHotkeys([...hotkeys, { id, combo: newCombo.trim(), action: newAction }]);
    setNewCombo("");
  };

  const handleDeleteHotkey = async (id: string) => {
    await saveHotkeys(hotkeys.filter((h) => h.id !== id));
  };

  const handleAddDraftItem = () => {
    const val = itemValue.trim();
    if (!val) return;
    const next: LaunchTarget =
      itemKind === "url"
        ? { kind: "url", url: val }
        : itemKind === "folder"
          ? { kind: "folder", path: val }
          : { kind: "app", path: val, args: [] };
    setDraftItems((prev) => [...prev, next]);
    setItemValue("");
  };

  const handleCreatePack = async () => {
    const name = packName.trim();
    if (!name) return;
    const next: LaunchPack = {
      id: `pack_${Date.now()}`,
      name,
      items: draftItems,
      audioDeviceId: packAudioId || null,
      hotkey: packHotkey.trim() || null,
    };
    await saveLaunchPacks([...packs, next]);
    setPackName("");
    setPackAudioId("");
    setPackHotkey("");
    setDraftItems([]);
  };

  const handleDeletePack = async (id: string) => {
    await saveLaunchPacks(packs.filter((p) => p.id !== id));
  };

  const handleRunPack = async (packId: string) => {
    setRunningPackId(packId);
    setPackMessage(null);
    try {
      const rep = await runLaunchPack(packId);
      const parts = [`${rep.packName} : ${rep.launched} cible(s) lancée(s)`];
      if (rep.audioSwitched) parts.push("sortie audio basculée");
      if (rep.errors.length > 0) parts.push(`erreurs : ${rep.errors.join(" ; ")}`);
      setPackMessage(parts.join(" · "));
    } catch (err) {
      setPackMessage(String(err));
    } finally {
      setRunningPackId(null);
    }
  };

  return (
    <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
      {/* ── Carte Raccourcis globaux ── */}
      <section aria-label="Raccourcis globaux" className="aether-card flex flex-col gap-3 p-4">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Keyboard size={16} className="text-(--accent)" aria-hidden="true" />
            <div>
              <h2 className="text-sm font-semibold">Raccourcis globaux</h2>
              <p className="text-[11px] text-(--text-muted)">
                RegisterHotKey Windows · 0 hook clavier bas-niveau
              </p>
            </div>
          </div>
          <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2 py-0.5 text-[10px] text-(--text-muted)">
            {hotkeys.length} actif(s)
          </span>
        </div>

        <div className="flex flex-col gap-2">
          {hotkeys.map((hk) => {
            const st = statuses[hk.id];
            const isCapturing = capturingId === hk.id;
            return (
              <div
                key={hk.id}
                className="flex flex-col gap-1 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0 truncate text-xs font-semibold text-(--text)">
                    {ACTION_LABELS[hk.action] ?? hk.action}
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setCapturingId(isCapturing ? null : hk.id)}
                      onKeyDown={(e) => {
                        if (isCapturing) void handleCaptureExisting(hk, e);
                      }}
                      className={`num cursor-pointer rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                        isCapturing
                          ? "border-(--accent) bg-(--accent-soft) text-(--accent)"
                          : "border-(--card-border) bg-(--card-bg-solid) text-(--text) hover:border-(--card-hover-border)"
                      }`}
                    >
                      {isCapturing ? "Appuyez sur une combinaison…" : hk.combo}
                    </button>
                    {hk.id !== "palette" && (
                      <button
                        type="button"
                        onClick={() => void handleDeleteHotkey(hk.id)}
                        aria-label={`Supprimer le raccourci ${hk.combo}`}
                        className="cursor-pointer rounded p-1 text-(--text-muted) hover:text-rose-400"
                      >
                        <Trash2 size={13} />
                      </button>
                    )}
                  </div>
                </div>
                {st && (
                  <div
                    className={`flex items-center gap-1 text-[10px] ${
                      st.registered ? "text-emerald-400" : "text-rose-400"
                    }`}
                  >
                    {st.registered ? (
                      <>
                        <CheckCircle2 size={11} /> Actif ({st.normalized})
                      </>
                    ) : (
                      <>
                        <AlertTriangle size={11} /> {st.error ?? "Conflit de raccourci"}
                      </>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>

        {/* Ajout d'un raccourci */}
        <div className="mt-auto flex flex-wrap items-center gap-2 border-t border-(--card-border) pt-3">
          <select
            value={newAction}
            onChange={(e) => setNewAction(e.target.value)}
            aria-label="Action du nouveau raccourci"
            className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs text-(--text) outline-none focus:border-(--accent)"
          >
            <option value="toggle_mic_mute">Mute Micro</option>
            <option value="toggle_mode">Basculer Normal / Gamer</option>
            <option value="toggle_palette">Ouvrir la Palette</option>
          </select>
          <button
            type="button"
            onClick={() => setCapturingNew((v) => !v)}
            onKeyDown={(e) => {
              if (!capturingNew) return;
              e.preventDefault();
              if (e.key === "Escape") {
                setCapturingNew(false);
                return;
              }
              const c = comboFromKeyEvent(e);
              if (c) {
                setNewCombo(c);
                setCapturingNew(false);
              }
            }}
            className="num cursor-pointer rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-[11px] text-(--text) hover:border-(--card-hover-border)"
          >
            {capturingNew ? "Appuyez…" : newCombo || "Capturer touche"}
          </button>
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={!newCombo}
            onClick={() => void handleAddHotkey()}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-(--accent) px-3 py-1.5 text-xs font-bold text-(--accent-fg) disabled:opacity-40"
          >
            <Plus size={13} /> Ajouter
          </motion.button>
        </div>
      </section>

      {/* ── Carte Packs de lancement ── */}
      <section aria-label="Packs de lancement" className="aether-card flex flex-col gap-3 p-4">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Layers size={16} className="text-(--accent)" aria-hidden="true" />
            <div>
              <h2 className="text-sm font-semibold">Packs de lancement</h2>
              <p className="text-[11px] text-(--text-muted)">
                Apps, dossiers, URLs & sortie audio en 1 raccourci
              </p>
            </div>
          </div>
          <span className="num rounded-full border border-(--card-border) bg-(--pill-bg) px-2 py-0.5 text-[10px] text-(--text-muted)">
            {packs.length} pack(s)
          </span>
        </div>

        <div className="flex flex-col gap-2">
          {packs.map((pack) => {
            const packStatus = pack.hotkey ? statuses[`pack:${pack.id}`] : undefined;
            const audioName = devices.find((d) => d.id === pack.audioDeviceId)?.name;
            return (
              <div
                key={pack.id}
                className="flex flex-col gap-1.5 rounded-lg border border-(--card-border) bg-(--pill-bg) px-3 py-2.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate text-xs font-semibold text-(--text)">{pack.name}</div>
                    <div className="text-[10px] text-(--text-muted)">
                      {pack.items.length} cible(s)
                      {audioName ? ` · Audio : ${audioName}` : ""}
                      {pack.hotkey ? ` · ${pack.hotkey}` : ""}
                    </div>
                  </div>
                  <div className="flex items-center gap-1">
                    <motion.button
                      type="button"
                      whileTap={{ scale: 0.96 }}
                      disabled={runningPackId === pack.id}
                      onClick={() => void handleRunPack(pack.id)}
                      className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-(--accent)/45 bg-(--accent-soft) px-2.5 py-1 text-[11px] font-semibold text-(--accent) hover:opacity-90 disabled:opacity-50"
                    >
                      <Play size={11} /> Lancer
                    </motion.button>
                    <button
                      type="button"
                      onClick={() => void handleDeletePack(pack.id)}
                      aria-label={`Supprimer le pack ${pack.name}`}
                      className="cursor-pointer rounded p-1 text-(--text-muted) hover:text-rose-400"
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
                {packStatus && !packStatus.registered && (
                  <div className="flex items-center gap-1 text-[10px] text-rose-400">
                    <AlertTriangle size={11} /> {packStatus.error}
                  </div>
                )}
              </div>
            );
          })}
        </div>

        {packMessage && (
          <p className="rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-[11px] text-(--text)">
            {packMessage}
          </p>
        )}

        {/* Création rapide d'un Pack */}
        <div className="mt-auto flex flex-col gap-2 border-t border-(--card-border) pt-3">
          <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
            <input
              type="text"
              value={packName}
              onChange={(e) => setPackName(e.target.value)}
              placeholder="Nom du pack (ex. Stream)"
              className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs text-(--text) outline-none focus:border-(--accent)"
            />
            <select
              value={packAudioId}
              onChange={(e) => setPackAudioId(e.target.value)}
              aria-label="Sortie audio optionnelle du pack"
              className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs text-(--text) outline-none focus:border-(--accent)"
            >
              <option value="">Sortie audio (optionnel)</option>
              {devices.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name}
                </option>
              ))}
            </select>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <select
              value={itemKind}
              onChange={(e) => setItemKind(e.target.value as LaunchTarget["kind"])}
              aria-label="Type de cible"
              className="rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2 py-1.5 text-xs text-(--text)"
            >
              <option value="url">URL</option>
              <option value="app">App (.exe)</option>
              <option value="folder">Dossier</option>
            </select>
            <input
              type="text"
              value={itemValue}
              onChange={(e) => setItemValue(e.target.value)}
              placeholder={
                itemKind === "url"
                  ? "https://..."
                  : itemKind === "app"
                    ? "C:\\...\\app.exe"
                    : "C:\\Users\\..."
              }
              className="min-w-0 flex-1 rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-xs text-(--text) outline-none focus:border-(--accent)"
            />
            <button
              type="button"
              onClick={handleAddDraftItem}
              className="cursor-pointer rounded-lg border border-(--card-border) bg-(--pill-bg) px-2.5 py-1.5 text-[11px] font-medium hover:border-(--card-hover-border)"
            >
              + Cible
            </button>
          </div>

          {draftItems.length > 0 && (
            <ul className="flex flex-col gap-1 text-[11px] text-(--text-muted)">
              {draftItems.map((it, idx) => (
                <li key={`${it.kind}-${idx}`} className="flex items-center justify-between gap-2">
                  <span className="flex min-w-0 items-center gap-1.5 truncate">
                    {it.kind === "url" ? (
                      <Globe size={11} />
                    ) : it.kind === "folder" ? (
                      <FolderOpen size={11} />
                    ) : (
                      <Terminal size={11} />
                    )}
                    <span className="truncate">{targetSummary(it)}</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => setDraftItems((prev) => prev.filter((_, i) => i !== idx))}
                    className="cursor-pointer text-(--text-muted) hover:text-rose-400"
                  >
                    <Trash2 size={11} />
                  </button>
                </li>
              ))}
            </ul>
          )}

          <div className="flex items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => setCapturingPackKey((v) => !v)}
              onKeyDown={(e) => {
                if (!capturingPackKey) return;
                e.preventDefault();
                if (e.key === "Escape") {
                  setCapturingPackKey(false);
                  return;
                }
                const c = comboFromKeyEvent(e);
                if (c) {
                  setPackHotkey(c);
                  setCapturingPackKey(false);
                }
              }}
              className="num cursor-pointer rounded-lg border border-(--card-border) bg-(--card-bg-solid) px-2.5 py-1.5 text-[11px] text-(--text-muted) hover:border-(--card-hover-border)"
            >
              {capturingPackKey ? "Appuyez…" : packHotkey || "Raccourci (optionnel)"}
            </button>
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={!packName.trim()}
              onClick={() => void handleCreatePack()}
              className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-(--accent) px-3 py-1.5 text-xs font-bold text-(--accent-fg) disabled:opacity-40"
            >
              <Plus size={13} /> Créer Pack
            </motion.button>
          </div>
        </div>
      </section>
    </div>
  );
}
