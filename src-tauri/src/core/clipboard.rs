//! Historique presse-papiers 100 % RAM-only avec écouteur Win32 natif (`HWND_MESSAGE`).
//! Zéro écriture disque, respect des formats de confidentialité Windows et RAII strict.
use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::GlobalSize;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowLongPtrW,
    TranslateMessage, UnregisterClassW, GWLP_USERDATA, HWND_MESSAGE, MSG, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSEXW,
};

use crate::state::AppState;
use crate::win32::raii::{ClipboardGuard, GlobalLockGuard, GlobalMemGuard};

/// Format Win32 standard `CF_UNICODETEXT`.
const CF_UNICODETEXT: u32 = 13;

/// Taille maximale d'une entrée texte conservée en RAM (64 Ko UTF-8).
pub const MAX_CLIP_ENTRY_BYTES: usize = 64 * 1024;
/// Nombre maximal d'entrées par défaut.
pub const DEFAULT_CLIPBOARD_MAX: usize = 25;
/// Plafond absolu pour `normal.clipboardMax`.
pub const MAX_CLIPBOARD_LIMIT: usize = 100;
/// Événement émis vers `main` uniquement lorsque la fenêtre est visible.
pub const CLIPBOARD_UPDATED_EVENT: &str = "clipboard:updated";

const LISTENER_CLASS_NAME: PCWSTR = w!("AetherClipboardListenerWindow");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipEntry {
    pub id: String,
    pub text: String,
    pub preview: String,
    pub char_count: usize,
    pub byte_len: usize,
    pub captured_at_ms: u64,
}

/// Ring-buffer mémoire pur (0 écriture disque, testable unitairement).
#[derive(Debug)]
pub struct ClipboardHistory {
    entries: VecDeque<ClipEntry>,
    max_entries: usize,
    next_seq: u64,
    ignore_next_copy: Option<String>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new(DEFAULT_CLIPBOARD_MAX)
    }
}

impl ClipboardHistory {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries: clamp_max_entries(max_entries),
            next_seq: 1,
            ignore_next_copy: None,
        }
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    pub fn set_max_entries(&mut self, max_entries: usize) {
        self.max_entries = clamp_max_entries(max_entries);
        self.entries.truncate(self.max_entries);
    }

    /// Marque le prochain texte écrit par Aether lui-même afin d'éviter un doublon lors
    /// du `WM_CLIPBOARDUPDATE` déclenché par `copy_clip_item`.
    pub fn mark_self_copy(&mut self, text: String) {
        self.ignore_next_copy = Some(text);
    }

    /// Efface le marqueur d'auto-copie (ex. si l'écriture presse-papiers a échoué).
    pub fn clear_self_copy(&mut self) {
        self.ignore_next_copy = None;
    }

    /// Ajoute une entrée texte si elle est valide (non vide, <= 64 Ko, non dupliquée
    /// consécutivement). Retourne l'entrée insérée ou `None` si ignorée.
    pub fn push(&mut self, text: String, captured_at_ms: u64) -> Option<ClipEntry> {
        if self.ignore_next_copy.take().as_deref() == Some(text.as_str()) {
            return None;
        }
        if text.trim().is_empty() || text.len() > MAX_CLIP_ENTRY_BYTES {
            return None;
        }
        if self.entries.front().is_some_and(|head| head.text == text) {
            return None;
        }

        let id = format!("clip-{}", self.next_seq);
        self.next_seq = self.next_seq.saturating_add(1);
        let preview = build_preview(&text, 120);
        let char_count = text.chars().count();
        let byte_len = text.len();

        let entry = ClipEntry {
            id,
            text,
            preview,
            char_count,
            byte_len,
            captured_at_ms,
        };
        self.entries.push_front(entry.clone());
        self.entries.truncate(self.max_entries);
        Some(entry)
    }

    pub fn list(&self) -> Vec<ClipEntry> {
        self.entries.iter().cloned().collect()
    }

    pub fn get_text(&self, id: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.text.clone())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.ignore_next_copy = None;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn clamp_max_entries(max_entries: usize) -> usize {
    max_entries.clamp(1, MAX_CLIPBOARD_LIMIT)
}

