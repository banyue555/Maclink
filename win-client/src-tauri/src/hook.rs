//! Win32 low-level keyboard hook (`WH_KEYBOARD_LL`) + global hotkeys (M1-10).
//!
//! Threading model
//! ---------------
//! * One dedicated "hook thread" owns a Win32 message loop. It registers the two global hotkeys
//!   (`Ctrl+Alt+Space`, `Ctrl+Alt+Esc`) with `RegisterHotKey`, so they work while the hook is
//!   released (Windows mode), and installs/removes the `WH_KEYBOARD_LL` hook on request.
//! * The hook callback is **non-blocking**: it runs the pure decision logic (`HookLogic`, array
//!   lookups only), sends the result through an unbounded `mpsc` channel and returns. All heavy
//!   work (encoding, window management, IPC to the frontend) happens on the pump thread.
//! * `Ctrl+Alt+Esc` additionally clears the `ACTIVE` flag and posts an unhook request to the hook
//!   thread from inside the callback, so the release does not depend on any other thread.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer,
    SetWindowsHookExW,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED,
    MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::hook_logic::{HookAction, HookLogic, WATCHED_MODIFIERS};
use crate::input_session::RawKey;
use crate::keymap::{VK_ESCAPE, VK_SPACE};

const WM_APP_INSTALL: u32 = WM_APP + 1;
const WM_APP_UNHOOK: u32 = WM_APP + 2;
const HOTKEY_TOGGLE: i32 = 1;
const HOTKEY_EMERGENCY: i32 = 2;
const PREHELD_TIMER: usize = 1;
const PREHELD_POLL_MS: u32 = 30;
const WM_TIMER: u32 = 0x0113;

#[derive(Debug)]
pub enum HookMsg {
    Action(HookAction),
    InstallFailed(String),
    HotkeyRegistrationFailed(String),
}

static TX: OnceLock<Sender<HookMsg>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOOK: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static THREAD_ID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static LOGIC: RefCell<HookLogic> = RefCell::new(HookLogic::new());
}

