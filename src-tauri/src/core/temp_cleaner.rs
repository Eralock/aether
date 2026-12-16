//! Nettoyeur `%TEMP%` sécurisé : scan borné (min-heap) et suppression atomique par handle
//! Win32 strictement confinée au dossier temporaire canonique, sans suivre ni symlinks ni jonctions.
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileDispositionInfo, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    VOLUME_NAME_DOS,
};

use crate::win32::raii::OwnedHandle;

const MAX_SCAN_DEPTH: usize = 16;
const MAX_SCAN_ENTRIES: usize = 2_000;
const MAX_VISITED_NODES: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TempEntry {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TempScan {
    pub count: usize,
    pub total_bytes: u64,
    pub truncated: bool,
    pub entries: Vec<TempEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    pub deleted: usize,
    pub skipped: usize,
    pub freed_bytes: u64,
}

/// Wrapper ordonné par taille pour maintenir un min-heap borné des plus gros fichiers.
#[derive(Eq, PartialEq)]
struct HeapEntry(TempEntry);

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0
            .size_bytes
            .cmp(&other.0.size_bytes)
            .then_with(|| self.0.path.cmp(&other.0.path))
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Vrai si l'entrée est un lien symbolique ou un reparse point NTFS (jonction, mount point).
fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return true;
        }
    }
    false
}

/// Retire le préfixe verbatim `\\?\UNC\` (vers `\\...`) ou `\\?\` pour un affichage lisible.
fn display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

/// Extrait les composants `(brut, minuscules Unicode)` d'un chemin absolu.
/// Refuse `..` ainsi que `:` et `\0` dans tout segment normal (bloque les ADS NTFS).
fn split_clean_components(path: &Path) -> Result<Vec<(OsString, String)>, String> {
    let cleaned = display_path(path);
    let cleaned_path = Path::new(&cleaned);
    let mut parts = Vec::new();
    for component in cleaned_path.components() {
        match component {
            Component::Prefix(p) => {
                let raw = p.as_os_str().to_os_string();
                let key = raw.to_string_lossy().to_lowercase();
                parts.push((raw, key));
            }
            Component::RootDir => {
                let raw = component.as_os_str().to_os_string();
                let key = raw.to_string_lossy().to_lowercase();
                parts.push((raw, key));
            }
            Component::Normal(seg) => {
                let text = seg.to_string_lossy();
                if text.contains(':') || text.contains('\0') {
                    return Err(
                        "Caractère interdit dans un segment de chemin (ADS/NUL refusé)."
                            .to_string(),
                    );
                }
                parts.push((seg.to_os_string(), text.to_lowercase()));
            }
            Component::ParentDir => {
                return Err("Traversée de répertoire ('..') refusée.".to_string());
            }
            Component::CurDir => {}
        }
    }
    if parts.is_empty() {
        return Err("Chemin vide refusé.".to_string());
    }
    Ok(parts)
}

fn is_strict_descendant_parts(
    root_parts: &[(OsString, String)],
    cand_parts: &[(OsString, String)],
) -> bool {
    cand_parts.len() > root_parts.len()
        && root_parts
            .iter()
            .zip(cand_parts.iter())
            .all(|((_, r), (_, c))| r == c)
}

