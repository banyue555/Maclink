# MacLink Phase 1 mock host

This Windows x64 host implements [MacLink protocol 1](../docs/protocol.md) for client development without a Mac. It sends H.264 color bars with a live frame counter. It logs input and echoes clipboard messages without injecting keystrokes or accessing the system clipboard.

## Install and run on Windows

Use PowerShell in the repository root with Node.js 24 x64 and npm on PATH. The full test suite uses installed Microsoft Edge. npm installs the Windows FFmpeg binary with libx264 through `@ffmpeg-installer/ffmpeg`. Keep optional dependencies enabled. No system FFmpeg or native compilation is required.

```powershell
Set-Location .\mock-host
npm.cmd install --no-audit --no-fund
npm.cmd run build
npm.cmd start
```

Connect to `ws://127.0.0.1:47820/maclink/v1/signal` on the same computer. For another computer, use a printed LAN IPv4 address or discover `_maclink._tcp.local`. Allow TCP signaling, WebRTC UDP traffic and, for discovery, multicast UDP 5353 on your private network. Manual connections still work when mDNS is unavailable.

The host listens on `0.0.0.0` and prints a fresh six-digit pairing code at startup. Use a trusted LAN because protocol 1 sends signaling over plain WebSocket. Media and DataChannels use WebRTC with a per-launch DTLS certificate and host ICE candidates only. The client must check the SDP fingerprint against the pairing response.

Press **Enter** in the host terminal to disconnect the active client for a reconnect test. **Ctrl+C** stops the server. Only one client can connect at a time. Five consecutive bad codes lock that source address for 60 seconds. The host ID persists in the ignored `.host-id.local` file. Tokens and the certificate live in memory and expire on restart.

## Configuration

Run these commands from `mock-host` after building. CLI flags override environment variables. Fixed codes are labeled `TEST` and should only be used for development.

| CLI flag | Environment variable | Default |
| --- | --- | --- |
| `--port` | `MACLINK_PORT` | `47820` (1–65535) |
| `--code` | `MACLINK_PAIR_CODE` | Random six digits, including leading zeros |
| `--fps` | `MACLINK_FPS` | `60` (integer 1–120) |
| `--no-mdns` | — | Discovery enabled |

To run with a fixed code, a different port and a lower frame rate, use

```powershell
npm.cmd start -- --port 47821 --code 012345 --fps 30 --no-mdns
```

For an environment-based launch with discovery, use a new PowerShell session in `mock-host` and run

```powershell
$env:MACLINK_PORT = '47821'
$env:MACLINK_PAIR_CODE = '012345'
$env:MACLINK_FPS = '30'
npm.cmd start
```

The output is 2560×1600 at the configured target rate. Actual FPS depends on available CPU and the receiver. The encoder inserts a keyframe about once per second. The host logs `request_idr` as specified for Phase 1.

## Test

From `mock-host` after installation, run

```powershell
npm.cmd test
```

This rebuilds TypeScript and runs Node’s test runner. Tests start their own listeners on ephemeral ports. The browser test opens headless Edge, pairs over WebSocket, negotiates WebRTC, checks for changing pixels in the counter region at 2560×1600 and exchanges messages on all three DataChannels. The remaining tests cover pairing and session behavior, discovery fallback, SDP and RTP, input layouts, control messages and clipboard integrity.

To run only the browser test with installed Google Chrome after building, use

```powershell
$env:MACLINK_BROWSER = 'chrome'
node --test dist/test/browser.test.js
```

## Client notes

- Send `hello` first. Keep responding to heartbeats even while the user enters a code. A valid saved token skips pairing. Otherwise send `pair_request` with the same client ID.
- Accept the host's offer, return `sdp_answer` and exchange `ice_candidate` messages through the empty candidate. Attach the video track to a muted autoplay video element.
- Read `input_echo` on `control`. The host also responds to `display_caps` and `ping`.
- Send ordered clipboard chunks with the SHA-256 of the complete UTF-8 text or decoded PNG bytes. Keep each JSON frame within 64 KiB. The mock buffers one transfer at a time, up to 4096 chunks and 32 MiB of encoded data. It verifies the hash, echoes each chunk with `origin` set to `host`, and suppresses consecutive repeats.
