//! Commandes IPC du Mode Normal : historique presse-papiers RAM-only, réglages Focus et notifications.
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_store::StoreExt;

use crate::core::clipboard::{
    self, clamp_max_entries, ClipEntry, DEFAULT_CLIPBOARD_MAX,
};
use crate::core::packs::LaunchTarget;
use crate::state::{default_true, AppState, SETTINGS_FILE};

const DEFAULT_FOCUS_MINUTES: u32 = 25;
const MIN_FOCUS_MINUTES: u32 = 1;
const MAX_FOCUS_MINUTES: u32 = 180;
const MAX_FOCUS_TOOLS: usize = 16;

fn default_focus_minutes() -> u32 {
    DEFAULT_FOCUS_MINUTES
}

fn default_clipboard_max() -> usize {
    DEFAULT_CLIPBOARD_MAX
}

/// Configuration du mode Normal persistée sous la clé `normal` de `settings.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalConfig {
    #[serde(default = "default_focus_minutes")]
    pub focus_minutes: u32,
    #[serde(default)]
    pub focus_tools: Vec<LaunchTarget>,
    #[serde(default = "default_true")]
    pub clipboard_enabled: bool,
    #[serde(default = "default_clipboard_max")]
    pub clipboard_max: usize,
}

impl Default for NormalConfig {
    fn default() -> Self {
        Self {
            focus_minutes: DEFAULT_FOCUS_MINUTES,
            focus_tools: Vec::new(),
            clipboard_enabled: true,
            clipboard_max: DEFAULT_CLIPBOARD_MAX,
        }
    }
}

impl NormalConfig {
    pub fn sanitized(mut self) -> Self {
        self.focus_minutes = self.focus_minutes.clamp(MIN_FOCUS_MINUTES, MAX_FOCUS_MINUTES);
        self.clipboard_max = clamp_max_entries(self.clipboard_max);
        self.focus_tools.truncate(MAX_FOCUS_TOOLS);
        self
    }
}

/// Charge la section `normal` depuis `settings.json` (fallback sur les valeurs par défaut).
pub fn load_normal_config(app: &AppHandle) -> NormalConfig {
    app.store(SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("normal"))
        .and_then(|val| serde_json::from_value::<NormalConfig>(val).ok())
        .unwrap_or_default()
        .sanitized()
}

fn persist_normal_config(app: &AppHandle, config: &NormalConfig) -> Result<(), String> {
    let store = app.store(SETTINGS_FILE).map_err(|e| e.to_string())?;
    let serialized = serde_json::to_value(config).map_err(|e| e.to_string())?;
    store.set("normal", serialized);
    store.save().map_err(|e| e.to_string())
}

/// Initialise la configuration presse-papiers RAM-only et lance l'écouteur Win32 `HWND_MESSAGE`.
pub fn init_clipboard_listener(app: &AppHandle) {
    let cfg = load_normal_config(app);
    let state = app.state::<AppState>();
    state.clipboard.set_enabled(cfg.clipboard_enabled);
    state.clipboard.set_max_entries(cfg.clipboard_max);
    clipboard::start_listener(app.clone(), Arc::clone(&state.clipboard));
}

/// Arrête proprement l'écouteur presse-papiers lors de la fermeture de l'application.
pub fn shutdown_clipboard(app: &AppHandle) {
    let state = app.state::<AppState>();
    clipboard::stop_listener(&state.clipboard);
}

#[tauri::command]
pub fn get_clipboard_history(state: State<'_, AppState>) -> Result<Vec<ClipEntry>, String> {
    Ok(state.clipboard.list())
}

#[tauri::command]
pub fn clear_clipboard_history(state: State<'_, AppState>) -> Result<(), String> {
    state.clipboard.clear();
    Ok(())
}

#[tauri::command]
pub async fn copy_clip_item(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let text = state
        .clipboard
        .get_text(&id)
        .ok_or_else(|| "Entrée presse-papiers introuvable en mémoire.".to_string())?;
    let armed = state.clipboard.is_enabled();
    if armed {
        state.clipboard.mark_self_copy(text.clone());
    }

    let result = tokio::task::spawn_blocking(move || clipboard::write_clipboard_text(&text))
        .await
        .map_err(|err| format!("Écriture presse-papiers interrompue : {err}"))
        .and_then(|res| res);

    if result.is_err() && armed {
        state.clipboard.clear_self_copy();
    }
    result
}

#[tauri::command]
pub async fn update_normal_settings(
    app: AppHandle,
    config: NormalConfig,
) -> Result<NormalConfig, String> {
    let clean = config.sanitized();
    let state = app.state::<AppState>();
    state.clipboard.set_enabled(clean.clipboard_enabled);
    state.clipboard.set_max_entries(clean.clipboard_max);

    let app_clone = app.clone();
    let to_save = clean.clone();
    tokio::task::spawn_blocking(move || persist_normal_config(&app_clone, &to_save))
        .await
        .map_err(|err| format!("Persistance des réglages Normal interrompue : {err}"))??;

    Ok(clean)
}

#[tauri::command]
pub fn send_focus_notification(
    app: AppHandle,
    title: String,
    body: String,
) -> Result<(), String> {
    let clean_title: String = title.trim().chars().take(100).collect();
    let clean_body: String = body.trim().chars().take(240).collect();
    if clean_title.is_empty() {
        return Err("Titre de notification vide.".to_string());
    }
    app.notification()
        .builder()
        .title(&clean_title)
        .body(&clean_body)
        .show()
        .map_err(|err| format!("Notification Windows impossible : {err}"))
}
