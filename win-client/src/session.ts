// Connection controller: signaling, pairing, WebRTC (video + 3 DataChannels), DTLS fingerprint
// verification, heartbeat/ping, automatic reconnect. The connection *state machine* itself lives in
// Rust (src-tauri/src/state.rs); this class reports events to it and mirrors the resulting state.
import {
  api,
  b64ToBytes,
  on,
  type ClientInfo,
  type ConnEvent,
  type DiscoveredHost,
  type HostAddr,
  type MacModeEvent,
  type StateSnapshot,
} from "./bridge";
import {
  ConnError,
  PROTO,
  describeErrorCode,
  uuid,
  type Envelope,
  type ErrorPayload,
  type HelloClient,
  type HelloHost,
  type IceCandidatePayload,
  type PairAck,
  type PairRequest,
  type SdpPayload,
} from "./protocol";
import {
  REPAIR_REQUIRED_CODE,
  REPAIR_REQUIRED_MESSAGE,
  codeForAttempt,
  decidePairing,
} from "./reconnect";
import { MessageWaiter, SignalingClient } from "./signaling";

export interface SessionUi {
  log(line: string): void;
  onSnapshot(snap: StateSnapshot): void;
  setVideoStream(stream: MediaStream | null): void;
  setLatency(ms: number | null): void;
  setDisplayConfig(text: string): void;
  setBanner(text: string | null): void;
  onEcho(text: string): void;
  onMacMode(ev: MacModeEvent): void;
  notifyError(message: string): void;
}

interface StoredSession {
  host_id: string;
  session_token: string;
  dtls_fingerprint: string;
}

class Cancelled extends Error {
  constructor() {
    super("cancelled");
  }
}

/** One signaling + WebRTC attempt. */
class Established {
  sig!: SignalingClient;
  waiter = new MessageWaiter();
  pc: RTCPeerConnection | null = null;
  input: RTCDataChannel | null = null;
  control: RTCDataChannel | null = null;
  clipboard: RTCDataChannel | null = null;
  stream: MediaStream | null = null;
  expectedFp = "";
  hostId = "";
  hostName = "";
  phase: "connecting" | "connected" | "dead" = "connecting";
  pendingIce: IceCandidatePayload[] = [];
  remoteDescSet = false;
  pcConnected = false;
  readyResolve?: () => void;
  readyReject?: (e: Error) => void;
  disconnectedTimer: number | undefined;
  timers: number[] = [];

  checkReady() {
    if (this.pcConnected && this.input?.readyState === "open" && this.control?.readyState === "open") {
      this.readyResolve?.();
    }
  }

  fail(err: Error) {
    this.waiter.rejectAll(err);
    this.readyReject?.(err);
  }

  kill() {
    if (this.phase === "dead") return;
    this.phase = "dead";
    for (const t of this.timers) window.clearInterval(t);
    window.clearTimeout(this.disconnectedTimer);
    this.timers = [];
    this.fail(new Cancelled());
    for (const dc of [this.input, this.control, this.clipboard]) {
      if (dc) {
        dc.onopen = dc.onclose = dc.onmessage = dc.onerror = null;
        try {
          dc.close();
        } catch {
          /* ignore */
        }
      }
    }
    if (this.pc) {
      this.pc.onconnectionstatechange = null;
      this.pc.onicecandidate = null;
      this.pc.ondatachannel = null;
      this.pc.ontrack = null;
      try {
        this.pc.close();
      } catch {
        /* ignore */
      }
    }
    this.sig?.close();
  }
}

export class Session {
  private info!: ClientInfo;
  private state: StateSnapshot["state"] = "Idle";
  private lastGeneration = -1;
  private run = 0;
  private conn: Established | null = null;
  private pending: Established | null = null;
  private target: { addr: HostAddr; code: string | null } | null = null;
  private discovered = new Map<string, DiscoveredHost>();
  private controlSeq = 0;
  private pings = new Map<number, number>();
  private macMode = false;
  private rttSamples: number[] = [];

  constructor(private ui: SessionUi) {}

