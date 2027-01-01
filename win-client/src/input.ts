// Mouse / wheel capture on the video element -> binary `input` packets (encoded in Rust,
// docs/protocol.md section 9). Keyboard events come from the Rust low-level hook
// (`input-packet` events) because the hook swallows them before the WebView sees them.
import { api } from "./bridge";
import type { Session } from "./session";

/** DOM MouseEvent.button (0 left, 1 middle, 2 right, 3 back, 4 forward) -> protocol button id. */
const BUTTON_MAP = [0, 2, 1, 3, 4];

export class InputCapture {
  private chain: Promise<void> = Promise.resolve();
  private moveScheduled = false;
  private pendingAbs: { x: number; y: number; buttons: number } | null = null;
  private pendingRel = { dx: 0, dy: 0, buttons: 0 };
  private held = new Set<number>();
  private last = { x: 0.5, y: 0.5 };

  constructor(
    private video: HTMLVideoElement,
    private session: Session,
    private opts: { natural: () => boolean; relative: () => boolean },
  ) {}

  attach() {
    const v = this.video;
    v.addEventListener("pointermove", (e) => this.onMove(e));
    v.addEventListener("pointerdown", (e) => this.onButton(e, true));
    v.addEventListener("pointerup", (e) => this.onButton(e, false));
    v.addEventListener("pointercancel", () => this.releaseButtons());
    v.addEventListener("contextmenu", (e) => e.preventDefault());
    v.addEventListener("wheel", (e) => this.onWheel(e), { passive: false });
    v.addEventListener("blur", () => this.releaseButtons());
  }

  private active(): boolean {
    return this.session.isMacMode() && this.session.currentState === "Connected";
  }

  /** Map a pointer position to 0..1 within the displayed video content (object-fit: contain). */
  private normalize(e: { clientX: number; clientY: number }): { x: number; y: number } {
    const r = this.video.getBoundingClientRect();
    const vw = this.video.videoWidth || r.width;
    const vh = this.video.videoHeight || r.height;
    const scale = Math.min(r.width / vw, r.height / vh);
    const cw = vw * scale;
    const ch = vh * scale;
    const ox = r.left + (r.width - cw) / 2;
    const oy = r.top + (r.height - ch) / 2;
    const clamp = (n: number) => Math.min(1, Math.max(0, n));
    return { x: clamp((e.clientX - ox) / cw), y: clamp((e.clientY - oy) / ch) };
  }

  private enqueue(make: () => Promise<ArrayBuffer>) {
    this.chain = this.chain
      .then(make)
      .then((buf) => this.session.sendInputBytes(buf))
      .catch(() => undefined);
  }

  private onMove(e: PointerEvent) {
    if (!this.active()) return;
    if (document.pointerLockElement === this.video) {
      this.pendingRel.dx += e.movementX;
      this.pendingRel.dy += e.movementY;
      this.pendingRel.buttons = e.buttons;
    } else {
      const p = this.normalize(e);
      this.pendingAbs = { ...p, buttons: e.buttons };
      this.last = p;
    }
    if (!this.moveScheduled) {
      this.moveScheduled = true;
      requestAnimationFrame(() => this.flushMove());
    }
  }

  private flushMove() {
    this.moveScheduled = false;
    if (this.pendingAbs) {
      const { x, y, buttons } = this.pendingAbs;
      this.pendingAbs = null;
      this.enqueue(() => api.mouseMoveAbs(buttons, x, y));
    }
    const r = this.pendingRel;
    if (r.dx !== 0 || r.dy !== 0) {
      const { dx, dy, buttons } = r;
      this.pendingRel = { dx: 0, dy: 0, buttons: 0 };
      this.enqueue(() => api.mouseMoveRel(buttons, Math.round(dx), Math.round(dy)));
    }
  }

  private onButton(e: PointerEvent, down: boolean) {
    if (!this.active()) return;
    e.preventDefault();
    if (down) {
      this.video.focus();
      try {
        this.video.setPointerCapture(e.pointerId);
      } catch {
        /* ignore */
      }
      if (this.opts.relative() && document.pointerLockElement !== this.video) {
        void this.video.requestPointerLock();
      }
    }
    const btn = BUTTON_MAP[e.button];
    if (btn === undefined) return;
    this.flushMove();
    const p = document.pointerLockElement === this.video ? this.last : this.normalize(e);
    this.last = p;
    if (down) this.held.add(btn);
    else this.held.delete(btn);
    const clicks = Math.min(255, Math.max(1, e.detail || 1));
    this.enqueue(() => api.mouseButton(btn, down, clicks, p.x, p.y));
  }

  private onWheel(e: WheelEvent) {
    if (!this.active()) return;
    e.preventDefault();
    const pixel = e.deltaMode === 0;
    let dx = e.deltaX;
    let dy = e.deltaY;
    if (e.deltaMode === 2) {
      dx *= 10;
      dy *= 10;
    }
    const natural = this.opts.natural();
    if (natural) {
      dx = -dx;
      dy = -dy;
    }
    this.enqueue(() => api.scroll(pixel, natural, dx, dy));
  }

  /** Release mouse buttons still considered down (leaving Mac Mode, focus loss). */
  releaseButtons() {
    for (const btn of this.held) {
      const { x, y } = this.last;
      this.enqueue(() => api.mouseButton(btn, false, 1, x, y));
    }
    this.held.clear();
  }

  onMacModeChanged(active: boolean) {
    if (!active) {
      this.releaseButtons();
      if (document.pointerLockElement === this.video) document.exitPointerLock();
    }
  }
}
