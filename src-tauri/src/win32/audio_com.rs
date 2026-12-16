//! Audio Windows user-mode via COM (`IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IPolicyConfig`).
//! Tous les appels doivent s'exécuter sur un thread bloquant (`tokio::task::spawn_blocking`)
//! sous protection `ComGuard::init_mta()`.
use std::ffi::c_void;

use serde::Serialize;
use windows::core::{IUnknown, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ,
};

use crate::win32::raii::ComGuard;

/// CLSID_CPolicyConfigClient (user-mode COM, Windows 7/10/11).
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
/// IID_IPolicyConfig (Windows 7/10/11) : `SetDefaultEndpoint` est au slot vtable 13.
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
const VTABLE_SET_DEFAULT_ENDPOINT_INDEX: usize = 13;

/// Garde RAII pour une chaîne UTF-16 allouée par COM (`IMMDevice::GetId`),
/// libérée via `CoTaskMemFree`.
struct CoTaskPwstr(PWSTR);

impl CoTaskPwstr {
    fn to_string_lossy(&self) -> Result<String, String> {
        if self.0.is_null() {
            return Err("identifiant périphérique audio nul".into());
        }
        // SAFETY: `self.0` provient de `IMMDevice::GetId` et pointe vers une chaîne UTF-16
        // terminée par NUL valide jusqu'au `Drop` de `self`.
        unsafe { self.0.to_string() }.map_err(|e| format!("conversion ID audio impossible: {e}"))
    }
}

