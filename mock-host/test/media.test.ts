import assert from "node:assert/strict";
import test from "node:test";
import { MediaStreamTrack, type RtpPacket } from "werift";
import { startVideo, VideoSender } from "../src/video.js";

test("Annex B pipe boundaries, FU-A fragmentation, marker and 90 kHz timing on a track", () => {
  const track = new MediaStreamTrack({ kind: "video" });
  const packets: RtpPacket[] = [];
  track.onReceiveRtp.subscribe(packet => packets.push(packet));
  const sender = new VideoSender(track, 60);
  const aud = Buffer.from("000000010910", "hex");
  const slice = Buffer.alloc(3100, 0xab);
  const first = Buffer.concat([aud, Buffer.from("00000165", "hex"), slice]);
  sender.write(Buffer.concat([first, aud.subarray(0, 3)]));
  assert.equal(packets.length, 0);
  sender.write(Buffer.concat([aud.subarray(3), Buffer.from("00000141aa", "hex"), aud]));
  assert.deepEqual(packets.map(p => p.payload[0] & 31), [9, 28, 28, 28, 9, 1]);
  assert.deepEqual(packets.map(p => p.header.marker), [false, false, false, true, false, true]);
  assert.ok(packets.every(p => p.payload.length <= 1200 && p.header.payloadType === 96));
  const fragments = packets.slice(1, 4);
  assert.deepEqual(fragments.map(p => p.payload[1]), [0x85, 5, 0x45]);
  assert.deepEqual(Buffer.concat(fragments.map(p => p.payload.subarray(2))), slice);
  for (const [i, p] of packets.entries()) {
    assert.equal((p.header.sequenceNumber - packets[0].header.sequenceNumber) & 0xffff, i);
    assert.equal((p.header.timestamp - packets[0].header.timestamp) >>> 0, i < 4 ? 0 : 1500);
  }
  track.stop();
});

test("bundled encoder emits SPS, PPS, IDR and subsequent frames at configured RTP rate", { timeout: 8000 }, async t => {
  const track = new MediaStreamTrack({ kind: "video" });
  const timestamps: number[] = [];
  const types = new Set<number>();
  await new Promise<void>((resolve, reject) => {
    track.onReceiveRtp.subscribe(({ header, payload }) => {
      const type = payload[0] & 31;
      types.add(type === 28 ? payload[1] & 31 : type);
      if (header.marker) timestamps.push(header.timestamp);
      if (timestamps.length === 3) resolve();
    });
    const stop = startVideo(track, 30, reject);
    t.after(() => { stop(); track.stop(); });
  });
  assert.ok([7, 8, 5, 1].every(type => types.has(type)));
  assert.equal((timestamps[2] - timestamps[0]) >>> 0, 6000);
});
