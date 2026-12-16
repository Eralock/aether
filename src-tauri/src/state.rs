//! État partagé de l'application (visibilité des fenêtres, mode UI, backdrop).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::Shortcut;
use tokio::sync::Notify;

use crate::core::clipboard::ClipboardRuntime;
use crate::core::game_watcher::AutoSwitchGame;
use crate::core::telemetry::{PingCache, TelemetryEngine, TelemetrySnapshot};
use crate::win32::vibrancy::Backdrop;

pub const SETTINGS_FILE: &str = "settings.json";

pub(crate) fn default_true() -> bool {
    true
}

/// État de la télémétrie lourde, partagé (via `Arc`) avec les threads bloquants.
#[derive(Default)]
pub struct TelemetryState {
    /// Moteur créé paresseusement au 1er tick (NVML/DXGI hors du démarrage).
    pub engine: Mutex<Option<TelemetryEngine>>,
    pub ping: PingCache,
    /// Dernier instantané émis (réutilisé par `get_telemetry_snapshot` s'il est frais).
    pub last: Mutex<Option<(Instant, TelemetrySnapshot)>>,
    /// Jeux configurés dans `gamer.autoSwitchGames` (protégés comme la liste blanche).
    pub protected_games: Mutex<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiMode {
    #[default]
    Normal,
    Gamer,
}

impl UiMode {
    pub fn toggled(self) -> Self {
        match self {
            UiMode::Normal => UiMode::Gamer,
            UiMode::Gamer => UiMode::Normal,
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(UiMode::Normal),
            "gamer" => Some(UiMode::Gamer),
            _ => None,
        }
    }
}

/// Instantané sérialisable envoyé au frontend.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeFlags {
    pub ui_mode: UiMode,
    pub main_visible: bool,
    pub hud_visible: bool,
    pub backdrop: Backdrop,
}

/// Thème visuel sélectionné (`settings.json` -> `themeId` et synchronisé dans `HudConfig`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    #[default]
    SteamDeep,
    ObsidianOled,
    FrostClean,
    CrimsonEsport,
}

impl ThemeId {
    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "steam-deep" => Some(ThemeId::SteamDeep),
            "obsidian-oled" => Some(ThemeId::ObsidianOled),
            "frost-clean" => Some(ThemeId::FrostClean),
            "crimson-esport" => Some(ThemeId::CrimsonEsport),
            _ => None,
        }
    }
}

/// Disposition visuelle du HUD overlay (`bar` | `panel` | `compact`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HudLayout {
    #[default]
    Bar,
    Panel,
    Compact,
}

/// Ancrage écran du HUD overlay sur le moniteur actif.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HudAnchor {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    BottomCenter,
    BottomLeft,
    BottomRight,
}

/// Configuration de la fenêtre Overlay HUD (`settings.json` -> `hud`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub layout: HudLayout,
    #[serde(default)]
    pub anchor: HudAnchor,
    #[serde(default = "default_hud_pos")]
    pub x: i32,
    #[serde(default = "default_hud_pos")]
    pub y: i32,
    #[serde(default = "default_hud_opacity")]
    pub opacity: f64,
    #[serde(default = "default_hud_scale")]
    pub scale: f64,
    #[serde(default)]
    pub theme_id: ThemeId,
    #[serde(default = "default_hud_metrics")]
    pub metrics: Vec<String>,
}

fn default_hud_pos() -> i32 {
    16
}

fn default_hud_opacity() -> f64 {
    0.9
}

fn default_hud_scale() -> f64 {
    1.0
}

fn default_hud_metrics() -> Vec<String> {
    vec![
        "cpu".to_string(),
        "gpu".to_string(),
        "ram".to_string(),
        "net".to_string(),
        "ping".to_string(),
        "clock".to_string(),
    ]
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            layout: HudLayout::default(),
            anchor: HudAnchor::default(),
            x: default_hud_pos(),
            y: default_hud_pos(),
            opacity: default_hud_opacity(),
            scale: default_hud_scale(),
            theme_id: ThemeId::default(),
            metrics: default_hud_metrics(),
        }
    }
}

impl HudConfig {
    /// Borne position, opacité, échelle et métriques autorisées.
    pub fn sanitized(mut self) -> Self {
        self.x = self.x.clamp(0, 7680);
        self.y = self.y.clamp(0, 4320);
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.25, 1.0)
        } else {
            default_hud_opacity()
        };
        self.scale = if self.scale.is_finite() {
            (self.scale.clamp(0.85, 1.25) * 100.0).round() / 100.0
        } else {
            default_hud_scale()
        };
        let allowed = ["cpu", "gpu", "ram", "net", "ping", "clock"];
        let mut clean = Vec::new();
        for metric in self.metrics {
            let lower = metric.trim().to_lowercase();
            if allowed.contains(&lower.as_str()) && !clean.contains(&lower) {
                clean.push(lower);
            }
        }
        if clean.is_empty() {
            clean.push("cpu".to_string());
            clean.push("ram".to_string());
        }
        self.metrics = clean;
        self
    }
}