impl Drop for CoTaskPwstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` a été alloué par l'allocateur de tâches COM (`IMMDevice::GetId`)
            // et est libéré exactement une fois ici.
            unsafe { CoTaskMemFree(Some(self.0 .0 as *const c_void)) };
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub devices: Vec<AudioDevice>,
    pub default_output_id: Option<String>,
    pub default_output_name: Option<String>,
    pub mic_muted: Option<bool>,
    pub mic_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MicToggleOutcome {
    pub muted: bool,
    pub label: String,
}

fn create_enumerator() -> Result<IMMDeviceEnumerator, String> {
    // SAFETY: `ComGuard` est actif sur le thread courant ; `MMDeviceEnumerator` est un
    // composant COM système user-mode standard.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| format!("impossible de créer IMMDeviceEnumerator: {e}"))
}

fn device_id(device: &IMMDevice) -> Result<String, String> {
    // SAFETY: `device` est un pointeur COM valide ; la chaîne retournée est immédiatement
    // encapsulée dans `CoTaskPwstr` pour libération RAII.
    let raw = unsafe { device.GetId() }
        .map_err(|e| format!("IMMDevice::GetId a échoué: {e}"))?;
    CoTaskPwstr(raw).to_string_lossy()
}

fn device_friendly_name(device: &IMMDevice, fallback: &str) -> String {
    // SAFETY: `OpenPropertyStore` en lecture seule et lecture de `PKEY_Device_FriendlyName` ;
    // `PROPVARIANT` implémente `Drop` (`PropVariantClear`) automatiquement.
    let store = match unsafe { device.OpenPropertyStore(STGM_READ) } {
        Ok(s) => s,
        Err(_) => return fallback.to_string(),
    };
    let prop = match unsafe { store.GetValue(&PKEY_Device_FriendlyName) } {
        Ok(p) => p,
        Err(_) => return fallback.to_string(),
    };
    let text = prop.to_string();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn default_capture_device(enumerator: &IMMDeviceEnumerator) -> Option<IMMDevice> {
    // SAFETY: appels COM lecture seule sous `ComGuard`.
    unsafe {
        enumerator
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole))
            .ok()
    }
}

fn read_mic_state(enumerator: &IMMDeviceEnumerator) -> (Option<bool>, Option<String>) {
    let Some(device) = default_capture_device(enumerator) else {
        return (None, None);
    };
    let name = device_friendly_name(&device, "Microphone");
    // SAFETY: activation de `IAudioEndpointVolume` sur le périphérique de capture par défaut.
    let volume: IAudioEndpointVolume = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(v) => v,
        Err(_) => return (None, Some(name)),
    };
    // SAFETY: `GetMute` lit un booléen simple sur l'endpoint actif.
    let muted = unsafe { volume.GetMute() }.ok().map(|b| b.as_bool());
    (muted, Some(name))
}

fn enumerate_outputs(enumerator: &IMMDeviceEnumerator) -> Result<(Vec<AudioDevice>, Option<String>), String> {
    // SAFETY: récupération de l'endpoint de rendu par défaut (optionnel si aucun périphérique).
    let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .ok()
        .and_then(|dev| device_id(&dev).ok());

    // SAFETY: énumération des périphériques de rendu actifs.
    let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        .map_err(|e| format!("EnumAudioEndpoints a échoué: {e}"))?;
    let count = unsafe { collection.GetCount() }
        .map_err(|e| format!("IMMDeviceCollection::GetCount a échoué: {e}"))?;

    let mut devices = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: `idx < count` garanti par la boucle.
        let Ok(dev) = (unsafe { collection.Item(idx) }) else {
            continue;
        };
        let Ok(id) = device_id(&dev) else {
            continue;
        };
        let name = device_friendly_name(&dev, "Sortie audio");
        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(AudioDevice { id, name, is_default });
    }
    Ok((devices, default_id))
}

/// Liste les sorties audio actives de Windows.
pub fn list_output_devices() -> Result<Vec<AudioDevice>, String> {
    let _com = ComGuard::init_mta()?;
    let enumerator = create_enumerator()?;
    let (devices, _) = enumerate_outputs(&enumerator)?;
    Ok(devices)
}

/// Retourne l'état audio complet (sorties actives, sortie par défaut, état muet micro).
pub fn get_audio_state() -> Result<AudioState, String> {
    let _com = ComGuard::init_mta()?;
    let enumerator = create_enumerator()?;
    let (devices, default_output_id) = enumerate_outputs(&enumerator)?;
    let default_output_name = devices
        .iter()
        .find(|d| d.is_default)
        .map(|d| d.name.clone());
    let (mic_muted, mic_name) = read_mic_state(&enumerator);
    Ok(AudioState {
        devices,
        default_output_id,
        default_output_name,
        mic_muted,
        mic_name,
    })
}

/// Bascule l'état muet du microphone par défaut (`eCommunications`, fallback `eConsole`).
pub fn toggle_mic_mute() -> Result<MicToggleOutcome, String> {
    let _com = ComGuard::init_mta()?;
    let enumerator = create_enumerator()?;
    let device = default_capture_device(&enumerator)
        .ok_or_else(|| "Aucun microphone actif détecté par Windows".to_string())?;
    let label = device_friendly_name(&device, "Microphone");

    // SAFETY: activation COM de `IAudioEndpointVolume` sur le périphérique de capture.
    let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("IAudioEndpointVolume indisponible: {e}"))?;
    // SAFETY: lecture puis écriture de l'état muet sur le même endpoint valide.
    let current = unsafe { volume.GetMute() }
        .map_err(|e| format!("lecture de l'état muet micro impossible: {e}"))?
        .as_bool();
    let next = !current;
    unsafe { volume.SetMute(next, std::ptr::null()) }
        .map_err(|e| format!("bascule du mute micro impossible: {e}"))?;

    Ok(MicToggleOutcome { muted: next, label })
}

/// Helper `unsafe` isolé appelant `IPolicyConfig::SetDefaultEndpoint` pour les 3 rôles Windows.
/// Retourne une erreur gracieuse si l'interface non documentée n'est pas disponible.
fn apply_policy_config_default(device_id: &str) -> Result<(), String> {
    let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
    let pcwstr = PCWSTR(wide.as_ptr());

    // SAFETY: `ComGuard` est actif ; `CLSID_POLICY_CONFIG_CLIENT` est instancié en user-mode.
    let unknown: IUnknown =
        unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }.map_err(
            |e| {
                format!(
                    "Changement de sortie par défaut indisponible sur cette version de Windows (CLSID_CPolicyConfigClient: {e})"
                )
            },
        )?;

    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: `QueryInterface` vérifie la présence d'`IPolicyConfig` ; si absent sur un futur
    // build Windows, retourne proprement `E_NOINTERFACE` sans panique.
    let qi = unsafe { unknown.query(&IID_POLICY_CONFIG, &mut raw) };
    if qi.is_err() || raw.is_null() {
        return Err(format!(
            "Interface IPolicyConfig indisponible sur cette version de Windows (HRESULT 0x{:08X})",
            qi.0 as u32
        ));
    }

    // SAFETY: `raw` détient une référence COM valide issue de `QueryInterface` ;
    // `IUnknown::from_raw` en prend possession RAII et appellera `Release` au `Drop`.
    let _policy_guard = unsafe { IUnknown::from_raw(raw) };

    type SetDefaultEndpointFn = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
    // SAFETY: `raw` pointe vers un objet COM implémentant `IPolicyConfig` (`f8679f50-...`)
    // dont le slot vtable 13 est `SetDefaultEndpoint(PCWSTR, ERole) -> HRESULT` (après
    // IUnknown[0..3] et les 10 méthodes précédentes[3..13]). `_policy_guard` garde l'objet vivant.
    let set_default_endpoint: SetDefaultEndpointFn = unsafe {
        let vtable = *(raw as *const *const usize);
        std::mem::transmute::<usize, SetDefaultEndpointFn>(
            *vtable.add(VTABLE_SET_DEFAULT_ENDPOINT_INDEX),
        )
    };

    for role in [eConsole, eMultimedia, eCommunications] {
        // SAFETY: `wide` reste vivant et terminé par NUL pendant toute la durée de l'appel.
        let hr = unsafe { set_default_endpoint(raw, pcwstr, role) };
        if hr.is_err() {
            return Err(format!(
                "SetDefaultEndpoint a échoué (rôle {:?}, HRESULT 0x{:08X})",
                role, hr.0 as u32
            ));
        }
    }
    Ok(())
}

/// Définit le périphérique de sortie audio par défaut et retourne son nom lisible (pour OSD).
pub fn set_default_output(target_device_id: &str) -> Result<String, String> {
    let trimmed = target_device_id.trim();
    if trimmed.is_empty() {
        return Err("Identifiant de périphérique audio vide".into());
    }
    let _com = ComGuard::init_mta()?;
    let enumerator = create_enumerator()?;
    let (devices, _) = enumerate_outputs(&enumerator)?;
    let device = devices
        .into_iter()
        .find(|d| d.id == trimmed)
        .ok_or_else(|| "Périphérique audio introuvable ou inactif".to_string())?;

    apply_policy_config_default(&device.id)?;
    Ok(device.name)
}
