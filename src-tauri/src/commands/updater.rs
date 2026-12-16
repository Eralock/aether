//! Auto-updater sécurisé Tauri v2 (signature Ed25519, progression temps réel, redémarrage propre).
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::commands::tools;

/// Résultat d'une vérification de mise à jour retourné au frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub configured: bool,
}

/// Événement `updater:progress` émis vers la fenêtre `main` pendant le téléchargement.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f64,
    pub phase: &'static str,
}

/// Extrait les endpoints configurés dans `tauri.conf.json -> plugins.updater.endpoints`.
fn configured_endpoints(app: &AppHandle) -> Vec<String> {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|v| v.get("endpoints"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Détecte un endpoint non configuré ou placeholder (ex. `TON_PSEUDO_GITHUB`).
pub(crate) fn is_placeholder_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const MARKERS: [&str; 6] = [
        "ton_pseudo_github",
        "your_username",
        "your-org",
        "example.com",
        "placeholder",
        "<user>",
    ];
    MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Indique si au moins un endpoint réel (non placeholder) est configuré.
pub(crate) fn are_endpoints_configured(endpoints: &[String]) -> bool {
    !endpoints.is_empty() && endpoints.iter().all(|ep| !is_placeholder_endpoint(ep))
}

/// Calcule un pourcentage borné `[0.0, 100.0]` à partir des octets téléchargés.
pub(crate) fn compute_download_percent(downloaded: u64, total: Option<u64>) -> f64 {
    match total {
        Some(total_bytes) if total_bytes > 0 => {
            let ratio = (downloaded as f64 / total_bytes as f64) * 100.0;
            ratio.clamp(0.0, 100.0)
        }
        _ => 0.0,
    }
}

/// Transforme une erreur brute de `tauri-plugin-updater` en message français clair.
pub(crate) fn format_updater_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("404") || lower.contains("not found") {
        return "Aucune release publiée n'a été trouvée sur le dépôt configuré (HTTP 404).".to_string();
    }
    if lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("connection refused")
        || lower.contains("network")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("error sending request")
    {
        return "Impossible de joindre le serveur de mises à jour. Vérifiez votre connexion Internet.".to_string();
    }
    if lower.contains("signature") || lower.contains("pubkey") || lower.contains("minisign") {
        return "Échec de vérification de la signature Ed25519 du package de mise à jour.".to_string();
    }
    if lower.contains("release json") || lower.contains("invalid json") || lower.contains("deserialize") {
        return "Le manifeste de mise à jour (latest.json) est invalide ou incomplet.".to_string();
    }
    format!("Erreur lors de la mise à jour : {raw}")
}

/// Vérifie la disponibilité d'une nouvelle version via l'endpoint configuré.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateCheckResult, String> {
    let current_version = app.package_info().version.to_string();
    let endpoints = configured_endpoints(&app);

    if !are_endpoints_configured(&endpoints) {
        return Ok(UpdateCheckResult {
            available: false,
            current_version,
            latest_version: None,
            notes: Some(
                "Le dépôt GitHub de mises à jour n'est pas encore configuré (remplacez TON_PSEUDO_GITHUB dans tauri.conf.json)."
                    .to_string(),
            ),
            date: None,
            configured: false,
        });
    }

    let updater = app
        .updater()
        .map_err(|err| format_updater_error(&err.to_string()))?;

    match updater.check().await {
        Ok(Some(update)) => Ok(UpdateCheckResult {
            available: true,
            current_version,
            latest_version: Some(update.version.clone()),
            notes: update.body.clone(),
            date: update.date.map(|d| d.to_string()),
            configured: true,
        }),
        Ok(None) => Ok(UpdateCheckResult {
            available: false,
            current_version,
            latest_version: None,
            notes: None,
            date: None,
            configured: true,
        }),
        Err(err) => Err(format_updater_error(&err.to_string())),
    }
}