fn build_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut last_was_space = true;
    let mut count = 0usize;
    let mut truncated = false;

    for ch in text.chars() {
        let mapped = if ch.is_whitespace() { ' ' } else { ch };
        if mapped == ' ' {
            if last_was_space {
                continue;
            }
            last_was_space = true;
        } else {
            last_was_space = false;
        }

        if count >= max_chars {
            truncated = true;
            break;
        }
        out.push(mapped);
        count += 1;
    }

    let trimmed = out.trim_end();
    if truncated {
        format!("{trimmed}…")
    } else {
        trimmed.to_string()
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// État runtime partagé du presse-papiers RAM-only (stocké dans `AppState`).
pub struct ClipboardRuntime {
    pub history: Mutex<ClipboardHistory>,
    pub enabled: AtomicBool,
    stop_requested: AtomicBool,
    listener_hwnd: AtomicIsize,
    listener_thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for ClipboardRuntime {
    fn default() -> Self {
        Self {
            history: Mutex::new(ClipboardHistory::default()),
            enabled: AtomicBool::new(true),
            stop_requested: AtomicBool::new(false),
            listener_hwnd: AtomicIsize::new(0),
            listener_thread: Mutex::new(None),
        }
    }
}

impl ClipboardRuntime {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_max_entries(&self, max_entries: usize) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_max_entries(max_entries);
    }

    pub fn list(&self) -> Vec<ClipEntry> {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list()
    }

    pub fn clear(&self) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn get_text(&self, id: &str) -> Option<String> {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_text(id)
    }

    pub fn mark_self_copy(&self, text: String) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_self_copy(text);
    }

    pub fn clear_self_copy(&self) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear_self_copy();
    }
}

struct ListenerContext {
    app: AppHandle,
    runtime: Arc<ClipboardRuntime>,
    fmt_exclude_monitor: u32,
    fmt_can_include_history: u32,
}

/// Démarre l'écouteur Win32 presse-papiers sur un thread dédié muni d'une fenêtre `HWND_MESSAGE`.
pub fn start_listener(app: AppHandle, runtime: Arc<ClipboardRuntime>) {
    let mut slot = runtime
        .listener_thread
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return;
    }

    runtime.stop_requested.store(false, Ordering::SeqCst);
    let runtime_for_thread = Arc::clone(&runtime);
    let spawned = thread::Builder::new()
        .name("aether-clipboard".to_string())
        .spawn(move || {
            run_listener_loop(app, runtime_for_thread);
        });

    match spawned {
        Ok(handle) => *slot = Some(handle),
        Err(err) => eprintln!("[aether] impossible de démarrer le thread presse-papiers: {err}"),
    }
}

