// M3-01 stable reconnect: decide how a `hello` reply from the Host is handled.
// Pure function (no DOM / Tauri), so it can be unit-tested with `node --test`.
//
// docs/protocol.md 4.1 / 4.2: the client sends its stored session_token in `hello`; if the token is
// still valid the Host answers `paired: true` and both sides go straight to SDP. A token is invalid
// after the Host restarts, or when it is unknown / expired; the Host then answers `paired: false`.

export const REPAIR_REQUIRED_CODE = "repair_required";

export const REPAIR_REQUIRED_MESSAGE =
  "The Host no longer accepts this session (it may have restarted). Enter the current 6-digit pairing code shown on the Host to pair again.";

export type PairingDecision =
  /** Host accepted the stored session_token: skip the pairing code. */
  | { kind: "resume" }
  /** Send pair_request with the code the user typed for this connection. */
  | { kind: "pair" }
  /** Stored session is gone and no code may be used: clear the stale token and ask the user to pair again. */
  | { kind: "repair_required"; clearSaved: boolean; message: string };

export function decidePairing(input: {
  /** True while automatically reconnecting after a lost connection. */
  reconnecting: boolean;
  /** `paired` from the Host's `hello`. */
  hostPaired: boolean;
  /** host_id of the stored session, or null when nothing is stored. */
  savedHostId: string | null;
  /** host_id from the Host's `hello`. */
  hostId: string;
  /** Whether the user supplied a pairing code for this connection attempt. */
  hasCode: boolean;
}): PairingDecision {
  const hasSaved = input.savedHostId !== null;
  if (input.hostPaired === true && hasSaved && input.savedHostId === input.hostId) {
    return { kind: "resume" };
  }
  // Automatic reconnect never falls back to a remembered pairing code: a valid session resumes via
  // session_token only, and a rejected session must send the user back to the pairing form.
  if (!input.reconnecting && input.hasCode) {
    return { kind: "pair" };
  }
  return { kind: "repair_required", clearSaved: hasSaved, message: REPAIR_REQUIRED_MESSAGE };
}

/**
 * Pairing code passed to a connection attempt.
 * Reconnect attempts always pass null so a remembered 6-digit code is never replayed.
 */
export function codeForAttempt(reconnecting: boolean, code: string | null): string | null {
  return reconnecting ? null : code;
}
