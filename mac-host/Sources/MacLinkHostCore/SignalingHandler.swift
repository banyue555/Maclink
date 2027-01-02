import Foundation

public enum SignalingSessionState: Equatable, Sendable {
    case awaitingHello
    case awaitingPair(clientId: String, clientName: String)
    case paired(clientId: String, clientName: String, sessionToken: String)
    case closed
}

public struct SignalingResponse: Equatable, Sendable {
    public let messages: [String]
    public let shouldClose: Bool
    public let shouldStartWebRTC: Bool
    public let receivedAnswer: SDPPayload?
    public let receivedICECandidate: ICECandidatePayload?

    public init(
        messages: [String] = [],
        shouldClose: Bool = false,
        shouldStartWebRTC: Bool = false,
        receivedAnswer: SDPPayload? = nil,
        receivedICECandidate: ICECandidatePayload? = nil
    ) {
        self.messages = messages
        self.shouldClose = shouldClose
        self.shouldStartWebRTC = shouldStartWebRTC
        self.receivedAnswer = receivedAnswer
        self.receivedICECandidate = receivedICECandidate
    }
}

private struct RawEnvelopeHeader: Decodable {
    let v: Int
    let type: String
    let id: String
    let ts: Int64
}

/// Pure proto = 1 WebSocket signaling state machine (docs/protocol.md sections 3-7).
public final class SignalingHandler: @unchecked Sendable {
    private let lock = NSLock()
    private let hostId: String
    private let hostName: String
    private let pairingCode: String
    private let dtlsFingerprint: String
    private let sessionStore: SessionStore
    private let codecs: [String]
    private let maxFailedAttempts: Int
    private let lockoutSeconds: TimeInterval

    private var _state: SignalingSessionState = .awaitingHello
    private var failedAttempts: Int = 0
    private var lockedUntil: Date?

    public var state: SignalingSessionState {
        lock.lock()
        defer { lock.unlock() }
        return _state
    }

    public init(
        hostId: String,
        hostName: String,
        pairingCode: String,
        dtlsFingerprint: String,
        sessionStore: SessionStore,
        codecs: [String] = ["H264", "HEVC"],
        maxFailedAttempts: Int = 5,
        lockoutSeconds: TimeInterval = 60
    ) {
        self.hostId = hostId
        self.hostName = hostName
        self.pairingCode = pairingCode
        self.dtlsFingerprint = dtlsFingerprint
        self.sessionStore = sessionStore
        self.codecs = codecs
        self.maxFailedAttempts = maxFailedAttempts
        self.lockoutSeconds = lockoutSeconds
    }

    /// Processes a single incoming WebSocket UTF-8 JSON text frame.
    public func handle(text: String, now: Date = Date()) -> SignalingResponse {
        lock.lock()
        defer { lock.unlock() }

        guard _state != .closed else {
            return SignalingResponse(shouldClose: true)
        }

        let data = Data(text.utf8)
        let decoder = JSONDecoder()

        let header: RawEnvelopeHeader
        do {
            header = try decoder.decode(RawEnvelopeHeader.self, from: data)
        } catch {
            return fatalErrorResponse(code: .`internal`, message: "Invalid signaling JSON", now: now)
        }

        guard header.v == MacLinkProtocol.version else {
            return fatalErrorResponse(
                code: .unsupportedVersion,
                message: "Unsupported protocol version \(header.v)",
                now: now
            )
        }

        switch header.type {
        case "hello":
            return handleHello(data: data, decoder: decoder, now: now)
        case "pair_request":
            return handlePairRequest(data: data, decoder: decoder, now: now)
        case "sdp_answer":
            return handleSDPAnswer(data: data, decoder: decoder, now: now)
        case "ice_candidate":
            return handleICECandidate(data: data, decoder: decoder, now: now)
        case "heartbeat":
            return handleHeartbeat(data: data, decoder: decoder, now: now)
        case "error":
            return handleClientError(data: data, decoder: decoder)
        default:
            let errMsg = encodeEnvelope(
                type: "error",
                payload: ErrorPayload(
                    code: .unknownType,
                    message: "Unknown message type: \(header.type)",
                    fatal: false
                ),
                now: now
            )
            return SignalingResponse(messages: [errMsg], shouldClose: false)
        }
    }

