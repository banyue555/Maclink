import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import dgram from "node:dgram";
import { once, on } from "node:events";
import test, { type TestContext } from "node:test";
import WebSocket from "ws";
import { defaultPort, startHost } from "../src/server.js";
import { records } from "../src/discovery.js";

const client = { client_id: randomUUID(), client_name: "AuroraX" };
const hello = { role: "client", proto: 1, ...client, app_version: "0.1.0", session_token: null,
  display: { width: 2560, height: 1600, scale: 1, refresh_hz: 60 } };
const hostId = randomUUID();
const code = "000123";

async function fixture(t: TestContext, fixed = true) {
  const logs: string[] = [];
  const host = await startHost({ port: 0, hostId, code: fixed ? code : undefined, mdns: false,
    log: line => logs.push(line) });
  t.after(() => host.close());
  const url = "ws://127.0.0.1:" + host.port + "/maclink/v1/signal";
  async function connect() {
    const ws = new WebSocket(url);
    const messages = on(ws, "message", { close: ["close"], signal: AbortSignal.timeout(12000) });
    const closed = once(ws, "close");
    await once(ws, "open");
    return {
      closed,
      send(type: string, payload: object, v = 1) {
        ws.send(JSON.stringify({ v, type, id: randomUUID(), ts: Date.now(), payload }));
      },
      async read(type?: string) {
        const result = await messages.next();
        assert.ok(!result.done, "socket closed while expecting " + type);
        const msg = JSON.parse(result.value[0].toString());
        assert.deepEqual(Object.keys(msg).sort(), ["id", "payload", "ts", "type", "v"]);
        assert.equal(msg.v, 1);
        if (!type) return msg;
        assert.equal(msg.type, type);
        assert.match(msg.id, /^[\da-f-]{36}$/);
        assert.ok(Number.isSafeInteger(msg.ts));
        return msg.payload;
      },
      async close() { ws.close(); await closed; },
    };
  }
  return { host, logs, connect, url };
}

test("default listener, random code, exact path and DNS-SD records", async t => {
  assert.equal(defaultPort, 47820);
  const { host, logs, url } = await fixture(t, false);
  assert.equal(logs[0], "Listening on ws://0.0.0.0:" + host.port + "/maclink/v1/signal");
  assert.ok(logs.some(line => /^Pairing code: \d{6}$/.test(line)));
  const bad = new WebSocket(url + "/wrong");
  await assert.rejects(once(bad, "open"), /400/);
  const [ptr, srv, txt] = records("Mock", hostId, "sha-256 AA:BB", host.port);
  assert.equal(ptr.name, "_maclink._tcp.local");
  assert.equal(ptr.data, "Mock._maclink._tcp.local");
  assert.ok(srv.type === "SRV" && srv.data.port === host.port);
  assert.deepEqual(txt.data, ["proto=1", "name=Mock", "id=" + hostId, "fp=sha-256 AA:BB", "pair=required"]);
});

test("mDNS socket failure leaves manual WebSocket pairing available", async t => {
  const logs: string[] = [];
  const socket = t.mock.method(dgram, "createSocket", () => { throw new Error("multicast disabled"); });
  const host = await startHost({ hostId, port: 0, log: line => logs.push(line) });
  socket.mock.restore();
  t.after(() => host.close());
  assert.ok(logs.some(line => line.includes("mDNS unavailable")));
  const ws = new WebSocket("ws://127.0.0.1:" + host.port + "/maclink/v1/signal");
  await once(ws, "open");
  ws.send(JSON.stringify({ v: 1, id: randomUUID(), ts: Date.now(), type: "hello", payload: hello }));
  const [response] = await once(ws, "message");
  assert.equal(JSON.parse(response.toString()).payload.paired, false);
  ws.close();
});

