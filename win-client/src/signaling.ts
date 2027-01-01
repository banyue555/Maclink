// WebSocket signaling client for ws://host:port/maclink/v1/signal (docs/protocol.md sections 3-7).
import {
  ConnError,
  PROTO,
  envelope,
  type Envelope,
  type HeartbeatPayload,
  type SignalType,
} from "./protocol";

export interface SignalingOptions {
  url: string;
  connectTimeoutMs: number;
  heartbeatIntervalMs: number;
  heartbeatLostMs: number;
  onMessage: (msg: Envelope) => void;
  /** Called once when the socket closed or heartbeat timed out (not when close() was called). */
  onLost: (reason: string) => void;
  /** Diagnostics; never receives payloads (they may contain the pairing code). */
  log: (line: string) => void;
}

export class SignalingClient {
  private ws: WebSocket | null = null;
  private hbTimer: number | undefined;
  private watchdog: number | undefined;
  private hbSeq = 0;
  private lastRx = 0;
  private closed = false;
  private lostFired = false;

  constructor(private opts: SignalingOptions) {}

  connect(): Promise<void> {
    return new Promise((resolve, reject) => {
      let settled = false;
      let ws: WebSocket;
      try {
        ws = new WebSocket(this.opts.url);
      } catch (e) {
        reject(new ConnError("ws_connect", `Cannot open WebSocket: ${String(e)}`, true));
        return;
      }
      this.ws = ws;
      const timer = window.setTimeout(() => {
        if (settled) return;
        settled = true;
        try {
          ws.close();
        } catch {
          /* ignore */
        }
        reject(
          new ConnError(
            "ws_timeout",
            `Could not reach the Host within ${this.opts.connectTimeoutMs / 1000} seconds. Check the address, that the Host is running and the firewall.`,
            true,
          ),
        );
      }, this.opts.connectTimeoutMs);

      ws.onopen = () => {
        if (settled) return;
        settled = true;
        window.clearTimeout(timer);
        this.lastRx = performance.now();
        this.startTimers();
        resolve();
      };
      ws.onerror = () => {
        /* followed by onclose */
      };
      ws.onclose = (ev) => {
        window.clearTimeout(timer);
        if (!settled) {
          settled = true;
          reject(
            new ConnError(
              "ws_connect",
              `Could not connect to the Host (WebSocket closed, code ${ev.code}). Check the address and that the Host is running.`,
              true,
            ),
          );
          return;
        }
        this.fireLost(`signaling connection closed (code ${ev.code})`);
      };
      ws.onmessage = (ev) => {
        this.lastRx = performance.now();
        if (typeof ev.data !== "string") return;
        let msg: Envelope;
        try {
          msg = JSON.parse(ev.data) as Envelope;
        } catch {
          this.opts.log("ignored non-JSON signaling frame");
          return;
        }
        if (msg.type === "heartbeat") {
          const hb = msg.payload as unknown as HeartbeatPayload;
          if (hb.reply_to == null) {
            this.send("heartbeat", { seq: ++this.hbSeq, reply_to: hb.seq } satisfies HeartbeatPayload);
          }
          return;
        }
        if (msg.v !== PROTO) {
          this.send("error", {
            code: "unsupported_version",
            message: `client speaks proto ${PROTO}`,
            fatal: true,
          });
        }
        this.opts.onMessage(msg);
      };
    });
  }

  private startTimers() {
    this.hbTimer = window.setInterval(() => {
      this.send("heartbeat", { seq: ++this.hbSeq, reply_to: null } satisfies HeartbeatPayload);
    }, this.opts.heartbeatIntervalMs);
    this.watchdog = window.setInterval(() => {
      if (performance.now() - this.lastRx > this.opts.heartbeatLostMs) {
        this.fireLost(`no heartbeat from Host for ${this.opts.heartbeatLostMs / 1000} s`);
      }
    }, 1000);
  }

  private fireLost(reason: string) {
    if (this.closed || this.lostFired) return;
    this.lostFired = true;
    this.stopTimers();
    this.opts.onLost(reason);
  }

  private stopTimers() {
    window.clearInterval(this.hbTimer);
    window.clearInterval(this.watchdog);
    this.hbTimer = undefined;
    this.watchdog = undefined;
  }

  send<P>(type: SignalType, payload: P): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return;
    this.ws.send(JSON.stringify(envelope(type, payload)));
  }

  /** Intentional close: does not trigger `onLost`. */
  close(): void {
    this.closed = true;
    this.stopTimers();
    const ws = this.ws;
    this.ws = null;
    if (ws) {
      ws.onclose = null;
      ws.onmessage = null;
      ws.onerror = null;
      try {
        ws.close();
      } catch {
        /* ignore */
      }
    }
  }
}

/** Small helper: await the next message satisfying `pred`, or reject on timeout / fatal error. */
export class MessageWaiter {
  private waiters: {
    pred: (m: Envelope) => boolean;
    resolve: (m: Envelope) => void;
    reject: (e: Error) => void;
    timer: number;
  }[] = [];
  private queue: Envelope[] = [];
  private failure: Error | null = null;

  push(msg: Envelope): void {
    for (let i = 0; i < this.waiters.length; i++) {
      const w = this.waiters[i];
      if (w.pred(msg)) {
        window.clearTimeout(w.timer);
        this.waiters.splice(i, 1);
        w.resolve(msg);
        return;
      }
    }
    this.queue.push(msg);
    if (this.queue.length > 100) this.queue.shift();
  }

  wait(pred: (m: Envelope) => boolean, timeoutMs: number, onTimeout: () => Error): Promise<Envelope> {
    const idx = this.queue.findIndex(pred);
    if (idx >= 0) return Promise.resolve(this.queue.splice(idx, 1)[0]);
    if (this.failure) return Promise.reject(this.failure);
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        this.waiters = this.waiters.filter((w) => w.timer !== timer);
        reject(onTimeout());
      }, timeoutMs);
      this.waiters.push({ pred, resolve, reject, timer });
    });
  }

  /** Rejects pending waits and makes every later wait fail immediately (sticky). */
  rejectAll(err: Error): void {
    if (!this.failure) this.failure = err;
    for (const w of this.waiters) {
      window.clearTimeout(w.timer);
      w.reject(err);
    }
    this.waiters = [];
  }
}
