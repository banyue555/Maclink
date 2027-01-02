import Foundation
import XCTest
@testable import MacLinkHostCore

final class SignalingHandlerTests: XCTestCase {
    private let hostId = "host-uuid-1"
    private let hostName = "Mac mini"
    private let pairingCode = "042198"
    private let fingerprint = "sha-256 AA:BB:CC:DD"

    private func encodeFrame<P: Codable & Equatable & Sendable>(
        v: Int = 1,
        type: String,
        payload: P
    ) throws -> String {
        let envelope = SignalEnvelope(v: v, type: type, payload: payload)
        let data = try JSONEncoder().encode(envelope)
        return String(decoding: data, as: UTF8.self)
    }

    private func decodeFrame<P: Codable & Equatable & Sendable>(
        _ text: String,
        as payloadType: P.Type
    ) throws -> SignalEnvelope<P> {
        try JSONDecoder().decode(SignalEnvelope<P>.self, from: Data(text.utf8))
    }

    private func makeClientHello(proto: Int = 1, clientId: String = "client-1", sessionToken: String? = nil) -> ClientHello {
        ClientHello(
            proto: proto,
            clientId: clientId,
            clientName: "AuroraX",
            appVersion: "0.1.0",
            sessionToken: sessionToken,
            display: DisplayInfo(width: 2560, height: 1600, scale: 1.0, refreshHz: 60)
        )
    }

    func testHelloVersionMismatchReturnsUnsupportedVersionAndCloses() throws {
        let store = SessionStore()
        let handler1 = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )

        // Envelope v != 1
        let badEnvelopeFrame = try encodeFrame(v: 2, type: "hello", payload: makeClientHello(proto: 1))
        let resp1 = handler1.handle(text: badEnvelopeFrame)
        XCTAssertTrue(resp1.shouldClose)
        XCTAssertEqual(handler1.state, .closed)
        let err1 = try decodeFrame(resp1.messages[0], as: ErrorPayload.self)
        XCTAssertEqual(err1.type, "error")
        XCTAssertEqual(err1.payload.code, .unsupportedVersion)
        XCTAssertTrue(err1.payload.fatal)

