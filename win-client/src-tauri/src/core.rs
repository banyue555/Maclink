//! Application core: connection state machine with side effects, Mac Mode (fullscreen + keyboard
//! hook) and the input pump that turns hook events into protocol `input` packets.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};

use crate::clipboard::ClipboardService;
use crate::discovery::Discovery;
use crate::hook::{HookControl, HookMsg};
use crate::hook_logic::HookAction;
use crate::input_session::{InputSession, RawKey};
use crate::protocol::RECONNECT_TOTAL_MS;
use crate::state::{ConnEvent, ConnState, Machine, StateSnapshot};

const VK_CAPITAL: i32 = 0x14;

#[derive(Debug, Clone, Serialize)]
pub struct MacModeEvent {
    pub active: bool,
    /// `user` | `hotkey` | `emergency` | `disconnected` | `error`
    pub reason: String,
    pub message: Option<String>,
}

pub struct Core {
    pub app: AppHandle,
    machine: Mutex<Machine>,
    pub input: Mutex<InputSession>,
    pub discovery: Discovery,
    pub clipboard: ClipboardService,
    hook: HookControl,
    mac_active: AtomicBool,
    prev_foreground: AtomicIsize,
}

fn caps_on() -> bool {
    unsafe { GetKeyState(VK_CAPITAL) & 1 != 0 }
}

impl Core {
    pub fn new(app: AppHandle, hook: HookControl, clipboard: ClipboardService) -> Arc<Core> {
        Arc::new(Core {
            app,
            machine: Mutex::new(Machine::new()),
            input: Mutex::new(InputSession::new()),
            discovery: Discovery::new(),
            clipboard,
            hook,
            mac_active: AtomicBool::new(false),
            prev_foreground: AtomicIsize::new(0),
        })
    }

    pub fn snapshot(&self) -> StateSnapshot {
        self.machine.lock().unwrap().snapshot()
    }

    pub fn state(&self) -> ConnState {
        self.machine.lock().unwrap().state()
    }

    pub fn mac_mode_active(&self) -> bool {
        self.mac_active.load(Ordering::SeqCst)
    }