/// `true` while the keyboard hook is swallowing keys.
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Nothing here may block: no locks, no allocation-heavy work, no IO.
    if code < 0 || !ACTIVE.load(Ordering::Relaxed) {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let msg = wparam as u32;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if !down && !up {
        return CallNextHookEx(null_mut(), code, wparam, lparam);
    }
    let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
    let raw = RawKey {
        vk: kb.vkCode as u16,
        scancode: kb.scanCode as u16,
        extended: kb.flags & LLKHF_EXTENDED != 0,
        down,
    };
    let injected = kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0;
    // A pre-held modifier key-up can be missed if callbacks were skipped. If that
    // modifier is already up, forget the marker so the next press is a normal key.
    // Keep the marker when this event is that modifier key-up, so Windows still
    // sees the release of a modifier it already knows is down.
    let mut still_down = held_modifiers();
    if !down && WATCHED_MODIFIERS.contains(&raw.vk) && !still_down.contains(&raw.vk) {
        still_down.push(raw.vk);
    }
    LOGIC.with(|l| {
        if let Ok(mut logic) = l.try_borrow_mut() {
            logic.clear_preheld_released(&still_down);
        }
    });
    let decision = LOGIC.with(|l| match l.try_borrow_mut() {
        Ok(mut l) => l.process(raw, injected),
        Err(_) => crate::hook_logic::HookDecision { swallow: false, action: None },
    });

    if let Some(action) = decision.action {
        if action == HookAction::EmergencyRelease {
            // Release immediately, independent of any other thread.
            ACTIVE.store(false, Ordering::SeqCst);
            let tid = THREAD_ID.load(Ordering::SeqCst);
            if tid != 0 {
                PostThreadMessageW(tid, WM_APP_UNHOOK, 0, 0);
            }
        }
        if let Some(tx) = TX.get() {
            let _ = tx.send(HookMsg::Action(action)); // unbounded channel: never blocks
        }
    }

    if decision.swallow {
        1
    } else {
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

fn held_modifiers() -> Vec<u16> {
    WATCHED_MODIFIERS
        .iter()
        .copied()
        .filter(|&vk| unsafe { GetAsyncKeyState(vk as i32) } < 0)
        .collect()
}

unsafe fn install_hook() {
    if !HOOK.load(Ordering::SeqCst).is_null() {
        ACTIVE.store(true, Ordering::SeqCst);
        return;
    }
    LOGIC.with(|l| l.borrow_mut().reset_with_held(&held_modifiers()));
    let hinst = GetModuleHandleW(null());
    let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hinst, 0);
    if h.is_null() {
        ACTIVE.store(false, Ordering::SeqCst);
        if let Some(tx) = TX.get() {
            let _ = tx.send(HookMsg::InstallFailed("SetWindowsHookExW(WH_KEYBOARD_LL) failed".into()));
        }
        return;
    }
    HOOK.store(h, Ordering::SeqCst);
    ACTIVE.store(true, Ordering::SeqCst);
    SetTimer(null_mut(), PREHELD_TIMER, PREHELD_POLL_MS, None);
    log::info!("keyboard hook installed");
}

unsafe fn uninstall_hook() {
    ACTIVE.store(false, Ordering::SeqCst);
    KillTimer(null_mut(), PREHELD_TIMER);
    let h = HOOK.swap(null_mut(), Ordering::SeqCst);
    if !h.is_null() {
        UnhookWindowsHookEx(h);
        log::info!("keyboard hook released");
    }
}

/// Handle used by the rest of the app to control the hook thread.
#[derive(Clone, Copy)]
pub struct HookControl {
    thread_id: u32,
}

impl HookControl {
    /// Spawns the hook thread and registers the global hotkeys.
    pub fn spawn(tx: Sender<HookMsg>) -> Result<HookControl, String> {
        let _ = TX.set(tx);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<u32>();
        std::thread::Builder::new()
            .name("maclink-hook".into())
            .spawn(move || unsafe {
                let mut msg: MSG = std::mem::zeroed();
                // Force creation of this thread's message queue before publishing the thread id.
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                THREAD_ID.store(tid, Ordering::SeqCst);

                let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                let ok1 = RegisterHotKey(null_mut(), HOTKEY_TOGGLE, mods, VK_SPACE as u32);
                let ok2 = RegisterHotKey(null_mut(), HOTKEY_EMERGENCY, mods, VK_ESCAPE as u32);
                if ok1 == 0 || ok2 == 0 {
                    if let Some(tx) = TX.get() {
                        let _ = tx.send(HookMsg::HotkeyRegistrationFailed(
                            "Could not register global hotkeys Ctrl+Alt+Space / Ctrl+Alt+Esc \
                             (already used by another app?). They still work while Mac Mode is active."
                                .into(),
                        ));
                    }
                }
                let _ = ready_tx.send(tid);

                loop {
                    let r = GetMessageW(&mut msg, null_mut(), 0, 0);
                    if r <= 0 {
                        break;
                    }
                    match msg.message {
                        WM_HOTKEY => {
                            let action = match msg.wParam as i32 {
                                HOTKEY_TOGGLE => Some(HookAction::ToggleMacMode),
                                HOTKEY_EMERGENCY => Some(HookAction::EmergencyRelease),
                                _ => None,
                            };
                            if let (Some(a), Some(tx)) = (action, TX.get()) {
                                let _ = tx.send(HookMsg::Action(a));
                            }
                        }
                        WM_TIMER => {
                            if ACTIVE.load(Ordering::SeqCst) {
                                let down = held_modifiers();
                                LOGIC.with(|l| l.borrow_mut().clear_preheld_released(&down));
                            }
                        }
                        WM_APP_INSTALL => install_hook(),
                        WM_APP_UNHOOK => uninstall_hook(),
                        WM_QUIT => break,
                        _ => {}
                    }
                }
                uninstall_hook();
                UnregisterHotKey(null_mut(), HOTKEY_TOGGLE);
                UnregisterHotKey(null_mut(), HOTKEY_EMERGENCY);
            })
            .map_err(|e| format!("cannot spawn hook thread: {e}"))?;
        let thread_id = ready_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| "hook thread did not start".to_string())?;
        Ok(HookControl { thread_id })
    }

    /// Ask the hook thread to install `WH_KEYBOARD_LL` (non-blocking).
    pub fn install(&self) {
        unsafe {
            PostThreadMessageW(self.thread_id, WM_APP_INSTALL, 0, 0);
        }
        // Mark active right away so `is_active()` reflects the request; the callback itself only
        // runs once the hook is installed.
    }

    /// Release the hook. Flags it inactive immediately (the callback then passes every key
    /// through) and asks the hook thread to unhook.
    pub fn uninstall(&self) {
        ACTIVE.store(false, Ordering::SeqCst);
        unsafe {
            PostThreadMessageW(self.thread_id, WM_APP_UNHOOK, 0, 0);
        }
    }

    pub fn shutdown(&self) {
        ACTIVE.store(false, Ordering::SeqCst);
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
    }
}
