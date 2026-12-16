//! Gardes RAII (`Drop`) pour les handles Win32 et COM utilisés par Aether.
//! Chaque handle est fermé exactement une fois, même en cas d'erreur précoce.
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
};
use windows::Win32::NetworkManagement::IpHelper::IcmpCloseHandle;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Performance::{PdhCloseQuery, PDH_HQUERY};
use windows::Win32::System::Registry::{RegCloseKey, HKEY};

/// Handle Win32 générique (`OpenProcess`, `CreateToolhelp32Snapshot`, `CreateFileW`, etc.)
/// systématiquement fermé via `CloseHandle` à la sortie de portée.
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    /// Prend possession exclusive d'un handle valide. Retourne `None` s'il est invalide.
    ///
    /// # Safety
    /// `handle` doit provenir d'une API Win32 fermable par `CloseHandle`, ne pas être
    /// déjà fermé ni détenu par un autre propriétaire RAII.
    pub(crate) unsafe fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() {
            None
        } else {
            Some(Self(handle))
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: le handle est garanti valide et exclusivement détenu (`new`) ;
        // il est fermé exactement une fois ici.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Handle ICMP (`IcmpCreateFile`) fermé via `IcmpCloseHandle`.
pub struct IcmpHandle(HANDLE);

impl IcmpHandle {
    /// Prend possession exclusive d'un handle ICMP valide. Retourne `None` s'il est invalide.
    ///
    /// # Safety
    /// `handle` doit provenir d'`IcmpCreateFile` et ne pas être possédé ailleurs.
    pub(crate) unsafe fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() {
            None
        } else {
            Some(Self(handle))
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for IcmpHandle {
    fn drop(&mut self) {
        // SAFETY: le handle provient d'`IcmpCreateFile`, est valide et exclusivement
        // détenu (`new`) ; il n'est fermé qu'ici, une seule fois.
        let _ = unsafe { IcmpCloseHandle(self.0) };
    }
}

/// Requête PDH (`PdhOpenQueryW`) fermée via `PdhCloseQuery`.
pub struct PdhQuery(PDH_HQUERY);

// SAFETY: un handle de requête PDH n'est pas lié au thread qui l'a créé ; tous les
// accès sont sérialisés par le `Mutex` du moteur de télémétrie.
unsafe impl Send for PdhQuery {}

impl PdhQuery {
    /// Prend possession exclusive d'une requête PDH valide. Retourne `None` si invalide.
    ///
    /// # Safety
    /// `query` doit provenir de `PdhOpenQueryW` et ne pas être possédée ailleurs.
    pub(crate) unsafe fn new(query: PDH_HQUERY) -> Option<Self> {
        if query.is_invalid() {
            None
        } else {
            Some(Self(query))
        }
    }

    pub(crate) fn raw(&self) -> PDH_HQUERY {
        self.0
    }
}

impl Drop for PdhQuery {
    fn drop(&mut self) {
        // SAFETY: requête ouverte par `PdhOpenQueryW`, exclusivement détenue (`new`),
        // fermée une seule fois ici (ferme aussi les compteurs attachés).
        let _ = unsafe { PdhCloseQuery(self.0) };
    }
}

/// Garde RAII pour l'initialisation COM sur le thread courant (`COINIT_MULTITHREADED`).
/// Appelle `CoUninitialize` dans `Drop` uniquement si `CoInitializeEx` a retourné
/// `S_OK` ou `S_FALSE` (jamais sur `RPC_E_CHANGED_MODE` où l'appartement ne nous appartient pas).
pub struct ComGuard {
    should_uninit: bool,
    /// Empêche `Send`/`Sync` : COM est lié au thread qui l'a initialisé.
    _not_send: PhantomData<*const ()>,
}

impl ComGuard {
    pub fn init_mta() -> Result<Self, String> {
        // SAFETY: `CoInitializeEx` avec `None` et `COINIT_MULTITHREADED` est sûr sur tout thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
                _not_send: PhantomData,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
                _not_send: PhantomData,
            })
        } else {
            Err(format!("CoInitializeEx a échoué (HRESULT 0x{:08X})", hr.0 as u32))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: `CoInitializeEx` a réussi avec `S_OK` ou `S_FALSE` sur ce thread,
            // et `ComGuard` est `!Send`, donc `CoUninitialize` s'exécute sur le même thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Garde RAII pour une clé de registre ouverte (`RegOpenKeyExW` / `RegCreateKeyExW`).
/// Appelle systématiquement `RegCloseKey` à la sortie de portée.
pub struct RegKeyGuard(HKEY);

impl RegKeyGuard {
    /// Prend possession exclusive d'une clé de registre ouverte. Retourne `None` si invalide.
    ///
    /// # Safety
    /// `key` doit provenir d'un appel réussi à `RegOpenKeyExW` / `RegCreateKeyExW`
    /// (jamais une clé prédéfinie comme `HKEY_CURRENT_USER`) et ne pas être détenue ailleurs.
    pub(crate) unsafe fn new(key: HKEY) -> Option<Self> {
        if key.is_invalid() {
            None
        } else {
            Some(Self(key))
        }
    }

    pub(crate) fn raw(&self) -> HKEY {
        self.0
    }
}

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        // SAFETY: clé ouverte et exclusivement détenue (`new`), fermée exactement une fois ici.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Garde RAII pour l'ouverture du presse-papiers Windows (`OpenClipboard` / `CloseClipboard`).
/// `!Send` car l'ouverture du presse-papiers est associée au thread/fenêtre appelant.
pub struct ClipboardGuard {
    _not_send: PhantomData<*const ()>,
}

impl ClipboardGuard {
    /// Ouvre le presse-papiers avec quelques tentatives courtes (un autre processus peut le
    /// verrouiller brièvement au moment où `WM_CLIPBOARDUPDATE` est émis).
    pub fn open(owner: Option<HWND>) -> Result<Self, String> {
        let mut last_err = String::new();
        for attempt in 0..4 {
            // SAFETY: `OpenClipboard` accepte un `Option<HWND>` valide ou `None`.
            match unsafe { OpenClipboard(owner) } {
                Ok(()) => {
                    return Ok(Self {
                        _not_send: PhantomData,
                    });
                }
                Err(err) => {
                    last_err = err.to_string();
                    if attempt < 3 {
                        thread::sleep(Duration::from_millis(12));
                    }
                }
            }
        }
        Err(format!("OpenClipboard a échoué : {last_err}"))
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: `OpenClipboard` a réussi dans `open` et ce garde est `!Send` ;
        // `CloseClipboard` est appelé exactement une fois sur le même thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Garde RAII pour un verrou mémoire global (`GlobalLock` / `GlobalUnlock`).
pub struct GlobalLockGuard {
    hmem: HGLOBAL,
    ptr: *mut c_void,
    _not_send: PhantomData<*const ()>,
}

impl GlobalLockGuard {
    /// Verrouille un handle `HGLOBAL` valide. Retourne `None` si `GlobalLock` échoue.
    ///
    /// # Safety
    /// `hmem` doit être un handle mémoire global valide pendant toute la durée de vie du garde.
    pub(crate) unsafe fn lock(hmem: HGLOBAL) -> Option<Self> {
        // SAFETY: précondition vérifiée par l'appelant (`hmem` valide).
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            None
        } else {
            Some(Self {
                hmem,
                ptr,
                _not_send: PhantomData,
            })
        }
    }

    pub(crate) fn as_ptr(&self) -> *const c_void {
        self.ptr
    }

    pub(crate) fn as_mut_ptr(&self) -> *mut c_void {
        self.ptr
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: `GlobalLock` a réussi pour `self.hmem` dans `lock` et est déverrouillé une fois.
        let _ = unsafe { GlobalUnlock(self.hmem) };
    }
}

/// Garde RAII pour un bloc `HGLOBAL` alloué par `GlobalAlloc(GMEM_MOVEABLE, ...)`.
/// Libère via `GlobalFree` si le transfert de propriété à `SetClipboardData` n'a pas eu lieu.
pub struct GlobalMemGuard {
    hmem: HGLOBAL,
    _not_send: PhantomData<*const ()>,
}

impl GlobalMemGuard {
    pub fn alloc_moveable(bytes: usize) -> Result<Self, String> {
        // SAFETY: `GlobalAlloc` avec `GMEM_MOVEABLE` et une taille positive retourne un handle
        // valide ou une erreur.
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
            .map_err(|err| format!("GlobalAlloc a échoué : {err}"))?;
        if hmem.is_invalid() {
            return Err("GlobalAlloc a retourné un handle invalide".to_string());
        }
        Ok(Self {
            hmem,
            _not_send: PhantomData,
        })
    }

    pub(crate) fn raw(&self) -> HGLOBAL {
        self.hmem
    }

    /// Transfère la propriété au système (à appeler uniquement après succès de `SetClipboardData`).
    pub(crate) fn into_transferred(self) {
        let _ = ManuallyDrop::new(self);
    }
}

impl Drop for GlobalMemGuard {
    fn drop(&mut self) {
        // SAFETY: `self.hmem` provient de `GlobalAlloc` et n'a pas été transféré à Windows.
        let _ = unsafe { GlobalFree(Some(self.hmem)) };
    }
}