/// Valide que `raw` désigne un enfant strict de `canon_root`, sans `..`, sans ADS,
/// sans sortir de la racine et sans traverser aucun symlink ni jonction NTFS.
/// Retourne `Ok(None)` uniquement si le fichier a déjà disparu (`NotFound`).
fn validate_child(
    canon_root: &Path,
    root_parts: &[(OsString, String)],
    raw: &str,
) -> Result<Option<(PathBuf, String)>, String> {
    if raw.trim().is_empty() {
        return Err("Chemin vide refusé.".to_string());
    }
    let candidate = Path::new(raw);
    if !candidate.is_absolute() {
        return Err(format!("Chemin relatif refusé : {raw}"));
    }

    let cand_parts = split_clean_components(candidate)?;
    if !is_strict_descendant_parts(root_parts, &cand_parts) {
        return Err(format!("Chemin hors du dossier temporaire ou racine interdite : {raw}"));
    }

    // Descente composant par composant depuis `canon_root` avec `symlink_metadata`.
    let mut current = canon_root.to_path_buf();
    let rel_parts = &cand_parts[root_parts.len()..];
    for (idx, (seg, _)) in rel_parts.iter().enumerate() {
        current.push(seg);
        let meta = match fs::symlink_metadata(&current) {
            Ok(m) => m,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(format!(
                    "Impossible de vérifier '{}' : {err}",
                    display_path(&current)
                ));
            }
        };
        if is_reparse_or_symlink(&meta) {
            return Err(format!("Lien symbolique ou jonction refusé : {raw}"));
        }
        let is_last = idx + 1 == rel_parts.len();
        if !is_last && !meta.is_dir() {
            return Err(format!("Composant parent invalide : {raw}"));
        }
        if is_last {
            if !meta.is_file() {
                return Err(format!(
                    "Seuls les fichiers réguliers peuvent être supprimés : {raw}"
                ));
            }
            let dedup_key = display_path(&current).to_lowercase();
            return Ok(Some((current, dedup_key)));
        }
    }
    Err(format!("Chemin invalide : {raw}"))
}

enum DeleteOutcome {
    Deleted(u64),
    Skipped,
}

