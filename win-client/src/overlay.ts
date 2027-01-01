// Overlay: real-time FPS (decoded video frames per second) and ping/pong latency, top-left of the
// video view (docs/prd.md 3.1, docs/protocol.md 10.2).

export class Overlay {
  private frames = 0;
  private useVfc = false;
  private lastTotalFrames = 0;
  private lastTick = performance.now();
  private latency: number | null = null;
  private timer: number | undefined;
  private resText = "";

  constructor(
    private video: HTMLVideoElement,
    private els: { fps: HTMLElement; lat: HTMLElement; res: HTMLElement },
  ) {}

  start() {
    type VFC = (cb: (now: number, meta: unknown) => void) => number;
    const v = this.video as HTMLVideoElement & { requestVideoFrameCallback?: VFC };
    if (v.requestVideoFrameCallback) {
      this.useVfc = true;
      const onFrame = () => {
        this.frames++;
        v.requestVideoFrameCallback!(onFrame);
      };
      v.requestVideoFrameCallback(onFrame);
    }
    this.timer = window.setInterval(() => this.render(), 500);
    this.render();
  }

  stop() {
    window.clearInterval(this.timer);
  }

  setLatency(ms: number | null) {
    this.latency = ms;
    this.render();
  }

  setResolutionText(t: string) {
    this.resText = t;
    this.render();
  }

  private render() {
    const now = performance.now();
    const dt = now - this.lastTick;
    const hasVideo = !!this.video.srcObject;
    if (dt >= 450) {
      let frameDelta = this.frames;
      this.frames = 0;
      if (!this.useVfc && typeof this.video.getVideoPlaybackQuality === "function") {
        const total = this.video.getVideoPlaybackQuality().totalVideoFrames;
        frameDelta = Math.max(0, total - this.lastTotalFrames);
        this.lastTotalFrames = total;
      }
      const fps = (frameDelta * 1000) / dt;
      this.lastTick = now;
      this.els.fps.textContent = hasVideo ? `FPS ${Math.round(fps)}` : "FPS --";
    }
    this.els.lat.textContent = this.latency == null ? "Ping -- ms" : `Ping ${this.latency.toFixed(1)} ms`;
    const vw = this.video.videoWidth;
    const vh = this.video.videoHeight;
    const dims = hasVideo && vw ? `${vw}x${vh}` : "";
    this.els.res.textContent = [dims, this.resText].filter(Boolean).join("  ");
  }
}
