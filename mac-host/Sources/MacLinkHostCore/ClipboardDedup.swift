import CryptoKit
import Foundation

public enum ClipboardOrigin: String, Codable, Equatable, Sendable {
    case client
    case host
}

public enum ClipboardMime: String, Codable, Equatable, Sendable {
    case textPlain = "text/plain"
    case imagePNG = "image/png"
}

public enum ClipboardEncoding: String, Codable, Equatable, Sendable {
    case utf8
    case base64
}

/// Clipboard DataChannel JSON chunk (docs/protocol.md section 11).
public struct ClipboardChunk: Codable, Equatable, Sendable {
    public let t: String
    public let origin: ClipboardOrigin
    public let seq: Int
    public let hash: String
    public let mime: ClipboardMime
    public let encoding: ClipboardEncoding
    public let chunkIndex: Int
    public let chunkCount: Int
    public let data: String

    public init(
        t: String = "clipboard",
        origin: ClipboardOrigin,
        seq: Int,
        hash: String,
        mime: ClipboardMime,
        encoding: ClipboardEncoding,
        chunkIndex: Int,
        chunkCount: Int,
        data: String
    ) {
        self.t = t
        self.origin = origin
        self.seq = seq
        self.hash = hash
        self.mime = mime
        self.encoding = encoding
        self.chunkIndex = chunkIndex
        self.chunkCount = chunkCount
        self.data = data
    }

    enum CodingKeys: String, CodingKey {
        case t
        case origin
        case seq
        case hash
        case mime
        case encoding
        case chunkIndex = "chunk_index"
        case chunkCount = "chunk_count"
        case data
    }
}

/// SHA-256 anti-loop filter for bidirectional clipboard sync (docs/protocol.md section 11).
public final class ClipboardDedup: @unchecked Sendable {
    private let lock = NSLock()
    private var currentHash: String?
    private var suppressedLocalHash: String?

    public init() {}

    /// Computes lowercase hex SHA-256 digest of raw bytes (e.g. PNG data).
    public static func sha256Hex(data: Data) -> String {
        let digest = SHA256.hash(data: data)
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    /// Computes lowercase hex SHA-256 digest of UTF-8 encoded text.
    public static func sha256Hex(text: String) -> String {
        sha256Hex(data: Data(text.utf8))
    }

    /// Decodes a base64 PNG payload and computes its raw-byte SHA-256 lowercase hex digest.
    public static func sha256Hex(base64PNG: String) -> String? {
        guard let data = Data(base64Encoded: base64PNG) else {
            return nil
        }
        return sha256Hex(data: data)
    }

    /// Decides whether an incoming remote clipboard payload with `hash` should be applied locally.
    /// Drops payloads matching the current local clipboard hash; records accepted remote hashes
    /// so the subsequent local pasteboard notification is suppressed without looping.
    public func shouldApplyRemote(hash: String) -> Bool {
        let normalized = hash.lowercased()
        lock.lock()
        defer { lock.unlock() }
        if currentHash == normalized {
            return false
        }
        currentHash = normalized
        suppressedLocalHash = normalized
        return true
    }

    /// Verifies text SHA-256 against `expectedHash` and checks remote anti-loop state.
    public func shouldApplyRemoteText(_ text: String, expectedHash: String) -> Bool {
        let actual = Self.sha256Hex(text: text)
        guard actual == expectedHash.lowercased() else {
            return false
        }
        return shouldApplyRemote(hash: actual)
    }

    /// Verifies PNG SHA-256 against `expectedHash` and checks remote anti-loop state.
    public func shouldApplyRemotePNG(_ pngData: Data, expectedHash: String) -> Bool {
        let actual = Self.sha256Hex(data: pngData)
        guard actual == expectedHash.lowercased() else {
            return false
        }
        return shouldApplyRemote(hash: actual)
    }

    /// Decides whether a locally observed clipboard change with `hash` should be sent to the peer.
    /// Suppresses changes caused by applying a remote clipboard update (anti-loop) and duplicate hashes,
    /// while permitting distinct local changes (including A -> B -> A).
    public func shouldSendLocal(hash: String) -> Bool {
        let normalized = hash.lowercased()
        lock.lock()
        defer { lock.unlock() }
        if suppressedLocalHash == normalized {
            suppressedLocalHash = nil
            return false
        }
        if currentHash == normalized {
            return false
        }
        suppressedLocalHash = nil
        currentHash = normalized
        return true
    }

    public func shouldSendLocalText(_ text: String) -> (shouldSend: Bool, hash: String) {
        let hash = Self.sha256Hex(text: text)
        return (shouldSendLocal(hash: hash), hash)
    }

    public func shouldSendLocalPNG(_ pngData: Data) -> (shouldSend: Bool, hash: String) {
        let hash = Self.sha256Hex(data: pngData)
        return (shouldSendLocal(hash: hash), hash)
    }

    public func reset() {
        lock.lock()
        currentHash = nil
        suppressedLocalHash = nil
        lock.unlock()
    }
}
