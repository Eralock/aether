//! Commande `get_telemetry_snapshot` + boucle `telemetry:tick` (1 Hz visible / 0 Hz masqué).
use std::net::Ipv4Addr;
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::time::{interval, MissedTickBehavior};

use crate::core::telemetry::{TelemetryEngine, TelemetrySnapshot};
use crate::state::{AppState, TelemetryState};
use crate::win32::icmp;

pub const TICK_EVENT: &str = "telemetry:tick";
const TICK: Duration = Duration::from_secs(1);
const FRESH_FOR: Duration = Duration::from_millis(1500);
const PING_TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const PING_TIMEOUT_MS: u32 = 600;

/// Lance une mesure ICMP sur un thread bloquant si aucune n'est en cours.
/// Le résultat sera visible au tick suivant : la cadence 1 Hz n'attend jamais le réseau.
fn request_ping(telemetry: &Arc<TelemetryState>) {
    if !telemetry.ping.try_begin() {
        return;
    }
    let telemetry = Arc::clone(telemetry);
    tauri::async_runtime::spawn_blocking(move || {
        telemetry.ping.finish(icmp::ping(PING_TARGET, PING_TIMEOUT_MS));
    });
}

/// Collecte synchrone (à appeler hors du thread principal / runtime async).
fn collect_blocking(telemetry: &TelemetryState) -> TelemetrySnapshot {
    let protected_games = telemetry
        .protected_games
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let snapshot = {
        let mut guard = telemetry.engine.lock().unwrap_or_else(|e| e.into_inner());
        let engine = guard.get_or_insert_with(TelemetryEngine::new);
        engine.collect(telemetry.ping.get(), &protected_games)
    };
    *telemetry.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), snapshot.clone()));
    snapshot
}

async fn collect(telemetry: Arc<TelemetryState>) -> Result<TelemetrySnapshot, String> {
    request_ping(&telemetry);
    tauri::async_runtime::spawn_blocking(move || collect_blocking(&telemetry))
        .await
        .map_err(|err| format!("collecte télémétrie interrompue : {err}"))
}

#[tauri::command]
pub async fn get_telemetry_snapshot(state: State<'_, AppState>) -> Result<TelemetrySnapshot, String> {
    let telemetry = Arc::clone(&state.telemetry);
    let cached = telemetry
        .last
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(at, _)| at.elapsed() < FRESH_FOR)
        .map(|(_, snap)| snap.clone());
    match cached {
        Some(snapshot) => Ok(snapshot),
        None => collect(telemetry).await,
    }
}

/// Boucle Zero-Overhead : émet `telemetry:tick` à 1 Hz tant que `main` ou `hud` est
/// visible ; sinon s'endort sur `Notify` (0 polling, 0 IPC) jusqu'au prochain réveil.
pub fn spawn_telemetry_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let state = app.state::<AppState>();
            if !state.ui_active() {
                // Enregistrement *avant* la re-vérification : aucun réveil ne peut être perdu.
                let mut notified = pin!(state.telemetry_wake.notified());
                notified.as_mut().enable();
                if !state.ui_active() {
                    state.telemetry.ping.reset();
                    notified.await;
                }
                ticker.reset_immediately();
                continue;
            }
            ticker.tick().await;
            if !state.ui_active() {
                continue;
            }
            match collect(Arc::clone(&state.telemetry)).await {
                Ok(snapshot) => {
                    if let Err(err) = app.emit(TICK_EVENT, &snapshot) {
                        eprintln!("[aether] émission télémétrie: {err}");
                    }
                }
                Err(err) => eprintln!("[aether] {err}"),
            }
        }
    });
}
