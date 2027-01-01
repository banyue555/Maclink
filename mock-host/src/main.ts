import { randomUUID } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { defaultPort, startHost } from "./server.js";

function hostId() {
  const file = new URL("../../.host-id.local", import.meta.url);
  try {
    writeFileSync(file, randomUUID(), { flag: "wx" });
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code !== "EEXIST") throw err;
  }
  return readFileSync(file, "utf8").trim();
}

const { values } = parseArgs({ options: {
  port: { type: "string" }, code: { type: "string" }, fps: { type: "string" },
  "no-mdns": { type: "boolean" },
}});
const port = Number(values.port ?? process.env.MACLINK_PORT ?? defaultPort);
const code = values.code ?? process.env.MACLINK_PAIR_CODE;
const fps = Number(values.fps ?? process.env.MACLINK_FPS ?? 60);
if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Expected port 1-65535");
if (code !== undefined && !/^\d{6}$/.test(code)) throw new Error("Expected six digits for test code");
if (!Number.isInteger(fps) || fps < 1 || fps > 120) throw new Error("Expected fps 1-120");

const host = await startHost({ port, code, fps, hostId: hostId(), mdns: !values["no-mdns"] });
if (process.stdin.isTTY) {
  console.log("Press Enter to disconnect the client. Ctrl+C stops the host.");
  process.stdin.on("data", () => host.disconnect());
}
process.once("SIGINT", () => {
  process.stdin.pause();
  void host.close();
});