/// Télécharge, vérifie la signature Ed25519, installe la mise à jour et redémarre Aether.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let endpoints = configured_endpoints(&app);
    if !are_endpoints_configured(&endpoints) {
        return Err(
            "Impossible d'installer : le dépôt GitHub de mises à jour n'est pas configuré."
                .to_string(),
        );
    }

    let updater = app
        .updater()
        .map_err(|err| format_updater_error(&err.to_string()))?;

    let update = updater
        .check()
        .await
        .map_err(|err| format_updater_error(&err.to_string()))?
        .ok_or_else(|| "Aether est déjà à jour.".to_string())?;

    let _ = app.emit_to(
        "main",
        "updater:progress",
        UpdateProgress {
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0.0,
            phase: "downloading",
        },
    );

    let downloaded = Arc::new(AtomicU64::new(0));
    let dl_chunk = Arc::clone(&downloaded);
    let dl_finish = Arc::clone(&downloaded);
    let app_chunk = app.clone();
    let app_finish = app.clone();

    update
        .download_and_install(
            move |chunk_length, content_length| {
                let total_dl = dl_chunk
                    .fetch_add(chunk_length as u64, Ordering::Relaxed)
                    .saturating_add(chunk_length as u64);
                let percent = compute_download_percent(total_dl, content_length);
                let _ = app_chunk.emit_to(
                    "main",
                    "updater:progress",
                    UpdateProgress {
                        downloaded_bytes: total_dl,
                        total_bytes: content_length,
                        percent,
                        phase: "downloading",
                    },
                );
            },
            move || {
                let final_bytes = dl_finish.load(Ordering::Relaxed);
                let _ = app_finish.emit_to(
                    "main",
                    "updater:progress",
                    UpdateProgress {
                        downloaded_bytes: final_bytes,
                        total_bytes: Some(final_bytes),
                        percent: 100.0,
                        phase: "installing",
                    },
                );
            },
        )
        .await
        .map_err(|err| format_updater_error(&err.to_string()))?;

    let final_bytes = downloaded.load(Ordering::Relaxed);
    let _ = app.emit_to(
        "main",
        "updater:progress",
        UpdateProgress {
            downloaded_bytes: final_bytes,
            total_bytes: Some(final_bytes),
            percent: 100.0,
            phase: "restarting",
        },
    );

    // Arrêt propre du listener presse-papiers avant redémarrage.
    tools::shutdown_clipboard(&app);
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_download_percent_handles_bounds_and_unknown_total() {
        assert_eq!(compute_download_percent(0, None), 0.0);
        assert_eq!(compute_download_percent(500, None), 0.0);
        assert_eq!(compute_download_percent(500, Some(0)), 0.0);
        assert!((compute_download_percent(250, Some(1000)) - 25.0).abs() < f64::EPSILON);
        assert!((compute_download_percent(1000, Some(1000)) - 100.0).abs() < f64::EPSILON);
        assert!((compute_download_percent(1500, Some(1000)) - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn detects_placeholder_endpoints() {
        assert!(is_placeholder_endpoint(""));
        assert!(is_placeholder_endpoint("   "));
        assert!(is_placeholder_endpoint(
            "https://github.com/TON_PSEUDO_GITHUB/aether/releases/latest/download/latest.json"
        ));
        assert!(is_placeholder_endpoint(
            "https://github.com/your_username/aether/releases/latest/download/latest.json"
        ));
        assert!(!is_placeholder_endpoint(
            "https://github.com/aether-app/aether/releases/latest/download/latest.json"
        ));

        assert!(!are_endpoints_configured(&[]));
        assert!(!are_endpoints_configured(&[
            "https://github.com/TON_PSEUDO_GITHUB/aether/releases/latest/download/latest.json"
                .to_string()
        ]));
        assert!(are_endpoints_configured(&[
            "https://github.com/aether-app/aether/releases/latest/download/latest.json".to_string()
        ]));
    }

    #[test]
    fn formats_updater_errors_in_french() {
        let not_found = format_updater_error("status code 404 Not Found");
        assert!(not_found.contains("404"));

        let offline = format_updater_error("error sending request for url: dns error");
        assert!(offline.contains("connexion Internet"));

        let sig = format_updater_error("signature verification failed");
        assert!(sig.contains("Ed25519"));

        let manifest = format_updater_error("failed to deserialize release json");
        assert!(manifest.contains("latest.json"));

        let generic = format_updater_error("unexpected io error");
        assert!(generic.contains("unexpected io error"));
    }
}
