# MacLink Windows Client (`win-client`)

Windows Tauri 2 client (Rust + TypeScript + Vite + WebView2) implementing `docs/protocol.md` (`proto = 1`).

## Features

- **Discovery (M1-06)**: Browses `_maclink._tcp.local` via mDNS (`mdns-sd`) in Rust and streams discovered hosts to the UI, while always supporting manual `IP:port` entry (default `127.0.0.1:47820`).
- **Signaling, Pairing & Media (M1-05, M1-07)**: WebSocket signaling over `/maclink/v1/signal` (`hello`, `pair_request`, `pair_ack`, `sdp_offer`, `sdp_answer`, `ice_candidate`, `heartbeat`, `error`), LAN-only WebRTC (`iceServers: []`), strict DTLS fingerprint verification before answering and via RTC stats, and windowed/fullscreen video playback.
- **Live Telemetry Overlay (M1-08)**: Top-left real-time FPS (`requestVideoFrameCallback`) and `control` DataChannel `ping`/`pong` RTT (ms).
- **Input Capture & Low-Level Keyboard Hook (M1-09, M1-10)**:
  - Binary `input` DataChannel encoding (little-endian, `docs/protocol.md` Section 9): `key` (18 B), `mouse_move` (20 B, absolute & relative), `mouse_button` (20 B), `scroll` (20 B, optional natural scrolling).
  - Default client-side modifier mapping: `Left Win -> Command`, `Left Alt -> Option`, `Ctrl -> Control`.
  - Non-blocking Win32 `WH_KEYBOARD_LL` hook on a dedicated thread: intercepts `Alt+Tab` and `Win` in Mac Mode so Windows does not react.
  - `Ctrl+Alt+Space`: toggles Mac Mode (borderless topmost fullscreen + keyboard hook, or exits fullscreen, releases hook, and restores previous Windows focus). Never sent to the Host as a normal key.
  - `Ctrl+Alt+Esc`: emergency release — always releases the keyboard hook and exits fullscreen so Windows hotkeys recover immediately. Never sent to the Host.
- **Clipboard Sync (M1-11)**: Win32 `AddClipboardFormatListener` on a hidden message-only window syncing `text/plain` (UTF-8) and `image/png` (base64, converted to/from `PNG` / `CF_DIB`) over the `clipboard` DataChannel with chunking and SHA-256 loop prevention.
- **Connection State Machine & Reconnect (M1-12)**: Full `Idle -> Discovering -> Pairing -> Signaling -> Connected -> Reconnecting -> Disconnected` machine in Rust with automatic backoff reconnect (0, 1, 2, 4, 5 s up to 30 s total), hook release during reconnect/disconnect, and readable error messages on failure or timeout.

## Prerequisites (Windows x64)

- Node.js 20+ (verified with v24.19.0) and `pnpm` (verified with 12.3.4)
- Rust toolchain + MSVC Build Tools + Windows SDK (verified with Rust 1.101.0)
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

If Rust is installed in a custom location (e.g. `D:\Rust`), add Cargo to `PATH` and set `RUSTUP_HOME` / `CARGO_HOME` in PowerShell:

```powershell
$env:RUSTUP_HOME = "D:\Rust\.rustup"
$env:CARGO_HOME  = "D:\Rust\.cargo"
$env:Path        = "D:\Rust\.cargo\bin;$env:Path"
```

> Note: If PowerShell's execution policy blocks `pnpm.ps1`, run `pnpm.cmd` instead of `pnpm` (or use `cmd.exe`).

## Commands

Run all commands from `win-client/`:

### Install dependencies

```powershell
pnpm install
```

### Development (Vite + Tauri 2 desktop app)

```powershell
pnpm tauri:dev
```

(To run the Vite frontend server alone on `http://127.0.0.1:1420`: `pnpm dev`.)

### Typecheck & Frontend Build

```powershell
pnpm typecheck
pnpm build
```

### Rust Check & Unit Tests

```powershell
cd src-tauri
cargo check
cargo test
```

Or from `win-client/`:

```powershell
pnpm check:rust
pnpm test:rust
pnpm test
```

### Production Tauri Bundle

```powershell
pnpm tauri:build
```

## Architecture

```text
win-client/
├── index.html                  # App shell: connection form, host list, video view & overlay
├── src/                        # TypeScript / Vite frontend (WebView2)
│   ├── main.ts                 # UI wiring, state rendering, discovery list, toolbar
│   ├── bridge.ts               # Typed Tauri invoke() / listen() bridge
│   ├── protocol.ts             # Proto v1 envelope/payload types & error messages
│   ├── signaling.ts            # WebSocket client (/maclink/v1/signal) + heartbeat watchdog
│   ├── session.ts              # Pairing, WebRTC PeerConnection, DataChannels, reconnect loop
│   ├── overlay.ts              # Top-left FPS & ping/pong latency overlay
│   ├── input.ts                # Mouse/wheel capture -> Rust binary encoder
│   └── style.css               # Dark UI + borderless Mac Mode styles
└── src-tauri/                  # Rust / Tauri 2 native backend
    ├── tauri.conf.json         # Tauri 2 window, CSP, WebView2 & bundle config
    ├── capabilities/default.json
    └── src/
        ├── lib.rs              # Tauri commands & app lifecycle
        ├── protocol.rs         # Constants, IP:port parser, pair code validation, backoff
        ├── state.rs            # Protocol connection state machine
        ├── discovery.rs        # mDNS browser for _maclink._tcp.local
        ├── fingerprint.rs      # SDP & cert DTLS fingerprint verification
        ├── input.rs            # Binary input packet encoder (Section 9)
        ├── keymap.rs           # Win VK -> USB HID usage & modifier remap
        ├── input_session.rs    # Held-key tracking, chord guard, shared seq
        ├── hook_logic.rs       # Pure, unit-tested keyboard hook decision engine
        ├── hook.rs             # Non-blocking WH_KEYBOARD_LL + RegisterHotKey thread
        ├── clipboard_sync.rs   # SHA-256 hashing, chunking/reassembly, echo loop guard
        ├── dib.rs              # PNG <-> Windows CF_DIB conversion
        ├── clipboard.rs        # AddClipboardFormatListener hidden window thread
        └── core.rs             # State side effects, Mac Mode window/focus/hook control
```
