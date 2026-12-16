//! Opérations mémoire et processus Win32 user-mode :
//! - Lecture du cache système (`K32GetPerformanceInfo`)
//! - Purge RAM utilisateur (`K32EmptyWorkingSet`, droits minimaux + RAII `OwnedHandle` + anti-TOCTOU)
//! - Fermeture polie par `WM_CLOSE` (`EnumWindows` / `PostMessageW`, aucun `TerminateProcess`)
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WAIT_TIMEOUT, WPARAM};
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetPerformanceInfo, K32GetProcessMemoryInfo, PERFORMANCE_INFORMATION,
    PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    GW_OWNER, WM_CLOSE,
};

use crate::core::ram::{
    bytes_to_mb_rounded, collect_protected_pids, is_protected_with_sets, normalize_protected_set,
    PurgeResult,
};
use crate::win32::process_snap::{self, ProcessEntry};
use crate::win32::raii::OwnedHandle;

/// Taille du cache système (fichiers en mémoire) en octets, via `GetPerformanceInfo`.
pub fn system_cache_bytes() -> Option<u64> {
    let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut info = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
    // SAFETY: `info` est une structure locale valide dont `cb` vaut exactement `size`.
    if !unsafe { K32GetPerformanceInfo(&mut info, size) }.as_bool() {
        return None;
    }
    let bytes = (info.SystemCache as u64).saturating_mul(info.PageSize as u64);
    (bytes > 0).then_some(bytes)
}

/// Instantané léger des processus (délégué à `win32::process_snap`, 0 `OpenProcess`).
pub fn list_processes() -> Result<Vec<ProcessEntry>, String> {
    process_snap::list_processes()
}

fn query_image_name(handle: &OwnedHandle) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `handle` détient `PROCESS_QUERY_LIMITED_INFORMATION` ; `buf` et `len` sont locaux.
    unsafe {
        QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    let used = (len as usize).min(buf.len());
    (used > 0).then(|| String::from_utf16_lossy(&buf[..used]))
}

fn process_creation_time(handle: &OwnedHandle) -> Option<(u32, u32)> {
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `handle` détient `PROCESS_QUERY_LIMITED_INFORMATION` ; les 4 `FILETIME` sont locaux.
    unsafe { GetProcessTimes(handle.raw(), &mut created, &mut exit, &mut kernel, &mut user) }
        .ok()?;
    Some((created.dwLowDateTime, created.dwHighDateTime))
}

fn is_process_alive(handle: &OwnedHandle) -> bool {
    // SAFETY: `handle` est ouvert avec `PROCESS_SYNCHRONIZE` ; timeout 0 (non bloquant).
    unsafe { WaitForSingleObject(handle.raw(), 0) == WAIT_TIMEOUT }
}

fn working_set_bytes(handle: &OwnedHandle) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: `handle` détient `PROCESS_QUERY_LIMITED_INFORMATION` ; `counters` est local.
    let ok = unsafe { K32GetProcessMemoryInfo(handle.raw(), &mut counters, size) }.as_bool();
    ok.then_some(counters.WorkingSetSize as u64)
}

enum TrimOutcome {
    Trimmed(u64),
    Protected,
    Skipped,
}

