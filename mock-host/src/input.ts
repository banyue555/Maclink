function coordinate(buf: Buffer, offset: number) {
  const value = buf.readFloatLE(offset);
  if (!(value >= 0 && value <= 1)) throw new Error("Invalid absolute coordinate");
  return value;
}

const actions = ["down", "up", "repeat"] as const;

export function decodeInput(buf: Buffer) {
  const type = buf[1];
  if (buf[0] !== 1 || buf.length !== (type === 1 ? 18 : 20)) {
    throw new Error("Invalid input header or length");
  }
  const header = { version: buf[0], type, flags: buf.readUInt16LE(2), seq: buf.readUInt32LE(4) };
  if (header.flags & (type === 1 ? ~3 : ~0)) throw new Error("Invalid input flags");
  switch (type) {
    case 1:
      if (buf[8] > 2 || buf[9] > 31) break;
      return { ...header, event: "key" as const, detail: {
        action: actions[buf[8]], modifiers: buf[9], hid_usage: buf.readUInt16LE(10),
        win_vk: buf.readUInt16LE(12), win_scancode: buf.readUInt16LE(14), mac_keycode: buf.readUInt16LE(16),
      }};
    case 2: {
      const mode = buf[8], buttons = buf.readUInt16LE(10);
      if (mode > 1 || buf[9] || buttons > 31) break;
      const position = mode === 0
        ? { x: coordinate(buf, 12), y: coordinate(buf, 16) }
        : { dx: buf.readInt32LE(12), dy: buf.readInt32LE(16) };
      return { ...header, event: "mouse_move" as const, detail: { mode, buttons, ...position } };
    }
    case 3:
      if (buf[8] > 4 || buf[9] > 1 || buf[11]) break;
      return { ...header, event: "mouse_button" as const, detail: {
        button: buf[8], action: actions[buf[9]], clicks: buf[10], x: coordinate(buf, 12), y: coordinate(buf, 16),
      }};
    case 4: {
      const dx = buf.readFloatLE(12), dy = buf.readFloatLE(16);
      if (buf[8] > 1 || buf[9] > 1 || buf.readUInt16LE(10) || !Number.isFinite(dx + dy)) break;
      return { ...header, event: "scroll" as const, detail: { unit: buf[8], flags: buf[9], dx, dy } };
    }
  }
  throw new Error("Invalid input event");
}

// Keep separate serial numbers so a newer move never hides a key release.
// No OS keys are injected. Discard all per-peer state on disconnect.
export class InputState {
  private latest = new Map<string, number>();

  accept(buf: Buffer) {
    const input = decodeInput(buf);
    if (input.event === "scroll") return input;
    const id = input.event === "key" ? "key:" + input.detail.hid_usage
      : input.event === "mouse_button" ? "button:" + input.detail.button : "move";
    const previous = this.latest.get(id);
    if (previous !== undefined && ((input.seq - previous) | 0) <= 0) return;
    this.latest.set(id, input.seq);
    return input;
  }
}
