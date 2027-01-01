// Signaling envelope and payload types, mirroring docs/protocol.md (proto = 1).

export const PROTO = 1;

export type SignalType =
  | "hello"
  | "pair_request"
  | "pair_ack"
  | "sdp_offer"
  | "sdp_answer"
  | "ice_candidate"
  | "heartbeat"
  | "error";

export interface Envelope<P = Record<string, unknown>> {
  v: number;
  type: string;
  id: string;
  ts: number;
  payload: P;
}

export interface HelloClient {
  role: "client";
  proto: number;
  client_id: string;
  client_name: string;
  app_version: string;
  session_token: string | null;
  display: { width: number; height: number; scale: number; refresh_hz: number };
}

export interface HelloHost {
  role: "host";
  proto: number;
  host_id: string;
  host_name: string;
  app_version: string;
  paired: boolean;
  codecs: string[];
}

export interface PairRequest {
  code: string;
  client_id: string;
  client_name: string;
}

export interface PairAckOk {
  ok: true;
  session_token: string;
  expires_at: number;
  dtls_fingerprint: string;
  host_id: string;
}
export interface PairAckFail {
  ok: false;
  reason: "bad_code" | "locked" | "expired" | "rejected" | string;
}
export type PairAck = PairAckOk | PairAckFail;

export interface SdpPayload {
  type: "offer" | "answer";
  sdp: string;
}

export interface IceCandidatePayload {
  candidate: string;
  sdpMid: string | null;
  sdpMLineIndex: number | null;
}

export interface HeartbeatPayload {
  seq: number;
  reply_to: number | null;
}

export interface ErrorPayload {
  code: string;
  message: string;
  fatal: boolean;
}

export function uuid(): string {
  return crypto.randomUUID();
}

export function envelope<P>(type: SignalType, payload: P): Envelope<P> {
  return { v: PROTO, type, id: uuid(), ts: Date.now(), payload };
}

/** Human-readable text for protocol error / pairing failure codes. */
export function describeErrorCode(code: string): string {
  switch (code) {
    case "bad_code":
      return "The pairing code was rejected by the Host. Check the 6 digits shown on the Host.";
    case "pair_locked":
    case "locked":
      return "Too many wrong pairing codes: the Host has locked pairing for 60 seconds.";
    case "expired":
      return "The pairing code has expired. Use the current code shown on the Host.";
    case "rejected":
      return "The Host rejected the pairing request.";
    case "unsupported_version":
      return "The Host does not support protocol version 1.";
    case "unauthorized":
      return "The Host requires pairing before this action.";
    case "fingerprint_mismatch":
      return "DTLS fingerprint mismatch: the Host is not the one you paired with. Disconnected for safety.";
    case "timeout":
      return "The Host timed out during the handshake.";
    case "busy":
      return "The Host already has an active client.";
    case "internal":
      return "The Host reported an internal error.";
    default:
      return `Host error: ${code}`;
  }
}

export class ConnError extends Error {
  constructor(
    public code: string,
    message: string,
    /** Whether an automatic reconnect attempt may try again. */
    public retryable = false,
  ) {
    super(message);
    this.name = "ConnError";
  }
}