    private func handleHello(data: Data, decoder: JSONDecoder, now: Date) -> SignalingResponse {
        guard case .awaitingHello = _state else {
            return fatalErrorResponse(code: .unauthorized, message: "Duplicate hello", now: now)
        }

        let envelope: SignalEnvelope<ClientHello>
        do {
            envelope = try decoder.decode(SignalEnvelope<ClientHello>.self, from: data)
        } catch {
            return fatalErrorResponse(code: .`internal`, message: "Invalid hello payload", now: now)
        }

        let hello = envelope.payload
        guard hello.role == "client", !hello.clientId.isEmpty else {
            return fatalErrorResponse(code: .`internal`, message: "Invalid client hello fields", now: now)
        }

        guard hello.proto == MacLinkProtocol.version else {
            return fatalErrorResponse(
                code: .unsupportedVersion,
                message: "Unsupported hello proto \(hello.proto)",
                now: now
            )
        }

        var resumed = false
        if let token = hello.sessionToken,
           !token.isEmpty,
           let record = sessionStore.validate(token: token, now: now),
           record.clientId == hello.clientId {
            resumed = true
            _state = .paired(
                clientId: hello.clientId,
                clientName: hello.clientName,
                sessionToken: record.token
            )
        } else {
            _state = .awaitingPair(clientId: hello.clientId, clientName: hello.clientName)
        }

        let hostHello = encodeEnvelope(
            type: "hello",
            payload: HostHello(
                hostId: hostId,
                hostName: hostName,
                paired: resumed,
                codecs: codecs
            ),
            now: now
        )
        return SignalingResponse(
            messages: [hostHello],
            shouldClose: false,
            shouldStartWebRTC: resumed
        )
    }

    private func handlePairRequest(data: Data, decoder: JSONDecoder, now: Date) -> SignalingResponse {
        guard case .awaitingPair(let expectedClientId, _) = _state else {
            return fatalErrorResponse(code: .unauthorized, message: "Unexpected pair_request", now: now)
        }

        let envelope: SignalEnvelope<PairRequest>
        do {
            envelope = try decoder.decode(SignalEnvelope<PairRequest>.self, from: data)
        } catch {
            return fatalErrorResponse(code: .`internal`, message: "Invalid pair_request payload", now: now)
        }

        let req = envelope.payload
        guard req.clientId == expectedClientId else {
            return fatalErrorResponse(code: .unauthorized, message: "Client ID mismatch", now: now)
        }

        if let lockedUntil, now < lockedUntil {
            let ack = encodeEnvelope(
                type: "pair_ack",
                payload: PairAck.failure(reason: .locked),
                now: now
            )
            let err = encodeEnvelope(
                type: "error",
                payload: ErrorPayload(code: .pairLocked, message: "Too many failed pairing attempts"),
                now: now
            )
            return SignalingResponse(messages: [ack, err], shouldClose: false)
        }

        if req.code != pairingCode {
            failedAttempts += 1
            if failedAttempts >= maxFailedAttempts {
                lockedUntil = now.addingTimeInterval(lockoutSeconds)
                let ack = encodeEnvelope(
                    type: "pair_ack",
                    payload: PairAck.failure(reason: .locked),
                    now: now
                )
                let err = encodeEnvelope(
                    type: "error",
                    payload: ErrorPayload(code: .pairLocked, message: "Too many failed pairing attempts"),
                    now: now
                )
                return SignalingResponse(messages: [ack, err], shouldClose: false)
            }
            let ack = encodeEnvelope(
                type: "pair_ack",
                payload: PairAck.failure(reason: .badCode),
                now: now
            )
            let err = encodeEnvelope(
                type: "error",
                payload: ErrorPayload(code: .badCode, message: "Pairing code rejected"),
                now: now
            )
            return SignalingResponse(messages: [ack, err], shouldClose: false)
        }

        failedAttempts = 0
        lockedUntil = nil
        let session = sessionStore.issueToken(
            clientId: req.clientId,
            clientName: req.clientName,
            ttlSeconds: nil,
            now: now
        )
        _state = .paired(
            clientId: req.clientId,
            clientName: req.clientName,
            sessionToken: session.token
        )

        let ack = encodeEnvelope(
            type: "pair_ack",
            payload: PairAck.success(
                sessionToken: session.token,
                expiresAt: 0,
                dtlsFingerprint: dtlsFingerprint,
                hostId: hostId
            ),
            now: now
        )
        return SignalingResponse(
            messages: [ack],
            shouldClose: false,
            shouldStartWebRTC: true
        )
    }

