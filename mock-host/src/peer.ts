import { MediaStream, MediaStreamTrack, RTCPeerConnection, useH264, type RTCCertificate } from "werift";
import { openChannels } from "./channels.js";
import { payloadType, startVideo } from "./video.js";

export function createPeer(
  certificate: RTCCertificate, fps: number, log: (line: string) => void,
  send: (type: string, payload: object) => void,
  fail: (code: "internal" | "timeout", message: string) => void,
) {
  const pc = new RTCPeerConnection({
    certificates: [certificate],
    iceServers: [], iceUseDefaultStunServer: false,
    iceAdditionalHostAddresses: ["127.0.0.1"], iceUseIpv6: false,
    bundlePolicy: "max-bundle",
    codecs: { video: [useH264({
      payloadType, parameters: "profile-level-id=42c034;packetization-mode=1;level-asymmetry-allowed=1",
    })] },
  });
  const track = new MediaStreamTrack({ kind: "video" });
  pc.addTransceiver(track, { direction: "sendonly", streams: [new MediaStream([track])] });
  openChannels(pc, fps, log);

  const timeout = setTimeout(() => fail("timeout", "SDP/ICE timeout"), 10_000);
  let stop: (() => void) | undefined;
  let closed = false;
  pc.connectionStateChange.subscribe(state => {
    if (closed) return;
    if (state === "connected" && !stop) {
      clearTimeout(timeout);
      log("Connected");
      stop = startVideo(track, fps, err => {
        log(err.message);
        fail("internal", "Video encoder failed");
      });
    }
    if (state === "failed" || state === "disconnected" || state === "closed") {
      fail("internal", "WebRTC disconnected");
    }
  });

  return {
    async offer() {
      const offer = await pc.createOffer();
      if (closed) return;
      send("sdp_offer", { type: "offer", sdp: offer.sdp });
      pc.onIceCandidate.subscribe(ice => {
        send("ice_candidate", {
          candidate: ice?.candidate ?? "",
          sdpMid: ice?.sdpMid ?? "0",
          sdpMLineIndex: ice?.sdpMLineIndex ?? 0,
        });
      });
      await pc.setLocalDescription(offer);
    },
    async answer(sdp: string) {
      await pc.setRemoteDescription({ type: "answer", sdp });
    },
    async candidate(candidate: string, sdpMid: string, sdpMLineIndex: number) {
      if (candidate === "") await pc.addIceCandidate(null);
      else if (/\btyp host\b/.test(candidate)) {
        await pc.addIceCandidate({ candidate, sdpMid, sdpMLineIndex });
      }
    },
    close() {
      closed = true;
      clearTimeout(timeout);
      stop?.();
      track.stop();
      return pc.close();
    },
  };
}
