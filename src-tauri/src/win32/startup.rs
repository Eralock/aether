//! Gestionnaire d'applications au démarrage Windows (`HKCU\Run` + `StartupApproved\Run`).
//! 100 % utilisateur standard (0 UAC), activation/désactivation non destructive via blob 12 octets,
//! handles de registre fermés via `RegKeyGuard` RAII (`RegCloseKey` dans `Drop`).
use serde::Serialize;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
};
use windows::Win32::System::Registry::{
    RegCreateKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

pub use crate::win32::raii::RegKeyGuard;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Valeur binaire standard 12 octets pour une entrée activée (`02 00 ...`).
pub const STARTUP_ENABLED_BLOB: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Valeur binaire standard 12 octets pour une entrée désactivée (`03 00 ...`).
pub const STARTUP_DISABLED_BLOB: [u8; 12] = [0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub enabled: bool,
}

/// Encode l'état activé/désactivé dans le blob binaire standard de 12 octets de Windows
/// (`02 00...` pour activé, `03 00...` pour désactivé).
pub fn encode_startup_approved(enabled: bool) -> [u8; 12] {
    if enabled {
        STARTUP_ENABLED_BLOB
    } else {
        STARTUP_DISABLED_BLOB
    }
}

/// Décode le blob `StartupApproved\Run` :
/// - Absent ou corrompu (`< 12` octets) -> `true` (comportement par défaut Windows pour `HKCU\Run`).
/// - Bit 0 du premier octet == 0 (`0x02`, `0x06`, `0x00`) -> `true` (activé).
/// - Bit 0 du premier octet == 1 (`0x03`, `0x01`, `0x07`) -> `false` (désactivé).
pub fn decode_startup_approved(blob: Option<&[u8]>) -> bool {
    match blob {
        Some(bytes) if bytes.len() >= 12 => (bytes[0] & 0x01) == 0,
        _ => true,
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn decode_reg_string(bytes: &[u8]) -> String {
    let mut wide = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        wide.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

fn open_hkcu_key(subkey: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<Option<RegKeyGuard>, String> {
    let wide = to_wide_nul(subkey);
    let mut raw = HKEY::default();
    // SAFETY: `wide` est terminé par NUL et `raw` est une variable locale valide.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            Some(0),
            access,
            &mut raw,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Impossible d'ouvrir HKCU\\{subkey} (code {}).",
            status.0
        ));
    }
    // SAFETY: `raw` vient d'un `RegOpenKeyExW` réussi et n'est détenu par personne d'autre.
    let guard = unsafe { RegKeyGuard::new(raw) }
        .ok_or_else(|| format!("Handle de registre invalide pour HKCU\\{subkey}."))?;
    Ok(Some(guard))
}

fn create_or_open_hkcu_key(
    subkey: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<RegKeyGuard, String> {
    let wide = to_wide_nul(subkey);
    let mut raw = HKEY::default();
    // SAFETY: `wide` est terminé par NUL, `raw` est local ; la clé est créée ou ouverte sous HKCU.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            access,
            None,
            &mut raw,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Impossible d'ouvrir/créer HKCU\\{subkey} (code {}).",
            status.0
        ));
    }
    // SAFETY: `raw` vient d'un `RegCreateKeyExW` réussi et appartient exclusivement au garde.
    unsafe { RegKeyGuard::new(raw) }
        .ok_or_else(|| format!("Handle de registre invalide pour HKCU\\{subkey}."))
}