test("bad code, pairing, pinned H264 offer, host ICE, disconnect and token resume", async t => {
  const { host, logs, connect } = await fixture(t);
  assert.ok(logs.includes("TEST pairing code: " + code));
  const c = await connect();
  c.send("hello", hello);
  const welcome = await c.read("hello");
  assert.deepEqual(welcome, { role: "host", proto: 1, host_id: hostId, host_name: welcome.host_name,
    app_version: "0.1.0", paired: false, codecs: ["H264"] });
  c.send("pair_request", { ...client, code: "678912" });
  assert.deepEqual(await c.read("pair_ack"), { ok: false, reason: "bad_code" });
  c.send("pair_request", { ...client, code });
  const ack = await c.read("pair_ack");
  assert.equal(ack.ok, true);
  assert.equal(ack.host_id, hostId);
  assert.equal(ack.expires_at, 0);
  assert.ok(Buffer.from(ack.session_token, "base64url").length >= 16);
  assert.match(ack.dtls_fingerprint, /^sha-256 (?:[A-F0-9]{2}:){31}[A-F0-9]{2}$/);
  const { type, sdp } = await c.read("sdp_offer");
  assert.equal(type, "offer");
  assert.equal(sdp.match(/^m=video/gm).length, 1);
  assert.match(sdp, /a=sendonly/);
  assert.match(sdp, /a=rtpmap:96 H264\/90000/);
  assert.match(sdp, /packetization-mode=1/);
  assert.match(sdp, /m=application .*webrtc-datachannel/);
  assert.deepEqual(sdp.match(/^a=fingerprint:.*$/gm), Array(2).fill("a=fingerprint:" + ack.dtls_fingerprint));
  let count = 0;
  for (;;) {
    const ice = await c.read("ice_candidate");
    assert.deepEqual(Object.keys(ice).sort(), ["candidate", "sdpMLineIndex", "sdpMid"]);
    if (!ice.candidate) break;
    assert.match(ice.candidate, /^candidate:.* typ host\b/);
    count++;
  }
  assert.ok(count > 0);
  host.disconnect();
  await c.closed;
  const resumed = await connect();
  resumed.send("hello", { ...hello, session_token: ack.session_token });
  assert.equal((await resumed.read("hello")).paired, true);
  assert.ok((await resumed.read("sdp_offer")).sdp.includes(ack.dtls_fingerprint));
  assert.ok(!logs.join("").includes(ack.session_token) && !logs.join("").includes("678912"));
  await resumed.close();
  const other = await connect();
  other.send("hello", { ...hello, client_id: randomUUID(), session_token: ack.session_token });
  assert.equal((await other.read("hello")).paired, false);
});

test("reject unsupported envelope and hello versions, unauthorized SDP and second client", async t => {
  const { connect } = await fixture(t);
  for (const [v, proto] of [[2, 1], [1, 2]]) {
    const c = await connect();
    c.send("hello", { ...hello, proto }, v);
    const error = await c.read("error");
    assert.equal(error.code, "unsupported_version");
    assert.equal(error.fatal, true);
    await c.closed;
  }
  const active = await connect();
  const second = await connect();
  assert.equal((await second.read("error")).code, "busy");
  await second.closed;
  active.send("unknown", {});
  const unknown = await active.read("error");
  assert.equal(unknown.code, "unknown_type");
  assert.equal(unknown.fatal, false);
  active.send("sdp_answer", { type: "answer", sdp: "v=0" });
  assert.equal((await active.read("error")).code, "unauthorized");
  await active.closed;
});

test("five failures lock the source across connections for 60 seconds", async t => {
  const { connect } = await fixture(t);
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const c = await connect();
  c.send("hello", hello);
  await c.read("hello");
  for (let i = 1; i <= 5; i++) {
    c.send("pair_request", { ...client, code: "999999" });
    assert.deepEqual(await c.read("pair_ack"), { ok: false, reason: i === 5 ? "locked" : "bad_code" });
  }
  assert.equal((await c.read("error")).code, "pair_locked");
  await c.close();
  const retry = await connect();
  retry.send("hello", hello);
  await retry.read("hello");
  t.mock.timers.tick(59999);
  retry.send("pair_request", { ...client, code });
  assert.equal((await retry.read("pair_ack")).reason, "locked");
  assert.equal((await retry.read("error")).code, "pair_locked");
  t.mock.timers.tick(1);
  retry.send("pair_request", { ...client, code });
  assert.equal((await retry.read("pair_ack")).ok, true);
  await retry.close();
});

test("heartbeat reply, host probes and fatal timeout after silence", { timeout: 10000 }, async t => {
  const { connect } = await fixture(t);
  const c = await connect();
  c.send("heartbeat", { seq: 9, reply_to: null });
  assert.deepEqual(await c.read("heartbeat"), { seq: 9, reply_to: 9 });
  assert.deepEqual(await c.read("heartbeat"), { seq: 1, reply_to: null });
  assert.deepEqual(await c.read("heartbeat"), { seq: 2, reply_to: null });
  // A third probe and the idle timer can both be due at the six-second mark.
  let final = await c.read();
  if (final.type === "heartbeat") final = await c.read();
  assert.equal(final.type, "error");
  assert.equal(final.payload.code, "timeout");
  assert.equal(final.payload.fatal, true);
  await c.closed;
});

