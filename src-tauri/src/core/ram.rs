//! Liste blanche vitale & anti-cheat pour la purge RAM et la fermeture polie.
//! Logique pure, sans appel Win32, testée unitairement.
use std::collections::{HashMap, HashSet, VecDeque};

use serde::Serialize;

/// Processus Windows critiques, audio/IME et services anti-cheat : jamais purgés ni fermés.
const PROTECTED_NAMES: &[&str] = &[
    // Noyau, session, audio & IME Windows
    "system",
    "system idle process",
    "memory compression",
    "secure system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "dwm",
    "explorer",
    "fontdrvhost",
    "sihost",
    "taskhostw",
    "audiodg",
    "ctfmon",
    "conhost",
    "msmpeng",
    "securityhealthservice",
    "wmiprvse",
    "spoolsv",
    "dllhost",
    "runtimebroker",
    // Anti-cheats (Vanguard, EAC, BattlEye, FACEIT, EA, PunkBuster, ACE, GameGuard)
    "vgk",
    "vgc",
    "easyanticheat",
    "easyanticheat_eos",
    "beservice",
    "beclient",
    "faceitservice",
    "faceitclient",
    "faceit",
    "riotclientservices",
    "eaanticheat.gameservice",
    "eaanticheat.gameservicelauncher",
    "pnkbstra",
    "pnkbstrb",
    "sguard64",
    "sguardsvc64",
    "gamemon",
    "gamemon64",
];

/// Résultat sérialisable d'une purge RAM utilisateur (`K32EmptyWorkingSet`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeResult {
    pub freed_mb: f64,
    pub freed_bytes: u64,
    pub trimmed_count: u32,
    pub skipped_protected: u32,
}

/// Normalise un nom ou chemin d'exécutable : retire espaces et guillemets, extrait le
/// basename, passe en minuscules Unicode et retire l'extension `.exe`.
pub fn normalize_exe_name(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'');
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let lower = base.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

/// Pré-normalise une liste de jeux/processus protégés une seule fois avant une boucle.
pub fn normalize_protected_set(extra: &[String]) -> HashSet<String> {
    extra
        .iter()
        .map(|entry| normalize_exe_name(entry))
        .filter(|name| !name.is_empty())
        .collect()
}

/// Retourne `roots` ainsi que tout leur arbre de descendants à partir de paires `(pid, parent_pid)`.
/// Protège contre les cycles éventuels dans le graphe de PIDs.
fn collect_descendants_from_roots(roots: &[u32], pid_parents: &[(u32, u32)]) -> HashSet<u32> {
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, parent) in pid_parents {
        if pid != 0 && pid != parent {
            children_by_parent.entry(parent).or_default().push(pid);
        }
    }

    let mut protected = HashSet::new();
    let mut queue = VecDeque::new();
    for &root in roots {
        if protected.insert(root) {
            queue.push_back(root);
        }
    }

    while let Some(current) = queue.pop_front() {
        if let Some(children) = children_by_parent.get(&current) {
            for &child in children {
                if protected.insert(child) {
                    queue.push_back(child);
                }
            }
        }
    }
    protected
}

/// Retourne `root_pid` ainsi que tout son arbre de descendants à partir de paires `(pid, parent_pid)`.
/// Protège contre les cycles éventuels dans le graphe de PIDs.
pub fn collect_descendant_pids(root_pid: u32, pid_parents: &[(u32, u32)]) -> HashSet<u32> {
    collect_descendants_from_roots(&[root_pid], pid_parents)
}

/// Retourne `self_pid`, tous les PIDs correspondant à `normalized_extra` (jeux/launchers configurés)
/// ainsi que l'intégralité de leurs arbres de processus enfants (ex. `valorant.exe` ->
/// `VALORANT-Win64-Shipping.exe`).
pub fn collect_protected_pids(
    self_pid: u32,
    processes: &[(u32, u32, &str)],
    normalized_extra: &HashSet<String>,
) -> HashSet<u32> {
    let mut roots = vec![self_pid];
    if !normalized_extra.is_empty() {
        for &(pid, _, name) in processes {
            if pid != 0 && normalized_extra.contains(&normalize_exe_name(name)) {
                roots.push(pid);
            }
        }
    }
    let pid_parents: Vec<(u32, u32)> = processes.iter().map(|&(pid, parent, _)| (pid, parent)).collect();
    collect_descendants_from_roots(&roots, &pid_parents)
}

/// Convertit un gain en octets en mégaoctets arrondis au dixième.
pub fn bytes_to_mb_rounded(bytes: u64) -> f64 {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    (mb * 10.0).round() / 10.0
}

/// Variante performante utilisant des ensembles pré-calculés (`protected_pids` inclut `self` + enfants).
pub fn is_protected_with_sets(
    pid: u32,
    name: &str,
    protected_pids: &HashSet<u32>,
    normalized_extra: &HashSet<String>,
) -> bool {
    if pid == 0 || pid == 4 || protected_pids.contains(&pid) {
        return true;
    }
    let normalized = normalize_exe_name(name);
    if normalized.is_empty() {
        return true;
    }
    PROTECTED_NAMES.contains(&normalized.as_str()) || normalized_extra.contains(&normalized)
}

/// Vrai si le processus est vital, anti-cheat, jeu configuré (`extra_protected`) ou `self`.
pub fn is_protected_process(pid: u32, name: &str, extra_protected: &[String]) -> bool {
    is_protected_process_with_self(pid, std::process::id(), name, extra_protected)
}

