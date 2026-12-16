//! Commandes IPC Jalon 5 : Boost Pré-Game, plans d'alimentation avec reprise crash,
//! boucle `game_watcher` 4 s anti-cheat safe, et gestionnaire démarrage `HKCU\Run`.
use std::collections::HashSet;
use std::pin::pin;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tokio::time::{interval, MissedTickBehavior};

use crate::commands::window as win_cmd;
use crate::core::game_watcher::{
    display_game_exe, normalize_game_exe, AutoSwitchGame, GameWatcherMachine, WatcherTransition,
};
use crate::core::ram::{
    collect_protected_pids, is_protected_with_sets, normalize_exe_name, normalize_protected_set,
};
use crate::state::{default_true, AppState, UiMode, SETTINGS_FILE};
use crate::win32::memory;
use crate::win32::power;
use crate::win32::process_snap;
use crate::win32::startup::{self, StartupEntry};

pub const AUTOSWITCH_EVENT: &str = "gamer:autoswitch";
const WATCHER_TICK: Duration = Duration::from_secs(4);

fn default_boost_plan() -> String {
    "high_performance".to_string()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoostConfig {
    #[serde(default = "default_boost_plan")]
    pub boost_power_plan: String,
    #[serde(default)]
    pub close_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub purge_ram: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoostReport {
    pub power_plan_changed: bool,
    pub active_power_guid: Option<String>,
    pub previous_power_guid: Option<String>,
    pub power_note: Option<String>,
    pub closed_apps: Vec<String>,
    pub skipped_apps: Vec<String>,
    pub freed_mb: f64,
    pub trimmed_count: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerRestoreReport {
    pub restored: bool,
    pub previous_guid: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSwitchEvent {
    pub active: bool,
    pub games: Vec<String>,
    pub ui_mode: UiMode,
    pub hud_visible: bool,
    pub power_restored: bool,
    pub boost_report: Option<BoostReport>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamerStatus {
    pub previous_power_guid: Option<String>,
    pub active_games: Vec<String>,
}

/// Champs éditables par l'utilisateur dans `settings.json -> gamer`.
/// `previousPowerGuid` reste strictement autoritatif côté Rust sous `state.power_lock`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamerConfigUpdate {
    pub boost_power_plan: String,
    pub close_apps: Vec<String>,
    pub auto_switch_games: Vec<AutoSwitchGame>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredGamerSection {
    #[serde(default = "default_boost_plan")]
    boost_power_plan: String,
    #[serde(default)]
    close_apps: Vec<String>,
    #[serde(default)]
    auto_switch_games: Vec<AutoSwitchGame>,
    #[serde(default)]
    previous_power_guid: Option<String>,
}

fn read_gamer_section(app: &AppHandle) -> Result<StoredGamerSection, String> {
    let store = app
        .store(SETTINGS_FILE)
        .map_err(|err| format!("Impossible d'ouvrir {SETTINGS_FILE} : {err}"))?;
    let Some(raw) = store.get("gamer") else {
        return Ok(StoredGamerSection::default());
    };
    serde_json::from_value::<StoredGamerSection>(raw)
        .map_err(|err| format!("Section gamer invalide dans {SETTINGS_FILE} : {err}"))
}

fn write_previous_power_guid(app: &AppHandle, guid: Option<String>) -> Result<(), String> {
    let store = app
        .store(SETTINGS_FILE)
        .map_err(|err| format!("Impossible d'ouvrir {SETTINGS_FILE} : {err}"))?;
    let mut gamer_obj = match store.get("gamer") {
        Some(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    match guid {
        Some(value) => {
            gamer_obj.insert("previousPowerGuid".to_string(), json!(value));
        }
        None => {
            gamer_obj.insert("previousPowerGuid".to_string(), Value::Null);
        }
    }
    store.set("gamer", Value::Object(gamer_obj));
    store
        .save()
        .map_err(|err| format!("Impossible de sauvegarder {SETTINGS_FILE} : {err}"))
}

/// Synchronise `autoSwitchGames` dans `AppState` (pour `game_watcher` et la protection RAM/fermeture)
/// et réveille immédiatement la boucle `game_watcher`.
pub fn sync_gamer_config_internal(app: &AppHandle) -> Vec<AutoSwitchGame> {
    let state = app.state::<AppState>();
    let games = match read_gamer_section(app) {
        Ok(section) => section.auto_switch_games,
        Err(err) => {
            eprintln!("[aether] lecture config gamer échouée (cache conservé) : {err}");
            return state
                .auto_switch_games
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
        }
    };

    let protected_exes: Vec<String> = games.iter().map(|g| g.exe.clone()).collect();
    *state
        .telemetry
        .protected_games
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = protected_exes;
    *state
        .auto_switch_games
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = games.clone();
    state.game_watcher_wake.notify_waiters();
    games
}

fn close_configured_apps(
    close_apps: &[String],
    extra_protected: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut closed = Vec::new();
    let mut skipped = Vec::new();
    if close_apps.is_empty() {
        return (closed, skipped);
    }

    let processes = match process_snap::list_processes() {
        Ok(list) => list,
        Err(err) => {
            eprintln!("[aether] snapshot closeApps: {err}");
            return (closed, skipped);
        }
    };

    let normalized_extra = normalize_protected_set(extra_protected);
    let proc_tuples: Vec<(u32, u32, &str)> = processes
        .iter()
        .map(|p| (p.pid, p.parent_pid, p.name.as_str()))
        .collect();
    let protected_pids =
        collect_protected_pids(std::process::id(), &proc_tuples, &normalized_extra);

    let mut seen_targets = HashSet::new();
    for raw_target in close_apps {
        let norm_target = normalize_exe_name(raw_target);
        if norm_target.is_empty() || !seen_targets.insert(norm_target.clone()) {
            continue;
        }
        let label = display_game_exe(&norm_target);

        // Vérifie la liste blanche vitale, anti-cheat et jeux protégés avant tout envoi `WM_CLOSE`.
        if is_protected_with_sets(u32::MAX, &norm_target, &protected_pids, &normalized_extra) {
            skipped.push(format!("{label} (protégé)"));
            continue;
        }

        let matching_pids: Vec<u32> = processes
            .iter()
            .filter(|p| normalize_exe_name(&p.name) == norm_target)
            .map(|p| p.pid)
            .collect();
        if matching_pids.is_empty() {
            continue;
        }

        let mut sent_any = false;
        for pid in matching_pids {
            if protected_pids.contains(&pid) {
                continue;
            }
            if memory::close_process_politely(pid, extra_protected).is_ok() {
                sent_any = true;
            }
        }
        if sent_any {
            closed.push(label);
        } else {
            skipped.push(label);
        }
    }

    (closed, skipped)
}

fn run_pregame_boost_blocking(app: &AppHandle, cfg: BoostConfig) -> Result<BoostReport, String> {
    let state = app.state::<AppState>();

    // 1. Plan d'alimentation (sérialisé via `power_lock`, persiste `previousPowerGuid` AVANT bascule).
    let (power_plan_changed, active_power_guid, previous_power_guid, power_note) = {
        let _guard = state.power_lock.lock().unwrap_or_else(|e| e.into_inner());
        let candidates = power::candidate_schemes(&cfg.boost_power_plan)?;
        if candidates.is_empty() {
            let prev = read_gamer_section(app)
                .ok()
                .and_then(|s| s.previous_power_guid);
            (
                false,
                power::get_active_scheme_guid()
                    .ok()
                    .map(|g| power::format_guid(&g)),
                prev,
                Some("Changement de plan d'alimentation désactivé.".to_string()),
            )
        } else {
            let current_guid = power::get_active_scheme_guid()?;
            let current_str = power::format_guid(&current_guid);
            let existing_prev = read_gamer_section(app)
                .ok()
                .and_then(|s| s.previous_power_guid);

            let already_target = candidates.iter().any(|(_, guid)| *guid == current_guid);
            let mut saved_now = false;
            if !already_target && existing_prev.is_none() {
                write_previous_power_guid(app, Some(current_str.clone()))?;
                saved_now = true;
            }

            let attempt = power::try_switch_to_candidates(&current_guid, &candidates);
            if !attempt.changed && saved_now {
                // Rollback propre : aucun plan n'a changé, inutile de garder `previousPowerGuid`.
                let _ = write_previous_power_guid(app, None);
            }

            let final_prev = if attempt.changed {
                existing_prev.or(Some(current_str))
            } else if saved_now {
                None
            } else {
                existing_prev
            };
            (
                attempt.changed,
                Some(attempt.active_guid),
                final_prev,
                attempt.note,
            )
        }
    };

    // 2. Fermeture polie `WM_CLOSE` des `closeApps` (liste blanche vitale/anti-cheat/jeux protégés).
    let games = sync_gamer_config_internal(app);
    let extra_protected: Vec<String> = games.into_iter().map(|g| g.exe).collect();
    let (closed_apps, skipped_apps) = close_configured_apps(&cfg.close_apps, &extra_protected);

    // 3. Purge RAM (`EmptyWorkingSet` user-mode) si demandée.
    let (freed_mb, trimmed_count) = if cfg.purge_ram {
        match memory::purge_user_working_sets(&extra_protected) {
            Ok(res) => (res.freed_mb, res.trimmed_count),
            Err(err) => {
                eprintln!("[aether] purge RAM pendant Boost Pré-Game: {err}");
                (0.0, 0)
            }
        }
    } else {
        (0.0, 0)
    };

    Ok(BoostReport {
        power_plan_changed,
        active_power_guid,
        previous_power_guid,
        power_note,
        closed_apps,
        skipped_apps,
        freed_mb,
        trimmed_count,
    })
}

fn restore_power_plan_blocking(app: &AppHandle) -> Result<PowerRestoreReport, String> {
    let state = app.state::<AppState>();
    let _guard = state.power_lock.lock().unwrap_or_else(|e| e.into_inner());

    let previous = read_gamer_section(app)
        .ok()
        .and_then(|s| s.previous_power_guid);
    let Some(guid_str) = previous else {
        return Ok(PowerRestoreReport {
            restored: false,
            previous_guid: None,
            message: "Aucun plan d'alimentation précédent à restaurer.".to_string(),
        });
    };

    let guid = match power::parse_guid(&guid_str) {
        Ok(parsed) => parsed,
        Err(err) => {
            // Nettoie le GUID corrompu pour éviter un échec permanent au démarrage.
            let _ = write_previous_power_guid(app, None);
            return Err(err);
        }
    };

    power::set_active_scheme_guid(&guid)?;
    write_previous_power_guid(app, None)?;

    Ok(PowerRestoreReport {
        restored: true,
        previous_guid: Some(guid_str),
        message: "Plan d'alimentation d'origine restauré.".to_string(),
    })
}

/// Reprise après crash au démarrage : si `previousPowerGuid` est non-nul et qu'aucun jeu surveillé
/// ne tourne, restaure proprement le plan d'alimentation d'origine en arrière-plan.
pub fn recover_power_plan_on_startup(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(section) = read_gamer_section(&app) else {
            return;
        };
        if section.previous_power_guid.is_none() {
            return;
        }
        let running = match process_snap::snapshot_normalized_names() {
            Ok(names) => names,
            Err(err) => {
                eprintln!("[aether] reprise alimentation (snapshot): {err}");
                return;
            }
        };
        let game_running = section.auto_switch_games.iter().any(|rule| {
            let norm = normalize_game_exe(&rule.exe);
            !norm.is_empty() && running.contains(&norm)
        });
        if game_running {
            return;
        }
        match restore_power_plan_blocking(&app) {
            Ok(report) if report.restored => {
                let state = app.state::<AppState>();
                let _ = app.emit(
                    AUTOSWITCH_EVENT,
                    AutoSwitchEvent {
                        active: false,
                        games: Vec::new(),
                        ui_mode: state.ui_mode(),
                        hud_visible: state.hud_visible.load(Ordering::Relaxed),
                        power_restored: true,
                        boost_report: None,
                    },
                );
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!("[aether] reprise plan d'alimentation après crash échouée : {err}");
            }
        }
    });
}

fn load_boost_config_from_store(app: &AppHandle) -> BoostConfig {
    match read_gamer_section(app) {
        Ok(section) => BoostConfig {
            boost_power_plan: section.boost_power_plan,
            close_apps: section.close_apps,
            purge_ram: true,
        },
        Err(_) => BoostConfig {
            boost_power_plan: default_boost_plan(),
            close_apps: Vec::new(),
            purge_ram: true,
        },
    }
}

/// Boucle asynchrone dédiée `game_watcher` (4 s), indépendante de la télémétrie Zero-Overhead.
/// N'effectue aucun snapshot tant que `autoSwitchGames` est vide (endormie sur `Notify`).
pub fn spawn_game_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut machine = GameWatcherMachine::new();
        let mut ticker = interval(WATCHER_TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            let configured: Vec<AutoSwitchGame> = {
                let state = app.state::<AppState>();
                let games = state
                    .auto_switch_games
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                games
            };

            // Zéro snapshot quand aucun jeu n'est configuré et aucune session n'est en cours.
            if configured.is_empty() && !machine.is_active() {
                let state = app.state::<AppState>();
                let mut notified = pin!(state.game_watcher_wake.notified());
                notified.as_mut().enable();
                let still_empty = state
                    .auto_switch_games
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_empty();
                if still_empty && !machine.is_active() {
                    notified.await;
                }
                ticker.reset_immediately();
                continue;
            }

            let running = match tauri::async_runtime::spawn_blocking(
                process_snap::snapshot_normalized_names,
            )
            .await
            {
                Ok(Ok(names)) => Some(names),
                Ok(Err(err)) => {
                    eprintln!("[aether] game_watcher snapshot: {err}");
                    None
                }
                Err(err) => {
                    eprintln!("[aether] game_watcher thread: {err}");
                    None
                }
            };

            if let Some(running) = running {
                let (current_mode, current_hud, manual_override) = {
                    let state = app.state::<AppState>();
                    (
                        state.ui_mode(),
                        state.hud_visible.load(Ordering::Relaxed),
                        state.take_manual_ui_mode(),
                    )
                };
                if let Some(manual_mode) = manual_override {
                    machine.notify_manual_mode_change(manual_mode);
                }

                if let Some(transition) =
                    machine.reconcile(&running, &configured, current_mode, current_hud)
                {
                    handle_watcher_transition(&app, transition, &machine).await;
                }
            }

            let state = app.state::<AppState>();
            let mut wake = pin!(state.game_watcher_wake.notified());
            wake.as_mut().enable();
            tokio::select! {
                _ = ticker.tick() => {}
                _ = wake => {
                    ticker.reset_immediately();
                }
            }
        }
    });
}

async fn handle_watcher_transition(
    app: &AppHandle,
    transition: WatcherTransition,
    machine: &GameWatcherMachine,
) {
    let state = app.state::<AppState>();
    *state
        .active_autoswitch_games
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = machine.active_games();

    match transition {
        WatcherTransition::Entered {
            games,
            enable_hud,
            run_boost,
        } => {
            if let Err(err) = win_cmd::apply_mode(app, UiMode::Gamer, false) {
                eprintln!("[aether] auto-switch Gamer: {err}");
            }
            if enable_hud {
                if let Err(err) = win_cmd::show_window(app, "hud") {
                    eprintln!("[aether] auto-switch HUD: {err}");
                }
            }
            let boost_report = if run_boost {
                let app_clone = app.clone();
                let cfg = load_boost_config_from_store(app);
                match tauri::async_runtime::spawn_blocking(move || {
                    run_pregame_boost_blocking(&app_clone, cfg)
                })
                .await
                {
                    Ok(Ok(report)) => Some(report),
                    Ok(Err(err)) => {
                        eprintln!("[aether] auto-switch Boost: {err}");
                        None
                    }
                    Err(err) => {
                        eprintln!("[aether] auto-switch Boost interrompu: {err}");
                        None
                    }
                }
            } else {
                None
            };

            let _ = app.emit(
                AUTOSWITCH_EVENT,
                AutoSwitchEvent {
                    active: true,
                    games,
                    ui_mode: state.ui_mode(),
                    hud_visible: state.hud_visible.load(Ordering::Relaxed),
                    power_restored: false,
                    boost_report,
                },
            );
        }
        WatcherTransition::GamesUpdated {
            games,
            enable_hud,
            run_boost,
        } => {
            if enable_hud {
                if let Err(err) = win_cmd::show_window(app, "hud") {
                    eprintln!("[aether] auto-switch HUD: {err}");
                }
            }
            let boost_report = if run_boost {
                let app_clone = app.clone();
                let cfg = load_boost_config_from_store(app);
                tauri::async_runtime::spawn_blocking(move || {
                    run_pregame_boost_blocking(&app_clone, cfg)
                })
                .await
                .ok()
                .and_then(Result::ok)
            } else {
                None
            };

            let _ = app.emit(
                AUTOSWITCH_EVENT,
                AutoSwitchEvent {
                    active: true,
                    games,
                    ui_mode: state.ui_mode(),
                    hud_visible: state.hud_visible.load(Ordering::Relaxed),
                    power_restored: false,
                    boost_report,
                },
            );
        }
        WatcherTransition::Exited {
            restore_ui_mode,
            hide_hud,
            restore_power_plan,
        } => {
            if let Err(err) = win_cmd::apply_mode(app, restore_ui_mode, false) {
                eprintln!("[aether] restauration mode UI: {err}");
            }
            if hide_hud {
                if let Err(err) = win_cmd::hide_window(app, "hud") {
                    eprintln!("[aether] masquage HUD auto-switch: {err}");
                }
            }
            let power_restored = if restore_power_plan {
                let app_clone = app.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    restore_power_plan_blocking(&app_clone)
                })
                .await
                {
                    Ok(Ok(rep)) => rep.restored,
                    Ok(Err(err)) => {
                        eprintln!("[aether] restauration alimentation: {err}");
                        false
                    }
                    Err(err) => {
                        eprintln!("[aether] restauration alimentation interrompue: {err}");
                        false
                    }
                }
            } else {
                false
            };

            let _ = app.emit(
                AUTOSWITCH_EVENT,
                AutoSwitchEvent {
                    active: false,
                    games: Vec::new(),
                    ui_mode: state.ui_mode(),
                    hud_visible: state.hud_visible.load(Ordering::Relaxed),
                    power_restored,
                    boost_report: None,
                },
            );
        }
    }
}

