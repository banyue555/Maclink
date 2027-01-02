//! MacLink Windows client - Tauri 2 backend.
//!
//! Division of labour (see `win-client/README.md`):
//! * **Rust (this crate)**: mDNS discovery, connection state machine + reconnect deadline,
//!   low-level keyboard hook / hotkeys / Mac Mode, binary `input` encoding, DTLS fingerprint
//!   verification, Windows clipboard listener + SHA-256 loop guard.
//! * **TypeScript (WebView2)**: WebSocket signaling, `RTCPeerConnection` (hardware-decoded video),
//!   the three DataChannels, and the UI.

#[cfg(not(windows))]
compile_error!("MacLink win-client targets Windows only (WH_KEYBOARD_LL, AddClipboardFormatListener).");

pub mod clipboard_sync;
pub mod dib;
pub mod discovery;
pub mod fingerprint;
pub mod hook_logic;
pub mod input;
pub mod input_session;
pub mod keymap;
pub mod protocol;
pub mod state;

#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod core;
#[cfg(windows)]
pub mod hook;

#[cfg(windows)]
mod app {
    use std::sync::mpsc::channel;
    use std::sync::Arc;

    use serde::Serialize;
    use tauri::ipc::Response;
    use tauri::{AppHandle, Manager, State};

    use crate::clipboard::ClipboardService;
    use crate::core::Core;
    use crate::fingerprint;
    use crate::hook::HookControl;
    use crate::input::{ButtonAction, MouseButton, ScrollUnit};
    use crate::protocol::{self, HostAddr};
    use crate::state::{ConnEvent, StateSnapshot};

    type Shared<'a> = State<'a, Arc<Core>>;

    #[derive(Serialize)]
    struct ClientInfo {
        client_name: String,
        app_version: &'static str,
        proto: u8,
        default_port: u16,
        signal_path: &'static str,
        heartbeat_interval_ms: u64,
        heartbeat_lost_ms: u64,
        ws_connect_timeout_ms: u64,
        sdp_ice_timeout_ms: u64,
        discovery_timeout_ms: u64,
        reconnect_total_ms: u64,
    }

    #[tauri::command]
    fn client_info() -> ClientInfo {
        ClientInfo {
            client_name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows Client".into()),
            app_version: env!("CARGO_PKG_VERSION"),
            proto: protocol::PROTO_VERSION,
            default_port: protocol::DEFAULT_PORT,
            signal_path: protocol::SIGNAL_PATH,
            heartbeat_interval_ms: protocol::HEARTBEAT_INTERVAL_MS,
            heartbeat_lost_ms: protocol::HEARTBEAT_LOST_MS,
            ws_connect_timeout_ms: protocol::WS_CONNECT_TIMEOUT_MS,
            sdp_ice_timeout_ms: protocol::SDP_ICE_TIMEOUT_MS,
            discovery_timeout_ms: protocol::MDNS_DISCOVERY_TIMEOUT_MS,
            reconnect_total_ms: protocol::RECONNECT_TOTAL_MS,
        }
    }

    #[tauri::command]
    fn normalize_host_addr(input: String) -> Result<HostAddr, String> {
        protocol::parse_host_addr(&input)
    }

    #[tauri::command]
    fn validate_pair_code(code: String) -> Result<(), String> {
        protocol::validate_pair_code(&code)
    }

    #[tauri::command]
    fn reconnect_delay(attempt: u32, elapsed_ms: u64) -> Option<u64> {
        protocol::reconnect_delay_ms(attempt, elapsed_ms)
    }

    #[tauri::command]
    fn verify_dtls_fingerprint(sdp: String, expected: String) -> Result<(), String> {
        fingerprint::verify_sdp_fingerprint(&sdp, &expected).map_err(|e| e.to_string())
    }

    #[tauri::command]
    fn fingerprints_match(a: String, b: String) -> Result<bool, String> {
        fingerprint::fingerprints_equal(&a, &b).map_err(|e| e.to_string())
    }

    // ---- state machine ----------------------------------------------------------------

    #[tauri::command]
    fn conn_event(core: Shared<'_>, event: ConnEvent) -> Result<StateSnapshot, String> {
        core.dispatch(event)
    }

    #[tauri::command]
    fn conn_snapshot(core: Shared<'_>) -> StateSnapshot {
        core.snapshot()
    }

    // ---- discovery --------------------------------------------------------------------

    /// mDNS is best effort: a failure is returned as an Err string for display, manual IP:port
    /// entry is unaffected.
    #[tauri::command]
    fn start_discovery(app: AppHandle, core: Shared<'_>) -> Result<(), String> {
        let r = core.discovery.start(&app);
        if let Err(e) = &r {
            log::warn!("{e}");
        }
        r
    }

    #[tauri::command]
    fn stop_discovery(core: Shared<'_>) {
        core.discovery.stop();
    }

    // ---- Mac Mode / input -------------------------------------------------------------

