//! Windows clipboard listener (`AddClipboardFormatListener`) and text / PNG access (M1-11).
//!
//! A hidden message-only window receives `WM_CLIPBOARDUPDATE`. Local changes are hashed
//! (SHA-256), filtered by the [`LoopGuard`] and emitted to the frontend as protocol `clipboard`
//! messages (chunked JSON strings) which it forwards over the `clipboard` DataChannel. Incoming
//! messages are reassembled, hash-verified and written to the local clipboard; their hash is
//! recorded first so the resulting listener notification is not sent back.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use windows_sys::Win32::Foundation::{GlobalFree, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    PostThreadMessageW, RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE,
    WM_QUIT, WNDCLASSW,
};

use crate::clipboard_sync::{
    build_messages, ClipboardMsg, ClipboardPayload, LoopGuard, Reassembler,
};
use crate::dib;

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn png_format() -> u32 {
    static FMT: OnceLock<u32> = OnceLock::new();
    *FMT.get_or_init(|| unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) })
}

unsafe fn open_clipboard(owner: HWND) -> bool {
    for _ in 0..25 {
        if OpenClipboard(owner) != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

unsafe fn read_global_bytes(fmt: u32) -> Option<Vec<u8>> {
    if IsClipboardFormatAvailable(fmt) == 0 {
        return None;
    }
    let h = GetClipboardData(fmt);
    if h.is_null() {
        return None;
    }
    let size = GlobalSize(h);
    let p = GlobalLock(h);
    if p.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(p as *const u8, size).to_vec();
    GlobalUnlock(h);
    Some(bytes)
}

/// Reads the current clipboard (text preferred, then PNG, then DIB converted to PNG).
pub fn read_clipboard(owner: HWND) -> Option<ClipboardPayload> {
    unsafe {
        if !open_clipboard(owner) {
            return None;
        }
        let result = (|| {
            if let Some(raw) = read_global_bytes(CF_UNICODETEXT) {
                let u16s: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|&c| c != 0)
                    .collect();
                let text = String::from_utf16_lossy(&u16s);
                if !text.is_empty() {
                    return Some(ClipboardPayload::Text(text));
                }
            }
            let png = png_format();
            if png != 0 {
                if let Some(bytes) = read_global_bytes(png) {
                    if bytes.starts_with(b"\x89PNG") {
                        return Some(ClipboardPayload::Png(bytes));
                    }
                }
            }
            for fmt in [CF_DIBV5, CF_DIB] {
                if let Some(raw) = read_global_bytes(fmt) {
                    if let Some(img) = dib::dib_to_rgba(&raw) {
                        if let Some(png) = dib::encode_png(&img) {
                            return Some(ClipboardPayload::Png(png));
                        }
                    }
                }
            }
            None
        })();
        CloseClipboard();
        result
    }
}

unsafe fn set_global(fmt: u32, data: &[u8]) -> bool {
    let h = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1));
    if h.is_null() {
        return false;
    }
    let p = GlobalLock(h);
    if p.is_null() {
        GlobalFree(h);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len());
    GlobalUnlock(h);
    if SetClipboardData(fmt, h).is_null() {
        GlobalFree(h);
        return false;
    }
    true // ownership moved to the system
}

/// Replaces the clipboard content. PNG is stored as registered "PNG" plus CF_DIB for
/// compatibility with apps that only know bitmaps.
pub fn write_clipboard(owner: HWND, payload: &ClipboardPayload) -> Result<(), String> {
    unsafe {
        if !open_clipboard(owner) {
            return Err("clipboard is locked by another application".into());
        }
        EmptyClipboard();
        let ok = match payload {
            ClipboardPayload::Text(s) => {
                let mut u: Vec<u16> = s.encode_utf16().collect();
                u.push(0);
                let bytes: Vec<u8> = u.iter().flat_map(|c| c.to_le_bytes()).collect();
                set_global(CF_UNICODETEXT, &bytes)
            }
            ClipboardPayload::Png(png) => {
                let fmt = png_format();
                let a = fmt != 0 && set_global(fmt, png);
                let b = dib::decode_png(png)
                    .map(|img| set_global(CF_DIB, &dib::rgba_to_dib(&img)))
                    .unwrap_or(false);
                a || b
            }
        };
        CloseClipboard();
        if ok {
            Ok(())
        } else {
            Err("failed to write clipboard data".into())
        }
    }
}

struct Inner {
    app: AppHandle,
    guard: Mutex<LoopGuard>,
    reasm: Mutex<Reassembler>,
    seq: Mutex<u64>,
    active: AtomicBool,
    owner: AtomicIsize,
    thread_id: AtomicU32,
}

static INNER: OnceLock<Arc<Inner>> = OnceLock::new();

#[derive(Clone)]
pub struct ClipboardService {
    inner: Arc<Inner>,
}

