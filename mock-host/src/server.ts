import { randomBytes, randomInt, randomUUID } from "node:crypto";
import { once } from "node:events";
import { hostname } from "node:os";
import { RTCDtlsTransport } from "werift";
import { WebSocket, WebSocketServer } from "ws";
import { addresses, advertise } from "./discovery.js";
import { createPeer } from "./peer.js";

export const path = "/maclink/v1/signal";
export const defaultPort = 47820;

interface Options {
  hostId: string;
  port?: number;
  code?: string;
  fps?: number;
  mdns?: boolean;
  log?: (line: string) => void;
  /** Test hook: session tokens expire this many ms after they were issued (default: valid until restart). */
  sessionTtlMs?: number;
}

function send(ws: WebSocket, type: string, payload: object) {
  if (ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify({ v: 1, type, id: randomUUID(), ts: Date.now(), payload }));
  }
}

function fatal(ws: WebSocket, code: string, message: string) {
  send(ws, "error", { code, message, fatal: true });
  ws.close();
}

export async function startHost(options: Options) {
  const { hostId, fps = 60, log = console.log } = options;
  const hostName = "MacLink " + hostname().split(".")[0].slice(0, 32);
  const code = options.code ?? String(randomInt(1_000_000)).padStart(6, "0");
  const certificate = await RTCDtlsTransport.generateCertificate();
  const fp = certificate.getFingerprints().find(fp => fp.algorithm === "sha-256")!;
  const fingerprint = fp.algorithm + " " + fp.value;
  // session_token store, keyed by client_id. Lives in memory only, so a restart invalidates every token.
  const sessions = new Map<string, { token: string; issuedAt: number }>();
  const sessionValid = (id: string, supplied: unknown) => {
    if (typeof supplied !== "string" || !supplied) return false;
    const entry = sessions.get(id);
    if (!entry || entry.token !== supplied) return false;
    if (options.sessionTtlMs !== undefined && Date.now() - entry.issuedAt >= options.sessionTtlMs) {
      sessions.delete(id);
      return false;
    }
    return true;
  };
  const failures = new Map<string, { count: number; until: number }>();
  const server = new WebSocketServer({
    host: "0.0.0.0", port: options.port ?? defaultPort, path, maxPayload: 256 * 1024,
  });
  await once(server, "listening");
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("No TCP listener");
  const port = address.port;
  log("Listening on ws://0.0.0.0:" + port + path);
  log("Manual addresses: " + ["127.0.0.1", ...addresses()].map(ip => ip + ":" + port).join(", "));
  log((options.code ? "TEST pairing code: " : "Pairing code: ") + code);
  const unpublish = options.mdns === false ? null : advertise(hostName, hostId, fingerprint, port, log);

  let active: WebSocket | undefined;
  server.on("connection", (ws, request) => {
    ws.on("error", () => ws.terminate());
    if (active?.readyState === WebSocket.OPEN) return fatal(ws, "busy", "Host already in use");
    active = ws;
    const source = request.socket.remoteAddress!;
    const reply = (type: string, payload: object) => send(ws, type, payload);
    const fail = (code: string, message: string) => fatal(ws, code, message);
    let clientId: string | undefined;
    let peer: ReturnType<typeof createPeer> | undefined;
    let seq = 0;

    const idle = setTimeout(() => fail("timeout", "Signaling timeout"), 6000);
    const heartbeat = setInterval(() => {
      reply("heartbeat", { seq: ++seq, reply_to: null });
    }, 2000);
    ws.once("close", () => {
      clearTimeout(idle);
      clearInterval(heartbeat);
      if (active === ws) active = undefined;
      void peer?.close().catch(() => log("WebRTC cleanup failed"));
      log("Disconnected");
    });

    function signal() {
      log("Signaling");
      peer = createPeer(certificate, fps, log, reply, fail);
      return peer.offer();
    }

    function pair(id: string, supplied: unknown) {
      const now = Date.now();
      const attempt = failures.get(source);
      const locked = () => {
        reply("pair_ack", { ok: false, reason: "locked" });
        reply("error", { code: "pair_locked", message: "Too many attempts", fatal: false });
      };
      if (attempt && attempt.until > now) return locked();
      if (supplied !== code) {
        const count = (attempt && !attempt.until ? attempt.count : 0) + 1;
        failures.set(source, { count, until: count >= 5 ? now + 60_000 : 0 });
        if (count >= 5) return locked();
        return reply("pair_ack", { ok: false, reason: "bad_code" });
      }
      failures.delete(source);
      const token = randomBytes(32).toString("base64url");
      sessions.set(id, { token, issuedAt: Date.now() });
      reply("pair_ack", {
        ok: true, session_token: token, expires_at: 0, dtls_fingerprint: fingerprint, host_id: hostId,
      });
      return signal();
    }

    async function handle(raw: string) {
      if (ws.readyState !== WebSocket.OPEN) return;
      let msg;
      try {
        msg = JSON.parse(raw);
      } catch {
        return fail("internal", "Expected JSON");
      }
      const p = msg?.payload;
      if (msg?.v !== 1 || (msg.type === "hello" && p?.proto !== 1)) {
        return fail("unsupported_version", "Expected protocol 1");
      }
      if (!p || typeof p !== "object" || Array.isArray(p)) return fail("internal", "Invalid payload");
      idle.refresh();
      switch (msg.type) {
        case "hello": {
          if (clientId || p.role !== "client" || typeof p.client_id !== "string" || !p.client_id) {
            return fail("unauthorized", "Expected client hello");
          }
          const id: string = p.client_id;
          clientId = id;
          const offered = typeof p.session_token === "string" && p.session_token.length > 0;
          const paired = offered && sessionValid(id, p.session_token);
          reply("hello", { role: "host", proto: 1, host_id: hostId, host_name: hostName,
            app_version: "0.1.0", paired, codecs: ["H264"] });
          if (paired) {
            log("Session resumed with session_token");
            return signal();
          }
          if (offered) log("Session token rejected (unknown, expired or from a previous Host run); pairing required");
          log("Pairing");
          return;
        }
        case "pair_request":
          if (!clientId || peer || p.client_id !== clientId) return fail("unauthorized", "Expected matching hello");
          return pair(clientId, p.code);
        case "sdp_answer":
          if (!peer) return fail("unauthorized", "Pairing required");
          if (p.type !== "answer" || typeof p.sdp !== "string") return fail("internal", "Invalid answer");
          return peer.answer(p.sdp);
        case "ice_candidate":
          if (!peer) return fail("unauthorized", "Pairing required");
          if (typeof p.candidate !== "string") return fail("internal", "Invalid ICE candidate");
          return peer.candidate(p.candidate, p.sdpMid, p.sdpMLineIndex);
        case "heartbeat":
          if (p.reply_to === null && Number.isSafeInteger(p.seq)) {
            reply("heartbeat", { seq: p.seq, reply_to: p.seq });
          }
          return;
        case "error":
          if (p.fatal === true) ws.close();
          return;
        default:
          reply("error", { code: "unknown_type", message: "Unknown message type", fatal: false });
      }
    }

    // Preserve WebSocket order across async SDP operations and trickled ICE.
    let pending = Promise.resolve();
    ws.on("message", (data, binary) => {
      if (binary) return fail("internal", "Expected text signaling");
      pending = pending.then(() => handle(data.toString()))
        .catch(() => fail("internal", "Signaling failed"));
    });
  });

  return {
    port,
    disconnect() { active?.close(); },
    async close() {
      unpublish?.();
      for (const ws of server.clients) ws.terminate();
      await new Promise<void>(resolve => server.close(() => resolve()));
    },
  };
}