#[tauri::command]
pub async fn run_pregame_boost(app: AppHandle, cfg: BoostConfig) -> Result<BoostReport, String> {
    tokio::task::spawn_blocking(move || run_pregame_boost_blocking(&app, cfg))
        .await
        .map_err(|err| format!("Boost Pré-Game interrompu : {err}"))?
}

#[tauri::command]
pub async fn restore_power_plan(app: AppHandle) -> Result<PowerRestoreReport, String> {
    tokio::task::spawn_blocking(move || restore_power_plan_blocking(&app))
        .await
        .map_err(|err| format!("Restauration du plan d'alimentation interrompue : {err}"))?
}

#[tauri::command]
pub async fn list_startup_apps() -> Result<Vec<StartupEntry>, String> {
    tokio::task::spawn_blocking(startup::list_startup_apps)
        .await
        .map_err(|err| format!("Lecture des apps au démarrage interrompue : {err}"))?
}

#[tauri::command]
pub async fn set_startup_app(name: String, enabled: bool) -> Result<(), String> {
    tokio::task::spawn_blocking(move || startup::set_startup_app(&name, enabled))
        .await
        .map_err(|err| format!("Mise à jour StartupApproved interrompue : {err}"))?
}

#[tauri::command]
pub fn sync_gamer_config(app: AppHandle) -> Result<(), String> {
    let _ = sync_gamer_config_internal(&app);
    Ok(())
}