  async init(): Promise<ClientInfo> {
    this.info = await api.clientInfo();
    await on<StateSnapshot>("conn-state", (s) => this.applySnapshot(s));
    await on<string>("input-packet", (b64) => this.sendInputBytes(b64ToBytes(b64)));
    await on<string[]>("clipboard-out", (msgs) => this.sendClipboard(msgs));
    await on<MacModeEvent>("mac-mode", (ev) => {
      this.macMode = ev.active;
      this.sendControl({ t: "mode", mac_mode: ev.active });
      this.ui.onMacMode(ev);
    });
    await on<DiscoveredHost>("host-discovered", (h) => this.discovered.set(h.fullname, h));
    await on<string>("host-removed", (n) => this.discovered.delete(n));
    this.applySnapshot(await api.connSnapshot());
    return this.info;
  }

  get currentState() {
    return this.state;
  }

  isMacMode() {
    return this.macMode;
  }

  // ------------------------------------------------------------------ state mirroring

  private applySnapshot(s: StateSnapshot) {
    if (s.generation < this.lastGeneration) return;
    const changed = s.generation !== this.lastGeneration;
    this.lastGeneration = s.generation;
    this.state = s.state;
    if (changed) {
      this.ui.log(`state: ${s.state}${s.error ? ` (${s.error.code}: ${s.error.message})` : ""}`);
      if (s.state === "Disconnected" || s.state === "Idle") this.hardTeardown();
    }
    this.ui.onSnapshot(s);
  }

  private async send(ev: ConnEvent): Promise<void> {
    try {
      this.applySnapshot(await api.connEvent(ev));
    } catch (e) {
      // e.g. the machine already moved on (user pressed Disconnect); not an error for the user.
      this.ui.log(`state event ${ev.kind} ignored: ${String(e)}`);
    }
  }

  private hardTeardown() {
    this.run++;
    this.conn?.kill();
    this.pending?.kill();
    this.conn = null;
    this.pending = null;
    this.pings.clear();
    this.rttSamples = [];
    this.ui.setVideoStream(null);
    this.ui.setLatency(null);
    this.ui.setBanner(null);
    void api.clipboardSetActive(false).catch(() => undefined);
  }

  private guard(run: number) {
    if (run !== this.run) throw new Cancelled();
  }

  // ------------------------------------------------------------------ public actions

  async connect(hostInput: string, codeInput: string): Promise<void> {
    if (!["Idle", "Disconnected"].includes(this.state)) return;
    const text = hostInput.trim();
    const auto = text === "";
    const code = codeInput.trim();
    let addr: HostAddr | null = null;
    try {
      if (!auto) addr = await api.normalizeHostAddr(text);
      if (code) await api.validatePairCode(code);
      if (!auto && !code && !this.loadSession(addr!.display)) {
        throw new Error("Enter the 6-digit pairing code shown on the Host.");
      }
    } catch (e) {
      this.ui.notifyError(String(e));
      return;
    }

    await this.send({ kind: "Start", manual: !auto });
    if (this.state !== "Discovering") return;
    const run = this.run;
    try {
      if (auto) {
        const host = await this.waitForDiscoveredHost(this.info.discovery_timeout_ms, run);
        if (!host) {
          await this.send({ kind: "DiscoveryTimeout" });
          return;
        }
        addr = await api.normalizeHostAddr(host.addr);
        this.ui.log(`mDNS host selected: ${host.name} (${host.addr})`);
        if (!code && !this.loadSession(addr.display)) {
          throw new ConnError("no_code", "Enter the 6-digit pairing code shown on the Host.");
        }
      }
      this.target = { addr: addr!, code: code || null };
      const est = await this.establish(run, addr!, code || null, false);
      this.guard(run);
      await this.enterConnected(est, false);
    } catch (e) {
      await this.failWith(run, e);
    }
  }

  async disconnect(): Promise<void> {
    await this.send({ kind: "UserDisconnect" });
    if (this.state !== "Disconnected") this.hardTeardown();
  }

  private async failWith(run: number, e: unknown) {
    if (e instanceof Cancelled || run !== this.run) return;
    const ce =
      e instanceof ConnError ? e : new ConnError("internal", `Unexpected error: ${String(e)}`, false);
    this.ui.log(`connection failed: ${ce.code}: ${ce.message}`);
    await this.send({ kind: "Fail", code: ce.code, message: ce.message });
  }

