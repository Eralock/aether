//! Commandes IPC raccourcis globaux (`RegisterHotKey` via `tauri-plugin-global-shortcut`)
//! et lancement sûr de cibles / Packs de lancement (sans shell arbitraire).
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_store::StoreExt;

use crate::commands::audio as audio_cmd;
use crate::commands::window as win_cmd;
use crate::core::packs::{
    self, HotkeyBinding, HotkeySyncStatus, LaunchPack, LaunchTarget, PackRunReport,
    DEFAULT_PALETTE_HOTKEY,
};
use crate::state::AppState;

/// Flag Win32 `CREATE_NO_WINDOW` : évite tout flash de console lors du lancement direct d'un `.exe`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HotkeyTriggeredPayload {
    id: String,
    combo: String,
    action: String,
}

fn dispatch_hotkey(app: &AppHandle, binding: &HotkeyBinding) {
    let _ = app.emit(
        "hotkey:triggered",
        HotkeyTriggeredPayload {
            id: binding.id.clone(),
            combo: binding.combo.clone(),
            action: binding.action.clone(),
        },
    );

    match binding.action.as_str() {
        "toggle_palette" => {
            if let Err(err) = win_cmd::show_window(app, "main") {
                eprintln!("[aether] affichage main pour palette impossible: {err}");
            }
            if let Err(err) = app.emit("palette:toggle", ()) {
                eprintln!("[aether] émission palette:toggle impossible: {err}");
            }
        }
        "toggle_mode" => {
            let next = app.state::<AppState>().ui_mode().toggled();
            if let Err(err) = win_cmd::apply_mode(app, next, true) {
                eprintln!("[aether] raccourci toggle_mode: {err}");
            }
        }
        "toggle_mic_mute" => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = audio_cmd::toggle_mic_mute_internal(&handle).await {
                    eprintln!("[aether] raccourci toggle_mic_mute: {err}");
                }
            });
        }
        other if other.starts_with("pack:") => {
            let pack_id = other.trim_start_matches("pack:").to_string();
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = run_launch_pack_internal(&handle, pack_id).await {
                    eprintln!("[aether] raccourci pack: {err}");
                }
            });
        }
        _ => {}
    }
}

/// Désenregistre proprement les anciens raccourcis gérés puis enregistre les nouveaux.
/// Une collision sur une combinaison n'empêche jamais l'enregistrement des autres.
pub fn sync_hotkeys_internal(
    app: &AppHandle,
    bindings: Vec<HotkeyBinding>,
) -> Vec<HotkeySyncStatus> {
    let gs = app.global_shortcut();
    let state = app.state::<AppState>();

    {
        let mut managed = state
            .managed_hotkeys
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for old in managed.drain(..) {
            let _ = gs.unregister(old);
        }
    }

    let mut seen_combos: HashSet<String> = HashSet::new();
    let mut newly_registered: Vec<Shortcut> = Vec::new();
    let mut statuses: Vec<HotkeySyncStatus> = Vec::with_capacity(bindings.len());

    for binding in bindings {
        let normalized = match packs::normalize_hotkey(&binding.combo) {
            Ok(norm) => norm,
            Err(err) => {
                statuses.push(HotkeySyncStatus {
                    id: binding.id,
                    combo: binding.combo,
                    normalized: String::new(),
                    registered: false,
                    error: Some(err),
                });
                continue;
            }
        };

        if !seen_combos.insert(normalized.clone()) {
            statuses.push(HotkeySyncStatus {
                id: binding.id,
                combo: binding.combo,
                normalized,
                registered: false,
                error: Some("Combinaison déjà assignée à un autre raccourci Aether".into()),
            });
            continue;
        }

        let shortcut = match normalized.parse::<Shortcut>() {
            Ok(sc) => sc,
            Err(err) => {
                statuses.push(HotkeySyncStatus {
                    id: binding.id,
                    combo: binding.combo,
                    normalized,
                    registered: false,
                    error: Some(format!("Combinaison non reconnue : {err}")),
                });
                continue;
            }
        };

        let binding_for_cb = HotkeyBinding {
            id: binding.id.clone(),
            combo: normalized.clone(),
            action: binding.action.clone(),
        };

        match gs.on_shortcut(shortcut, move |app_handle, _sc, event| {
            if event.state() == ShortcutState::Pressed {
                dispatch_hotkey(app_handle, &binding_for_cb);
            }
        }) {
            Ok(()) => {
                newly_registered.push(shortcut);
                statuses.push(HotkeySyncStatus {
                    id: binding.id,
                    combo: binding.combo,
                    normalized,
                    registered: true,
                    error: None,
                });
            }
            Err(err) => {
                statuses.push(HotkeySyncStatus {
                    id: binding.id,
                    combo: binding.combo,
                    normalized,
                    registered: false,
                    error: Some(format!(
                        "Combinaison déjà utilisée par Windows ou une autre application ({err})"
                    )),
                });
            }
        }
    }

    let mut managed = state
        .managed_hotkeys
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *managed = newly_registered;

    statuses
}