/// Arrête proprement l'écouteur (`WM_CLOSE` -> `RemoveClipboardFormatListener` + `DestroyWindow`).
pub fn stop_listener(runtime: &ClipboardRuntime) {
    runtime.stop_requested.store(true, Ordering::SeqCst);
    let raw_hwnd = runtime.listener_hwnd.swap(0, Ordering::SeqCst);
    if raw_hwnd != 0 {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        // SAFETY: `hwnd` est un handle de notre fenêtre message-only encore vivant ;
        // `PostMessageW(WM_CLOSE)` réveille `GetMessageW` sans bloquer le thread appelant.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    let handle = runtime
        .listener_thread
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(join) = handle {
        let _ = join.join();
    }
}

fn run_listener_loop(app: AppHandle, runtime: Arc<ClipboardRuntime>) {
    // SAFETY: `GetModuleHandleW(None)` retourne le handle de l'exécutable courant.
    let hmodule = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => module,
        Err(err) => {
            eprintln!("[aether] GetModuleHandleW échoué: {err}");
            return;
        }
    };
    let hinstance = HINSTANCE(hmodule.0);

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(clipboard_wnd_proc),
        hInstance: hinstance,
        lpszClassName: LISTENER_CLASS_NAME,
        ..Default::default()
    };

    // SAFETY: `wc` est valide et `LISTENER_CLASS_NAME` est statique (`'static`).
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        // Classe éventuellement déjà enregistrée dans le même process : on tente quand même CreateWindowExW.
        eprintln!("[aether] RegisterClassExW a retourné 0 (classe déjà enregistrée ou erreur)");
    }

    // SAFETY: création d'une fenêtre message-only (`HWND_MESSAGE`) sans affichage ni focus.
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            LISTENER_CLASS_NAME,
            w!("AetherClipboardListener"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(err) => {
            eprintln!("[aether] CreateWindowExW(HWND_MESSAGE) échoué: {err}");
            return;
        }
    };

    // SAFETY: `RegisterClipboardFormatW` prend des chaînes UTF-16 nul-terminées statiques.
    let fmt_exclude_monitor =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    // SAFETY: idem pour le format standard Windows Clipboard History.
    let fmt_can_include_history =
        unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };

    let ctx = Box::new(ListenerContext {
        app,
        runtime: Arc::clone(&runtime),
        fmt_exclude_monitor,
        fmt_can_include_history,
    });
    let ctx_ptr = Box::into_raw(ctx);

    // SAFETY: `hwnd` nous appartient sur ce thread ; `ctx_ptr` reste valide jusqu'après `GetMessageW`.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
    }

    // SAFETY: `hwnd` est valide et créé sur ce thread.
    if let Err(err) = unsafe { AddClipboardFormatListener(hwnd) } {
        eprintln!("[aether] AddClipboardFormatListener échoué: {err}");
        // SAFETY: nettoyage immédiat si l'abonnement échoue.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            drop(Box::from_raw(ctx_ptr));
        }
        return;
    }

    runtime
        .listener_hwnd
        .store(hwnd.0 as isize, Ordering::SeqCst);

    // Si `stop_listener` a déjà été appelé avant l'enregistrement du `hwnd`, on détruit
    // immédiatement la fenêtre sans entrer dans `GetMessageW` (évite tout deadlock sur `join()`).
    if runtime.stop_requested.load(Ordering::SeqCst) {
        runtime.listener_hwnd.store(0, Ordering::SeqCst);
        // SAFETY: `hwnd` nous appartient sur ce thread ; désabonnement et destruction avant libération de `ctx_ptr`.
        unsafe {
            let _ = RemoveClipboardFormatListener(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            let _ = UnregisterClassW(LISTENER_CLASS_NAME, Some(hinstance));
            drop(Box::from_raw(ctx_ptr));
        }
        return;
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: boucle standard de messages Win32 pour la fenêtre de ce thread.
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        // SAFETY: `msg` provient de `GetMessageW`.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    runtime.listener_hwnd.store(0, Ordering::SeqCst);

    // SAFETY: la fenêtre est détruite et la boucle de messages terminée ;
    // aucun `WndProc` ne peut plus accéder à `ctx_ptr`.
    unsafe {
        let _ = UnregisterClassW(LISTENER_CLASS_NAME, Some(hinstance));
        drop(Box::from_raw(ctx_ptr));
    }
}

/// Procédure de fenêtre Win32 protégée contre tout unwind Rust à travers la frontière FFI.
unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        handle_window_message(hwnd, msg, wparam, lparam)
    }));
    match outcome {
        Ok(res) => res,
        Err(_) => {
            eprintln!("[aether] panique interceptée dans clipboard_wnd_proc");
            LRESULT(0)
        }
    }
}

