import Foundation

/// Constants matching docs/protocol.md (proto = 1).
public enum MacLinkProtocol {
    public static let version: Int = 1
    public static let defaultPort: UInt16 = 47820
    public static let signalPath: String = "/maclink/v1/signal"
    public static let mdnsServiceType: String = "_maclink._tcp.local"
    public static let appVersion: String = "0.1.0"
}

/// Outer signaling WebSocket text frame envelope (docs/protocol.md section 3).
public struct SignalEnvelope<Payload: Codable & Equatable & Sendable>: Codable, Equatable, Sendable {
    public let v: Int
    public let type: String
    public let id: String
    public let ts: Int64
    public let payload: Payload

    public init(
        v: Int = MacLinkProtocol.version,
        type: String,
        id: String = UUID().uuidString.lowercased(),
        ts: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        payload: Payload
    ) {
        self.v = v
        self.type = type
        self.id = id
        self.ts = ts
        self.payload = payload
    }
}

public struct DisplayInfo: Codable, Equatable, Sendable {
    public let width: Int
    public let height: Int
    public let scale: Double
    public let refreshHz: Int

    public init(width: Int, height: Int, scale: Double, refreshHz: Int) {
        self.width = width
        self.height = height
        self.scale = scale
        self.refreshHz = refreshHz
    }

    enum CodingKeys: String, CodingKey {
        case width
        case height
        case scale
        case refreshHz = "refresh_hz"
    }
}

/// Client -> Host hello payload (docs/protocol.md section 4.2).
public struct ClientHello: Codable, Equatable, Sendable {
    public let role: String
    public let proto: Int
    public let clientId: String
    public let clientName: String
    public let appVersion: String
    public let sessionToken: String?
    public let display: DisplayInfo

    public init(
        role: String = "client",
        proto: Int = MacLinkProtocol.version,
        clientId: String,
        clientName: String,
        appVersion: String,
        sessionToken: String?,
        display: DisplayInfo
    ) {
        self.role = role
        self.proto = proto
        self.clientId = clientId
        self.clientName = clientName
        self.appVersion = appVersion
        self.sessionToken = sessionToken
        self.display = display
    }

    enum CodingKeys: String, CodingKey {
        case role
        case proto
        case clientId = "client_id"
        case clientName = "client_name"
        case appVersion = "app_version"
        case sessionToken = "session_token"
        case display
    }
}

/// Host -> Client hello payload (docs/protocol.md section 4.2).
public struct HostHello: Codable, Equatable, Sendable {
    public let role: String
    public let proto: Int
    public let hostId: String
    public let hostName: String
    public let appVersion: String
    public let paired: Bool
    public let codecs: [String]

    public init(
        role: String = "host",
        proto: Int = MacLinkProtocol.version,
        hostId: String,
        hostName: String,
        appVersion: String = MacLinkProtocol.appVersion,
        paired: Bool,
        codecs: [String] = ["H264", "HEVC"]
    ) {
        self.role = role
        self.proto = proto
        self.hostId = hostId
        self.hostName = hostName
        self.appVersion = appVersion
        self.paired = paired
        self.codecs = codecs
    }

    enum CodingKeys: String, CodingKey {
        case role
        case proto
        case hostId = "host_id"
        case hostName = "host_name"
        case appVersion = "app_version"
        case paired
        case codecs
    }
}

/// Client -> Host pair_request payload (docs/protocol.md section 4.3).
public struct PairRequest: Codable, Equatable, Sendable {
    public let code: String
    public let clientId: String
    public let clientName: String

    public init(code: String, clientId: String, clientName: String) {
        self.code = code
        self.clientId = clientId
        self.clientName = clientName
    }

    enum CodingKeys: String, CodingKey {
        case code
        case clientId = "client_id"
        case clientName = "client_name"
    }
}

public enum PairRejectReason: String, Codable, Equatable, CaseIterable, Sendable {
    case badCode = "bad_code"
    case locked = "locked"
    case expired = "expired"
    case rejected = "rejected"
}