    private func handleSDPAnswer(data: Data, decoder: JSONDecoder, now: Date) -> SignalingResponse {
        guard case .paired = _state else {
            return fatalErrorResponse(code: .unauthorized, message: "Pairing required", now: now)
        }

        let envelope: SignalEnvelope<SDPPayload>
        do {
            envelope = try decoder.decode(SignalEnvelope<SDPPayload>.self, from: data)
        } catch {
            return fatalErrorResponse(code: .`internal`, message: "Invalid sdp_answer payload", now: now)
        }

        guard envelope.payload.type == "answer", !envelope.payload.sdp.isEmpty else {
            return fatalErrorResponse(code: .`internal`, message: "Invalid SDP answer", now: now)
        }

        return SignalingResponse(receivedAnswer: envelope.payload)
    }

    private func handleICECandidate(data: Data, decoder: JSONDecoder, now: Date) -> SignalingResponse {
        guard case .paired = _state else {
            return fatalErrorResponse(code: .unauthorized, message: "Pairing required", now: now)
        }

        let envelope: SignalEnvelope<ICECandidatePayload>
        do {
            envelope = try decoder.decode(SignalEnvelope<ICECandidatePayload>.self, from: data)
        } catch {
            return fatalErrorResponse(code: .`internal`, message: "Invalid ice_candidate payload", now: now)
        }

        return SignalingResponse(receivedICECandidate: envelope.payload)
    }

    private func handleHeartbeat(data: Data, decoder: JSONDecoder, now: Date) -> SignalingResponse {
        guard let envelope = try? decoder.decode(SignalEnvelope<HeartbeatPayload>.self, from: data) else {
            return SignalingResponse()
        }
        if envelope.payload.replyTo == nil {
            let pong = encodeEnvelope(
                type: "heartbeat",
                payload: HeartbeatPayload(seq: envelope.payload.seq, replyTo: envelope.payload.seq),
                now: now
            )
            return SignalingResponse(messages: [pong])
        }
        return SignalingResponse()
    }

    private func handleClientError(data: Data, decoder: JSONDecoder) -> SignalingResponse {
        if let envelope = try? decoder.decode(SignalEnvelope<ErrorPayload>.self, from: data),
           envelope.payload.fatal {
            _state = .closed
            return SignalingResponse(shouldClose: true)
        }
        return SignalingResponse()
    }

    private func fatalErrorResponse(code: ErrorCode, message: String, now: Date) -> SignalingResponse {
        _state = .closed
        let msg = encodeEnvelope(
            type: "error",
            payload: ErrorPayload(code: code, message: message, fatal: true),
            now: now
        )
        return SignalingResponse(messages: [msg], shouldClose: true)
    }

    private func encodeEnvelope<P: Codable & Equatable & Sendable>(
        type: String,
        payload: P,
        now: Date
    ) -> String {
        let envelope = SignalEnvelope(
            type: type,
            ts: Int64(now.timeIntervalSince1970 * 1000),
            payload: payload
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(envelope),
              let text = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return text
    }
}