fn handle_window_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            // SAFETY: `GWLP_USERDATA` pointe vers un `ListenerContext` valide tant que la fenêtre existe.
            let raw_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const ListenerContext;
            if let Some(ctx) = unsafe { raw_ptr.as_ref() } {
                on_clipboard_update(hwnd, ctx);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: désenregistrement propre avant destruction de la fenêtre.
            unsafe {
                let _ = RemoveClipboardFormatListener(hwnd);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: signale à `GetMessageW` de sortir proprement de la boucle.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: délégation standard pour tous les autres messages Win32.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn on_clipboard_update(hwnd: HWND, ctx: &ListenerContext) {
    // Pause immédiate si la fonctionnalité est désactivée : on n'ouvre même pas le presse-papiers.
    if !ctx.runtime.is_enabled() {
        return;
    }

    let text = match read_clipboard_text(
        hwnd,
        ctx.fmt_exclude_monitor,
        ctx.fmt_can_include_history,
    ) {
        Ok(Some(text)) => text,
        Ok(None) | Err(_) => return,
    };

    let inserted = ctx
        .runtime
        .history
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(text, now_epoch_ms());

    if let Some(entry) = inserted {
        let state = ctx.app.state::<AppState>();
        if state.main_visible.load(Ordering::Relaxed) {
            let _ = ctx.app.emit_to("main", CLIPBOARD_UPDATED_EVENT, &entry);
        }
    }
}

/// Lit le texte Unicode du presse-papiers en respectant les formats de confidentialité Windows.
fn read_clipboard_text(
    owner: HWND,
    fmt_exclude_monitor: u32,
    fmt_can_include_history: u32,
) -> Result<Option<String>, String> {
    let _clip = ClipboardGuard::open(Some(owner))?;

    // 1. Respect des gestionnaires de mots de passe (`ExcludeClipboardContentFromMonitorProcessing`).
    if fmt_exclude_monitor != 0 {
        // SAFETY: le presse-papiers est ouvert via `_clip`.
        if unsafe { IsClipboardFormatAvailable(fmt_exclude_monitor) }.is_ok() {
            return Ok(None);
        }
    }

    // 2. Respect du format Windows `CanIncludeInClipboardHistory` (fail-closed : DWORD != 0 requis).
    if fmt_can_include_history != 0 {
        // SAFETY: le presse-papiers est ouvert via `_clip`.
        if unsafe { IsClipboardFormatAvailable(fmt_can_include_history) }.is_ok() {
            // SAFETY: le presse-papiers est ouvert via `_clip`.
            let allowed = unsafe { GetClipboardData(fmt_can_include_history) }
                .ok()
                .and_then(|handle| {
                    let hmem = HGLOBAL(handle.0);
                    // SAFETY: `hmem` provient de `GetClipboardData` tant que `_clip` est vivant.
                    let size = unsafe { GlobalSize(hmem) };
                    if size < std::mem::size_of::<u32>() {
                        return None;
                    }
                    // SAFETY: `hmem` est valide pendant la portée de `_clip`.
                    let lock = unsafe { GlobalLockGuard::lock(hmem) }?;
                    // SAFETY: `size >= 4`, lecture non alignée sécurisée d'un `u32`.
                    Some(unsafe { std::ptr::read_unaligned(lock.as_ptr().cast::<u32>()) })
                });
            if !matches!(allowed, Some(val) if val != 0) {
                return Ok(None);
            }
        }
    }

    // 3. Lecture texte Unicode uniquement (`CF_UNICODETEXT`).
    // SAFETY: le presse-papiers est ouvert via `_clip`.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
        return Ok(None);
    }

    // SAFETY: le presse-papiers est ouvert via `_clip`.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }
        .map_err(|err| format!("GetClipboardData(CF_UNICODETEXT) échoué : {err}"))?;
    let hmem = HGLOBAL(handle.0);

    // SAFETY: `hmem` est valide pendant la portée de `_clip`.
    let byte_size = unsafe { GlobalSize(hmem) };
    // Rejet rapide des entrées géantes avant même de convertir en UTF-8 (marge x2 pour UTF-16).
    let max_utf16_bytes = (MAX_CLIP_ENTRY_BYTES * 2) + 4;
    if byte_size == 0 || byte_size > max_utf16_bytes {
        return Ok(None);
    }

    // SAFETY: `hmem` est valide pendant la portée de `_clip`.
    let Some(lock) = (unsafe { GlobalLockGuard::lock(hmem) }) else {
        return Ok(None);
    };

    let max_u16 = byte_size / std::mem::size_of::<u16>();
    // SAFETY: `lock.as_ptr()` pointe vers au moins `max_u16` éléments `u16` tant que `lock` est vivant.
    let slice = unsafe { std::slice::from_raw_parts(lock.as_ptr().cast::<u16>(), max_u16) };
    let nul_pos = slice.iter().position(|&unit| unit == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..nul_pos]);

    if text.len() > MAX_CLIP_ENTRY_BYTES {
        return Ok(None);
    }
    Ok(Some(text))
}