    #[tauri::command]
    async fn mac_mode_set(core: Shared<'_>, enabled: bool) -> Result<bool, String> {
        if enabled {
            core.enter_mac_mode("user")?;
        } else {
            core.exit_mac_mode("user", None);
        }
        Ok(core.mac_mode_active())
    }

    #[tauri::command]
    fn mac_mode_status(core: Shared<'_>) -> bool {
        core.mac_mode_active()
    }

    /// Plain fullscreen (no keyboard hook) for the video view.
    #[tauri::command]
    async fn window_fullscreen(app: AppHandle, enabled: bool) -> Result<(), String> {
        let win = app.get_webview_window("main").ok_or("main window not found")?;
        win.set_fullscreen(enabled).map_err(|e| e.to_string())
    }

    #[tauri::command]
    fn input_mouse_move_abs(core: Shared<'_>, buttons: u16, x: f32, y: f32) -> Response {
        Response::new(core.input.lock().unwrap().mouse_move_abs(buttons, x, y))
    }

    #[tauri::command]
    fn input_mouse_move_rel(core: Shared<'_>, buttons: u16, dx: i32, dy: i32) -> Response {
        Response::new(core.input.lock().unwrap().mouse_move_rel(buttons, dx, dy))
    }

    #[tauri::command]
    fn input_mouse_button(
        core: Shared<'_>,
        button: u8,
        down: bool,
        clicks: u8,
        x: f32,
        y: f32,
    ) -> Result<Response, String> {
        let b = MouseButton::from_u8(button).ok_or("unknown mouse button")?;
        let action = if down { ButtonAction::Down } else { ButtonAction::Up };
        Ok(Response::new(core.input.lock().unwrap().mouse_button(b, action, clicks, x, y)))
    }

    #[tauri::command]
    fn input_scroll(core: Shared<'_>, pixel: bool, natural: bool, dx: f32, dy: f32) -> Response {
        let unit = if pixel { ScrollUnit::Pixel } else { ScrollUnit::Line };
        Response::new(core.input.lock().unwrap().scroll(unit, natural, dx, dy))
    }

    // ---- autostart --------------------------------------------------------------------

    #[tauri::command]
    fn get_autostart() -> Result<bool, String> {
        crate::autostart::is_enabled()
    }

    #[tauri::command]
    fn set_autostart(enabled: bool) -> Result<bool, String> {
        crate::autostart::set_enabled(enabled)
    }

    // ---- clipboard --------------------------------------------------------------------

    #[tauri::command]
    fn clipboard_set_active(core: Shared<'_>, active: bool) {
        core.clipboard.set_active(active);
    }

    #[tauri::command]
    fn clipboard_receive(core: Shared<'_>, json: String) -> Result<String, String> {
        core.clipboard.receive(&json).map(|s| s.to_string())
    }

    pub fn run() {
        let _ = env_logger::Builder::from_env(
            env_logger::Env::default().default_filter_or("info,mdns_sd=warn"),
        )
        .try_init();

        tauri::Builder::default()
            // Tao registers keyboard Raw Input by default. While this WebView2 window is
            // focused, that registration can stop WH_KEYBOARD_LL callbacks from being
            // delivered, so Mac Mode misses keys and Alt+Tab / Win leak to Windows.
            // Always maps to RIDEV_REMOVE and keeps the low-level hook receiving keys.
            .device_event_filter(tauri::DeviceEventFilter::Always)
            .setup(|app| {
                let handle = app.handle().clone();
                let (tx, rx) = channel();
                let hook = HookControl::spawn(tx)?;
                let clipboard = ClipboardService::start(handle.clone())?;
                let core = Core::new(handle, hook, clipboard);
                app.manage(core.clone());
                let pump = core.clone();
                std::thread::Builder::new()
                    .name("maclink-input-pump".into())
                    .spawn(move || pump.run_pump(rx))?;
                log::info!("MacLink client backend initialized");
                Ok(())
            })
            .on_window_event(|window, event| {
                if let tauri::WindowEvent::Destroyed = event {
                    if let Some(core) = window.try_state::<Arc<Core>>() {
                        core.shutdown();
                    }
                }
            })
            .invoke_handler(tauri::generate_handler![
                client_info,
                normalize_host_addr,
                validate_pair_code,
                reconnect_delay,
                verify_dtls_fingerprint,
                fingerprints_match,
                conn_event,
                conn_snapshot,
                start_discovery,
                stop_discovery,
                mac_mode_set,
                mac_mode_status,
                window_fullscreen,
                input_mouse_move_abs,
                input_mouse_move_rel,
                input_mouse_button,
                input_scroll,
                get_autostart,
                set_autostart,
                clipboard_set_active,
                clipboard_receive,
            ])
            .run(tauri::generate_context!())
            .expect("error while running MacLink");
    }
}

#[cfg(windows)]
pub use app::run;