test("M3-01 transient drop resumes with session_token and no pairing code", async t => {
  const { host, logs, connect } = await fixture(t);
  const c = await connect();
  c.send("hello", hello);
  assert.equal((await c.read("hello")).paired, false);
  c.send("pair_request", { ...client, code });
  const ack = await c.read("pair_ack");
  assert.equal(ack.ok, true);
  await c.read("sdp_offer");
  // Brief drop while the Host process stays alive.
  host.disconnect();
  await c.closed;

  const resumed = await connect();
  resumed.send("hello", { ...hello, session_token: ack.session_token });
  assert.equal((await resumed.read("hello")).paired, true);
  assert.equal((await resumed.read("sdp_offer")).type, "offer");
  assert.ok(logs.includes("Session resumed with session_token"));
  assert.ok(!logs.join("").includes(ack.session_token));
  await resumed.close();
});

test("M3-01 Host restart rejects the old session_token and requires pairing again", async t => {
  const logs: string[] = [];
  const first = await startHost({ port: 0, hostId, code, mdns: false, log: line => logs.push(line) });
  const port = first.port;
  const url = "ws://127.0.0.1:" + port + "/maclink/v1/signal";
  async function helloOn(token: string | null) {
    const ws = new WebSocket(url);
    await once(ws, "open");
    const reply = once(ws, "message");
    ws.send(JSON.stringify({ v: 1, type: "hello", id: randomUUID(), ts: Date.now(),
      payload: { ...hello, session_token: token } }));
    const [data] = await reply;
    return { ws, payload: JSON.parse(data.toString()).payload };
  }
  const paired = await helloOn(null);
  paired.ws.send(JSON.stringify({ v: 1, type: "pair_request", id: randomUUID(), ts: Date.now(),
    payload: { ...client, code } }));
  const [ackRaw] = await once(paired.ws, "message");
  const ack = JSON.parse(ackRaw.toString()).payload;
  assert.equal(ack.ok, true);
  paired.ws.close();
  await first.close();

  // Same host_id and, as Mock Host allows, the same fixed test code: the old token must still be refused.
  const second = await startHost({ port, hostId, code, mdns: false, log: line => logs.push(line) });
  t.after(() => second.close());
  const stale = await helloOn(ack.session_token);
  assert.equal(stale.payload.paired, false);
  assert.ok(logs.some(line => line.startsWith("Session token rejected")));
  // Re-pairing with the current code issues a new token.
  const ackReply = once(stale.ws, "message");
  stale.ws.send(JSON.stringify({ v: 1, type: "pair_request", id: randomUUID(), ts: Date.now(),
    payload: { ...client, code } }));
  const fresh = JSON.parse((await ackReply)[0].toString()).payload;
  assert.equal(fresh.ok, true);
  assert.notEqual(fresh.session_token, ack.session_token);
  stale.ws.close();
  await once(stale.ws, "close");

  const again = await helloOn(fresh.session_token);
  assert.equal(again.payload.paired, true);
  again.ws.close();
  assert.ok(!logs.join("").includes(ack.session_token));
});

test("M3-01 unknown or expired session_token is rejected", async t => {
  const logs: string[] = [];
  const host = await startHost({ port: 0, hostId, code, mdns: false, sessionTtlMs: 300,
    log: line => logs.push(line) });
  t.after(() => host.close());
  const url = "ws://127.0.0.1:" + host.port + "/maclink/v1/signal";
  async function open() {
    const ws = new WebSocket(url);
    await once(ws, "open");
    return ws;
  }
  async function helloReply(ws: WebSocket, token: string | null) {
    const reply = once(ws, "message");
    ws.send(JSON.stringify({ v: 1, type: "hello", id: randomUUID(), ts: Date.now(),
      payload: { ...hello, session_token: token } }));
    return JSON.parse((await reply)[0].toString()).payload;
  }
  const c = await open();
  assert.equal((await helloReply(c, null)).paired, false);
  c.send(JSON.stringify({ v: 1, type: "pair_request", id: randomUUID(), ts: Date.now(),
    payload: { ...client, code } }));
  const ack = JSON.parse((await once(c, "message"))[0].toString()).payload;
  assert.equal(ack.ok, true);
  c.close();
  await once(c, "close");

  const unknown = await open();
  assert.equal((await helloReply(unknown, "not-a-real-session-token")).paired, false);
  unknown.close();
  await once(unknown, "close");

  await new Promise(resolve => setTimeout(resolve, 400));
  const expired = await open();
  assert.equal((await helloReply(expired, ack.session_token)).paired, false);
  expired.close();
  assert.equal(logs.filter(line => line.startsWith("Session token rejected")).length, 2);
});