        // Payload proto != 1
        let handler2 = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )
        let badProtoFrame = try encodeFrame(v: 1, type: "hello", payload: makeClientHello(proto: 99))
        let resp2 = handler2.handle(text: badProtoFrame)
        XCTAssertTrue(resp2.shouldClose)
        let err2 = try decodeFrame(resp2.messages[0], as: ErrorPayload.self)
        XCTAssertEqual(err2.payload.code, .unsupportedVersion)
        XCTAssertTrue(err2.payload.fatal)
    }

    func testPairingFlowBadCodeCorrectCodeAndSDPICEValidation() throws {
        let store = SessionStore()
        let handler = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )

        // 1. Hello without session_token -> paired: false
        let helloResp = handler.handle(text: try encodeFrame(type: "hello", payload: makeClientHello()))
        XCTAssertFalse(helloResp.shouldClose)
        XCTAssertFalse(helloResp.shouldStartWebRTC)
        let hostHello = try decodeFrame(helloResp.messages[0], as: HostHello.self)
        XCTAssertEqual(hostHello.type, "hello")
        XCTAssertEqual(hostHello.payload.paired, false)
        XCTAssertEqual(hostHello.payload.hostId, hostId)

        // 2. Wrong pairing code -> pair_ack(ok: false, reason: bad_code) + non-fatal error(bad_code)
        let badPairResp = handler.handle(
            text: try encodeFrame(
                type: "pair_request",
                payload: PairRequest(code: "999999", clientId: "client-1", clientName: "AuroraX")
            )
        )
        XCTAssertFalse(badPairResp.shouldClose)
        XCTAssertFalse(badPairResp.shouldStartWebRTC)
        XCTAssertEqual(badPairResp.messages.count, 2)
        let badAck = try decodeFrame(badPairResp.messages[0], as: PairAck.self)
        XCTAssertEqual(badAck.payload.ok, false)
        XCTAssertEqual(badAck.payload.reason, .badCode)
        let badErr = try decodeFrame(badPairResp.messages[1], as: ErrorPayload.self)
        XCTAssertEqual(badErr.payload.code, .badCode)
        XCTAssertFalse(badErr.payload.fatal)

        // 3. Correct pairing code -> pair_ack(ok: true, session_token, dtls_fingerprint) + start WebRTC
        let okPairResp = handler.handle(
            text: try encodeFrame(
                type: "pair_request",
                payload: PairRequest(code: pairingCode, clientId: "client-1", clientName: "AuroraX")
            )
        )
        XCTAssertFalse(okPairResp.shouldClose)
        XCTAssertTrue(okPairResp.shouldStartWebRTC)
        let okAck = try decodeFrame(okPairResp.messages[0], as: PairAck.self)
        XCTAssertEqual(okAck.type, "pair_ack")
        XCTAssertEqual(okAck.payload.ok, true)
        XCTAssertEqual(okAck.payload.dtlsFingerprint, fingerprint)
        XCTAssertEqual(okAck.payload.hostId, hostId)
        XCTAssertEqual(okAck.payload.expiresAt, 0)
        let issuedToken = try XCTUnwrap(okAck.payload.sessionToken)
        XCTAssertGreaterThanOrEqual(issuedToken.count, 32)

        // 4. Valid sdp_answer & ice_candidate accepted after pairing
        let sdpResp = handler.handle(
            text: try encodeFrame(type: "sdp_answer", payload: SDPPayload(type: "answer", sdp: "v=0\r\n"))
        )
        XCTAssertFalse(sdpResp.shouldClose)
        XCTAssertEqual(sdpResp.receivedAnswer, SDPPayload(type: "answer", sdp: "v=0\r\n"))

        let iceResp = handler.handle(
            text: try encodeFrame(
                type: "ice_candidate",
                payload: ICECandidatePayload(
                    candidate: "candidate:1 1 UDP 2122252543 10.10.0.1 54321 typ host",
                    sdpMid: "0",
                    sdpMLineIndex: 0
                )
            )
        )
        XCTAssertFalse(iceResp.shouldClose)
        XCTAssertEqual(iceResp.receivedICECandidate?.sdpMid, "0")

        // End-of-candidates (empty candidate string) is also valid
        let eocResp = handler.handle(
            text: try encodeFrame(type: "ice_candidate", payload: ICECandidatePayload(candidate: ""))
        )
        XCTAssertFalse(eocResp.shouldClose)
        XCTAssertEqual(eocResp.receivedICECandidate?.candidate, "")

        // Heartbeat echo
        let hbResp = handler.handle(
            text: try encodeFrame(type: "heartbeat", payload: HeartbeatPayload(seq: 7, replyTo: nil))
        )
        let hbEcho = try decodeFrame(hbResp.messages[0], as: HeartbeatPayload.self)
        XCTAssertEqual(hbEcho.payload, HeartbeatPayload(seq: 7, replyTo: 7))
    }

    func testSessionTokenResumeAndRestartOrExpiredRejection() throws {
        let t0 = Date(timeIntervalSince1970: 1_766_822_400)
        let store = SessionStore()
        let issued = store.issueToken(clientId: "client-1", clientName: "AuroraX", ttlSeconds: 60, now: t0)

        // 1. Valid session_token resumes directly (paired: true, shouldStartWebRTC: true)
        let resumeHandler = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )
        let resumeResp = resumeHandler.handle(
            text: try encodeFrame(type: "hello", payload: makeClientHello(sessionToken: issued.token)),
            now: t0.addingTimeInterval(30)
        )
        XCTAssertFalse(resumeResp.shouldClose)
        XCTAssertTrue(resumeResp.shouldStartWebRTC)
        let resumeHello = try decodeFrame(resumeResp.messages[0], as: HostHello.self)
        XCTAssertEqual(resumeHello.payload.paired, true)

        // 2. Expired session_token rejected (paired: false)
        let expiredHandler = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )
        let expiredResp = expiredHandler.handle(
            text: try encodeFrame(type: "hello", payload: makeClientHello(sessionToken: issued.token)),
            now: t0.addingTimeInterval(60)
        )
        XCTAssertFalse(expiredResp.shouldClose)
        XCTAssertFalse(expiredResp.shouldStartWebRTC)
        let expiredHello = try decodeFrame(expiredResp.messages[0], as: HostHello.self)
        XCTAssertEqual(expiredHello.payload.paired, false)

        // 3. Host restart (fresh empty SessionStore) rejects old token (paired: false)
        let restartedStore = SessionStore()
        let restartHandler = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: "654321",
            dtlsFingerprint: fingerprint,
            sessionStore: restartedStore
        )
        let restartResp = restartHandler.handle(
            text: try encodeFrame(type: "hello", payload: makeClientHello(sessionToken: issued.token)),
            now: t0.addingTimeInterval(10)
        )
        XCTAssertFalse(restartResp.shouldClose)
        XCTAssertFalse(restartResp.shouldStartWebRTC)
        let restartHello = try decodeFrame(restartResp.messages[0], as: HostHello.self)
        XCTAssertEqual(restartHello.payload.paired, false)
    }

    func testLockoutAfterFiveFailedAttemptsAndUnauthorizedSDPRejection() throws {
        let t0 = Date(timeIntervalSince1970: 1_766_822_400)
        let store = SessionStore()
        let handler = SignalingHandler(
            hostId: hostId,
            hostName: hostName,
            pairingCode: pairingCode,
            dtlsFingerprint: fingerprint,
            sessionStore: store
        )
        _ = handler.handle(text: try encodeFrame(type: "hello", payload: makeClientHello()), now: t0)

        for attempt in 1...5 {
            let resp = handler.handle(
                text: try encodeFrame(
                    type: "pair_request",
                    payload: PairRequest(code: "000000", clientId: "client-1", clientName: "AuroraX")
                ),
                now: t0.addingTimeInterval(Double(attempt))
            )
            let ack = try decodeFrame(resp.messages[0], as: PairAck.self)
            let err = try decodeFrame(resp.messages[1], as: ErrorPayload.self)
            if attempt < 5 {
                XCTAssertEqual(ack.payload.reason, .badCode)
                XCTAssertEqual(err.payload.code, .badCode)
            } else {
                XCTAssertEqual(ack.payload.reason, .locked)
                XCTAssertEqual(err.payload.code, .pairLocked)
            }
        }

        // Sending sdp_answer before pairing returns fatal unauthorized
        let unauthResp = handler.handle(
            text: try encodeFrame(type: "sdp_answer", payload: SDPPayload(type: "answer", sdp: "v=0\r\n")),
            now: t0.addingTimeInterval(10)
        )
        XCTAssertTrue(unauthResp.shouldClose)
        let unauthErr = try decodeFrame(unauthResp.messages[0], as: ErrorPayload.self)
        XCTAssertEqual(unauthErr.payload.code, .unauthorized)
        XCTAssertTrue(unauthErr.payload.fatal)
    }
}
