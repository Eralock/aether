//! Mica / Acrylic via `window-vibrancy` (user-mode, sans injection ni hook).
use serde::Serialize;
use tauri::WebviewWindow;
use window_vibrancy::{apply_acrylic, apply_mica, clear_acrylic, clear_mica};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    Mica,
    Acrylic,
    #[default]
    None,
}

/// Applique Mica (Windows 11), puis Acrylic en repli. Ne panique jamais :
/// sur un build non supporté, retourne `Backdrop::None` (fond opaque côté CSS).
pub fn apply_normal(window: &WebviewWindow) -> Backdrop {
    if apply_mica(window, None).is_ok() {
        return Backdrop::Mica;
    }
    if apply_acrylic(window, Some((243, 243, 243, 90))).is_ok() {
        return Backdrop::Acrylic;
    }
    Backdrop::None
}

/// Retire tout effet (mode Gamer : fond OLED opaque `#09090B`). Erreurs ignorées volontairement.
pub fn clear(window: &WebviewWindow) {
    let _ = clear_mica(window);
    let _ = clear_acrylic(window);
}