/// Allège le working set d'un processus utilisateur avec vérification anti-TOCTOU :
/// 1. Ouvre d'abord avec `PROCESS_QUERY_LIMITED_INFORMATION` seul (épingle le PID côté noyau).
/// 2. Lit le chemin d'image réel + `creation_time` et revalide la liste blanche (fail-safe).
/// 3. Ouvre ensuite avec `PROCESS_SET_QUOTA`, vérifie que `creation_time` est identique, puis purge.
fn trim_single_process(
    pid: u32,
    protected_pids: &HashSet<u32>,
    normalized_extra: &HashSet<String>,
) -> TrimOutcome {
    // SAFETY: ouverture en lecture limitée ; handle exclusivement confié à `OwnedHandle`.
    let Ok(raw_query) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return TrimOutcome::Skipped;
    };
    let Some(query_handle) = (unsafe { OwnedHandle::new(raw_query) }) else {
        return TrimOutcome::Skipped;
    };

    // Fail-safe : si l'identité ou la date de création est illisible, on n'ouvre pas `SET_QUOTA`.
    let (Some(image_path), Some(created)) = (
        query_image_name(&query_handle),
        process_creation_time(&query_handle),
    ) else {
        return TrimOutcome::Skipped;
    };

    if is_protected_with_sets(pid, &image_path, protected_pids, normalized_extra) {
        return TrimOutcome::Protected;
    }

    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA;
    // SAFETY: `query_handle` maintient le PID réservé ; handle confié à `OwnedHandle`.
    let Ok(raw_quota) = (unsafe { OpenProcess(access, false, pid) }) else {
        return TrimOutcome::Skipped;
    };
    let Some(quota_handle) = (unsafe { OwnedHandle::new(raw_quota) }) else {
        return TrimOutcome::Skipped;
    };

    if process_creation_time(&quota_handle) != Some(created) {
        return TrimOutcome::Skipped;
    }

    let Some(before) = working_set_bytes(&quota_handle) else {
        return TrimOutcome::Skipped;
    };
    // SAFETY: `quota_handle` détient `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA`.
    if !unsafe { K32EmptyWorkingSet(quota_handle.raw()) }.as_bool() {
        return TrimOutcome::Skipped;
    }
    let after = working_set_bytes(&quota_handle).unwrap_or(before);
    TrimOutcome::Trimmed(before.saturating_sub(after))
}

/// Purge les working sets des processus utilisateur non protégés et mesure le gain réel.
pub fn purge_user_working_sets(extra_protected: &[String]) -> Result<PurgeResult, String> {
    let processes = list_processes()?;
    let normalized_extra = normalize_protected_set(extra_protected);
    let proc_tuples: Vec<(u32, u32, &str)> = processes
        .iter()
        .map(|p| (p.pid, p.parent_pid, p.name.as_str()))
        .collect();
    let protected_pids =
        collect_protected_pids(std::process::id(), &proc_tuples, &normalized_extra);

    let mut freed_bytes: u64 = 0;
    let mut trimmed_count: u32 = 0;
    let mut skipped_protected: u32 = 0;

    for proc in processes {
        if is_protected_with_sets(proc.pid, &proc.name, &protected_pids, &normalized_extra) {
            skipped_protected = skipped_protected.saturating_add(1);
            continue;
        }
        match trim_single_process(proc.pid, &protected_pids, &normalized_extra) {
            TrimOutcome::Trimmed(gain) => {
                freed_bytes = freed_bytes.saturating_add(gain);
                trimmed_count = trimmed_count.saturating_add(1);
            }
            TrimOutcome::Protected => {
                skipped_protected = skipped_protected.saturating_add(1);
            }
            TrimOutcome::Skipped => {}
        }
    }

    Ok(PurgeResult {
        freed_mb: bytes_to_mb_rounded(freed_bytes),
        freed_bytes,
        trimmed_count,
        skipped_protected,
    })
}

struct EnumWindowsCtx {
    target_pid: u32,
    primary: Vec<HWND>,
    fallback: Vec<HWND>,
}

/// Callback `EnumWindows` : collecte les fenêtres top-level visibles appartenant à `target_pid`.
/// Protégé par `catch_unwind` contre tout unwind à travers la frontière FFI `extern "system"`.
unsafe extern "system" fn collect_pid_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ok = catch_unwind(AssertUnwindSafe(|| {
        if lparam.0 == 0 {
            return false;
        }
        // SAFETY: `lparam` pointe vers l'`EnumWindowsCtx` sur la pile de `find_closable_windows`,
        // vivant pendant tout l'appel synchrone d'`EnumWindows` sur ce même thread.
        let ctx = unsafe { &mut *(lparam.0 as *mut EnumWindowsCtx) };
        let mut win_pid: u32 = 0;
        // SAFETY: `hwnd` est fourni par Windows ; `win_pid` est une variable locale valide.
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut win_pid)) };
        if win_pid == ctx.target_pid {
            // SAFETY: vérifications lecture seule sur un `HWND` énuméré par Windows.
            let alive_and_visible =
                unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() };
            if alive_and_visible {
                // SAFETY: vérifie si la fenêtre possède un propriétaire (`GW_OWNER`).
                let has_owner = unsafe { GetWindow(hwnd, GW_OWNER) }
                    .ok()
                    .is_some_and(|owner| !owner.0.is_null());
                // Re-vérifie `IsWindow` pour ne pas classer une fenêtre détruite en `primary`.
                if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    if has_owner {
                        ctx.fallback.push(hwnd);
                    } else {
                        ctx.primary.push(hwnd);
                    }
                }
            }
        }
        true
    }));
    BOOL::from(ok.unwrap_or(false))
}

