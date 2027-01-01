import { spawn } from "node:child_process";
import { randomInt } from "node:crypto";
import ffmpeg from "@ffmpeg-installer/ffmpeg";
import { H264Packetizer, type MediaStreamTrack } from "werift";

export const display = { width: 2560, height: 1600, codec: "H264", bitrate_kbps: 25000 };
export const payloadType = 96;

// x264 emits one four-byte Annex B start code + AUD per access unit. A pipe
// read can split even that prefix, or contain several complete frames.
const delimiter = Buffer.from([0, 0, 0, 1, 9]);

export class VideoSender {
  private pending: Buffer = Buffer.alloc(0);
  private frame = 0;
  private readonly start = randomInt(2 ** 32);
  private readonly packetizer = new H264Packetizer({ payloadType, inputFormat: "annexb" });

  constructor(private track: MediaStreamTrack, private fps: number) {}

  write(chunk: Buffer) {
    this.pending = Buffer.concat([this.pending, chunk]);
    let end: number;
    while ((end = this.pending.indexOf(delimiter, delimiter.length)) !== -1) {
      const frame = this.pending.subarray(0, end);
      this.pending = this.pending.subarray(end);
      const timestamp = (this.start + Math.round(this.frame++ * 90000 / this.fps)) >>> 0;
      for (const packet of this.packetizer.packetize(frame, timestamp)) {
        this.track.writeRtp(packet);
      }
    }
    if (this.pending.length > 8 * 1024 * 1024) throw new Error("Missing H.264 frame boundary");
  }
}

export function startVideo(track: MediaStreamTrack, fps: number, fail: (err: Error) => void) {
  const sender = new VideoSender(track, fps);
  const font = process.platform === "win32"
    ? "fontfile='" + (process.env.WINDIR ?? "C:/Windows").replaceAll("\\", "/").replace(":", "\\:") + "/Fonts/consola.ttf'"
    : "font=monospace";
  const source = "smptebars=size=" + display.width + "x" + display.height + ":rate=" + fps
    + ",drawtext=" + font + ":text='FRAME  %{n}':fontsize=144:fontcolor=white"
    + ":box=1:boxcolor=black:boxborderw=32:x=(w-tw)/2:y=(h-th)/2";
  const encoder = spawn(ffmpeg.path, [
    "-nostdin", "-loglevel", "error", "-re", "-f", "lavfi", "-i", source,
    "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast", "-tune", "zerolatency",
    "-profile:v", "baseline", "-level:v", "5.2", "-b:v", display.bitrate_kbps + "k",
    "-g", String(fps), "-x264-params", "aud=1:repeat-headers=1",
    "-f", "h264", "pipe:1",
  ], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });

  let stopped = false;
  const stop = () => {
    stopped = true;
    encoder.kill();
  };
  let errors = "";
  encoder.stderr.on("data", chunk => { errors = (errors + chunk).slice(-1024); });
  encoder.once("error", fail);
  encoder.once("close", code => {
    if (!stopped) fail(new Error("Encoder exited (" + code + ") " + errors));
  });
  encoder.stdout.on("data", chunk => {
    if (stopped) return;
    try {
      sender.write(chunk);
    } catch (err) {
      stop();
      fail(err as Error);
    }
  });
  return stop;
}