  private async waitForDiscoveredHost(timeoutMs: number, run: number): Promise<DiscoveredHost | null> {
    const t0 = performance.now();
    while (performance.now() - t0 < timeoutMs) {
      this.guard(run);
      const first = this.discovered.values().next().value as DiscoveredHost | undefined;
      if (first) return first;
      await new Promise((r) => window.setTimeout(r, 100));
    }
    return null;
  }

  // ------------------------------------------------------------------ session storage

  private storageKey(addr: string) {
    return `maclink.session.${addr}`;
  }
  private loadSession(addr: string): StoredSession | null {
    try {
      const raw = localStorage.getItem(this.storageKey(addr));
      return raw ? (JSON.parse(raw) as StoredSession) : null;
    } catch {
      return null;
    }
  }
  private saveSession(addr: string, s: StoredSession) {
    localStorage.setItem(this.storageKey(addr), JSON.stringify(s));
  }
  private clearSession(addr: string) {
    localStorage.removeItem(this.storageKey(addr));
  }
  private clientId(): string {
    let id = localStorage.getItem("maclink.client_id");
    if (!id) {
      id = uuid();
      localStorage.setItem("maclink.client_id", id);
    }
    return id;
  }

  // ------------------------------------------------------------------ establish

  private throwIfError(msg: Envelope): void {
    if (msg.type !== "error") return;
    const p = msg.payload as unknown as ErrorPayload;
    throw new ConnError(
      p.code,
      `${describeErrorCode(p.code)}${p.message ? ` (${p.message})` : ""}`,
      p.code === "busy" || p.code === "timeout",
    );
  }

