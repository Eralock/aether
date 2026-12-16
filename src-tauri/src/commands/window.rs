//! Commandes IPC fenêtre, HUD click-through & cycle de vie, helpers partagés avec le tray.
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Size, State, WebviewWindow,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_store::StoreExt;

use crate::state::{AppState, HudAnchor, HudConfig, HudLayout, RuntimeFlags, ThemeId, UiMode};
pub use crate::state::SETTINGS_FILE;
use crate::win32::vibrancy::{self, Backdrop};

pub const HUD_CONFIG_EVENT: &str = "hud:config";

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Main,
    Hud,
}

impl Target {
    fn label(self) -> &'static str {
        match self {
            Target::Main => "main",
            Target::Hud => "hud",
        }
    }
}

fn window_by_label(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    app.get_webview_window(label)
        .ok_or_else(|| format!("fenêtre introuvable: {label}"))
}

fn set_visible_flag(state: &AppState, label: &str, visible: bool) {
    let flag = if label == "hud" {
        &state.hud_visible
    } else {
        &state.main_visible
    };
    flag.store(visible, Ordering::Relaxed);
    state.telemetry_wake.notify_waiters();
}

/// Lit `uiMode` depuis le store (défaut : Normal).
pub fn load_saved_mode(app: &AppHandle) -> UiMode {
    app.store(SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("uiMode"))
        .and_then(|value| value.as_str().and_then(UiMode::from_str_opt))
        .unwrap_or_default()
}

/// Lit `hud` depuis `settings.json` et synchronise le thème actif (`themeId`).
pub fn load_saved_hud_config(app: &AppHandle) -> HudConfig {
    let store = app.store(SETTINGS_FILE).ok();
    let mut cfg = store
        .as_ref()
        .and_then(|s| s.get("hud"))
        .and_then(|value| serde_json::from_value::<HudConfig>(value).ok())
        .unwrap_or_default();
    if let Some(theme) = store
        .as_ref()
        .and_then(|s| s.get("themeId"))
        .and_then(|value| value.as_str().and_then(ThemeId::from_str_opt))
    {
        cfg.theme_id = theme;
    }
    cfg.sanitized()
}

fn persist_mode(app: &AppHandle, mode: UiMode) -> Result<(), String> {
    let store = app.store(SETTINGS_FILE).map_err(|e| e.to_string())?;
    let value = match mode {
        UiMode::Normal => "normal",
        UiMode::Gamer => "gamer",
    };
    store.set("uiMode", json!(value));
    store.save().map_err(|e| e.to_string())
}

fn persist_hud_config(app: &AppHandle, config: &HudConfig) -> Result<(), String> {
    let store = app.store(SETTINGS_FILE).map_err(|e| e.to_string())?;
    let serialized = serde_json::to_value(config).map_err(|e| e.to_string())?;
    store.set("hud", serialized);
    store.save().map_err(|e| e.to_string())
}

/// Calcule `(x, y, width, height)` en pixels logiques selon la disposition, l'ancrage et l'échelle.
pub(crate) fn compute_hud_geometry(
    config: &HudConfig,
    work_x: f64,
    work_y: f64,
    work_w: f64,
    work_h: f64,
) -> (f64, f64, f64, f64) {
    let scale = if config.scale.is_finite() {
        config.scale.clamp(0.85, 1.25)
    } else {
        1.0
    };
    let margin = 14.0;
    let max_w = (work_w - margin * 2.0).max(220.0);
    let max_h = (work_h - margin * 2.0).max(44.0);

    let (base_w, base_h) = match config.layout {
        HudLayout::Bar => (940.0 * scale, 52.0 * scale),
        HudLayout::Panel => (356.0 * scale, 304.0 * scale),
        HudLayout::Compact => (256.0 * scale, 128.0 * scale),
    };

    let width = base_w.min(max_w).ceil();
    let height = base_h.min(max_h).ceil();

    let x = match config.anchor {
        HudAnchor::TopLeft | HudAnchor::BottomLeft => work_x + margin,
        HudAnchor::TopCenter | HudAnchor::BottomCenter => {
            work_x + ((work_w - width) / 2.0).max(margin)
        }
        HudAnchor::TopRight | HudAnchor::BottomRight => {
            work_x + (work_w - width - margin).max(margin)
        }
    };

    let y = match config.anchor {
        HudAnchor::TopLeft | HudAnchor::TopCenter | HudAnchor::TopRight => work_y + margin,
        HudAnchor::BottomLeft | HudAnchor::BottomCenter | HudAnchor::BottomRight => {
            work_y + (work_h - height - margin).max(margin)
        }
    };

    (x.round(), y.round(), width, height)
}

