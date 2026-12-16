//! Commandes IPC audio Windows user-mode (exécutées dans `spawn_blocking` pour ne jamais bloquer l'UI).
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::win32::audio_com::{self, AudioDevice, AudioState};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOsdPayload {
    pub kind: String,
    pub muted: Option<bool>,
    pub label: String,
}

fn emit_osd(app: &AppHandle, payload: AudioOsdPayload) {
    if let Err(err) = app.emit("audio:osd", payload) {
        eprintln!("[aether] émission audio:osd impossible: {err}");
    }
}

pub async fn toggle_mic_mute_internal(app: &AppHandle) -> Result<bool, String> {
    let outcome = tokio::task::spawn_blocking(audio_com::toggle_mic_mute)
        .await
        .map_err(|e| format!("tâche audio interrompue: {e}"))??;
    emit_osd(
        app,
        AudioOsdPayload {
            kind: "mic".to_string(),
            muted: Some(outcome.muted),
            label: outcome.label,
        },
    );
    Ok(outcome.muted)
}

pub async fn set_default_output_internal(app: &AppHandle, device_id: String) -> Result<(), String> {
    let label = tokio::task::spawn_blocking(move || audio_com::set_default_output(&device_id))
        .await
        .map_err(|e| format!("tâche audio interrompue: {e}"))??;
    emit_osd(
        app,
        AudioOsdPayload {
            kind: "output".to_string(),
            muted: None,
            label,
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn list_audio_devices() -> Result<Vec<AudioDevice>, String> {
    tokio::task::spawn_blocking(audio_com::list_output_devices)
        .await
        .map_err(|e| format!("tâche audio interrompue: {e}"))?
}

#[tauri::command]
pub async fn get_audio_state() -> Result<AudioState, String> {
    tokio::task::spawn_blocking(audio_com::get_audio_state)
        .await
        .map_err(|e| format!("tâche audio interrompue: {e}"))?
}

#[tauri::command]
pub async fn toggle_mic_mute(app: AppHandle) -> Result<bool, String> {
    toggle_mic_mute_internal(&app).await
}

#[tauri::command]
pub async fn set_default_audio_output(app: AppHandle, device_id: String) -> Result<(), String> {
    set_default_output_internal(&app, device_id).await
}
