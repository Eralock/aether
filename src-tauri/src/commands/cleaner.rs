//! Commandes IPC du Jalon 3 : purge RAM, fermeture polie, scan & nettoyage `%TEMP%`.
//! Toutes les opérations Win32 / FS / store s'exécutent dans `tokio::task::spawn_blocking`.
use tauri::{AppHandle, Manager};
use tauri_plugin_store::StoreExt;

use crate::core::ram::PurgeResult;
use crate::core::temp_cleaner::{self, CleanResult, TempScan};
use crate::state::AppState;
use crate::win32::memory;

const SETTINGS_FILE: &str = "settings.json";

/// Lit `gamer.autoSwitchGames[].exe` depuis `settings.json`.
/// Retourne `Err` si le store est illisible afin d'éviter un mode fail-open silencieux.
pub fn load_protected_games(app: &AppHandle) -> Result<Vec<String>, String> {
    let store = app
        .store(SETTINGS_FILE)
        .map_err(|err| format!("Impossible d'ouvrir {SETTINGS_FILE} : {err}"))?;
    let Some(gamer) = store.get("gamer") else {
        return Ok(Vec::new());
    };
    let Some(games) = gamer.get("autoSwitchGames").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    Ok(games
        .iter()
        .filter_map(|item| item.get("exe").and_then(|v| v.as_str()))
        .map(str::to_string)
        .collect())
}

/// Synchronise la liste des jeux protégés dans `AppState` (fail-safe : en cas d'erreur
/// de lecture du store, conserve la liste déjà en cache au lieu de la vider).
pub fn sync_protected_games(app: &AppHandle) -> Vec<String> {
    let state = app.state::<AppState>();
    match load_protected_games(app) {
        Ok(games) => {
            *state
                .telemetry
                .protected_games
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = games.clone();
            games
        }
        Err(err) => {
            eprintln!("[aether] lecture jeux protégés échouée (cache conservé) : {err}");
            state
                .telemetry
                .protected_games
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        }
    }
}

#[tauri::command]
pub async fn purge_ram(app: AppHandle) -> Result<PurgeResult, String> {
    tokio::task::spawn_blocking(move || {
        let extra_protected = sync_protected_games(&app);
        memory::purge_user_working_sets(&extra_protected)
    })
    .await
    .map_err(|err| format!("Purge RAM interrompue : {err}"))?
}

#[tauri::command]
pub async fn close_process(app: AppHandle, pid: u32) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let extra_protected = sync_protected_games(&app);
        memory::close_process_politely(pid, &extra_protected)
    })
    .await
    .map_err(|err| format!("Fermeture processus interrompue : {err}"))?
    .map(|_| ())
}

#[tauri::command]
pub async fn scan_temp_files() -> Result<TempScan, String> {
    tokio::task::spawn_blocking(temp_cleaner::scan_temp_files)
        .await
        .map_err(|err| format!("Analyse %TEMP% interrompue : {err}"))?
}

#[tauri::command]
pub async fn clean_temp_files(paths: Vec<String>) -> Result<CleanResult, String> {
    tokio::task::spawn_blocking(move || temp_cleaner::clean_temp_files(&paths))
        .await
        .map_err(|err| format!("Nettoyage %TEMP% interrompu : {err}"))?
}
