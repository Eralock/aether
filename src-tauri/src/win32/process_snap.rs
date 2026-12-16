//! Snapshot léger des processus Win32 — 100 % Anti-Cheat Safe.
//! Utilise exclusivement `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` + `OwnedHandle` RAII.
//! Strictement 0 appel à `OpenProcess` dans ce module.
use std::collections::HashSet;

use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use crate::core::ram::normalize_exe_name;
use crate::win32::raii::OwnedHandle;

#[derive(Clone, Debug)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
}

fn wide_nul_to_string(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len])
}

/// Énumère les processus en cours via `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` seul.
/// N'ouvre jamais de handle de processus (`OpenProcess` interdit ici).
pub fn list_processes() -> Result<Vec<ProcessEntry>, String> {
    // SAFETY: appel user-mode lecture seule ; le handle retourné est immédiatement confié à `OwnedHandle`.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|err| format!("Impossible d'énumérer les processus : {err}"))?;
    let snapshot = unsafe { OwnedHandle::new(raw) }
        .ok_or_else(|| "Handle de snapshot processus invalide.".to_string())?;

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    let mut result = Vec::new();
    // SAFETY: `snapshot` est vivant et `entry.dwSize` vaut exactement `size_of::<PROCESSENTRY32W>()`.
    if unsafe { Process32FirstW(snapshot.raw(), &mut entry) }.is_err() {
        return Ok(result);
    }
    loop {
        result.push(ProcessEntry {
            pid: entry.th32ProcessID,
            parent_pid: entry.th32ParentProcessID,
            name: wide_nul_to_string(&entry.szExeFile),
        });
        // SAFETY: itération tant que `snapshot` est vivant et `entry` correctement initialisé.
        if unsafe { Process32NextW(snapshot.raw(), &mut entry) }.is_err() {
            break;
        }
    }
    Ok(result)
}

/// Retourne l'ensemble des noms d'exécutables actifs normalisés (minuscules, sans `.exe`).
/// Utilisé par `game_watcher` : 0 `OpenProcess`, 100 % anti-cheat safe.
pub fn snapshot_normalized_names() -> Result<HashSet<String>, String> {
    let entries = list_processes()?;
    let mut names = HashSet::with_capacity(entries.len());
    for proc in entries {
        let normalized = normalize_exe_name(&proc.name);
        if !normalized.is_empty() {
            names.insert(normalized);
        }
    }
    Ok(names)
}