/// Charge les raccourcis + raccourcis de packs depuis `settings.json` et les enregistre au démarrage.
pub fn init_saved_hotkeys(app: &AppHandle) {
    let mut bindings: Vec<HotkeyBinding> = app
        .store(win_cmd::SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("hotkeys"))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    if bindings.is_empty() {
        bindings.push(HotkeyBinding {
            id: "palette".to_string(),
            combo: DEFAULT_PALETTE_HOTKEY.to_string(),
            action: "toggle_palette".to_string(),
        });
    }

    if let Some(packs) = load_launch_packs(app) {
        for pack in packs {
            if let Some(combo) = pack.hotkey.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                bindings.push(HotkeyBinding {
                    id: format!("pack:{}", pack.id),
                    combo: combo.to_string(),
                    action: format!("pack:{}", pack.id),
                });
            }
        }
    }

    let statuses = sync_hotkeys_internal(app, bindings);
    for st in statuses.into_iter().filter(|s| !s.registered) {
        if let Some(err) = st.error {
            eprintln!("[aether] raccourci '{}' ({}) non enregistré: {err}", st.id, st.combo);
        }
    }
}

fn load_launch_packs(app: &AppHandle) -> Option<Vec<LaunchPack>> {
    app.store(win_cmd::SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("launchPacks"))
        .and_then(|v| serde_json::from_value::<Vec<LaunchPack>>(v).ok())
}

fn execute_target(app: &AppHandle, target: &LaunchTarget) -> Result<(), String> {
    match target {
        LaunchTarget::App { path, args } => {
            let exe_path = packs::validate_exe_path(path)?;
            packs::validate_args(args)?;
            Command::new(&exe_path)
                .args(args)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("impossible de lancer {}: {e}", exe_path.display()))?;
            Ok(())
        }
        LaunchTarget::Folder { path } => {
            let folder = packs::validate_folder_path(path)?;
            let folder_str = folder.to_string_lossy().to_string();
            app.opener()
                .open_path(folder_str, None::<&str>)
                .map_err(|e| format!("impossible d'ouvrir le dossier: {e}"))
        }
        LaunchTarget::Url { url } => {
            let valid = packs::validate_url(url)?;
            app.opener()
                .open_url(valid, None::<&str>)
                .map_err(|e| format!("impossible d'ouvrir l'URL: {e}"))
        }
    }
}

pub async fn run_launch_pack_internal(
    app: &AppHandle,
    pack_id: String,
) -> Result<PackRunReport, String> {
    let packs = load_launch_packs(app).unwrap_or_default();
    let pack = packs
        .into_iter()
        .find(|p| p.id == pack_id)
        .ok_or_else(|| format!("Pack de lancement introuvable : {pack_id}"))?;

    let mut errors = Vec::new();
    let mut audio_switched = false;

    if let Some(device_id) = pack
        .audio_device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match audio_cmd::set_default_output_internal(app, device_id.to_string()).await {
            Ok(()) => audio_switched = true,
            Err(err) => errors.push(format!("Audio : {err}")),
        }
    }

    let mut launched = 0usize;
    for target in &pack.items {
        match execute_target(app, target) {
            Ok(()) => launched += 1,
            Err(err) => errors.push(err),
        }
    }

    Ok(PackRunReport {
        pack_id: pack.id,
        pack_name: pack.name,
        launched,
        audio_switched,
        errors,
    })
}

#[tauri::command]
pub fn sync_hotkeys(app: AppHandle, bindings: Vec<HotkeyBinding>) -> Result<Vec<HotkeySyncStatus>, String> {
    Ok(sync_hotkeys_internal(&app, bindings))
}

#[tauri::command]
pub fn launch_target(app: AppHandle, target: LaunchTarget) -> Result<(), String> {
    execute_target(&app, &target)
}

#[tauri::command]
pub async fn run_launch_pack(app: AppHandle, pack_id: String) -> Result<PackRunReport, String> {
    run_launch_pack_internal(&app, pack_id).await
}
