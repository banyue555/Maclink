import Foundation

/// Generates and validates 6-digit numeric pairing codes (docs/protocol.md section 4.1).
public enum PairingCodeGenerator {
    public static func generate() -> String {
        var rng = SystemRandomNumberGenerator()
        return generate(using: &rng)
    }

    public static func generate<G: RandomNumberGenerator>(using generator: inout G) -> String {
        let value = Int.random(in: 0..<1_000_000, using: &generator)
        return String(format: "%06d", value)
    }

    public static func isValid(_ code: String) -> Bool {
        code.count == 6 && code.allSatisfy { $0.isASCII && $0.isNumber }
    }
}

public struct SessionRecord: Equatable, Sendable {
    public let token: String
    public let clientId: String
    public let clientName: String
    public let issuedAt: Date
    public let expiresAt: Date?

    public init(
        token: String,
        clientId: String,
        clientName: String,
        issuedAt: Date,
        expiresAt: Date?
    ) {
        self.token = token
        self.clientId = clientId
        self.clientName = clientName
        self.issuedAt = issuedAt
        self.expiresAt = expiresAt
    }

    public func isExpired(at now: Date) -> Bool {
        guard let expiresAt else { return false }
        return now >= expiresAt
    }
}

/// In-memory session token store; tokens do not persist across Host restarts.
public final class SessionStore: @unchecked Sendable {
    private let lock = NSLock()
    private var sessions: [String: SessionRecord] = [:]

    public init() {}

    /// Issues a new >= 128-bit (256-bit) base64url session token.
    public func issueToken(
        clientId: String,
        clientName: String,
        ttlSeconds: TimeInterval? = nil,
        now: Date = Date()
    ) -> SessionRecord {
        let token = Self.generateToken()
        let expiresAt = ttlSeconds.map { now.addingTimeInterval($0) }
        let record = SessionRecord(
            token: token,
            clientId: clientId,
            clientName: clientName,
            issuedAt: now,
            expiresAt: expiresAt
        )
        lock.lock()
        sessions[token] = record
        lock.unlock()
        return record
    }

    /// Validates a session token, returning the record if valid and not expired.
    public func validate(token: String, now: Date = Date()) -> SessionRecord? {
        lock.lock()
        defer { lock.unlock() }
        guard let record = sessions[token] else {
            return nil
        }
        if record.isExpired(at: now) {
            sessions.removeValue(forKey: token)
            return nil
        }
        return record
    }

    public func revoke(token: String) {
        lock.lock()
        sessions.removeValue(forKey: token)
        lock.unlock()
    }

    public func revokeAll() {
        lock.lock()
        sessions.removeAll()
        lock.unlock()
    }

    private static func generateToken() -> String {
        var rng = SystemRandomNumberGenerator()
        var bytes = [UInt8](repeating: 0, count: 32)
        for i in bytes.indices {
            bytes[i] = UInt8.random(in: 0...UInt8.max, using: &rng)
        }
        return Data(bytes)
            .base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}