fn active_monitor_logical_work_area(
    app: &AppHandle,
    hud: &WebviewWindow,
) -> (f64, f64, f64, f64) {
    let monitor = app
        .get_webview_window("main")
        .and_then(|main| main.current_monitor().ok().flatten())
        .or_else(|| hud.current_monitor().ok().flatten())
        .or_else(|| hud.primary_monitor().ok().flatten());

    if let Some(mon) = monitor {
        let sf = mon.scale_factor().max(0.5);
        let area = mon.work_area();
        return (
            f64::from(area.position.x) / sf,
            f64::from(area.position.y) / sf,
            f64::from(area.size.width) / sf,
            f64::from(area.size.height) / sf,
        );
    }

    (0.0, 0.0, 1920.0, 1040.0)
}

/// Applique les propriétés Win32 du HUD : toujours au-dessus, sans focus, click-through,
/// redimensionné et ancré sur le moniteur actif selon `layout`, `anchor` et `scale`.
fn apply_hud_window_props(
    app: &AppHandle,
    window: &WebviewWindow,
    config: &HudConfig,
) -> Result<(), String> {
    window
        .set_focusable(false)
        .map_err(|e| format!("HUD non-focusable impossible : {e}"))?;
    let _ = window.set_always_on_top(true);
    window
        .set_ignore_cursor_events(true)
        .map_err(|e| format!("HUD click-through impossible : {e}"))?;

    let (wx, wy, ww, wh) = active_monitor_logical_work_area(app, window);
    let (x, y, width, height) = compute_hud_geometry(config, wx, wy, ww, wh);

    let _ = window.set_size(Size::Logical(LogicalSize::new(width, height)));
    let _ = window.set_position(Position::Logical(LogicalPosition::new(x, y)));
    Ok(())
}

/// Initialise la fenêtre HUD au démarrage (click-through, sans vol de focus, position persistée).
pub fn init_hud_window(app: &AppHandle) {
    let config = load_saved_hud_config(app);
    let state = app.state::<AppState>();
    state.set_hud_config(config.clone());

    if let Some(hud) = app.get_webview_window("hud") {
        if let Err(err) = apply_hud_window_props(app, &hud, &config) {
            eprintln!("[aether] init HUD: {err}");
        }
        let _ = app.emit_to("hud", HUD_CONFIG_EVENT, &config);
        if config.enabled {
            if let Err(err) = show_window(app, "hud") {
                eprintln!("[aether] affichage HUD initial: {err}");
            }
        }
    }
}

/// Applique un mode en mémoire (backdrop + état + événement), sans I/O disque.
fn apply_mode_ui(app: &AppHandle, mode: UiMode) -> Result<RuntimeFlags, String> {
    let state = app.state::<AppState>();
    let backdrop = match app.get_webview_window("main") {
        Some(window) => match mode {
            UiMode::Normal => vibrancy::apply_normal(&window),
            UiMode::Gamer => {
                vibrancy::clear(&window);
                Backdrop::None
            }
        },
        None => Backdrop::None,
    };
    state.set_ui_mode(mode);
    state.set_backdrop(backdrop);
    let flags = state.flags();
    app.emit("mode:changed", flags).map_err(|e| e.to_string())?;
    Ok(flags)
}