    /// Applies a connection event, emits `conn-state`, and runs the state's side effects.
    pub fn dispatch(self: &Arc<Self>, ev: ConnEvent) -> Result<StateSnapshot, String> {
        let snap = {
            let mut m = self.machine.lock().unwrap();
            m.apply(&ev).map_err(|e| e.to_string())?
        };
        log::info!("state -> {:?} (gen {})", snap.state, snap.generation);
        let _ = self.app.emit("conn-state", snap.clone());

        match snap.state {
            ConnState::Connected => {
                // If we recovered from Reconnecting while still in Mac Mode, re-engage the hook.
                if self.mac_active.load(Ordering::SeqCst) {
                    self.hook.install();
                }
            }
            ConnState::Disconnected => {
                // Hook must be released and fullscreen left, whatever the reason.
                self.exit_mac_mode("disconnected", snap.error.as_ref().map(|e| e.message.clone()));
                self.clipboard.set_active(false);
            }
            ConnState::Reconnecting => {
                // Protocol section 12: release the keyboard hook while disconnected/reconnecting,
                // keeping fullscreen + banner if in Mac Mode (Ctrl+Alt+Esc still works via
                // RegisterHotKey and exits fullscreen).
                self.hook.uninstall();
                let _ = self.input.lock().unwrap().release_all(caps_on());
                self.clipboard.set_active(false);

                let core = self.clone();
                let gen = snap.generation;
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(RECONNECT_TOTAL_MS)).await;
                    let still_waiting = {
                        let m = core.machine.lock().unwrap();
                        m.state() == ConnState::Reconnecting && m.generation() == gen
                    };
                    if still_waiting {
                        log::warn!("reconnect deadline reached, giving up");
                        let _ = core.dispatch(ConnEvent::ReconnectTimeout);
                    }
                });
            }
            _ => {}
        }
        Ok(snap)
    }

    fn main_window(&self) -> Option<tauri::WebviewWindow> {
        self.app.get_webview_window("main")
    }

    fn emit_mac_mode(&self, active: bool, reason: &str, message: Option<String>) {
        let _ = self.app.emit(
            "mac-mode",
            MacModeEvent { active, reason: reason.to_string(), message },
        );
    }

    /// Enter Mac Mode: borderless topmost fullscreen + keyboard hook.
    pub fn enter_mac_mode(&self, reason: &str) -> Result<(), String> {
        if self.mac_active.load(Ordering::SeqCst) {
            return Ok(());
        }
        match self.state() {
            ConnState::Connected | ConnState::Reconnecting => {}
            s => {
                return Err(format!(
                    "Mac Mode needs an active connection (state is {s:?}). Connect to a Host first."
                ))
            }
        }
        let win = self.main_window().ok_or("main window not found")?;
        // Remember the Windows window that had focus so Ctrl+Alt+Space can restore it.
        let own = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        let fg = unsafe { GetForegroundWindow() } as isize;
        self.prev_foreground
            .store(if fg != 0 && fg != own { fg } else { 0 }, Ordering::SeqCst);

        let _ = win.unminimize();
        let _ = win.show();
        win.set_always_on_top(true).map_err(|e| e.to_string())?;
        win.set_fullscreen(true).map_err(|e| e.to_string())?;
        let _ = win.set_focus();

        self.mac_active.store(true, Ordering::SeqCst);
        self.hook.install();
        self.emit_mac_mode(true, reason, None);
        log::info!("Mac Mode ON ({reason})");
        Ok(())
    }

    /// Leave Mac Mode: release the hook first (so Windows hotkeys work again at once), release
    /// keys still held on the Host, leave fullscreen and restore the previous Windows focus.
    pub fn exit_mac_mode(&self, reason: &str, message: Option<String>) {
        let was_active = self.mac_active.swap(false, Ordering::SeqCst);
        // 1. Hook first; this is the part that must never fail.
        self.hook.uninstall();

        // 2. Release any keys still down on the Host.
        if was_active {
            let ups = self.input.lock().unwrap().release_all(caps_on());
            for p in ups {
                let _ = self.app.emit("input-packet", B64.encode(p));
            }
        }

        // 3. Window state. Emergency release and disconnect always leave fullscreen.
        let prev = self.prev_foreground.swap(0, Ordering::SeqCst);
        if let Some(win) = self.main_window() {
            let _ = win.set_always_on_top(false);
            let _ = win.set_fullscreen(false);
            let restore_prev = was_active && reason == "hotkey" && prev != 0;
            if restore_prev {
                let _ = win.minimize();
                unsafe {
                    let h = prev as *mut std::ffi::c_void;
                    if IsWindow(h) != 0 {
                        SetForegroundWindow(h);
                    }
                }
            }
        }
        if was_active || reason == "emergency" {
            self.emit_mac_mode(false, reason, message);
            log::info!("Mac Mode OFF ({reason})");
        }
    }

    pub fn toggle_mac_mode(&self, reason: &str) {
        if self.mac_active.load(Ordering::SeqCst) {
            self.exit_mac_mode(reason, None);
        } else if let Err(e) = self.enter_mac_mode(reason) {
            log::warn!("cannot enter Mac Mode: {e}");
            self.emit_mac_mode(false, "refused", Some(e));
        }
    }

    /// Clean shutdown on application exit: release hook, stop hotkeys, mDNS, and clipboard listener.
    pub fn shutdown(&self) {
        self.exit_mac_mode("closing", None);
        self.discovery.stop();
        self.hook.shutdown();
        self.clipboard.shutdown();
    }

    /// Consumes hook/hotkey events; runs on its own thread (never inside the hook callback).
    pub fn run_pump(self: Arc<Self>, rx: Receiver<HookMsg>) {
        while let Ok(msg) = rx.recv() {
            match msg {
                HookMsg::Action(HookAction::Key(raw)) => self.on_key(raw),
                HookMsg::Action(HookAction::ToggleMacMode) => self.toggle_mac_mode("hotkey"),
                HookMsg::Action(HookAction::EmergencyRelease) => {
                    self.exit_mac_mode(
                        "emergency",
                        Some("Emergency release (Ctrl+Alt+Esc): keyboard hook released.".into()),
                    );
                }
                HookMsg::InstallFailed(e) => {
                    self.exit_mac_mode("error", Some(format!("Keyboard hook failed: {e}")));
                }
                HookMsg::HotkeyRegistrationFailed(e) => {
                    log::warn!("{e}");
                    let _ = self.app.emit("hotkey-warning", e);
                }
            }
        }
    }

    fn on_key(&self, raw: RawKey) {
        if !self.mac_active.load(Ordering::SeqCst) {
            return;
        }
        let packet = self.input.lock().unwrap().on_raw_key(raw, caps_on());
        match packet {
            Some(p) => {
                let _ = self.app.emit("input-packet", B64.encode(p));
            }
            None => log::debug!("key vk=0x{:02X} not forwarded (unmapped/hotkey)", raw.vk),
        }
    }
}