fn query_binary_value(key: &RegKeyGuard, name: &str) -> Option<Vec<u8>> {
    let wide_name = to_wide_nul(name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut size: u32 = 0;
    // SAFETY: interrogation de la taille requise sur une clé ouverte valide.
    let status = unsafe {
        RegQueryValueExW(
            key.raw(),
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || value_type != REG_BINARY || size == 0 || size > 4096 {
        return None;
    }

    let mut buf = vec![0u8; size as usize];
    // SAFETY: `buf` a exactement la taille `size` demandée par Windows.
    let status = unsafe {
        RegQueryValueExW(
            key.raw(),
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || value_type != REG_BINARY {
        return None;
    }
    buf.truncate((size as usize).min(buf.len()));
    Some(buf)
}

fn run_entry_exists(run_key: &RegKeyGuard, name: &str) -> bool {
    let wide_name = to_wide_nul(name);
    let mut value_type = REG_VALUE_TYPE(0);
    // SAFETY: vérification en lecture seule de l'existence de la valeur dans `HKCU\Run`.
    let status = unsafe {
        RegQueryValueExW(
            run_key.raw(),
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            None,
        )
    };
    status == ERROR_SUCCESS && (value_type == REG_SZ || value_type == REG_EXPAND_SZ)
}

/// Liste les entrées `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` croisées avec
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`.
pub fn list_startup_apps() -> Result<Vec<StartupEntry>, String> {
    let Some(run_key) = open_hkcu_key(RUN_SUBKEY, KEY_READ)? else {
        return Ok(Vec::new());
    };
    // `ERROR_FILE_NOT_FOUND` retourne déjà `Ok(None)` ; toute autre erreur (ex. `ERROR_ACCESS_DENIED`)
    // est propagée au lieu d'afficher faussement toutes les entrées comme activées.
    let approved_key = open_hkcu_key(APPROVED_SUBKEY, KEY_READ)?;

    let mut entries = Vec::new();
    let mut index: u32 = 0;

    loop {
        let mut name_buf = vec![0u16; 512];
        let mut data_buf = vec![0u8; 2048];
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut raw_type: u32 = 0;

        // SAFETY: `run_key` est valide ; `name_buf`/`data_buf` correspondent aux longueurs passées.
        let mut status = unsafe {
            RegEnumValueW(
                run_key.raw(),
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut raw_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };

        if status == ERROR_MORE_DATA {
            let needed_data = (data_len as usize).saturating_add(4).min(65536);
            name_buf.resize(1024, 0);
            data_buf.resize(needed_data, 0);
            name_len = name_buf.len() as u32;
            data_len = data_buf.len() as u32;
            // SAFETY: seconde tentative avec buffers agrandis.
            status = unsafe {
                RegEnumValueW(
                    run_key.raw(),
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut raw_type),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                )
            };
        }

        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        index = index.saturating_add(1);
        if status != ERROR_SUCCESS {
            continue;
        }

        let val_type = REG_VALUE_TYPE(raw_type);
        if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
            continue;
        }

        let used_name = (name_len as usize).min(name_buf.len());
        let name = String::from_utf16_lossy(&name_buf[..used_name]);
        if name.trim().is_empty() {
            continue;
        }
        let used_data = (data_len as usize).min(data_buf.len());
        let command = decode_reg_string(&data_buf[..used_data]);
        let approved_blob = approved_key
            .as_ref()
            .and_then(|key| query_binary_value(key, &name));
        let enabled = decode_startup_approved(approved_blob.as_deref());

        entries.push(StartupEntry {
            name,
            command,
            enabled,
        });
    }

    entries.sort_by_key(|e| e.name.to_lowercase());
    Ok(entries)
}

/// Active ou désactive une application au démarrage de manière **non destructive** :
/// écrit le blob binaire 12 octets (`02 00...` / `03 00...`) dans `StartupApproved\Run`
/// sans jamais modifier ni supprimer l'entrée dans `HKCU\Run`.
pub fn set_startup_app(name: &str, enabled: bool) -> Result<(), String> {
    if name.trim().is_empty() || name.contains('\0') {
        return Err("Nom d'entrée de démarrage invalide.".to_string());
    }

    let run_key = open_hkcu_key(RUN_SUBKEY, KEY_QUERY_VALUE)?
        .ok_or_else(|| "La clé HKCU\\Run est introuvable.".to_string())?;
    if !run_entry_exists(&run_key, name) {
        return Err(format!(
            "Entrée '{name}' introuvable dans HKCU\\Run : modification refusée."
        ));
    }

    let approved_key = create_or_open_hkcu_key(APPROVED_SUBKEY, KEY_SET_VALUE)?;
    let wide_name = to_wide_nul(name);
    let blob = encode_startup_approved(enabled);

    // SAFETY: `approved_key` est ouvert avec `KEY_SET_VALUE`, `wide_name` est terminé par NUL,
    // `blob` est une tranche valide de 12 octets.
    let status = unsafe {
        RegSetValueExW(
            approved_key.raw(),
            PCWSTR(wide_name.as_ptr()),
            Some(0),
            REG_BINARY,
            Some(&blob),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Impossible de mettre à jour StartupApproved pour '{name}' (code {}).",
            status.0
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_produces_standard_12_byte_blobs() {
        let enabled = encode_startup_approved(true);
        assert_eq!(enabled.len(), 12);
        assert_eq!(enabled[0], 0x02);
        assert!(enabled[1..].iter().all(|&b| b == 0));

        let disabled = encode_startup_approved(false);
        assert_eq!(disabled.len(), 12);
        assert_eq!(disabled[0], 0x03);
        assert!(disabled[1..].iter().all(|&b| b == 0));
    }

    #[test]
    fn decode_handles_absent_empty_and_standard_blobs() {
        assert!(decode_startup_approved(None));
        assert!(decode_startup_approved(Some(&[])));
        assert!(decode_startup_approved(Some(&encode_startup_approved(true))));
        assert!(!decode_startup_approved(Some(&encode_startup_approved(false))));
    }

    #[test]
    fn decode_handles_windows_task_manager_variants_with_timestamps() {
        let disabled_with_filetime: [u8; 12] = [
            0x03, 0x00, 0x00, 0x00, 0x80, 0x1A, 0x06, 0xD2, 0x33, 0x91, 0xDA, 0x01,
        ];
        assert!(!decode_startup_approved(Some(&disabled_with_filetime)));

        let enabled_variant: [u8; 12] = [0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(decode_startup_approved(Some(&enabled_variant)));

        let disabled_variant: [u8; 12] = [0x07, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        assert!(!decode_startup_approved(Some(&disabled_variant)));
    }

    #[test]
    fn decode_treats_corrupted_short_blobs_as_enabled() {
        assert!(decode_startup_approved(Some(&[0x03])));
        assert!(decode_startup_approved(Some(&[0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
    }
}
