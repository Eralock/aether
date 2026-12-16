//! Gestion des plans d'alimentation Windows via `PowrProf` (`PowerGetActiveScheme` / `PowerSetActiveScheme`).
//! Le pointeur `GUID` alloué par `PowerGetActiveScheme` est libéré systématiquement via `LocalFree` (RAII).
use windows::core::GUID;
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};

/// Plan Windows « Performances élevées » (`8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`).
pub const HIGH_PERFORMANCE_GUID: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

/// Plan Windows « Performances optimales » / Ultimate Performance (`e9a42b02-d5df-448d-aa00-03f14749eb61`).
pub const ULTIMATE_PERFORMANCE_GUID: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);

/// Plan Windows « Utilisation normale » / Balanced (`381b4222-f694-41f0-9685-ff5bb260df2e`).
pub const BALANCED_GUID: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

/// Garde RAII pour le `*mut GUID` alloué via `LocalAlloc` par `PowerGetActiveScheme`.
struct LocalGuidGuard(*mut GUID);

impl LocalGuidGuard {
    fn copy_guid(&self) -> Option<GUID> {
        if self.0.is_null() {
            None
        } else {
            // SAFETY: pointeur non nul alloué par `PowerGetActiveScheme` pour un `GUID` complet.
            Some(unsafe { *self.0 })
        }
    }
}

impl Drop for LocalGuidGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `PowerGetActiveScheme` documente que le buffer doit être libéré par `LocalFree`.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.0.cast()))) };
        }
    }
}

/// Formate un `GUID` Win32 en chaîne canonique `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` (minuscules).
pub fn format_guid(guid: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7],
    )
}

/// Parse une chaîne GUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`, accolades optionnelles).
pub fn parse_guid(raw: &str) -> Result<GUID, String> {
    let clean = raw
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}');
    let parts: Vec<&str> = clean.split('-').collect();
    if parts.len() != 5
        || parts[0].len() != 8
        || parts[1].len() != 4
        || parts[2].len() != 4
        || parts[3].len() != 4
        || parts[4].len() != 12
    {
        return Err(format!("GUID de plan d'alimentation invalide : '{raw}'"));
    }

    let data1 = u32::from_str_radix(parts[0], 16)
        .map_err(|_| format!("GUID invalide (segment 1) : '{raw}'"))?;
    let data2 = u16::from_str_radix(parts[1], 16)
        .map_err(|_| format!("GUID invalide (segment 2) : '{raw}'"))?;
    let data3 = u16::from_str_radix(parts[2], 16)
        .map_err(|_| format!("GUID invalide (segment 3) : '{raw}'"))?;

    let mut data4 = [0u8; 8];
    let tail = format!("{}{}", parts[3], parts[4]);
    for (idx, slot) in data4.iter_mut().enumerate() {
        let start = idx * 2;
        *slot = u8::from_str_radix(&tail[start..start + 2], 16)
            .map_err(|_| format!("GUID invalide (octets finaux) : '{raw}'"))?;
    }

    Ok(GUID::from_values(data1, data2, data3, data4))
}

/// Liste ordonnée des plans candidats pour un profil demandé (avec fallback propre).
pub fn candidate_schemes(plan: &str) -> Result<Vec<(String, GUID)>, String> {
    match plan.trim().to_lowercase().as_str() {
        "" | "none" | "keep" => Ok(Vec::new()),
        "high_performance" => Ok(vec![
            ("Performances élevées".to_string(), HIGH_PERFORMANCE_GUID),
            ("Performances optimales".to_string(), ULTIMATE_PERFORMANCE_GUID),
        ]),
        "ultimate_performance" => Ok(vec![
            ("Performances optimales".to_string(), ULTIMATE_PERFORMANCE_GUID),
            ("Performances élevées".to_string(), HIGH_PERFORMANCE_GUID),
        ]),
        "balanced" => Ok(vec![("Utilisation normale".to_string(), BALANCED_GUID)]),
        custom => {
            let guid = parse_guid(custom)?;
            Ok(vec![(format_guid(&guid), guid)])
        }
    }
}

/// Lit le GUID du plan d'alimentation actif via `PowerGetActiveScheme`.
pub fn get_active_scheme_guid() -> Result<GUID, String> {
    let mut raw_ptr: *mut GUID = std::ptr::null_mut();
    // SAFETY: `raw_ptr` est une variable locale valide ; `PowerGetActiveScheme` y écrit
    // un pointeur alloué via `LocalAlloc`, aussitôt pris en charge par `LocalGuidGuard`.
    let status = unsafe { PowerGetActiveScheme(None, &mut raw_ptr) };
    let guard = LocalGuidGuard(raw_ptr);
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Impossible de lire le plan d'alimentation actif (code {}).",
            status.0
        ));
    }
    guard
        .copy_guid()
        .ok_or_else(|| "PowerGetActiveScheme a retourné un pointeur GUID nul.".to_string())
}