impl ClipboardService {
    /// Creates the service and starts the listener thread.
    pub fn start(app: AppHandle) -> Result<ClipboardService, String> {
        let inner = Arc::new(Inner {
            app,
            guard: Mutex::new(LoopGuard::new()),
            reasm: Mutex::new(Reassembler::new()),
            seq: Mutex::new(0),
            active: AtomicBool::new(false),
            owner: AtomicIsize::new(0),
            thread_id: AtomicU32::new(0),
        });
        let _ = INNER.set(inner.clone());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("maclink-clipboard".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(null());
                let class = wide("MacLinkClipboardListener");
                let wc = WNDCLASSW {
                    style: 0,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinst,
                    hIcon: null_mut(),
                    hCursor: null_mut(),
                    hbrBackground: null_mut(),
                    lpszMenuName: null(),
                    lpszClassName: class.as_ptr(),
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    hinst,
                    null::<c_void>(),
                );
                if hwnd.is_null() {
                    let _ = ready_tx.send(Err("cannot create clipboard listener window".into()));
                    return;
                }
                if AddClipboardFormatListener(hwnd) == 0 {
                    let _ = ready_tx.send(Err("AddClipboardFormatListener failed".into()));
                    DestroyWindow(hwnd);
                    return;
                }
                if let Some(i) = INNER.get() {
                    i.thread_id.store(GetCurrentThreadId(), Ordering::SeqCst);
                    i.owner.store(hwnd as isize, Ordering::SeqCst);
                    // Seed the guard with the current content so pre-existing clipboard data is
                    // neither echoed nor sent when the session starts.
                    if let Some(p) = read_clipboard(hwnd) {
                        i.guard.lock().unwrap().on_local_change(&p.hash());
                    }
                }
                let _ = ready_tx.send(Ok(()));
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                RemoveClipboardFormatListener(hwnd);
                DestroyWindow(hwnd);
            })
            .map_err(|e| format!("cannot spawn clipboard thread: {e}"))?;
        ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "clipboard listener did not start".to_string())??;
        Ok(ClipboardService { inner })
    }

    /// Enable/disable forwarding of local changes (on while the clipboard DataChannel is open).
    pub fn set_active(&self, active: bool) {
        self.inner.active.store(active, Ordering::SeqCst);
        if !active {
            self.inner.reasm.lock().unwrap().clear();
        } else {
            // Do not leak whatever was copied before the channel opened.
            let owner = self.inner.owner.load(Ordering::SeqCst) as HWND;
            if let Some(p) = read_clipboard(owner) {
                self.inner.guard.lock().unwrap().on_local_change(&p.hash());
            }
        }
    }

    /// Handles one JSON message received on the `clipboard` DataChannel.
    /// Returns `"applied"`, `"dropped"` (duplicate hash) or `"pending"` (more chunks expected).
    pub fn receive(&self, json: &str) -> Result<&'static str, String> {
        let msg: ClipboardMsg =
            serde_json::from_str(json).map_err(|e| format!("invalid clipboard JSON: {e}"))?;
        let done = self
            .inner
            .reasm
            .lock()
            .unwrap()
            .push(&msg)
            .map_err(|e| e.to_string())?;
        let Some((hash, payload)) = done else {
            return Ok("pending");
        };
        let should_write = self.inner.guard.lock().unwrap().on_remote(&hash);
        if !should_write {
            return Ok("dropped");
        }
        let owner = self.inner.owner.load(Ordering::SeqCst) as HWND;
        match write_clipboard(owner, &payload) {
            Ok(()) => Ok("applied"),
            Err(e) => {
                self.inner.guard.lock().unwrap().forget();
                Err(e)
            }
        }
    }

    /// Stops the clipboard listener thread cleanly.
    pub fn shutdown(&self) {
        self.inner.active.store(false, Ordering::SeqCst);
        let tid = self.inner.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Some(inner) = INNER.get() {
            on_local_update(inner, hwnd);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn on_local_update(inner: &Arc<Inner>, hwnd: HWND) {
    // Small delay: apps often publish several formats in quick succession.
    std::thread::sleep(Duration::from_millis(30));
    let Some(payload) = read_clipboard(hwnd) else {
        return;
    };
    let hash = payload.hash();
    let should_send = inner.guard.lock().unwrap().on_local_change(&hash);
    if !should_send || !inner.active.load(Ordering::SeqCst) {
        return;
    }
    let msgs = {
        let mut seq = inner.seq.lock().unwrap();
        build_messages("client", &mut seq, &payload)
    };
    let jsons: Vec<String> = msgs
        .iter()
        .filter_map(|m| serde_json::to_string(m).ok())
        .collect();
    log::info!(
        "clipboard changed: sending {} ({} chunk(s))",
        payload.mime(),
        jsons.len()
    );
    let _ = inner.app.emit("clipboard-out", jsons);
}