fn final_path_of_handle(handle: &OwnedHandle) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    // SAFETY: `handle` est un handle fichier valide ; `buf` est alloué localement.
    let len = unsafe { GetFinalPathNameByHandleW(handle.raw(), &mut buf, VOLUME_NAME_DOS) };
    if len == 0 {
        return None;
    }
    if (len as usize) >= buf.len() {
        buf.resize((len as usize) + 1, 0);
        // SAFETY: `buf` a été redimensionné pour contenir la chaîne complète + NUL.
        let len2 = unsafe { GetFinalPathNameByHandleW(handle.raw(), &mut buf, VOLUME_NAME_DOS) };
        if len2 == 0 || (len2 as usize) >= buf.len() {
            return None;
        }
        return Some(PathBuf::from(String::from_utf16_lossy(&buf[..len2 as usize])));
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Suppression atomique sur handle Win32 (anti-TOCTOU) :
/// 1. Ouvre sans suivre les reparse points (`FILE_FLAG_OPEN_REPARSE_POINT`).
/// 2. Vérifie `GetFileInformationByHandle` (ni dossier ni reparse point).
/// 3. Vérifie `GetFinalPathNameByHandleW` strictement sous `canon_root`.
/// 4. Marque le fichier pour suppression sur ce même handle (`FileDispositionInfo`).
fn delete_file_by_handle(
    path: &Path,
    root_parts: &[(OsString, String)],
) -> Result<DeleteOutcome, String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let access = DELETE.0 | FILE_READ_ATTRIBUTES.0;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

    // SAFETY: `wide` est une chaîne UTF-16 terminée par NUL ; handle confié à `OwnedHandle`.
    let raw = match unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            share,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => return Ok(DeleteOutcome::Skipped),
    };
    let Some(handle) = (unsafe { OwnedHandle::new(raw) }) else {
        return Ok(DeleteOutcome::Skipped);
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` détient `FILE_READ_ATTRIBUTES` ; `info` est local.
    if unsafe { GetFileInformationByHandle(handle.raw(), &mut info) }.is_err() {
        return Ok(DeleteOutcome::Skipped);
    }
    let forbidden_attrs = FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0;
    if info.dwFileAttributes & forbidden_attrs != 0 {
        return Err(format!(
            "Entrée modifiée en dossier ou reparse point refusée : {}",
            display_path(path)
        ));
    }

    let Some(final_path) = final_path_of_handle(&handle) else {
        return Err(format!(
            "Impossible de résoudre le chemin final du handle : {}",
            display_path(path)
        ));
    };
    let final_parts = split_clean_components(&final_path)?;
    if !is_strict_descendant_parts(root_parts, &final_parts) {
        return Err(format!(
            "Déviation hors du dossier temporaire détectée (TOCTOU bloqué) : {}",
            display_path(path)
        ));
    }

    let size_bytes = ((info.nFileSizeHigh as u64) << 32) | (info.nFileSizeLow as u64);
    let disp = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: `handle` détient `DELETE` ; `disp` est un `FILE_DISPOSITION_INFO` local valide.
    let res = unsafe {
        SetFileInformationByHandle(
            handle.raw(),
            FileDispositionInfo,
            (&disp as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    match res {
        Ok(()) => Ok(DeleteOutcome::Deleted(size_bytes)),
        Err(_) => Ok(DeleteOutcome::Skipped),
    }
}

struct ScanAccumulator {
    heap: BinaryHeap<Reverse<HeapEntry>>,
    visited: usize,
    truncated: bool,
}

fn scan_recursive(dir: &Path, depth: usize, acc: &mut ScanAccumulator) {
    if depth > MAX_SCAN_DEPTH || acc.visited >= MAX_VISITED_NODES {
        acc.truncated = true;
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        if acc.visited >= MAX_VISITED_NODES {
            acc.truncated = true;
            break;
        }
        acc.visited += 1;

        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_or_symlink(&meta) {
            continue;
        }
        if meta.is_dir() {
            scan_recursive(&path, depth + 1, acc);
        } else if meta.is_file() {
            let item = TempEntry {
                path: display_path(&path),
                name: entry.file_name().to_string_lossy().into_owned(),
                size_bytes: meta.len(),
            };
            if acc.heap.len() < MAX_SCAN_ENTRIES {
                acc.heap.push(Reverse(HeapEntry(item)));
            } else {
                acc.truncated = true;
                if let Some(smallest) = acc.heap.peek() {
                    if item.size_bytes > smallest.0 .0.size_bytes {
                        let _ = acc.heap.pop();
                        acc.heap.push(Reverse(HeapEntry(item)));
                    }
                }
            }
        }
    }
}

/// Scanne un dossier racine arbitraire (utilisé par `scan_temp_files` et les tests).
pub fn scan_dir(root: &Path) -> Result<TempScan, String> {
    let canon_root =
        fs::canonicalize(root).map_err(|err| format!("Dossier temporaire inaccessible : {err}"))?;
    let root_meta = fs::symlink_metadata(&canon_root)
        .map_err(|err| format!("Métadonnées temporaires inaccessibles : {err}"))?;
    if !root_meta.is_dir() || is_reparse_or_symlink(&root_meta) {
        return Err("La racine temporaire n'est pas un dossier régulier.".to_string());
    }

    let mut acc = ScanAccumulator {
        heap: BinaryHeap::with_capacity(MAX_SCAN_ENTRIES.min(256)),
        visited: 0,
        truncated: false,
    };
    scan_recursive(&canon_root, 0, &mut acc);

    let mut entries: Vec<TempEntry> = acc.heap.into_iter().map(|Reverse(h)| h.0).collect();
    entries.sort_unstable_by_key(|e| Reverse(e.size_bytes));
    let total_bytes = entries
        .iter()
        .fold(0u64, |total, e| total.saturating_add(e.size_bytes));
    let count = entries.len();
    Ok(TempScan { count, total_bytes, truncated: acc.truncated, entries })
}

/// Valide tous les chemins demandés puis supprime chaque fichier via son handle Win32.
/// Refuse globalement tout dépassement de quota, traversal, chemin externe, ADS, symlink ou jonction.
pub fn clean_in_dir(root: &Path, paths: &[String]) -> Result<CleanResult, String> {
    if paths.len() > MAX_SCAN_ENTRIES {
        return Err(format!(
            "Trop de fichiers demandés ({} > limite de {MAX_SCAN_ENTRIES}).",
            paths.len()
        ));
    }

    let canon_root =
        fs::canonicalize(root).map_err(|err| format!("Dossier temporaire inaccessible : {err}"))?;
    let root_parts = split_clean_components(&canon_root)?;

    let mut validated: Vec<PathBuf> = Vec::with_capacity(paths.len());
    let mut seen: HashSet<String> = HashSet::with_capacity(paths.len());
    let mut skipped: usize = 0;

    // Phase 1 : validation structurelle et anti-jonction de tous les chemins.
    for raw in paths {
        match validate_child(&canon_root, &root_parts, raw)? {
            Some((safe_path, dedup_key)) => {
                if seen.insert(dedup_key) {
                    validated.push(safe_path);
                }
            }
            None => skipped += 1,
        }
    }

    // Phase 2 : suppression atomique par handle (re-vérifie reparse point et chemin final noyau).
    let mut deleted: usize = 0;
    let mut freed_bytes: u64 = 0;
    for path in validated {
        match delete_file_by_handle(&path, &root_parts)? {
            DeleteOutcome::Deleted(size) => {
                deleted += 1;
                freed_bytes = freed_bytes.saturating_add(size);
            }
            DeleteOutcome::Skipped => {
                skipped += 1;
            }
        }
    }

    Ok(CleanResult { deleted, skipped, freed_bytes })
}

/// Scanne `%TEMP%` de l'utilisateur courant.
pub fn scan_temp_files() -> Result<TempScan, String> {
    scan_dir(&std::env::temp_dir())
}

/// Nettoie uniquement les chemins préalablement prévisualisés dans `%TEMP%`.
pub fn clean_temp_files(paths: &[String]) -> Result<CleanResult, String> {
    clean_in_dir(&std::env::temp_dir(), paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestSandbox {
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
    }

    impl TestSandbox {
        fn new(tag: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let base = std::env::temp_dir().join(format!(
                "aether_temp_test_{tag}_{}_{id}",
                std::process::id()
            ));
            let root = base.join("temp_root");
            let outside = base.join("outside_secret");
            let _ = fs::remove_dir_all(&base);
            fs::create_dir_all(&root).expect("création root test");
            fs::create_dir_all(&outside).expect("création outside test");
            Self { base, root, outside }
        }
    }

    impl Drop for TestSandbox {
        fn drop(&mut self) {
            if let Ok(entries) = fs::read_dir(&self.root) {
                for entry in entries.flatten() {
                    if let Ok(meta) = fs::symlink_metadata(entry.path()) {
                        if is_reparse_or_symlink(&meta) {
                            let _ = fs::remove_dir(entry.path());
                            let _ = fs::remove_file(entry.path());
                        }
                    }
                }
            }
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn scans_and_cleans_regular_files_only() {
        let sb = TestSandbox::new("basic");
        let f1 = sb.root.join("a.tmp");
        let nested = sb.root.join("sub");
        fs::create_dir_all(&nested).expect("sub");
        let f2 = nested.join("b.log");
        fs::write(&f1, vec![1u8; 1024]).expect("write f1");
        fs::write(&f2, vec![2u8; 2048]).expect("write f2");

        let scan = scan_dir(&sb.root).expect("scan_dir");
        assert_eq!(scan.count, 2);
        assert_eq!(scan.total_bytes, 3072);
        assert!(!scan.truncated);
        assert_eq!(scan.entries[0].name, "b.log");

        let paths: Vec<String> = scan.entries.into_iter().map(|e| e.path).collect();
        let cleaned = clean_in_dir(&sb.root, &paths).expect("clean_in_dir");
        assert_eq!(cleaned.deleted, 2);
        assert_eq!(cleaned.skipped, 0);
        assert_eq!(cleaned.freed_bytes, 3072);
        assert!(!f1.exists());
        assert!(!f2.exists());
    }

    #[test]
    fn rejects_path_traversal_and_preserves_outside_file() {
        let sb = TestSandbox::new("traversal");
        let secret = sb.outside.join("keep.txt");
        fs::write(&secret, b"important").expect("write secret");

        let traversal = format!(
            "{}\\..\\outside_secret\\keep.txt",
            display_path(&fs::canonicalize(&sb.root).expect("canon"))
        );
        let result = clean_in_dir(&sb.root, &[traversal]);
        assert!(result.is_err(), "le path traversal doit être refusé");
        assert!(secret.exists(), "le fichier hors racine doit rester intact");
    }

    #[test]
    fn rejects_external_absolute_path_and_root_itself() {
        let sb = TestSandbox::new("external");
        let secret = sb.outside.join("secret.txt");
        fs::write(&secret, b"ne pas toucher").expect("write secret");

        let ext = display_path(&fs::canonicalize(&secret).expect("canon"));
        assert!(clean_in_dir(&sb.root, &[ext]).is_err());
        assert!(secret.exists());

        let root_str = display_path(&fs::canonicalize(&sb.root).expect("canon"));
        assert!(clean_in_dir(&sb.root, &[root_str]).is_err());
    }

    #[test]
    fn rejects_ads_payload_cap_and_deduplicates_case_variants() {
        let sb = TestSandbox::new("ads_cap");
        let f = sb.root.join("note.tmp");
        fs::write(&f, b"hello").expect("write note");
        let root_str = display_path(&fs::canonicalize(&sb.root).expect("canon"));

        // Rejet ADS NTFS
        let ads = format!("{root_str}\\note.tmp:hidden");
        assert!(clean_in_dir(&sb.root, &[ads]).is_err());
        assert!(f.exists());

        // Rejet dépassement de quota
        let too_many = vec![format!("{root_str}\\note.tmp"); MAX_SCAN_ENTRIES + 1];
        assert!(clean_in_dir(&sb.root, &too_many).is_err());
        assert!(f.exists());

        // Déduplication insensible à la casse
        let dup = vec![
            format!("{root_str}\\note.tmp"),
            format!("{root_str}\\NOTE.TMP"),
        ];
        let cleaned = clean_in_dir(&sb.root, &dup).expect("clean dedup");
        assert_eq!(cleaned.deleted, 1);
        assert_eq!(cleaned.skipped, 0);
    }

    #[test]
    fn display_path_preserves_unc_prefix() {
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\srv\share\Temp")),
            r"\\srv\share\Temp"
        );
        assert_eq!(display_path(Path::new(r"\\?\C:\Temp")), r"C:\Temp");
    }

    #[cfg(windows)]
    #[test]
    fn ignores_and_rejects_ntfs_junctions() {
        use std::process::Command;

        let sb = TestSandbox::new("junction");
        let secret = sb.outside.join("do_not_delete.txt");
        fs::write(&secret, b"protege").expect("write secret");

        let junction = sb.root.join("link_out");
        let status = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &sb.outside.to_string_lossy(),
            ])
            .status()
            .expect("mklink /J");
        assert!(status.success(), "mklink /J doit réussir sans élévation");

        let scan = scan_dir(&sb.root).expect("scan_dir");
        assert_eq!(scan.count, 0, "la jonction ne doit pas être parcourue");

        let via_junction = format!(
            "{}\\link_out\\do_not_delete.txt",
            display_path(&fs::canonicalize(&sb.root).expect("canon"))
        );
        let result = clean_in_dir(&sb.root, &[via_junction]);
        assert!(result.is_err(), "la suppression à travers une jonction doit être refusée");
        assert!(secret.exists(), "le fichier cible de la jonction doit rester intact");
    }
}