/// Met à jour les champs éditables de `gamer` dans `settings.json` de façon atomique sous
/// `state.power_lock`, en préservant intact le `previousPowerGuid` autoritatif côté Rust.
#[tauri::command]
pub async fn save_gamer_config(
    app: AppHandle,
    config: GamerConfigUpdate,
) -> Result<GamerStatus, String> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let previous_power_guid = {
            let _guard = state.power_lock.lock().unwrap_or_else(|e| e.into_inner());
            let store = app
                .store(SETTINGS_FILE)
                .map_err(|err| format!("Impossible d'ouvrir {SETTINGS_FILE} : {err}"))?;
            let mut gamer_obj = match store.get("gamer") {
                Some(Value::Object(map)) => map,
                _ => serde_json::Map::new(),
            };
            let existing_prev = gamer_obj
                .get("previousPowerGuid")
                .and_then(|v| v.as_str())
                .map(str::to_string);

            gamer_obj.insert("boostPowerPlan".to_string(), json!(config.boost_power_plan));
            gamer_obj.insert("closeApps".to_string(), json!(config.close_apps));
            gamer_obj.insert(
                "autoSwitchGames".to_string(),
                serde_json::to_value(&config.auto_switch_games).map_err(|e| e.to_string())?,
            );
            if !gamer_obj.contains_key("previousPowerGuid") {
                gamer_obj.insert("previousPowerGuid".to_string(), Value::Null);
            }

            store.set("gamer", Value::Object(gamer_obj));
            store
                .save()
                .map_err(|err| format!("Impossible de sauvegarder {SETTINGS_FILE} : {err}"))?;
            existing_prev
        };

        let _ = sync_gamer_config_internal(&app);
        let active_games = state
            .active_autoswitch_games
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Ok(GamerStatus {
            previous_power_guid,
            active_games,
        })
    })
    .await
    .map_err(|err| format!("Sauvegarde config gamer interrompue : {err}"))?
}

#[tauri::command]
pub fn get_gamer_status(app: AppHandle) -> GamerStatus {
    let state = app.state::<AppState>();
    let previous_power_guid = read_gamer_section(&app)
        .ok()
        .and_then(|s| s.previous_power_guid);
    let active_games = state
        .active_autoswitch_games
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    GamerStatus {
        previous_power_guid,
        active_games,
    }
}
