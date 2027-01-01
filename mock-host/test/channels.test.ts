import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Clipboard } from "../src/channels.js";
import { decodeInput, InputState } from "../src/input.js";

const packet = (hex: string) => Buffer.from(hex.replaceAll(" ", ""), "hex");

test("little-endian key header, modifiers and all physical key fields", () => {
  assert.deepEqual(decodeInput(packet("01 01 0300 78563412 02 1f e300 5b00 5b00 ffff")), {
    version: 1, type: 1, flags: 3, seq: 0x12345678, event: "key",
    detail: { action: "repeat", modifiers: 31, hid_usage: 0xe3, win_vk: 91, win_scancode: 91, mac_keycode: 65535 },
  });
});

test("absolute and signed relative motion, buttons, and scroll without double inversion", () => {
  const detail = (hex: string) => decodeInput(packet(hex)).detail;
  assert.deepEqual(detail("0102 0000 01000000 00 00 1100 0000803e 0000403f"),
    { mode: 0, buttons: 17, x: 0.25, y: 0.75 });
  assert.deepEqual(detail("0102 0000 02000000 01 00 0200 feffffff 00010000"),
    { mode: 1, buttons: 2, dx: -2, dy: 256 });
  assert.deepEqual(detail("0103 0000 03000000 04 01 02 00 0000803f 0000003f"),
    { button: 4, action: "up", clicks: 2, x: 1, y: 0.5 });
  assert.deepEqual(detail("0104 0000 04000000 01 01 0000 000080bf 00002040"),
    { unit: 1, flags: 1, dx: -1, dy: 2.5 });
});

test("invalid input is rejected and stale events are discarded across uint32 wrap", () => {
  for (const hex of ["01", "0202 0000 00000000 00000000 00000000 00000000",
    "0102 0000 00000000 00000000 0000807f 00000000", "0103 0000 00000000 000000ff 00000000 00000000"]) {
    assert.throws(() => decodeInput(packet(hex)));
  }
  const state = new InputState();
  const move = (seq: string) => state.accept(packet("0102 0000 " + seq + " 00000000 00000000 00000000"));
  assert.ok(move("ffffffff"));
  assert.ok(move("00000000"));
  assert.equal(move("ffffffff"), undefined);
  assert.equal(move("00000000"), undefined);
  assert.ok(state.accept(packet("0101 0000 09000000 0100 0400 4100 1e00 ffff")));
  assert.equal(state.accept(packet("0101 0000 08000000 0000 0400 4100 1e00 ffff")), undefined);
});

test("clipboard validates complete hashes before echo, suppresses loops and permits A-B-A", () => {
  const clips = new Clipboard();
  const data = "你好".repeat(12000);
  const hash = createHash("sha256").update(data).digest("hex");
  const parts = [data.slice(0, 12000), data.slice(12000)].map((data, chunk_index) => ({
    t: "clipboard" as const, origin: "client" as const, seq: chunk_index + 1, hash,
    mime: "text/plain" as const, encoding: "utf8" as const, chunk_index, chunk_count: 2, data,
  }));
  assert.deepEqual(clips.receive(parts[1]), []);
  assert.deepEqual(clips.receive(parts[0]), []);
  assert.deepEqual(clips.receive({ ...parts[1], data: "corrupt" }), []);
  assert.deepEqual(clips.receive(parts[0]), []);
  const echoes = parts.map(part => ({ ...part, origin: "host" }));
  assert.deepEqual(clips.receive(parts[1]), echoes);
  for (const part of parts) assert.deepEqual(clips.receive(part), []);

  const png = Buffer.from("89504e470d0a1a0a", "hex");
  const image = { ...parts[0], mime: "image/png" as const, encoding: "base64" as const,
    hash: createHash("sha256").update(png).digest("hex") };
  const a = { ...image, data: png.toString("base64").slice(0, 5) };
  const b = { ...image, chunk_index: 1, data: png.toString("base64").slice(5) };
  assert.deepEqual(clips.receive(a), []);
  assert.deepEqual(clips.receive(b), [a, b].map(part => ({ ...part, origin: "host" })));
  assert.deepEqual(clips.receive(a), []);
  assert.deepEqual(clips.receive(b), []);
  assert.deepEqual(clips.receive({ ...parts[0], origin: "host" }), []);
  assert.deepEqual(clips.receive(parts[0]), []);
  assert.deepEqual(clips.receive(parts[1]), echoes);
  const padded = [{ ...a, data: png.subarray(0, 4).toString("base64") },
    { ...b, data: png.subarray(4).toString("base64") }];
  assert.deepEqual(clips.receive(padded[0]), []);
  assert.deepEqual(clips.receive(padded[1]), padded.map(part => ({ ...part, origin: "host" })));
});
