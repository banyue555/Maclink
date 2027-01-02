# MacLink

**English** | [简体中文](./README.zh-CN.md)

> **Status: Phase 1 complete (Work in Progress)**
>
> All Phase 1 tasks (M1-01–M1-13) have been verified on Windows: the Windows Tauri 2 client (`win-client/`) works with the local Mock Host (`mock-host/`), including the 2560×1600 WebRTC test stream, pairing/DTLS verification, keyboard and mouse, clipboard, and automatic reconnection. Phase 2 (macOS Swift Host, `mac-host/`) has not started yet, so MacLink cannot connect to a real Mac at this time.

MacLink is a software KVM that turns a Windows laptop into a low-latency display, keyboard, and mouse for a Mac mini or MacBook. Press one hotkey to switch between Windows and macOS—no hardware KVM box, capture card, or cloud relay required.

- Website: https://maclink.xyz (Pre-launch)
- Local Windows project directory: `D:\Projects\MacLink`
- Code sync: Local folder + public GitHub repository [banyue555/Maclink](https://github.com/banyue555/Maclink)

## Architecture Overview

```text
+--------------------------------------+        LAN / Peer-to-Peer         +--------------------------------------+
|  macOS Host (Mac mini / MacBook)     | <===============================> |  Windows Client (MECHREVO Aurora X)  |
|  Swift, macOS 14+                    |                                   |  Tauri 2 (Rust + WebView2/TypeScript)|
|                                      |   WebRTC Video (H.264/HEVC)       |                                      |
|  1. Virtual Display 2560x1600 (16:10)| --------------------------------> |  1. Fullscreen render, NVDEC decode  |
|  2. ScreenCaptureKit capture         |                                   |  2. WH_KEYBOARD_LL low-level hook    |
|  3. VideoToolbox hardware encode     |   WebRTC DataChannel              |  3. Hotkey toggle Windows <-> macOS  |
|  4. CGEvent input injection          | <-------------------------------> |  4. Bidirectional clipboard sync     |
+--------------------------------------+   (input / control / clipboard)   +--------------------------------------+
```

- **Transport**: LAN WebRTC with local WebSocket signaling—no public STUN/TURN dependency.
- **Discovery**: mDNS `_maclink._tcp.local`, with manual `IP:port` fallback.
- **Auth**: 6-digit pairing code + DTLS fingerprint pinning.
- **Development order**: Because a Mac mini is not on hand yet, Phase 1 builds the **Windows Tauri Client + local Mock Host** aligned to `docs/protocol.md`, followed by the native macOS Swift Host in Phase 2.

## Repository Structure

Current files:

```text
MacLink/
├── README.md
├── README.zh-CN.md
├── .gitignore
└── docs/
    ├── prd.md        # Product requirements, scope, milestones, acceptance criteria
    ├── protocol.md   # Shared wire & transport protocol (single source of truth)
    └── tasks.md      # Phased task checklist and verification criteria
```

Planned code directories (created by corresponding tasks):

```text
MacLink/
├── mock-host/        # Phase 1: Local test Mock Host (Node.js or Rust)
├── win-client/       # Phase 1: Windows Tauri 2 client
└── mac-host/         # Phase 2: macOS 14+ Swift Host
```

## Working with Codex & `docs/`

1. Before coding, read `README.md` (or `README.zh-CN.md`), `docs/prd.md`, `docs/protocol.md`, and `docs/tasks.md`.
2. Pick one task at a time from `docs/tasks.md` (e.g. `M1-03`) and read its prerequisite docs first.
3. All network messages, input payloads, clipboard frames, and state transitions must strictly follow `docs/protocol.md`—neither side may invent ad-hoc fields.
4. If implementation requires changing the protocol, update `docs/protocol.md` first (with version/changelog notes), then update both sides together.
5. Verify each task against its acceptance criteria before checking it off in `docs/tasks.md` with a one-line verification note.
6. Keep tight loops: plan -> implement -> test/review -> update task status -> next task.

## Documentation Status

- `docs/` contains the initial engineering specifications (in Simplified Chinese) ready for Codex to consume directly. Default port (`47820`), timeouts, and binary layouts are draft conventions—update `docs/protocol.md` and sync both ends if adjusted during implementation.