/// Écrit un texte Unicode dans le presse-papiers Windows avec RAII strict.
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_CLIP_ENTRY_BYTES {
        return Err("Entrée presse-papiers trop volumineuse".to_string());
    }

    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let byte_len = utf16
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| "Dépassement de taille UTF-16".to_string())?;

    let _clip = ClipboardGuard::open(None)?;

    // SAFETY: le presse-papiers est ouvert via `_clip`.
    unsafe { EmptyClipboard() }.map_err(|err| format!("EmptyClipboard échoué : {err}"))?;

    let mem = GlobalMemGuard::alloc_moveable(byte_len)?;
    {
        // SAFETY: `mem.raw()` est un handle `HGLOBAL` valide de taille `byte_len`.
        let lock = unsafe { GlobalLockGuard::lock(mem.raw()) }
            .ok_or_else(|| "GlobalLock a échoué".to_string())?;
        // SAFETY: `lock.as_mut_ptr()` dispose de `byte_len` octets non chevauchants.
        unsafe {
            std::ptr::copy_nonoverlapping(
                utf16.as_ptr().cast::<u8>(),
                lock.as_mut_ptr().cast::<u8>(),
                byte_len,
            );
        }
    } // `GlobalUnlock` exécuté avant `SetClipboardData`.

    // SAFETY: le presse-papiers est ouvert, la mémoire est déverrouillée et de taille `byte_len`.
    unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.raw().0))) }
        .map_err(|err| format!("SetClipboardData échoué : {err}"))?;

    // Propriété transférée à Windows : ne plus appeler `GlobalFree`.
    mem.into_transferred();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_max_entries_ring_buffer() {
        let mut hist = ClipboardHistory::new(3);
        assert!(hist.push("un".into(), 1).is_some());
        assert!(hist.push("deux".into(), 2).is_some());
        assert!(hist.push("trois".into(), 3).is_some());
        assert!(hist.push("quatre".into(), 4).is_some());

        let items = hist.list();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "quatre");
        assert_eq!(items[1].text, "trois");
        assert_eq!(items[2].text, "deux");

        // Réduction dynamique du plafond.
        hist.set_max_entries(2);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist.list()[1].text, "trois");
    }

    #[test]
    fn deduplicates_consecutive_entries_only() {
        let mut hist = ClipboardHistory::new(10);
        assert!(hist.push("alpha".into(), 1).is_some());
        assert!(hist.push("alpha".into(), 2).is_none());
        assert!(hist.push("beta".into(), 3).is_some());
        assert!(hist.push("alpha".into(), 4).is_some());
        assert_eq!(hist.len(), 3);
    }

    #[test]
    fn rejects_empty_and_giant_entries() {
        let mut hist = ClipboardHistory::new(10);
        assert!(hist.push("   \n\t ".into(), 1).is_none());
        let giant = "a".repeat(MAX_CLIP_ENTRY_BYTES + 1);
        assert!(hist.push(giant, 2).is_none());
        let exact_limit = "b".repeat(MAX_CLIP_ENTRY_BYTES);
        assert!(hist.push(exact_limit, 3).is_some());
        assert_eq!(hist.len(), 1);
    }

    #[test]
    fn suppresses_self_copy_and_clears_completely() {
        let mut hist = ClipboardHistory::new(5);
        let first = hist.push("premier".into(), 1).unwrap();
        let _second = hist.push("second".into(), 2).unwrap();

        assert_eq!(hist.get_text(&first.id).as_deref(), Some("premier"));
        hist.mark_self_copy("premier".into());
        assert!(hist.push("premier".into(), 3).is_none());
        assert_eq!(hist.len(), 2);

        hist.clear();
        assert!(hist.is_empty());
        assert!(hist.list().is_empty());
    }

    #[test]
    fn ignore_next_copy_is_consumed_even_on_mismatch() {
        let mut hist = ClipboardHistory::new(5);
        hist.mark_self_copy("attendu".into());
        // Un texte différent consomme le marqueur et est bien inséré.
        assert!(hist.push("autre".into(), 1).is_some());
        // Un futur push de "attendu" n'est plus bloqué par un marqueur périmé.
        assert!(hist.push("attendu".into(), 2).is_some());
        assert_eq!(hist.len(), 2);
    }

    #[test]
    fn builds_clean_single_line_preview() {
        let preview = build_preview("  ligne 1\r\n\tligne 2   ", 20);
        assert_eq!(preview, "ligne 1 ligne 2");

        let long = "é".repeat(150);
        let truncated = build_preview(&long, 120);
        assert!(truncated.ends_with('…'));
        assert_eq!(truncated.chars().count(), 121);
    }
}
