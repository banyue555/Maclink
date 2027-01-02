import "./style.css";
import { api, on, type ConnState, type DiscoveredHost, type MacModeEvent, type StateSnapshot } from "./bridge";
import { InputCapture } from "./input";
import { Overlay } from "./overlay";
import { Session, type SessionUi } from "./session";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const els = {
  badge: $("state-badge"),
  detail: $("state-detail"),
  errorBox: $("error-box"),
  host: $<HTMLInputElement>("host-input"),
  code: $<HTMLInputElement>("code-input"),
  connect: $<HTMLButtonElement>("connect-btn"),
  disconnect: $<HTMLButtonElement>("disconnect-btn"),
  hostList: $("host-list"),
  mdns: $("mdns-status"),
  natural: $<HTMLInputElement>("natural-scroll"),
  relative: $<HTMLInputElement>("relative-mouse"),
  autostart: $<HTMLInputElement>("autostart-toggle"),
  log: $("log"),
  connectPanel: $("connect-panel"),
  videoPanel: $("video-panel"),
  video: $<HTMLVideoElement>("remote-video"),
  banner: $("banner"),
  echo: $("echo"),
  macBtn: $<HTMLButtonElement>("macmode-btn"),
  fsBtn: $<HTMLButtonElement>("fullscreen-btn"),
  videoDisc: $<HTMLButtonElement>("video-disconnect-btn"),
  ovFps: $("ov-fps"),
  ovLat: $("ov-lat"),
  ovRes: $("ov-res"),
};

const overlay = new Overlay(els.video, { fps: els.ovFps, lat: els.ovLat, res: els.ovRes });
let plainFullscreen = false;
let bannerOverride: number | undefined;

function log(line: string) {
  const t = new Date().toLocaleTimeString();
  els.log.textContent += `[${t}] ${line}\n`;
  const lines = els.log.textContent!.split("\n");
  if (lines.length > 250) els.log.textContent = lines.slice(-200).join("\n");
  els.log.scrollTop = els.log.scrollHeight;
}

function showError(text: string | null) {
  els.errorBox.hidden = !text;
  els.errorBox.textContent = text ?? "";
}

function setBanner(text: string | null) {
  els.banner.hidden = !text;
  els.banner.textContent = text ?? "";
}

const ui: SessionUi = {
  log,
  notifyError: (m) => showError(m),
  setBanner,
  setLatency: (ms) => overlay.setLatency(ms),
  setDisplayConfig: (t) => overlay.setResolutionText(t),
  onEcho: (t) => {
    els.echo.textContent = t;
  },
  setVideoStream: (stream) => {
    els.video.srcObject = stream;
    if (stream) void els.video.play().catch(() => undefined);
  },
  onSnapshot: renderSnapshot,
  onMacMode: (ev) => renderMacMode(ev),
};

const session = new Session(ui);
const capture = new InputCapture(els.video, session, {
  natural: () => els.natural.checked,
  relative: () => els.relative.checked,
});

function renderSnapshot(s: StateSnapshot) {
  const st: ConnState = s.state;
  els.badge.textContent = st;
  els.badge.className = `badge state-${st.toLowerCase()}`;
  els.detail.textContent = s.description;
  showError(s.error ? `${s.error.message}  [${s.error.code}]` : null);

  const busy = st !== "Idle" && st !== "Disconnected";
  els.connect.disabled = busy;
  els.disconnect.disabled = !busy;
  els.host.disabled = busy;
  els.code.disabled = busy;

  const showVideo = st === "Connected" || st === "Reconnecting";
  els.videoPanel.hidden = !showVideo;
  els.connectPanel.hidden = showVideo;
  if (!showVideo) {
    plainFullscreen = false;
    els.fsBtn.textContent = "Fullscreen";
    void api.windowFullscreen(false).catch(() => undefined);
  }
  els.macBtn.disabled = !showVideo;
  if (st === "Reconnecting") setBanner("Connection lost. Reconnecting...");
  if (st === "Connected" && bannerOverride === undefined) setBanner(null);
  if (st === "Disconnected" || st === "Idle") overlay.setResolutionText("");
}

