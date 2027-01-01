import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { createServer } from "node:http";
import { once } from "node:events";
import { resolve } from "node:path";
import test from "node:test";
import { chromium } from "playwright-core";
import { startHost, path } from "../src/server.js";

test("Chromium decodes changing 2560x1600 video and uses all three channels", { timeout: 30_000 }, async t => {
  const logs: string[] = [];
  const host = await startHost({ hostId: randomUUID(), port: 0, code: "004321", mdns: false,
    log: line => logs.push(line) });
  t.after(() => host.close());
  const tmp = resolve("dist", "browser-tmp");
  mkdirSync(tmp, { recursive: true });
  process.env.TEMP = process.env.TMP = process.env.TMPDIR = tmp;
  const browser = await chromium.launch({ channel: process.env.MACLINK_BROWSER ?? "msedge", headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const fixture = createServer((_, response) => {
    response.writeHead(200, { "Content-Type": "text/html" });
    response.end("<video muted autoplay></video>");
  }).listen(0, "127.0.0.1");
  t.after(() => { fixture.close(); });
  await once(fixture, "listening");
  const address = fixture.address();
  assert.ok(address && typeof address === "object");
  await page.goto("http://127.0.0.1:" + address.port);
  page.on("pageerror", err => t.diagnostic(err.message));

  const clips = [
    { mime: "text/plain", encoding: "utf8", data: "MacLink 你好 🖥" },
    { mime: "image/png", encoding: "base64", data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=" },
  ].map((clip, i) => ({
    t: "clipboard", origin: "client", seq: i + 1, ...clip, chunk_index: 0, chunk_count: 1,
    hash: createHash("sha256").update(Buffer.from(clip.data, clip.encoding as BufferEncoding)).digest("hex"),
  }));
  const result = await page.evaluate(async ({ url, clips }) => {
    const video = document.querySelector("video")!;
    const pc = new RTCPeerConnection({ iceServers: [] });
    const socket = new WebSocket(url);
    const client = { client_id: crypto.randomUUID(), client_name: "test" };
    const channels: Record<string, RTCDataChannel> = {};
    const replies: Record<string, any[]> = { control: [], clipboard: [] };
    let error = "", fingerprint = "";
    socket.onerror = () => { error = "WebSocket failed"; };
    const send = (type: string, payload: object) =>
      socket.send(JSON.stringify({ v: 1, id: crypto.randomUUID(), ts: Date.now(), type, payload }));
    const waitUntil = async (check: () => boolean, label: string) => {
      const until = Date.now() + 12000;
      while (!check()) {
        if (error) throw new Error(error);
        if (Date.now() > until) throw new Error(label + " timed out, state " + pc.connectionState);
        await new Promise(resolve => setTimeout(resolve, 30));
      }
    };
    pc.ontrack = e => { video.srcObject = new MediaStream([e.track]); };
    pc.ondatachannel = ({ channel }) => {
      channels[channel.label] = channel;
      channel.onmessage = e => replies[channel.label].push(JSON.parse(e.data));
    };
    pc.onicecandidate = ({ candidate: c }) => send("ice_candidate", {
      candidate: c?.candidate ?? "", sdpMid: c?.sdpMid ?? "0", sdpMLineIndex: c?.sdpMLineIndex ?? 0,
    });
    socket.onopen = () => send("hello", { role: "client", proto: 1, ...client,
      app_version: "0.1.0", session_token: null, display: { width: 2560, height: 1600, scale: 1, refresh_hz: 60 } });
    socket.onmessage = async e => {
      const { type, payload: p } = JSON.parse(e.data);
      try {
        switch (type) {
          case "hello": send("pair_request", { ...client, code: "004321" }); break;
          case "pair_ack": fingerprint = p.dtls_fingerprint; break;
          case "sdp_offer":
            if (!fingerprint || !p.sdp.includes("a=fingerprint:" + fingerprint)) throw new Error("fingerprint mismatch");
            await pc.setRemoteDescription(p);
            await pc.setLocalDescription(await pc.createAnswer());
            send("sdp_answer", pc.localDescription!);
            break;
          case "ice_candidate": await pc.addIceCandidate(p); break;
          case "heartbeat":
            if (p.reply_to === null) send("heartbeat", { seq: p.seq, reply_to: p.seq });
            break;
          case "error": error = p.code; break;
        }
      } catch (err) {
        error = String(err);
      }
    };
    await waitUntil(() => ["input", "control", "clipboard"].every(k => channels[k]?.readyState === "open"), "channels");
    const { input, control, clipboard } = channels;
    control.send(JSON.stringify({ t: "display_caps", seq: 1, width: 2560, height: 1600,
      scale: 1, refresh_hz: 60, codecs: ["H264"] }));
    control.send(JSON.stringify({ t: "ping", seq: 2, sent_ts: 123456789 }));
    control.send(JSON.stringify({ t: "request_idr", seq: 3 }));
    await waitUntil(() => replies.control.length >= 2, "control");
    for (const type of [1, 2, 3, 4]) {
      const bytes = new Uint8Array(type === 1 ? 18 : 20);
      bytes.set([1, type, 0, 0, type]);
      if (type === 1) bytes.set([0, 1, 4, 0, 65, 0, 30, 0, 255, 255], 8);
      if (type === 3) bytes[10] = 1;
      input.send(bytes);
    }
    for (const clip of clips) {
      clipboard.send(JSON.stringify(clip));
      clipboard.send(JSON.stringify(clip));
    }
    await waitUntil(() => replies.control.length >= 6 && replies.clipboard.length >= 2, "channel replies");
    await waitUntil(() => video.videoWidth > 0 && video.currentTime > 0, "video");
    // Sample just the counter on the static bars. Require a substantial pixel
    // change so that decoding noise alone cannot pass the test.
    const canvas = document.createElement("canvas");
    canvas.width = 240;
    canvas.height = 80;
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    const sample = () => {
      ctx.drawImage(video, 1280, 720, 480, 160, 0, 0, 240, 80);
      return ctx.getImageData(0, 0, 240, 80).data;
    };
    const before = sample();
    await waitUntil(() => sample().filter((v, i) => Math.abs(v - before[i]) > 100).length > 500, "frame counter");
    const result = {
      dimensions: [video.videoWidth, video.videoHeight], replies,
      reliability: [input, control, clipboard].map(c => [c.ordered, c.maxRetransmits, c.maxPacketLifeTime]),
    };
    pc.close();
    socket.close();
    return result;
  }, { url: "ws://127.0.0.1:" + host.port + path, clips });

  assert.deepEqual(result.dimensions, [2560, 1600]);
  assert.deepEqual(result.reliability, [[false, 0, null], [true, null, null], [true, null, null]]);
  const { control, clipboard } = result.replies;
  assert.deepEqual(control.find(m => m.t === "display_config"), {
    t: "display_config", seq: 1, width: 2560, height: 1600, fps: 60, codec: "H264", bitrate_kbps: 25000,
  });
  assert.deepEqual(control.find(m => m.t === "pong"), { t: "pong", seq: 2, reply_to: 2, sent_ts: 123456789 });
  assert.ok(logs.includes("request_idr"));
  const echoes = control.filter(m => m.t === "input_echo");
  assert.deepEqual(echoes.map(m => m.event).sort(), ["key", "mouse_button", "mouse_move", "scroll"]);
  for (const echo of echoes) {
    assert.ok(logs.some(line => line.includes('"event":"' + echo.event + '"')));
  }
  assert.equal(echoes.find(m => m.event === "key").detail.hid_usage, 4);
  assert.deepEqual(clipboard, clips.map(c => ({ ...c, origin: "host" })));
});
