//! Logique métier pure pour les raccourcis globaux et les Packs de lancement.
//! Validation stricte des cibles (zéro shell arbitraire) + normalisation des raccourcis.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_PALETTE_HOTKEY: &str = "Ctrl+Alt+Space";

/// Interpréteurs de commandes ou moteurs de script strictement refusés comme cible `.exe`.
const BLOCKED_EXECUTABLES: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
    "bash.exe",
    "wsl.exe",
    "sh.exe",
    "rundll32.exe",
    "regsvr32.exe",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBinding {
    pub id: String,
    pub combo: String,
    pub action: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeySyncStatus {
    pub id: String,
    pub combo: String,
    pub normalized: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LaunchTarget {
    App {
        path: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Folder {
        path: String,
    },
    Url {
        url: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPack {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub items: Vec<LaunchTarget>,
    #[serde(default)]
    pub audio_device_id: Option<String>,
    #[serde(default)]
    pub hotkey: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRunReport {
    pub pack_id: String,
    pub pack_name: String,
    pub launched: usize,
    pub audio_switched: bool,
    pub errors: Vec<String>,
}

fn contains_control_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Valide strictement une URL (`http://` ou `https://` uniquement, sans caractères de contrôle).
pub fn validate_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL vide".into());
    }
    if contains_control_chars(trimmed) || trimmed.chars().any(char::is_whitespace) {
        return Err("URL invalide : caractères de contrôle ou espaces interdits".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return Err("Schéma d'URL refusé : seuls http:// et https:// sont autorisés".into());
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') {
        return Err("URL invalide : hôte manquant".into());
    }
    Ok(trimmed.to_string())
}

/// Valide qu'un chemin pointe vers un exécutable `.exe` existant et non bloqué.
pub fn validate_exe_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Chemin d'exécutable vide".into());
    }
    if contains_control_chars(trimmed) {
        return Err("Chemin d'exécutable invalide : caractères de contrôle interdits".into());
    }
    let path = PathBuf::from(trimmed);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if ext.as_deref() != Some("exe") {
        return Err("Seuls les fichiers .exe sont autorisés pour lancer une application".into());
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if BLOCKED_EXECUTABLES.contains(&file_name.as_str()) {
        return Err(format!(
            "Exécutable refusé pour des raisons de sécurité : {file_name}"
        ));
    }
    if !path.is_file() {
        return Err(format!("Exécutable introuvable : {}", path.display()));
    }
    Ok(path)
}

/// Valide les arguments passés directement à un exécutable (sans interpréteur shell).
pub fn validate_args(args: &[String]) -> Result<(), String> {
    for arg in args {
        if contains_control_chars(arg) {
            return Err("Argument invalide : caractères de contrôle interdits".into());
        }
    }
    Ok(())
}

/// Valide qu'un chemin pointe vers un dossier existant.
pub fn validate_folder_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Chemin de dossier vide".into());
    }
    if contains_control_chars(trimmed) {
        return Err("Chemin de dossier invalide : caractères de contrôle interdits".into());
    }
    let path = Path::new(trimmed);
    if !path.is_dir() {
        return Err(format!("Dossier introuvable : {}", path.display()));
    }
    Ok(path.to_path_buf())
}

/// Normalise une combinaison clavier vers la forme canonique acceptée par
/// `tauri-plugin-global-shortcut` (ex. `" ctrl + alt + space "` -> `"Ctrl+Alt+Space"`).
/// Exige au moins un modificateur et exactement une touche principale.
pub fn normalize_hotkey(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Raccourci vide".into());
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut super_key = false;
    let mut main_key: Option<String> = None;

    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return Err("Format de raccourci invalide".into());
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "commandorcontrol" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "super" | "win" | "meta" | "cmd" | "command" => super_key = true,
            other => {
                if main_key.is_some() {
                    return Err("Le raccourci ne peut contenir qu'une seule touche principale".into());
                }
                main_key = Some(canonical_key(other)?);
            }
        }
    }

    let key = main_key
        .ok_or_else(|| "Le raccourci doit inclure une touche principale (ex. Space, K, F8)".to_string())?;
    if !(ctrl || alt || shift || super_key) {
        return Err("Le raccourci global doit inclure au moins un modificateur (Ctrl, Alt, Shift ou Super)".into());
    }

    let mut parts = Vec::with_capacity(5);
    if ctrl {
        parts.push("Ctrl".to_string());
    }
    if alt {
        parts.push("Alt".to_string());
    }
    if shift {
        parts.push("Shift".to_string());
    }
    if super_key {
        parts.push("Super".to_string());
    }
    parts.push(key);
    Ok(parts.join("+"))
}