function renderMacMode(ev: MacModeEvent) {
  capture.onMacModeChanged(ev.active);
  document.body.classList.toggle("mac-mode", ev.active);
  els.macBtn.textContent = ev.active ? "Leave Mac Mode" : "Enter Mac Mode";
  if (ev.message) {
    log(ev.message);
    if (ev.reason === "refused") showError(ev.message);
    if (ev.reason === "emergency" || ev.reason === "error" || ev.reason === "disconnected") {
      setBanner(ev.message);
      window.clearTimeout(bannerOverride);
      bannerOverride = window.setTimeout(() => {
        bannerOverride = undefined;
        if (session.currentState === "Connected") setBanner(null);
      }, 5000);
    }
  }
  log(`Mac Mode ${ev.active ? "ON" : "OFF"} (${ev.reason})`);
}

// ---------------------------------------------------------------- discovery list
const hosts = new Map<string, DiscoveredHost>();
function renderHosts() {
  els.hostList.innerHTML = "";
  if (hosts.size === 0) {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = "No hosts found yet (manual IP:port always works).";
    els.hostList.appendChild(li);
    return;
  }
  for (const h of hosts.values()) {
    const li = document.createElement("li");
    li.textContent = `${h.name}  -  ${h.addr}`;
    li.title = h.host_id ?? h.fullname;
    li.addEventListener("click", () => {
      els.host.value = h.addr;
      els.code.focus();
    });
    els.hostList.appendChild(li);
  }
}

// ---------------------------------------------------------------- wiring
els.code.addEventListener("input", () => {
  els.code.value = els.code.value.replace(/\D/g, "").slice(0, 6);
});
for (const el of [els.host, els.code]) {
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter") els.connect.click();
  });
}
els.connect.addEventListener("click", () => {
  showError(null);
  void session.connect(els.host.value, els.code.value);
});
els.disconnect.addEventListener("click", () => void session.disconnect());
els.videoDisc.addEventListener("click", () => void session.disconnect());
els.macBtn.addEventListener("click", async () => {
  try {
    await api.macModeSet(!session.isMacMode());
  } catch (e) {
    showError(String(e));
  }
});
els.fsBtn.addEventListener("click", async () => {
  plainFullscreen = !plainFullscreen;
  els.fsBtn.textContent = plainFullscreen ? "Exit fullscreen" : "Fullscreen";
  await api.windowFullscreen(plainFullscreen).catch((e) => showError(String(e)));
});
document.addEventListener("keydown", (e) => {
  // Windowed/fullscreen video (no hook): Esc leaves plain fullscreen.
  if (e.key === "Escape" && plainFullscreen && !session.isMacMode()) els.fsBtn.click();
});

els.autostart.addEventListener("change", async () => {
  const desired = els.autostart.checked;
  els.autostart.disabled = true;
  try {
    const actual = await api.setAutostart(desired);
    els.autostart.checked = actual;
    log(`Windows startup launch ${actual ? "enabled" : "disabled"}`);
  } catch (e) {
    els.autostart.checked = !desired;
    const msg = `Failed to update Windows startup setting: ${String(e)}`;
    log(msg);
    showError(msg);
  } finally {
    els.autostart.disabled = false;
  }
});

async function boot() {
  overlay.start();
  capture.attach();
  renderHosts();
  await on<DiscoveredHost>("host-discovered", (h) => {
    hosts.set(h.fullname, h);
    renderHosts();
  });
  await on<string>("host-removed", (n) => {
    hosts.delete(n);
    renderHosts();
  });
  await on<string>("mdns-status", (s) => {
    els.mdns.textContent = `mDNS: ${s}`;
  });
  await on<string>("hotkey-warning", (m) => log(`warning: ${m}`));
  const info = await session.init();
  log(`MacLink client ${info.app_version} (proto ${info.proto}) on ${info.client_name}`);
  try {
    els.autostart.checked = await api.getAutostart();
  } catch (e) {
    els.autostart.disabled = true;
    log(`autostart status unavailable: ${String(e)}`);
  }
  try {
    await api.startDiscovery();
    els.mdns.textContent = "mDNS: browsing _maclink._tcp.local";
  } catch (e) {
    els.mdns.textContent = "mDNS: unavailable, use manual IP:port";
    log(`mDNS unavailable: ${String(e)} (manual IP:port still works)`);
  }
}

boot().catch((e) => {
  log(`startup error: ${String(e)}`);
  showError(`Startup error: ${String(e)}`);
});