  private async establish(
    run: number,
    addr: HostAddr,
    code: string | null,
    reconnecting: boolean,
  ): Promise<Established> {
    const est = new Established();
    this.pending = est;
    try {
      est.sig = new SignalingClient({
        url: addr.ws_url,
        connectTimeoutMs: this.info.ws_connect_timeout_ms,
        heartbeatIntervalMs: this.info.heartbeat_interval_ms,
        heartbeatLostMs: this.info.heartbeat_lost_ms,
        log: (l) => this.ui.log(l),
        onMessage: (m) => this.onSignal(est, m),
        onLost: (reason) => this.onLost(est, reason),
      });
      await est.sig.connect();
      this.guard(run);

      // --- hello
      const saved = this.loadSession(addr.display);
      const hello: HelloClient = {
        role: "client",
        proto: PROTO,
        client_id: this.clientId(),
        client_name: this.info.client_name,
        app_version: this.info.app_version,
        session_token: saved?.session_token ?? null,
        display: {
          width: Math.round(screen.width * devicePixelRatio),
          height: Math.round(screen.height * devicePixelRatio),
          scale: devicePixelRatio,
          refresh_hz: 60,
        },
      };
      est.sig.send("hello", hello);
      const helloMsg = await est.waiter.wait(
        (m) => m.type === "hello" || m.type === "error",
        this.info.ws_connect_timeout_ms,
        () => new ConnError("timeout", "The Host did not answer the hello message in time.", true),
      );
      this.guard(run);
      this.throwIfError(helloMsg);
      const host = helloMsg.payload as unknown as HelloHost;
      if (host.proto !== PROTO) {
        throw new ConnError("unsupported_version", describeErrorCode("unsupported_version"), false);
      }
      est.hostId = host.host_id;
      est.hostName = host.host_name;
      this.ui.log(`Host: ${host.host_name} (paired=${host.paired})`);
      if (!reconnecting) await this.send({ kind: "HelloDone" });
      this.guard(run);

      // --- pairing (skipped when the stored session token is still valid)
      const decision = decidePairing({
        reconnecting,
        hostPaired: host.paired === true,
        savedHostId: saved?.host_id ?? null,
        hostId: host.host_id,
        hasCode: codeForAttempt(reconnecting, code) !== null,
      });
      if (decision.kind === "resume" && saved) {
        est.expectedFp = saved.dtls_fingerprint;
        this.ui.log("session token accepted, skipping pairing code");
      } else {
        if (saved) this.clearSession(addr.display); // token no longer valid (Host restarted?)
        if (decision.kind !== "pair" || !code) {
          if (reconnecting) {
            this.ui.log("Host rejected the stored session token; re-pairing required");
            throw new ConnError(REPAIR_REQUIRED_CODE, REPAIR_REQUIRED_MESSAGE, false);
          }
          throw new ConnError(
            REPAIR_REQUIRED_CODE,
            saved
              ? REPAIR_REQUIRED_MESSAGE
              : "Enter the 6-digit pairing code shown on the Host.",
            false,
          );
        }
        const req: PairRequest = { code, client_id: this.clientId(), client_name: this.info.client_name };
        est.sig.send("pair_request", req);
        const ackMsg = await est.waiter.wait(
          (m) => m.type === "pair_ack" || m.type === "error",
          this.info.sdp_ice_timeout_ms,
          () => new ConnError("timeout", "The Host did not answer the pairing request in time.", true),
        );
        this.guard(run);
        this.throwIfError(ackMsg);
        const ack = ackMsg.payload as unknown as PairAck;
        if (!ack.ok) {
          const reason = ack.reason === "locked" ? "pair_locked" : ack.reason;
          throw new ConnError(reason, describeErrorCode(ack.reason), false);
        }
        this.saveSession(addr.display, {
          host_id: ack.host_id,
          session_token: ack.session_token,
          dtls_fingerprint: ack.dtls_fingerprint,
        });
        est.expectedFp = ack.dtls_fingerprint;
        est.hostId = ack.host_id;
        this.ui.log("pairing accepted");
      }
      if (!reconnecting) await this.send({ kind: "Paired" });
      this.guard(run);

      // --- SDP / ICE within 10 s
      const deadline = performance.now() + this.info.sdp_ice_timeout_ms;
      const remaining = () => Math.max(1, deadline - performance.now());
      const offerMsg = await est.waiter.wait(
        (m) => m.type === "sdp_offer" || m.type === "error",
        remaining(),
        () => new ConnError("timeout", "Timed out waiting for the Host's video offer (SDP).", true),
      );
      this.guard(run);
      this.throwIfError(offerMsg);
      const offer = offerMsg.payload as unknown as SdpPayload;

      // DTLS fingerprint check BEFORE answering (docs/protocol.md 4.5).
      try {
        await api.verifyDtlsFingerprint(offer.sdp, est.expectedFp);
      } catch (e) {
        this.clearSession(addr.display);
        est.sig.send("error", {
          code: "fingerprint_mismatch",
          message: "DTLS fingerprint mismatch",
          fatal: true,
        } satisfies ErrorPayload);
        throw new ConnError("fingerprint_mismatch", `${describeErrorCode("fingerprint_mismatch")} ${String(e)}`, false);
      }

      const ready = new Promise<void>((resolve, reject) => {
        est.readyResolve = resolve;
        est.readyReject = reject;
      });
      const readyTimer = window.setTimeout(
        () =>
          est.readyReject?.(
            new ConnError("timeout", "Timed out establishing the WebRTC connection (ICE/DTLS).", true),
          ),
        remaining(),
      );
      ready.catch(() => undefined);
      this.buildPeerConnection(est);
      const pc = est.pc!;
      await pc.setRemoteDescription({ type: "offer", sdp: offer.sdp });
      est.remoteDescSet = true;
      for (const c of est.pendingIce.splice(0)) await this.addRemoteCandidate(pc, c);
      const answer = await pc.createAnswer();
      await pc.setLocalDescription(answer);
      est.sig.send("sdp_answer", { type: "answer", sdp: answer.sdp ?? "" } satisfies SdpPayload);
      try {
        await ready;
      } finally {
        window.clearTimeout(readyTimer);
      }
      this.guard(run);

      await this.verifyStatsFingerprint(est, addr.display);
      this.guard(run);
      return est;
    } catch (e) {
      est.kill();
      if (this.pending === est) this.pending = null;
      throw e;
    }
  }