fn find_closable_windows(pid: u32) -> (Vec<HWND>, Vec<HWND>) {
    let mut ctx = EnumWindowsCtx {
        target_pid: pid,
        primary: Vec::new(),
        fallback: Vec::new(),
    };
    let ptr = (&mut ctx as *mut EnumWindowsCtx) as isize;
    // SAFETY: `EnumWindows` est synchrone et ne conserve pas `LPARAM` après retour ;
    // `ctx` vit sur la pile pendant toute la durée de l'énumération.
    let _ = unsafe { EnumWindows(Some(collect_pid_windows), LPARAM(ptr)) };
    (ctx.primary, ctx.fallback)
}

fn post_close_batch(handle: &OwnedHandle, windows: &[HWND]) -> u32 {
    let mut sent: u32 = 0;
    for &hwnd in windows {
        if !is_process_alive(handle) {
            break;
        }
        // SAFETY: `PostMessageW` poste `WM_CLOSE` de façon asynchrone sans jamais bloquer.
        if unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() {
            sent = sent.saturating_add(1);
        }
    }
    sent
}

/// Envoie un `WM_CLOSE` poli aux fenêtres top-level d'un processus non protégé.
/// Garde le `OwnedHandle` ouvert pour empêcher toute réutilisation du PID (anti-TOCTOU)
/// et n'appelle jamais `TerminateProcess`.
pub fn close_process_politely(pid: u32, extra_protected: &[String]) -> Result<u32, String> {
    let processes = list_processes()?;
    let normalized_extra = normalize_protected_set(extra_protected);
    let proc_tuples: Vec<(u32, u32, &str)> = processes
        .iter()
        .map(|p| (p.pid, p.parent_pid, p.name.as_str()))
        .collect();
    let protected_pids =
        collect_protected_pids(std::process::id(), &proc_tuples, &normalized_extra);

    let snapshot_name = processes
        .iter()
        .find(|p| p.pid == pid)
        .map(|p| p.name.as_str())
        .ok_or_else(|| format!("Processus introuvable (PID {pid}) : déjà fermé ?"))?;

    if is_protected_with_sets(pid, snapshot_name, &protected_pids, &normalized_extra) {
        return Err(format!("Processus protégé ({snapshot_name}) : fermeture refusée."));
    }

    // Épingle le PID via un handle ouvert (lecture limitée + synchronisation) pendant tout l'envoi.
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: ouverture sans droits d'écriture ; handle exclusivement confié à `OwnedHandle`.
    let raw = unsafe { OpenProcess(access, false, pid) }.map_err(|_| {
        format!("Processus protégé ou inaccessible ({snapshot_name}, PID {pid}) : fermeture refusée.")
    })?;
    let handle = unsafe { OwnedHandle::new(raw) }.ok_or_else(|| {
        format!("Impossible d'ouvrir le processus ({snapshot_name}, PID {pid}).")
    })?;

    let image_path = query_image_name(&handle).ok_or_else(|| {
        format!("Impossible de vérifier l'identité du processus (PID {pid}) : fermeture refusée.")
    })?;
    if is_protected_with_sets(pid, &image_path, &protected_pids, &normalized_extra) {
        return Err(format!("Processus protégé ({snapshot_name}) : fermeture refusée."));
    }
    if !is_process_alive(&handle) {
        return Err(format!("Processus déjà terminé ({snapshot_name}, PID {pid})."));
    }

    let (primary, fallback) = find_closable_windows(pid);
    if primary.is_empty() && fallback.is_empty() {
        return Err(format!(
            "Aucune fenêtre fermable trouvée pour {snapshot_name} (PID {pid})."
        ));
    }

    let mut sent = post_close_batch(&handle, &primary);
    if sent == 0 {
        sent = post_close_batch(&handle, &fallback);
    }
    if sent == 0 {
        return Err(format!(
            "Impossible d'envoyer une demande de fermeture à {snapshot_name} (PID {pid})."
        ));
    }
    Ok(sent)
}
