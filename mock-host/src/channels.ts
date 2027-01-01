import { createHash } from "node:crypto";
import type { RTCPeerConnection } from "werift";
import { InputState } from "./input.js";
import { display } from "./video.js";

interface Clip {
  t: "clipboard";
  origin: "client" | "host";
  seq: number;
  hash: string;
  mime: "text/plain" | "image/png";
  encoding: "utf8" | "base64";
  chunk_index: number;
  chunk_count: number;
  data: string;
}

function contentHash(parts: Clip[]) {
  const hash = createHash("sha256");
  const data = parts.map(part => part.data).join("");
  if (parts[0].encoding === "utf8") return hash.update(data).digest("hex");

  // Some senders split one base64 string, others encode each binary
  // chunk separately. Interior padding marks separate base64 blocks.
  const blocks = /=[^=]/.test(data) ? parts.map(part => part.data) : [data];
  for (const block of blocks) {
    const bytes = Buffer.from(block, "base64");
    if (bytes.toString("base64") !== block) return;
    hash.update(bytes);
  }
  return hash.digest("hex");
}

// The reliable channel is ordered. Verify the entire content before echoing
// any part of it, and remember only the current hash once the echo is sent.
export class Clipboard {
  private lastHash?: string;
  private parts: Clip[] = [];
  private size = 0;

  receive(msg: Clip): Clip[] {
    if (msg.t !== "clipboard" || msg.origin !== "client" || !Number.isSafeInteger(msg.seq)
      || typeof msg.data !== "string" || typeof msg.hash !== "string" || !/^[a-f0-9]{64}$/i.test(msg.hash)
      || msg.hash.toLowerCase() === this.lastHash
      || !Number.isInteger(msg.chunk_count) || msg.chunk_count < 1 || msg.chunk_count > 4096
      || !((msg.mime === "text/plain" && msg.encoding === "utf8")
        || (msg.mime === "image/png" && msg.encoding === "base64"))) return [];

    const { hash, chunk_count, mime, encoding } = msg;
    if (msg.chunk_index === 0) {
      this.parts = [];
      this.size = 0;
    }
    const first = this.parts[0];
    if (msg.chunk_index !== this.parts.length ||
      (first && (first.hash !== hash || first.chunk_count !== chunk_count || first.mime !== mime))) return [];
    this.size += Buffer.byteLength(msg.data);
    if (this.size > 32 * 1024 * 1024) {
      this.parts = [];
      return [];
    }
    this.parts.push({
      t: "clipboard", origin: "host", seq: msg.seq, hash, mime, encoding,
      chunk_index: msg.chunk_index, chunk_count, data: msg.data,
    });
    if (this.parts.length < chunk_count) return [];

    const parts = this.parts;
    this.parts = [];
    const digest = contentHash(parts);
    if (digest !== hash.toLowerCase()) return [];
    this.lastHash = digest;
    return parts;
  }
}

export function openChannels(pc: RTCPeerConnection, fps: number, log: (line: string) => void) {
  const input = pc.createDataChannel("input", { ordered: false, maxRetransmits: 0 });
  const control = pc.createDataChannel("control", { ordered: true });
  const clipboard = pc.createDataChannel("clipboard", { ordered: true });
  const events = new InputState();
  const clips = new Clipboard();
  let seq = 0;

  input.onMessage.subscribe(data => {
    if (!Buffer.isBuffer(data)) return;
    try {
      const decoded = events.accept(data);
      if (!decoded) return;
      log(JSON.stringify(decoded));
      control.send(JSON.stringify({ t: "input_echo", seq: ++seq, event: decoded.event, detail: decoded.detail }));
    } catch {
      log("Invalid input packet");
    }
  });
  control.onMessage.subscribe(data => {
    if (typeof data !== "string") return;
    try {
      const msg = JSON.parse(data);
      if (!Number.isSafeInteger(msg?.seq)) return;
      switch (msg.t) {
        case "display_caps":
          control.send(JSON.stringify({ t: "display_config", seq: ++seq, ...display, fps }));
          break;
        case "ping":
          if (Number.isFinite(msg.sent_ts)) {
            control.send(JSON.stringify({ t: "pong", seq: ++seq, reply_to: msg.seq, sent_ts: msg.sent_ts }));
          }
          break;
        case "request_idr":
          log("request_idr");
          break;
        case "mode":
          if (typeof msg.mac_mode === "boolean") log("mac_mode=" + msg.mac_mode);
      }
    } catch {
      log("Invalid control message");
    }
  });
  clipboard.onMessage.subscribe(data => {
    if (typeof data !== "string") return;
    try {
      for (const part of clips.receive(JSON.parse(data))) clipboard.send(JSON.stringify(part));
    } catch {
      log("Invalid clipboard message");
    }
  });
}
