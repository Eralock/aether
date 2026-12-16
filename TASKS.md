# Plan d'exécution — Aether (`pc-companion/`, `com.aether.companion`)

## Vérification obligatoire à chaque jalon (depuis `pc-companion/`)
- Rust : `& ..\.agents\scripts\run-filtered.ps1 'cargo check --manifest-path src-tauri/Cargo.toml'` et `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
- Front : `& ..\.agents\scripts\run-filtered.ps1 'npx tsc --noEmit'` et `& ..\.agents\scripts\run-filtered.ps1 'npm run build'`
- Tests Rust (dès le Jalon 2) : `& ..\.agents\scripts\run-filtered.ps1 'cargo test --manifest-path src-tauri/Cargo.toml'`

## Jalon 1 — Squelette Tauri v2, Tray, Thèmes & Store
- [x] Initialiser `pc-companion/` (`Aether`, `com.aether.companion`, 0 UAC) : `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `hud.html`, `src-tauri/{Cargo.toml,tauri.conf.json,build.rs}`.
- [x] Configurer les 7 plugins officiels, `capabilities/{default,hud}.json`, System Tray et fermeture vers tray (`src-tauri/src/{main,lib,state}.rs`, `commands/window.rs`, `win32/vibrancy.rs`).
- [x] Implémenter la fenêtre frameless Mica/Acrylic ↔ Obsidian `#09090B`, le switch animé Normal↔Gamer et la persistance store (`src/{main,App}.tsx`, `styles/tokens.css`, `lib/tauri.ts`, `stores/appStore.ts`, `components/Titlebar.tsx`).
- **Critères** : 2e lancement ramène la fenêtre ; fermeture masque dans le tray ; switch Normal↔Gamer fluide et persisté au redémarrage ; 4 checks verts.

## Jalon 2 — Télémétrie temps réel, Zero-Overhead & Score de Santé
- [x] Implémenter le moteur CPU/cœurs, RAM (utilisée/cache/libre), Disques, Réseau + Ping `IcmpSendEcho`, GPU `nvml-wrapper` + fallback `win32/dxgi_gpu.rs` (`core/{telemetry,health_score}.rs`, `commands/telemetry.rs`).
- [x] Câbler la pause Zero-Overhead (`AtomicBool` + `Notify` dans `state.rs`) passant la télémétrie lourde (`sysinfo`/NVML/ping) à `0 Hz` quand `main` et `hud` sont masqués.
- [x] Construire `stores/telemetryStore.ts` (ring-buffer 60 pts) et `components/BentoTelemetry.tsx` (Normal : Score Santé simple ; Gamer : sparklines complètes).
- **Critères** : 0 événement `telemetry:tick` fenêtre masquée ; fallback GPU sans crash hors NVIDIA ; tests unitaires `health_score` + 4 checks verts.

## Jalon 3 — Purge RAM RAII, Top 5 Processus & Nettoyeur `%TEMP%`
- [x] Implémenter `win32/{raii,memory}.rs` (`OwnedHandle`, `EmptyWorkingSet` utilisateur), liste blanche vitale, Top 5 gourmands et `close_process(pid)` (`WM_CLOSE` poli avant escalade, refus liste blanche) (`core/ram.rs`, `commands/cleaner.rs`).
- [x] Implémenter scan/aperçu et suppression sécurisée `%TEMP%` sans suivre symlinks/jonctions (`core/temp_cleaner.rs`).
- [x] Créer `components/RamCleanerPanel.tsx` + action 1-clic Normal *« Alléger mon PC »*.
- **Critères** : purge RAM affiche les Mo libérés et `close_process` refuse les processus protégés ; `%TEMP%` exige prévisualisation ; audit `deep-review` (sécurité Win32/FS) + 4 checks verts.

## Jalon 4 — Raccourcis globaux, Packs, Command Palette & Audio
- [x] Implémenter raccourcis `RegisterHotKey` (défaut `Ctrl+Alt+Space`, configurable, erreur propre si occupé) et lancement cibles/Packs sans shell arbitraire (`core/packs.rs`, `commands/shortcuts.rs`).
- [x] Implémenter `win32/audio_com.rs` (`ComGuard`, `IMMDeviceEnumerator`, `IAudioEndpointVolume` pour Mute Micro, `IPolicyConfig` avec fallback gracieux pour sortie) et `commands/audio.rs` (`audio:osd`).
- [x] Construire `components/CommandPalette.tsx` (`Ctrl+Alt+Space` via `cmdk`), `ShortcutsPacks.tsx` et `AudioWidget.tsx` (OSD discret).
- **Critères** : `Ctrl+Alt+Space` ouvre la palette depuis toute app ; conflit raccourci remonté proprement ; `ram`/`gamer`/`normal`/`audio`/packs et mute micro opérationnels ; 4 checks verts.

## Jalon 5 — Automatisation Gamer, HUD Click-Through & Démarrage Windows
- [x] Implémenter plans d'alimentation `PowrProf` avec reprise crash `previousPowerGuid` (`win32/power.rs`), Boost Pré-Game et `core/game_watcher.rs` (`win32/process_snap.rs`, 0 `OpenProcess`, boucle lente `4s` active uniquement si `autoSwitchGames` non vide).
- [x] Implémenter gestionnaire démarrage `HKCU\Run` + `StartupApproved` non destructif (`win32/startup.rs`, `commands/gamer.rs`).
- [x] Créer `src/hud-main.tsx`, `components/{HudOverlay,GamerAutomation}.tsx` (fenêtre `hud` always-on-top `set_ignore_cursor_events(true)`).
- **Critères** : lancement `.exe` listé active Gamer+HUD+Boost (même `main` masquée) et fermeture restaure état/plan ; HUD click-through sans vol de focus ; audit `deep-review` (anti-cheat/RAII) + 4 checks verts.

## Jalon 6 — Outils Normal, Polish GPU-only & Packaging NSIS/MSI
- [x] Implémenter historique presse-papiers RAM-only via `AddClipboardFormatListener` sur fenêtre `HWND_MESSAGE` dédiée (`core/clipboard.rs`, `commands/tools.rs`) et `components/NormalTools.tsx` (Focus Pomodoro + outils + presse-papiers).
- [x] Activer `tauri-plugin-autostart`, polir transitions GPU-only (`transform`/`opacity`), vérifier empreinte veille `< 50 Mo` et 0 % GPU masqué.
- [x] Configurer packaging NSIS/MSI (`Aether`, `com.aether.companion`) dans `tauri.conf.json` et exécuter `npx tauri build --no-sign`.
- **Critères** : installateur généré sans erreur ; audit final `deep-review` (mémoire, capabilities, anti-cheat) + 4 checks + tests verts.
