# Architecture — Aether (`pc-companion/`, `com.aether.companion`)

## 1. Arborescence cible
```text
pc-companion/
├── index.html | hud.html | package.json | tsconfig.json | vite.config.ts
├── src/
│   ├── main.tsx                     # Entrée fenêtre principale (Normal / Gamer)
│   ├── hud-main.tsx                 # Entrée légère dédiée à l'Overlay HUD
│   ├── App.tsx                      # Shell frameless, thèmes, écouteurs IPC
│   ├── styles/tokens.css            # Tokens Tailwind v4 (Frost Clean & Obsidian #09090B)
│   ├── lib/tauri.ts                 # Wrappers typés invoke() / listen()
│   ├── stores/{appStore,telemetryStore}.ts # État Zustand + ring-buffer 60 pts
│   └── components/
│       ├── Titlebar.tsx             # Drag region, switch Normal↔Gamer, contrôles tray
│       ├── CommandPalette.tsx       # Palette Ctrl+Alt+Space (cmdk)
│       ├── BentoTelemetry.tsx       # Cartes Bento, sparklines SVG, Score Santé PC
│       ├── RamCleanerPanel.tsx      # Purge RAM + Top 5 processus + aperçu %TEMP%
│       ├── AudioWidget.tsx          # Switch sortie audio + Mute Micro + OSD discret
│       ├── ShortcutsPacks.tsx       # Raccourcis globaux + Packs de lancement
│       ├── GamerAutomation.tsx      # Boost Pré-Game, Auto-Switch .exe, Startup Win
│       ├── NormalTools.tsx          # Mode Focus Pomodoro + historique presse-papiers
│       └── HudOverlay.tsx           # Mini-HUD temps réel (fenêtre hud.html)
└── src-tauri/
    ├── Cargo.toml | tauri.conf.json | build.rs
    ├── capabilities/{default.json,hud.json} # Permissions minimales par fenêtre
    └── src/
        ├── main.rs | lib.rs         # Bootstrap Tauri v2, tray, 7 plugins officiels
        ├── state.rs                 # AppState (AtomicBool visibilité, Notify, guards)
        ├── commands/                # Handlers #[tauri::command] minces
        │   └── {window,telemetry,cleaner,shortcuts,audio,gamer,tools}.rs
        ├── core/                    # Logique métier pure (testable unitairement)
        │   └── {telemetry,health_score,ram,temp_cleaner,packs,game_watcher,clipboard}.rs
        └── win32/                   # Wrappers Win32/COM isolés & RAII strict
            └── {raii,vibrancy,dxgi_gpu,memory,audio_com,power,startup,process_snap}.rs
```

## 2. Contrats IPC (`#[tauri::command]` & événements)
- **Identité & Plugins** : `Aether` (`com.aether.companion`), 100 % utilisateur standard sans élévation UAC. Plugins : `single-instance`, `store`, `autostart`, `global-shortcut`, `positioner`, `notification`, `opener` (`tauri-plugin-shell` exclu).
- **Fenêtre & Cycle de vie** : `set_ui_mode(mode: "normal"|"gamer")`, `set_window_visibility(target: "main"|"hud", visible: bool)`, `set_hud_clickthrough(enabled: bool)`, `get_runtime_flags()`.
- **Télémétrie** : `get_telemetry_snapshot() -> TelemetrySnapshot` (CPU global/cœurs, RAM utilisée/cache/libre, GPU NVML ou fallback DXGI `%`/`VRAM`/`temp?`/`fan?`, disques, réseau RX/TX + ping `IcmpSendEcho`, `healthScore` 0–100, `topProcesses[5]`).
- **RAM, Processus & `%TEMP%`** : `purge_ram() -> PurgeResult { freedMb, trimmedCount, skippedProtected }`, `close_process(pid: u32) -> Result<(), String>` (fermeture polie `WM_CLOSE` avant escalade, refus liste blanche), `scan_temp_files() -> TempScan`, `clean_temp_files(paths: Vec<String>) -> CleanResult`.
- **Raccourcis & Packs** : `sync_hotkeys(bindings: Vec<HotkeyBinding>)` (erreur propre si raccourci occupé), `launch_target(target: LaunchTarget)`, `run_launch_pack(packId: String)`.
- **Audio** : `list_audio_devices() -> Vec<AudioDevice>`, `set_default_audio_output(deviceId: String)` (`IPolicyConfig` + fallback gracieux), `toggle_mic_mute() -> bool` (`IAudioEndpointVolume`), `get_audio_state() -> AudioState`.
- **Gamer & Startup** : `run_pregame_boost(cfg: BoostConfig) -> BoostReport`, `restore_power_plan()`, `list_startup_apps() -> Vec<StartupEntry>`, `set_startup_app(name: String, enabled: bool)`.
- **Outils Normal** : `get_clipboard_history() -> Vec<ClipEntry>`, `clear_clipboard_history()`, `copy_clip_item(id: String)`.
- **Événements (Rust -> UI)** : `telemetry:tick` (1 Hz si `main` ou `hud` visible, 0 Hz sinon), `mode:changed`, `audio:osd`, `gamer:autoswitch`, `hotkey:triggered`, `clipboard:updated`, `palette:toggle`.