/// Variante pure avec `self_pid` explicite pour les tests unitaires déterministes.
pub fn is_protected_process_with_self(
    pid: u32,
    self_pid: u32,
    name: &str,
    extra_protected: &[String],
) -> bool {
    let mut protected_pids = HashSet::with_capacity(1);
    protected_pids.insert(self_pid);
    let normalized_extra = normalize_protected_set(extra_protected);
    is_protected_with_sets(pid, name, &protected_pids, &normalized_extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_vital_windows_processes_regardless_of_case_and_extension() {
        for name in [
            "System",
            "Memory Compression",
            "Secure System",
            "REGISTRY",
            "smss.exe",
            "CSRSS.EXE",
            "wininit.exe",
            "WinLogon.exe",
            "Services.exe",
            "lsass.exe",
            "svchost.exe",
            "DWM.exe",
            "Explorer.EXE",
            "fontdrvhost.exe",
            "sihost.exe",
            "taskhostw.exe",
            "audiodg.exe",
            "ctfmon.exe",
            "conhost.exe",
            "MsMpEng.exe",
            "SecurityHealthService.exe",
            "WmiPrvSE.exe",
            "spoolsv.exe",
            "dllhost.exe",
            "RuntimeBroker.exe",
        ] {
            assert!(
                is_protected_process_with_self(1234, 9999, name, &[]),
                "{name} doit être protégé"
            );
        }
    }

    #[test]
    fn protects_anticheats() {
        for name in [
            "vgk",
            "vgc.exe",
            "EasyAntiCheat.exe",
            "EASYANTICHEAT_EOS.EXE",
            "BEService.exe",
            "BEClient.exe",
            "FACEITService.exe",
            "FACEITClient.exe",
            "faceit.exe",
            "RiotClientServices.exe",
            "EAAntiCheat.GameService.exe",
            "EAAntiCheat.GameServiceLauncher.exe",
            "PnkBstrA.exe",
            "PnkBstrB.exe",
            "SGuard64.exe",
            "SGuardSvc64.exe",
            "GameMon.exe",
            "GameMon64.exe",
        ] {
            assert!(
                is_protected_process_with_self(4321, 9999, name, &[]),
                "{name} doit être protégé"
            );
        }
    }

    #[test]
    fn protects_self_and_kernel_pids() {
        let my_pid = std::process::id();
        assert!(is_protected_process(my_pid, "aether.exe", &[]));
        assert!(is_protected_process_with_self(9999, 9999, "notepad.exe", &[]));
        assert!(is_protected_process_with_self(0, 9999, "anything.exe", &[]));
        assert!(is_protected_process_with_self(4, 9999, "anything.exe", &[]));
    }

    #[test]
    fn protects_self_descendants_including_webview2_tree() {
        // 100 (aether) -> 200 (msedgewebview2) -> 300 (gpu) & 301 (renderer) ; 400 indépendant
        let tree = vec![(100, 1), (200, 100), (300, 200), (301, 200), (400, 1)];
        let protected = collect_descendant_pids(100, &tree);
        let empty = HashSet::new();

        assert!(is_protected_with_sets(100, "aether.exe", &protected, &empty));
        assert!(is_protected_with_sets(200, "msedgewebview2.exe", &protected, &empty));
        assert!(is_protected_with_sets(300, "msedgewebview2.exe", &protected, &empty));
        assert!(is_protected_with_sets(301, "msedgewebview2.exe", &protected, &empty));
        assert!(!is_protected_with_sets(400, "notepad.exe", &protected, &empty));
    }

    #[test]
    fn protects_configured_games_with_quotes_and_unicode_case() {
        let games = vec![
            "\"C:\\Games\\CS2.EXE\"".to_string(),
            "'ÉditionSpéciale.exe'".to_string(),
        ];
        assert!(is_protected_process_with_self(2222, 9999, "cs2.exe", &games));
        assert!(is_protected_process_with_self(2223, 9999, "éditionspéciale.exe", &games));
        assert!(!is_protected_process_with_self(2224, 9999, "notepad.exe", &games));
    }

    #[test]
    fn protects_configured_games_and_their_descendant_pids() {
        // 100 (aether) -> 101 (webview2) ; 500 (valorant.exe launcher) -> 501 (VALORANT-Win64-Shipping.exe) -> 502 (crashhandler)
        let procs = [
            (100, 1, "aether.exe"),
            (101, 100, "msedgewebview2.exe"),
            (500, 1, "valorant.exe"),
            (501, 500, "VALORANT-Win64-Shipping.exe"),
            (502, 501, "CrashReportClient.exe"),
            (600, 1, "chrome.exe"),
        ];
        let extra = normalize_protected_set(&["valorant.exe".to_string()]);
        let protected = collect_protected_pids(100, &procs, &extra);

        assert!(is_protected_with_sets(500, "valorant.exe", &protected, &extra));
        assert!(is_protected_with_sets(501, "VALORANT-Win64-Shipping.exe", &protected, &extra));
        assert!(is_protected_with_sets(502, "CrashReportClient.exe", &protected, &extra));
        assert!(!is_protected_with_sets(600, "chrome.exe", &protected, &extra));
    }

    #[test]
    fn allows_normal_user_applications() {
        for name in ["chrome.exe", "discord.exe", "notepad.exe", "Code.exe"] {
            assert!(
                !is_protected_process_with_self(5555, 9999, name, &[]),
                "{name} ne doit pas être protégé"
            );
        }
    }

    #[test]
    fn normalize_handles_paths_quotes_unicode_and_whitespace() {
        assert_eq!(normalize_exe_name("  \"C:\\Windows\\System32\\DWM.EXE\" "), "dwm");
        assert_eq!(normalize_exe_name("'Étoile.EXE'"), "étoile");
        assert_eq!(normalize_exe_name("vgk"), "vgk");
    }
}