/// Host -> Client pair_ack payload (docs/protocol.md section 4.4).
public struct PairAck: Codable, Equatable, Sendable {
    public let ok: Bool
    public let sessionToken: String?
    public let expiresAt: Int64?
    public let dtlsFingerprint: String?
    public let hostId: String?
    public let reason: PairRejectReason?

    public init(
        ok: Bool,
        sessionToken: String? = nil,
        expiresAt: Int64? = nil,
        dtlsFingerprint: String? = nil,
        hostId: String? = nil,
        reason: PairRejectReason? = nil
    ) {
        self.ok = ok
        self.sessionToken = sessionToken
        self.expiresAt = expiresAt
        self.dtlsFingerprint = dtlsFingerprint
        self.hostId = hostId
        self.reason = reason
    }

    public static func success(
        sessionToken: String,
        expiresAt: Int64 = 0,
        dtlsFingerprint: String,
        hostId: String
    ) -> PairAck {
        PairAck(
            ok: true,
            sessionToken: sessionToken,
            expiresAt: expiresAt,
            dtlsFingerprint: dtlsFingerprint,
            hostId: hostId,
            reason: nil
        )
    }

    public static func failure(reason: PairRejectReason) -> PairAck {
        PairAck(ok: false, reason: reason)
    }

    enum CodingKeys: String, CodingKey {
        case ok
        case sessionToken = "session_token"
        case expiresAt = "expires_at"
        case dtlsFingerprint = "dtls_fingerprint"
        case hostId = "host_id"
        case reason
    }
}

/// SDP offer / answer payload (docs/protocol.md section 5).
public struct SDPPayload: Codable, Equatable, Sendable {
    public let type: String
    public let sdp: String

    public init(type: String, sdp: String) {
        self.type = type
        self.sdp = sdp
    }
}

/// Trickled ICE candidate payload (docs/protocol.md section 5).
/// An empty candidate string represents end-of-candidates.
public struct ICECandidatePayload: Codable, Equatable, Sendable {
    public let candidate: String
    public let sdpMid: String?
    public let sdpMLineIndex: Int?

    public init(candidate: String, sdpMid: String? = nil, sdpMLineIndex: Int? = nil) {
        self.candidate = candidate
        self.sdpMid = sdpMid
        self.sdpMLineIndex = sdpMLineIndex
    }
}

/// Bidirectional signaling heartbeat payload (docs/protocol.md section 6).
public struct HeartbeatPayload: Codable, Equatable, Sendable {
    public let seq: Int
    public let replyTo: Int?

    public init(seq: Int, replyTo: Int?) {
        self.seq = seq
        self.replyTo = replyTo
    }

    enum CodingKeys: String, CodingKey {
        case seq
        case replyTo = "reply_to"
    }
}

/// Signaling error codes (docs/protocol.md section 7).
public enum ErrorCode: String, Codable, Equatable, CaseIterable, Sendable {
    case unsupportedVersion = "unsupported_version"
    case unknownType = "unknown_type"
    case badCode = "bad_code"
    case pairLocked = "pair_locked"
    case unauthorized = "unauthorized"
    case fingerprintMismatch = "fingerprint_mismatch"
    case timeout = "timeout"
    case busy = "busy"
    case `internal` = "internal"

    public var isFatal: Bool {
        switch self {
        case .unknownType, .badCode, .pairLocked:
            return false
        case .unsupportedVersion, .unauthorized, .fingerprintMismatch, .timeout, .busy, .`internal`:
            return true
        }
    }
}

/// Error payload (docs/protocol.md section 7).
public struct ErrorPayload: Codable, Equatable, Sendable {
    public let code: ErrorCode
    public let message: String
    public let fatal: Bool

    public init(code: ErrorCode, message: String, fatal: Bool? = nil) {
        self.code = code
        self.message = message
        self.fatal = fatal ?? code.isFatal
    }
}