/// Applique un mode : backdrop Mica/Acrylic (Normal) ou fond OLED (Gamer), puis notifie l'UI.
/// Si `persist` est vrai (action utilisateur), informe `game_watcher` et persiste en arrière-plan.
pub fn apply_mode(app: &AppHandle, mode: UiMode, persist: bool) -> Result<RuntimeFlags, String> {
    let flags = apply_mode_ui(app, mode)?;
    if persist {
        app.state::<AppState>().record_manual_ui_mode(mode);
        let app_clone = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(err) = persist_mode(&app_clone, mode) {
                eprintln!("[aether] persistance uiMode impossible: {err}");
            }
        });
    }
    Ok(flags)
}

pub fn show_window(app: &AppHandle, label: &str) -> Result<(), String> {
    let window = window_by_label(app, label)?;
    let state = app.state::<AppState>();
    if label == "hud" {
        let cfg = state.hud_config();
        apply_hud_window_props(app, &window, &cfg)?;
        // Jamais de `set_focus()` sur le HUD : ne vole jamais le focus d'un jeu Borderless.
        window.show().map_err(|e| e.to_string())?;
        set_visible_flag(&state, "hud", true);
        let _ = app.emit_to("hud", HUD_CONFIG_EVENT, &cfg);
        let _ = app.emit("mode:changed", state.flags());
    } else {
        window.show().map_err(|e| e.to_string())?;
        if label == "main" {
            window.unminimize().map_err(|e| e.to_string())?;
            window.set_focus().map_err(|e| e.to_string())?;
        }
        set_visible_flag(&state, label, true);
    }
    Ok(())
}

pub fn hide_window(app: &AppHandle, label: &str) -> Result<(), String> {
    let window = window_by_label(app, label)?;
    window.hide().map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    set_visible_flag(&state, label, false);
    if label == "hud" {
        let _ = app.emit("mode:changed", state.flags());
    }
    Ok(())
}

/// Bascule afficher/masquer selon l'état réel (visible et non minimisée).
pub fn toggle_main(app: &AppHandle) -> Result<(), String> {
    let window = window_by_label(app, "main")?;
    let shown = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
    if shown {
        hide_window(app, "main")
    } else {
        show_window(app, "main")
    }
}

#[tauri::command]
pub async fn set_ui_mode(app: AppHandle, mode: UiMode) -> Result<RuntimeFlags, String> {
    let flags = apply_mode_ui(&app, mode)?;
    app.state::<AppState>().record_manual_ui_mode(mode);
    let app_clone = app.clone();
    tokio::task::spawn_blocking(move || persist_mode(&app_clone, mode))
        .await
        .map_err(|err| format!("Persistance uiMode interrompue : {err}"))??;
    Ok(flags)
}

#[tauri::command]
pub fn set_window_visibility(app: AppHandle, target: Target, visible: bool) -> Result<(), String> {
    if visible {
        show_window(&app, target.label())
    } else {
        hide_window(&app, target.label())
    }
}