  private buildPeerConnection(est: Established) {
    // LAN only: no STUN/TURN (docs/protocol.md section 1).
    const pc = new RTCPeerConnection({ iceServers: [], bundlePolicy: "max-bundle" });
    est.pc = pc;
    pc.onicecandidate = (e) => {
      const mid = pc.getTransceivers()[0]?.mid ?? "0";
      if (e.candidate) {
        est.sig.send("ice_candidate", {
          candidate: e.candidate.candidate,
          sdpMid: e.candidate.sdpMid,
          sdpMLineIndex: e.candidate.sdpMLineIndex,
        } satisfies IceCandidatePayload);
      } else {
        est.sig.send("ice_candidate", { candidate: "", sdpMid: mid, sdpMLineIndex: 0 } satisfies IceCandidatePayload);
      }
    };
    pc.ontrack = (e) => {
      est.stream = e.streams[0] ?? new MediaStream([e.track]);
      try {
        // Ask Chromium for minimum playout delay (low-latency streaming).
        (e.receiver as unknown as { jitterBufferTarget?: number }).jitterBufferTarget = 0;
        (e.receiver as unknown as { playoutDelayHint?: number }).playoutDelayHint = 0;
      } catch {
        /* optional */
      }
      this.ui.log(`video track received (${e.track.kind})`);
      this.ui.setVideoStream(est.stream);
    };
    pc.ondatachannel = (e) => this.wireChannel(est, e.channel);
    pc.onconnectionstatechange = () => {
      const s = pc.connectionState;
      this.ui.log(`peer connection: ${s}`);
      if (s === "connected") {
        est.pcConnected = true;
        window.clearTimeout(est.disconnectedTimer);
        est.checkReady();
      } else if (s === "failed" || s === "closed") {
        est.fail(new ConnError("ice_failed", "WebRTC connection failed (ICE/DTLS).", true));
        this.onLost(est, `peer connection ${s}`);
      } else if (s === "disconnected") {
        window.clearTimeout(est.disconnectedTimer);
        est.disconnectedTimer = window.setTimeout(() => {
          if (pc.connectionState === "disconnected") this.onLost(est, "peer connection disconnected");
        }, 3000);
      }
    };
  }

  private wireChannel(est: Established, dc: RTCDataChannel) {
    dc.binaryType = "arraybuffer";
    const label = dc.label;
    this.ui.log(`data channel: ${label}`);
    if (label === "input") est.input = dc;
    else if (label === "control") est.control = dc;
    else if (label === "clipboard") est.clipboard = dc;
    else return;
    dc.onopen = () => {
      this.ui.log(`data channel open: ${label}`);
      est.checkReady();
      if (label === "clipboard" && est.phase === "connected") {
        void api.clipboardSetActive(true).catch(() => undefined);
      }
    };
    dc.onclose = () => {
      this.ui.log(`data channel closed: ${label}`);
      if (label === "clipboard") {
        void api.clipboardSetActive(false).catch(() => undefined);
        return;
      }
      this.onLost(est, `${label} channel closed`);
    };
    if (label === "control") dc.onmessage = (ev) => this.onControl(est, ev.data);
    if (label === "clipboard") {
      dc.onmessage = (ev) => {
        if (typeof ev.data !== "string") return;
        api.clipboardReceive(ev.data).then(
          (r) => this.ui.log(`clipboard from Host: ${r}`),
          (err) => this.ui.log(`clipboard from Host rejected: ${String(err)}`),
        );
      };
    }
    if (dc.readyState === "open") dc.onopen?.(new Event("open"));
  }

  private async addRemoteCandidate(pc: RTCPeerConnection, c: IceCandidatePayload) {
    try {
      if (!c.candidate) {
        await pc.addIceCandidate(null);
      } else {
        await pc.addIceCandidate({
          candidate: c.candidate,
          sdpMid: c.sdpMid ?? undefined,
          sdpMLineIndex: c.sdpMLineIndex ?? undefined,
        });
      }
    } catch (e) {
      this.ui.log(`addIceCandidate failed: ${String(e)}`);
    }
  }