pub struct AppState {
    pub main_visible: AtomicBool,
    pub hud_visible: AtomicBool,
    /// Réveille la télémétrie lourde quand la visibilité change (Zero-Overhead).
    pub telemetry_wake: Notify,
    /// Réveille `game_watcher` dès que `autoSwitchGames` change (0 snapshot si vide).
    pub game_watcher_wake: Notify,
    pub telemetry: Arc<TelemetryState>,
    /// Historique presse-papiers 100 % RAM-only et état de l'écouteur Win32.
    pub clipboard: Arc<ClipboardRuntime>,
    /// Raccourcis globaux actuellement enregistrés par Aether (désenregistrés avant chaque sync).
    pub managed_hotkeys: Mutex<Vec<Shortcut>>,
    /// Jeux configurés pour l'auto-switch Gamer (synchronisés depuis `settings.json`).
    pub auto_switch_games: Mutex<Vec<AutoSwitchGame>>,
    /// Jeux actuellement détectés par `game_watcher`.
    pub active_autoswitch_games: Mutex<Vec<String>>,
    /// Sérialise les lectures/écritures de plan d'alimentation et `previousPowerGuid`.
    pub power_lock: Mutex<()>,
    /// Dernier changement manuel de `uiMode` (pour informer `game_watcher` en cours de session).
    manual_mode_override: Mutex<Option<UiMode>>,
    hud_config: Mutex<HudConfig>,
    ui_mode: Mutex<UiMode>,
    backdrop: Mutex<Backdrop>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            main_visible: AtomicBool::new(false),
            hud_visible: AtomicBool::new(false),
            telemetry_wake: Notify::new(),
            game_watcher_wake: Notify::new(),
            telemetry: Arc::new(TelemetryState::default()),
            clipboard: Arc::new(ClipboardRuntime::default()),
            managed_hotkeys: Mutex::new(Vec::new()),
            auto_switch_games: Mutex::new(Vec::new()),
            active_autoswitch_games: Mutex::new(Vec::new()),
            power_lock: Mutex::new(()),
            manual_mode_override: Mutex::new(None),
            hud_config: Mutex::new(HudConfig::default()),
            ui_mode: Mutex::new(UiMode::Normal),
            backdrop: Mutex::new(Backdrop::None),
        }
    }
}

impl AppState {
    pub fn record_manual_ui_mode(&self, mode: UiMode) {
        *self
            .manual_mode_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(mode);
        self.game_watcher_wake.notify_waiters();
    }

    pub fn take_manual_ui_mode(&self) -> Option<UiMode> {
        self.manual_mode_override
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn hud_config(&self) -> HudConfig {
        self.hud_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_hud_config(&self, config: HudConfig) {
        *self.hud_config.lock().unwrap_or_else(|e| e.into_inner()) = config;
    }

    pub fn ui_mode(&self) -> UiMode {
        *self.ui_mode.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_ui_mode(&self, mode: UiMode) {
        *self.ui_mode.lock().unwrap_or_else(|e| e.into_inner()) = mode;
    }

    pub fn backdrop(&self) -> Backdrop {
        *self.backdrop.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_backdrop(&self, backdrop: Backdrop) {
        *self.backdrop.lock().unwrap_or_else(|e| e.into_inner()) = backdrop;
    }

    /// Vrai si la télémétrie lourde doit tourner (`main` ou `hud` visible).
    pub fn ui_active(&self) -> bool {
        self.main_visible.load(Ordering::Relaxed) || self.hud_visible.load(Ordering::Relaxed)
    }

    pub fn flags(&self) -> RuntimeFlags {
        RuntimeFlags {
            ui_mode: self.ui_mode(),
            main_visible: self.main_visible.load(Ordering::Relaxed),
            hud_visible: self.hud_visible.load(Ordering::Relaxed),
            backdrop: self.backdrop(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_config_deserializes_legacy_payload_with_defaults() {
        let legacy = serde_json::json!({
            "enabled": true,
            "x": 24,
            "y": 32,
            "opacity": 0.8,
            "metrics": ["cpu", "gpu", "ram", "ping"]
        });
        let cfg: HudConfig = serde_json::from_value(legacy).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.layout, HudLayout::Bar);
        assert_eq!(cfg.anchor, HudAnchor::TopCenter);
        assert_eq!(cfg.theme_id, ThemeId::SteamDeep);
        assert!((cfg.scale - 1.0).abs() < f64::EPSILON);
        assert_eq!(cfg.metrics, vec!["cpu", "gpu", "ram", "ping"]);
    }

    #[test]
    fn hud_config_sanitizes_scale_opacity_and_metrics() {
        let raw = HudConfig {
            enabled: true,
            layout: HudLayout::Panel,
            anchor: HudAnchor::BottomRight,
            x: -50,
            y: 99999,
            opacity: 2.5,
            scale: 0.4,
            theme_id: ThemeId::CrimsonEsport,
            metrics: vec![
                "CPU".into(),
                "invalid".into(),
                "cpu".into(),
                "net".into(),
                "clock".into(),
            ],
        };
        let clean = raw.sanitized();
        assert_eq!(clean.x, 0);
        assert_eq!(clean.y, 4320);
        assert!((clean.opacity - 1.0).abs() < f64::EPSILON);
        assert!((clean.scale - 0.85).abs() < f64::EPSILON);
        assert_eq!(clean.metrics, vec!["cpu", "net", "clock"]);
    }
}