## 3. Schéma du store local (`%APPDATA%/com.aether.companion/settings.json`)
```json
{
  "schemaVersion": 1,
  "uiMode": "normal",
  "startWithWindows": false,
  "startMinimized": true,
  "hud": { "enabled": false, "x": 16, "y": 16, "opacity": 0.85, "metrics": ["cpu","gpu","ram","ping"] },
  "hotkeys": [{ "id": "palette", "combo": "Ctrl+Alt+Space", "action": "toggle_palette" }],
  "launchPacks": [{ "id": "fps", "name": "Session FPS", "items": [], "audioDeviceId": null, "hotkey": null }],
  "gamer": {
    "boostPowerPlan": "high_performance",
    "closeApps": ["chrome.exe", "slack.exe"],
    "autoSwitchGames": [{ "exe": "valorant.exe", "enableHud": true, "runBoost": true }],
    "previousPowerGuid": null
  },
  "normal": { "focusMinutes": 25, "focusTools": [], "clipboardEnabled": true, "clipboardMax": 25 }
}
```

## 4. Garanties Anti-Cheat, Zero-Overhead & RAII Win32
- **Zéro surface anti-cheat & zéro UAC** : aucun pilote noyau (`WinRing0` banni), aucune injection DLL, aucun hook `WH_KEYBOARD_LL`/`WH_MOUSE_LL`. Raccourcis via `RegisterHotKey`, HUD via fenêtre Tauri `WS_EX_TRANSPARENT`, ping via `IcmpSendEcho`, démarrage via `HKCU\Run`, presse-papiers via `AddClipboardFormatListener` sur sa propre fenêtre message-only (`HWND_MESSAGE`) sans bloquer la boucle Tauri.
- **Purge RAM & fermeture polie** : `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA)` + `K32EmptyWorkingSet` (processus utilisateur) et `close_process` via `WM_CLOSE` avant escalade, filtrés par liste blanche vitale (`System`, `csrss`, `lsass`, `services`, `svchost`, `dwm`, `explorer`, anti-cheats `vgk`/`vgc`/`EasyAntiCheat`/`BEService`, jeux actifs, self).
- **Zero-Overhead vs `game_watcher`** : quand `main` et `hud` sont masqués, seule la télémétrie lourde (`sysinfo`/NVML/ping) passe à `0 Hz` via `AtomicBool` + `Notify` ; `game_watcher` (`CreateToolhelp32Snapshot`, 0 `OpenProcess`) tourne sur sa propre boucle lente (`4s`) **uniquement** si `autoSwitchGames` est non vide.
- **RAII & reprise sur crash** : `OwnedHandle` (`CloseHandle`), `ComGuard` (`CoUninitialize`), `RegKeyGuard` (`RegCloseKey`) ; `previousPowerGuid` persisté pour restaurer le plan d'alimentation après crash.
- **Sécurité FS & vie privée** : `%TEMP%` canonicalisé sans suivre symlinks/jonctions ; historique presse-papiers texte conservé uniquement en RAM.