  /** Second line of defence: compare the certificate WebRTC actually negotiated. */
  private async verifyStatsFingerprint(est: Established, addrDisplay: string) {
    const pc = est.pc;
    if (!pc) return;
    const stats = await pc.getStats();
    let certId: string | undefined;
    stats.forEach((r) => {
      if (r.type === "transport" && r.remoteCertificateId) certId = r.remoteCertificateId as string;
    });
    const cert = certId ? (stats.get(certId) as { fingerprint?: string; fingerprintAlgorithm?: string } | undefined) : undefined;
    if (!cert?.fingerprint) {
      this.ui.log("remote DTLS certificate not exposed in stats; relying on the SDP fingerprint check");
      return;
    }
    const actual = `${cert.fingerprintAlgorithm ?? "sha-256"} ${cert.fingerprint}`;
    const same = await api.fingerprintsMatch(actual, est.expectedFp).catch(() => false);
    if (!same) {
      this.clearSession(addrDisplay);
      est.sig.send("error", {
        code: "fingerprint_mismatch",
        message: "DTLS fingerprint mismatch",
        fatal: true,
      } satisfies ErrorPayload);
      throw new ConnError("fingerprint_mismatch", describeErrorCode("fingerprint_mismatch"), false);
    }
    this.ui.log("DTLS fingerprint verified");
  }

  // ------------------------------------------------------------------ signaling messages

  private onSignal(est: Established, msg: Envelope) {
    switch (msg.type) {
      case "ice_candidate": {
        const c = msg.payload as unknown as IceCandidatePayload;
        if (est.pc && est.remoteDescSet) void this.addRemoteCandidate(est.pc, c);
        else est.pendingIce.push(c);
        return;
      }
      case "hello":
      case "pair_ack":
      case "sdp_offer":
        est.waiter.push(msg);
        return;
      case "error": {
        const p = msg.payload as unknown as ErrorPayload;
        if (est.phase === "connected") {
          this.ui.log(`Host error: ${p.code} ${p.message}`);
          if (p.fatal) this.onLost(est, `Host error ${p.code}`);
        } else {
          est.waiter.push(msg);
        }
        return;
      }
      default:
        this.ui.log(`ignored signaling message type '${msg.type}'`);
        est.sig.send("error", {
          code: "unknown_type",
          message: `unknown type ${msg.type}`,
          fatal: false,
        } satisfies ErrorPayload);
    }
  }

  private onLost(est: Established, reason: string) {
    if (est.phase === "connecting") {
      est.fail(new ConnError("ws_lost", `Connection lost during setup: ${reason}`, true));
      return;
    }
    if (est.phase !== "connected" || est !== this.conn) return;
    this.ui.log(`link lost: ${reason}`);
    est.kill();
    this.conn = null;
    this.ui.setVideoStream(null);
    this.ui.setLatency(null);
    void this.beginReconnect();
  }

  // ------------------------------------------------------------------ connected phase

  private async enterConnected(est: Established, reconnecting: boolean) {
    if (this.pending === est) this.pending = null;
    est.phase = "connected";
    this.conn = est;
    await this.send({ kind: reconnecting ? "Recovered" : "LinkUp" });
    if (this.state !== "Connected") {
      est.kill();
      return;
    }
    this.ui.setBanner(null);
    // The session is established; drop the pairing code so nothing can replay it later.
    if (this.target) this.target.code = null;
    this.ui.log(`connected to ${est.hostName || "Host"}`);
    est.timers.push(window.setInterval(() => this.sendPing(), 1000));
    this.sendPing();
    const caps = {
      t: "display_caps",
      width: Math.round(screen.width * devicePixelRatio),
      height: Math.round(screen.height * devicePixelRatio),
      scale: devicePixelRatio,
      refresh_hz: 60,
      codecs: ["H264", "HEVC"],
    };
    this.sendControl(caps);
    this.sendControl({ t: "request_idr" });
    this.sendControl({ t: "mode", mac_mode: this.macMode });
    if (est.clipboard?.readyState === "open") void api.clipboardSetActive(true).catch(() => undefined);
  }