fn canonical_key(lower: &str) -> Result<String, String> {
    if lower.len() == 1 {
        let ch = lower.chars().next().unwrap_or_default();
        if ch.is_ascii_alphabetic() {
            return Ok(ch.to_ascii_uppercase().to_string());
        }
        if ch.is_ascii_digit() {
            return Ok(ch.to_string());
        }
    }
    if let Some(num_str) = lower.strip_prefix('f') {
        if let Ok(n) = num_str.parse::<u8>() {
            if (1..=24).contains(&n) {
                return Ok(format!("F{n}"));
            }
        }
    }
    let mapped = match lower {
        "space" | "spacebar" => "Space",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "escape" | "esc" => "Escape",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        _ => return Err(format!("Touche non prise en charge : {lower}")),
    };
    Ok(mapped.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_http_and_https_urls() {
        assert_eq!(
            validate_url("  https://example.com/path?a=1 ").unwrap(),
            "https://example.com/path?a=1"
        );
        assert_eq!(
            validate_url("http://localhost:3000").unwrap(),
            "http://localhost:3000"
        );
    }

    #[test]
    fn rejects_dangerous_url_schemes_and_shell_strings() {
        for bad in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "ftp://example.com",
            "cmd /c calc.exe",
            "powershell -Command Get-Process",
            "https://example.com/foo bar",
            "https://example.com/\nfoo",
            "https://",
        ] {
            assert!(validate_url(bad).is_err(), "devrait refuser: {bad}");
        }
    }

    #[test]
    fn validates_exe_paths_and_blocks_shells() {
        let current = std::env::current_exe().expect("current_exe");
        assert!(validate_exe_path(&current.to_string_lossy()).is_ok());

        assert!(validate_exe_path("").is_err());
        assert!(validate_exe_path("C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(validate_exe_path("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe").is_err());
        assert!(validate_exe_path("C:\\Program Files\\PowerShell\\7\\pwsh.exe").is_err());
        assert!(validate_exe_path("C:\\Windows\\System32\\mshta.exe").is_err());
        assert!(validate_exe_path("C:\\definitely_not_existing_aether_999.exe").is_err());
        assert!(validate_exe_path("C:\\Windows\\System32\\drivers\\etc\\hosts").is_err());
    }

    #[test]
    fn validates_folder_paths() {
        let tmp = std::env::temp_dir();
        assert!(validate_folder_path(&tmp.to_string_lossy()).is_ok());
        assert!(validate_folder_path("").is_err());
        assert!(validate_folder_path("C:\\non_existent_folder_aether_999").is_err());

        let current = std::env::current_exe().expect("current_exe");
        assert!(validate_folder_path(&current.to_string_lossy()).is_err());
    }

    #[test]
    fn normalizes_hotkeys_and_rejects_invalid_combos() {
        assert_eq!(normalize_hotkey(" ctrl + alt + space ").unwrap(), "Ctrl+Alt+Space");
        assert_eq!(normalize_hotkey("alt+ctrl+f8").unwrap(), "Ctrl+Alt+F8");
        assert_eq!(normalize_hotkey("shift+win+k").unwrap(), "Shift+Super+K");
        assert_eq!(normalize_hotkey("Ctrl+Shift+1").unwrap(), "Ctrl+Shift+1");

        assert!(normalize_hotkey("").is_err());
        assert!(normalize_hotkey("Space").is_err());
        assert!(normalize_hotkey("Ctrl+Alt").is_err());
        assert!(normalize_hotkey("Ctrl+A+B").is_err());
        assert!(normalize_hotkey("Ctrl+Alt+F99").is_err());
        assert!(normalize_hotkey("Ctrl++A").is_err());
    }
}