/// Active un plan d'alimentation Windows par son GUID via `PowerSetActiveScheme`.
pub fn set_active_scheme_guid(guid: &GUID) -> Result<(), String> {
    // SAFETY: `guid` pointe vers une structure `GUID` valide pendant toute la durée de l'appel.
    let status = unsafe { PowerSetActiveScheme(None, Some(guid as *const GUID)) };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "Impossible d'appliquer le plan d'alimentation {} (code {}).",
            format_guid(guid),
            status.0
        ));
    }
    Ok(())
}

/// Résultat d'une tentative d'activation du plan Boost (avec fallback si absent sur le PC).
#[derive(Clone, Debug)]
pub struct PowerSwitchAttempt {
    pub changed: bool,
    pub active_guid: String,
    pub label: Option<String>,
    pub note: Option<String>,
}

/// Tente de basculer sur le premier plan disponible dans `candidates`.
/// Si le PC est déjà sur le plan préféré, retourne `changed: false` sans erreur.
/// Si aucun plan candidat n'existe sur cette machine (ex. Modern Standby S0ix), retourne
/// un fallback propre (`changed: false` + `note`) sans paniquer ni échouer.
pub fn try_switch_to_candidates(
    current: &GUID,
    candidates: &[(String, GUID)],
) -> PowerSwitchAttempt {
    let current_str = format_guid(current);
    if candidates.is_empty() {
        return PowerSwitchAttempt {
            changed: false,
            active_guid: current_str,
            label: None,
            note: Some("Changement de plan d'alimentation désactivé.".to_string()),
        };
    }

    if let Some((label, _)) = candidates.iter().find(|(_, guid)| guid == current) {
        return PowerSwitchAttempt {
            changed: false,
            active_guid: current_str,
            label: Some(label.clone()),
            note: Some(format!("Plan déjà actif : {label}.")),
        };
    }

    let mut last_err = String::new();
    for (idx, (label, guid)) in candidates.iter().enumerate() {
        match set_active_scheme_guid(guid) {
            Ok(()) => {
                let note = if idx == 0 {
                    Some(format!("Plan activé : {label}."))
                } else {
                    Some(format!("Plan principal absent — fallback appliqué : {label}."))
                };
                return PowerSwitchAttempt {
                    changed: true,
                    active_guid: format_guid(guid),
                    label: Some(label.clone()),
                    note,
                };
            }
            Err(err) => {
                last_err = err;
            }
        }
    }

    PowerSwitchAttempt {
        changed: false,
        active_guid: current_str,
        label: None,
        note: Some(format!(
            "Plan Performances élevées indisponible sur ce PC (mode Modern Standby ?) : {last_err}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_format_and_parse_roundtrip() {
        let formatted = format_guid(&HIGH_PERFORMANCE_GUID);
        assert_eq!(formatted, "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
        let parsed = parse_guid(&formatted).unwrap();
        assert_eq!(parsed, HIGH_PERFORMANCE_GUID);
    }

    #[test]
    fn parse_guid_accepts_braces_and_uppercase() {
        let parsed = parse_guid("  {E9A42B02-D5DF-448D-AA00-03F14749EB61} ").unwrap();
        assert_eq!(parsed, ULTIMATE_PERFORMANCE_GUID);
    }

    #[test]
    fn parse_guid_rejects_malformed_strings() {
        assert!(parse_guid("not-a-guid").is_err());
        assert!(parse_guid("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635z").is_err());
        assert!(parse_guid("").is_err());
    }

    #[test]
    fn candidate_schemes_provides_fallback_order() {
        let high = candidate_schemes("high_performance").unwrap();
        assert_eq!(high.len(), 2);
        assert_eq!(high[0].1, HIGH_PERFORMANCE_GUID);
        assert_eq!(high[1].1, ULTIMATE_PERFORMANCE_GUID);

        let ult = candidate_schemes("ultimate_performance").unwrap();
        assert_eq!(ult.len(), 2);
        assert_eq!(ult[0].1, ULTIMATE_PERFORMANCE_GUID);
        assert_eq!(ult[1].1, HIGH_PERFORMANCE_GUID);

        assert!(candidate_schemes("none").unwrap().is_empty());
    }
}