#[tauri::command]
pub fn set_hud_clickthrough(app: AppHandle, enabled: bool) -> Result<(), String> {
    window_by_label(&app, "hud")?
        .set_ignore_cursor_events(enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn configure_hud(app: AppHandle, config: HudConfig) -> Result<RuntimeFlags, String> {
    let clean = config.sanitized();
    let app_clone = app.clone();
    let to_save = clean.clone();
    tokio::task::spawn_blocking(move || persist_hud_config(&app_clone, &to_save))
        .await
        .map_err(|err| format!("Persistance config HUD interrompue : {err}"))??;

    let state = app.state::<AppState>();
    state.set_hud_config(clean.clone());

    let hud = window_by_label(&app, "hud")?;
    apply_hud_window_props(&app, &hud, &clean)?;
    let _ = app.emit_to("hud", HUD_CONFIG_EVENT, &clean);

    if clean.enabled {
        show_window(&app, "hud")?;
    } else if state.hud_visible.load(Ordering::Relaxed) {
        hide_window(&app, "hud")?;
    }
    Ok(state.flags())
}

#[tauri::command]
pub fn get_hud_config(state: State<'_, AppState>) -> HudConfig {
    state.hud_config()
}

#[tauri::command]
pub fn get_runtime_flags(state: State<'_, AppState>) -> RuntimeFlags {
    state.flags()
}

/// Préférences de démarrage Windows et réduction initiale dans le System Tray.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartSettings {
    pub start_with_windows: bool,
    pub start_minimized: bool,
}

/// Lit `startMinimized` depuis `settings.json` (défaut : `true`).
pub fn load_start_minimized(app: &AppHandle) -> bool {
    app.store(SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("startMinimized"))
        .and_then(|val| val.as_bool())
        .unwrap_or(true)
}

fn load_saved_start_with_windows(app: &AppHandle) -> bool {
    app.store(SETTINGS_FILE)
        .ok()
        .and_then(|store| store.get("startWithWindows"))
        .and_then(|val| val.as_bool())
        .unwrap_or(false)
}

fn persist_autostart_settings(
    app: &AppHandle,
    settings: AutostartSettings,
) -> Result<(), String> {
    let store = app.store(SETTINGS_FILE).map_err(|e| e.to_string())?;
    store.set("startWithWindows", json!(settings.start_with_windows));
    store.set("startMinimized", json!(settings.start_minimized));
    store.save().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_autostart_settings(app: AppHandle) -> Result<AutostartSettings, String> {
    let start_with_windows = app
        .autolaunch()
        .is_enabled()
        .unwrap_or_else(|_| load_saved_start_with_windows(&app));
    let start_minimized = load_start_minimized(&app);
    Ok(AutostartSettings {
        start_with_windows,
        start_minimized,
    })
}

#[tauri::command]
pub async fn set_autostart_settings(
    app: AppHandle,
    start_with_windows: bool,
    start_minimized: bool,
) -> Result<AutostartSettings, String> {
    let autolaunch = app.autolaunch();
    let current = autolaunch.is_enabled().unwrap_or(false);
    if start_with_windows && !current {
        autolaunch
            .enable()
            .map_err(|err| format!("Activation du démarrage Windows impossible : {err}"))?;
    } else if !start_with_windows && current {
        autolaunch
            .disable()
            .map_err(|err| format!("Désactivation du démarrage Windows impossible : {err}"))?;
    }

    let actual_enabled = autolaunch.is_enabled().unwrap_or(start_with_windows);
    let updated = AutostartSettings {
        start_with_windows: actual_enabled,
        start_minimized,
    };

    let app_clone = app.clone();
    tokio::task::spawn_blocking(move || persist_autostart_settings(&app_clone, updated))
        .await
        .map_err(|err| format!("Persistance des réglages de démarrage interrompue : {err}"))??;

    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_geometry_centers_bar_on_top() {
        let cfg = HudConfig {
            layout: HudLayout::Bar,
            anchor: HudAnchor::TopCenter,
            scale: 1.0,
            ..HudConfig::default()
        };
        let (x, y, w, h) = compute_hud_geometry(&cfg, 0.0, 0.0, 1920.0, 1040.0);
        assert_eq!(w, 940.0);
        assert_eq!(h, 52.0);
        assert_eq!(x, 490.0);
        assert_eq!(y, 14.0);
    }

    #[test]
    fn hud_geometry_places_panel_bottom_right_with_scale() {
        let cfg = HudConfig {
            layout: HudLayout::Panel,
            anchor: HudAnchor::BottomRight,
            scale: 1.2,
            ..HudConfig::default()
        };
        let (x, y, w, h) = compute_hud_geometry(&cfg, 1920.0, 0.0, 2560.0, 1400.0);
        assert_eq!(w, (356.0_f64 * 1.2).ceil());
        assert_eq!(h, (304.0_f64 * 1.2).ceil());
        assert_eq!(x, (1920.0 + 2560.0 - w - 14.0).round());
        assert_eq!(y, (1400.0 - h - 14.0).round());
    }

    #[test]
    fn hud_geometry_clamps_bar_width_on_small_display() {
        let cfg = HudConfig {
            layout: HudLayout::Bar,
            anchor: HudAnchor::BottomCenter,
            scale: 1.25,
            ..HudConfig::default()
        };
        let (x, y, w, h) = compute_hud_geometry(&cfg, 0.0, 0.0, 800.0, 600.0);
        assert_eq!(w, 772.0);
        assert_eq!(x, 14.0);
        assert_eq!(y, (600.0 - h - 14.0).round());
    }
}