  private async beginReconnect() {
    await this.send({ kind: "LinkLost" });
    if (this.state !== "Reconnecting" || !this.target) return;
    const run = this.run;
    const t0 = performance.now();
    let attempt = 0;
    this.ui.setBanner("Connection lost. Reconnecting...");
    try {
      for (;;) {
        this.guard(run);
        const elapsed = Math.max(0, Math.round(performance.now() - t0));
        const delay = await api.reconnectDelay(attempt, elapsed);
        if (delay === null) {
          await this.send({ kind: "ReconnectTimeout" });
          return;
        }
        if (delay > 0) {
          await new Promise((r) => window.setTimeout(r, delay));
        }
        this.guard(run);
        if (this.state !== "Reconnecting") return;
        const left = Math.max(0, Math.round((this.info.reconnect_total_ms - (performance.now() - t0)) / 1000));
        this.ui.setBanner(`Connection lost. Reconnecting (attempt ${attempt + 1}, ${left} s left)...`);
        try {
          // M3-01: reconnect with the stored session_token only; never replay the pairing code.
          const est = await this.establish(
            run,
            this.target.addr,
            codeForAttempt(true, this.target.code),
            true,
          );
          this.guard(run);
          await this.enterConnected(est, true);
          return;
        } catch (e) {
          if (e instanceof Cancelled || run !== this.run) return;
          const ce = e instanceof ConnError ? e : new ConnError("internal", String(e), true);
          this.ui.log(`reconnect attempt ${attempt + 1} failed: ${ce.code}: ${ce.message}`);
          if (!ce.retryable) {
            await this.send({ kind: "Fail", code: ce.code, message: ce.message });
            return;
          }
          attempt++;
        }
      }
    } catch (e) {
      if (!(e instanceof Cancelled)) this.ui.log(`reconnect loop error: ${String(e)}`);
    }
  }

  // ------------------------------------------------------------------ control channel

  private nextSeq() {
    return ++this.controlSeq;
  }

  sendControl(msg: Record<string, unknown>) {
    const dc = this.conn?.control;
    if (!dc || dc.readyState !== "open") return;
    dc.send(JSON.stringify({ ...msg, seq: this.nextSeq() }));
  }

  private sendPing() {
    const dc = this.conn?.control;
    if (!dc || dc.readyState !== "open") return;
    const seq = this.nextSeq();
    this.pings.set(seq, performance.now());
    if (this.pings.size > 20) this.pings.delete(this.pings.keys().next().value as number);
    dc.send(JSON.stringify({ t: "ping", seq, sent_ts: Date.now() }));
  }

  private onControl(est: Established, data: unknown) {
    if (typeof data !== "string") return;
    let m: Record<string, unknown>;
    try {
      m = JSON.parse(data) as Record<string, unknown>;
    } catch {
      return;
    }
    switch (m.t) {
      case "pong": {
        const t0 = this.pings.get(m.reply_to as number);
        if (t0 !== undefined) {
          this.pings.delete(m.reply_to as number);
          const rtt = performance.now() - t0;
          this.rttSamples.push(rtt);
          if (this.rttSamples.length > 5) this.rttSamples.shift();
          const avg = this.rttSamples.reduce((a, b) => a + b, 0) / this.rttSamples.length;
          this.ui.setLatency(avg);
        }
        break;
      }
      case "ping":
        est.control?.send(
          JSON.stringify({ t: "pong", seq: this.nextSeq(), reply_to: m.seq, sent_ts: m.sent_ts }),
        );
        break;
      case "display_config":
        this.ui.setDisplayConfig(
          `${m.width}x${m.height}@${m.fps} ${m.codec}${m.bitrate_kbps ? ` ${Math.round(Number(m.bitrate_kbps) / 1000)} Mbps` : ""}`,
        );
        break;
      case "input_echo":
        this.ui.onEcho(`Host got ${String(m.event)} ${JSON.stringify(m.detail)}`);
        break;
      default:
        this.ui.log(`control: ${String(m.t)}`);
    }
  }

  // ------------------------------------------------------------------ input / clipboard out

  sendInputBytes(bytes: Uint8Array | ArrayBuffer) {
    const dc = this.conn?.input;
    if (!dc || dc.readyState !== "open") return;
    if (bytes instanceof Uint8Array) {
      dc.send(bytes as Uint8Array<ArrayBuffer>);
    } else {
      dc.send(bytes);
    }
  }

  private sendClipboard(msgs: string[]) {
    const dc = this.conn?.clipboard;
    if (!dc || dc.readyState !== "open") return;
    for (const m of msgs) dc.send(m);
  }
}
