// Thin typed wrappers around Tauri commands/events exposed by src-tauri (lib.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ConnState =
  | "Idle"
  | "Discovering"
  | "Pairing"
  | "Signaling"
  | "Connected"
  | "Reconnecting"
  | "Disconnected";

export interface ErrorInfo {
  code: string;
  message: string;
}

export interface StateSnapshot {
  state: ConnState;
  description: string;
  error: ErrorInfo | null;
  generation: number;
}

export type ConnEvent =
  | { kind: "Start"; manual: boolean }
  | { kind: "DiscoveryTimeout" }
  | { kind: "HelloDone" }
  | { kind: "Paired" }
  | { kind: "LinkUp" }
  | { kind: "LinkLost" }
  | { kind: "Recovered" }
  | { kind: "ReconnectTimeout" }
  | { kind: "UserDisconnect" }
  | { kind: "Fail"; code: string; message: string };

export interface HostAddr {
  host: string;
  port: number;
  display: string;
  ws_url: string;
}

export interface DiscoveredHost {
  fullname: string;
  name: string;
  host_id: string | null;
  addresses: string[];
  port: number;
  proto: string | null;
  fingerprint: string | null;
  pair: string | null;
  addr: string;
}

export interface ClientInfo {
  client_name: string;
  app_version: string;
  proto: number;
  default_port: number;
  signal_path: string;
  heartbeat_interval_ms: number;
  heartbeat_lost_ms: number;
  ws_connect_timeout_ms: number;
  sdp_ice_timeout_ms: number;
  discovery_timeout_ms: number;
  reconnect_total_ms: number;
}

export interface MacModeEvent {
  active: boolean;
  reason: string;
  message: string | null;
}

export const api = {
  clientInfo: () => invoke<ClientInfo>("client_info"),
  normalizeHostAddr: (input: string) => invoke<HostAddr>("normalize_host_addr", { input }),
  validatePairCode: (code: string) => invoke<void>("validate_pair_code", { code }),
  reconnectDelay: (attempt: number, elapsedMs: number) =>
    invoke<number | null>("reconnect_delay", { attempt: Math.max(0, Math.trunc(attempt)), elapsedMs: Math.max(0, Math.round(elapsedMs)) }),
  verifyDtlsFingerprint: (sdp: string, expected: string) =>
    invoke<void>("verify_dtls_fingerprint", { sdp, expected }),
  fingerprintsMatch: (a: string, b: string) => invoke<boolean>("fingerprints_match", { a, b }),

  connEvent: (event: ConnEvent) => invoke<StateSnapshot>("conn_event", { event }),
  connSnapshot: () => invoke<StateSnapshot>("conn_snapshot"),

  startDiscovery: () => invoke<void>("start_discovery"),
  stopDiscovery: () => invoke<void>("stop_discovery"),

  macModeSet: (enabled: boolean) => invoke<boolean>("mac_mode_set", { enabled }),
  macModeStatus: () => invoke<boolean>("mac_mode_status"),
  windowFullscreen: (enabled: boolean) => invoke<void>("window_fullscreen", { enabled }),

  // Each returns the encoded binary `input` packet (docs/protocol.md section 9).
  mouseMoveAbs: (buttons: number, x: number, y: number) =>
    invoke<ArrayBuffer>("input_mouse_move_abs", { buttons, x, y }),
  mouseMoveRel: (buttons: number, dx: number, dy: number) =>
    invoke<ArrayBuffer>("input_mouse_move_rel", { buttons, dx, dy }),
  mouseButton: (button: number, down: boolean, clicks: number, x: number, y: number) =>
    invoke<ArrayBuffer>("input_mouse_button", { button, down, clicks, x, y }),
  scroll: (pixel: boolean, natural: boolean, dx: number, dy: number) =>
    invoke<ArrayBuffer>("input_scroll", { pixel, natural, dx, dy }),

  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),

  clipboardSetActive: (active: boolean) => invoke<void>("clipboard_set_active", { active }),
  clipboardReceive: (json: string) => invoke<string>("clipboard_receive", { json }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
