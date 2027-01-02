import Foundation
import XCTest
@testable import MacLinkHostCore

final class MacLinkHostCoreTests: XCTestCase {
    func testPairingCodeFormatAndZeroPadding() {
        for _ in 0..<50 {
            let code = PairingCodeGenerator.generate()
            XCTAssertEqual(code.count, 6)
            XCTAssertTrue(PairingCodeGenerator.isValid(code), "Expected valid 6-digit code, got \(code)")
        }

        XCTAssertTrue(PairingCodeGenerator.isValid("000042"))
        XCTAssertFalse(PairingCodeGenerator.isValid("12345"))
        XCTAssertFalse(PairingCodeGenerator.isValid("1234567"))
        XCTAssertFalse(PairingCodeGenerator.isValid("12a456"))
    }

    func testPairingCodeRandomness() {
        let codes = Set((0..<20).map { _ in PairingCodeGenerator.generate() })
        XCTAssertGreaterThan(codes.count, 1, "Expected generated pairing codes to vary across runs")
    }

    func testProtocolHelloAndPairRoundtrip() throws {
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()

        let clientHello = SignalEnvelope(
            type: "hello",
            id: "550e8400-e29b-41d4-a716-446655440000",
            ts: 1766822400000,
            payload: ClientHello(
                clientId: "client-uuid",
                clientName: "AuroraX",
                appVersion: "0.1.0",
                sessionToken: nil,
                display: DisplayInfo(width: 2560, height: 1600, scale: 1.0, refreshHz: 60)
            )
        )
        let clientData = try encoder.encode(clientHello)
        let decodedClient = try decoder.decode(SignalEnvelope<ClientHello>.self, from: clientData)
        XCTAssertEqual(decodedClient, clientHello)
        XCTAssertEqual(decodedClient.v, 1)

        let hostHello = SignalEnvelope(
            type: "hello",
            payload: HostHello(
                hostId: "host-uuid",
                hostName: "Mac mini",
                paired: false
            )
        )
        let hostData = try encoder.encode(hostHello)
        let decodedHost = try decoder.decode(SignalEnvelope<HostHello>.self, from: hostData)
        XCTAssertEqual(decodedHost, hostHello)

        let pairReq = SignalEnvelope(
            type: "pair_request",
            payload: PairRequest(code: "042198", clientId: "client-uuid", clientName: "AuroraX")
        )
        let reqData = try encoder.encode(pairReq)
        let decodedReq = try decoder.decode(SignalEnvelope<PairRequest>.self, from: reqData)
        XCTAssertEqual(decodedReq, pairReq)

        let ackSuccess = SignalEnvelope(
            type: "pair_ack",
            payload: PairAck.success(
                sessionToken: "abc123_token",
                expiresAt: 0,
                dtlsFingerprint: "sha-256 AA:BB:CC:DD",
                hostId: "host-uuid"
            )
        )
        let ackData = try encoder.encode(ackSuccess)
        let decodedAck = try decoder.decode(SignalEnvelope<PairAck>.self, from: ackData)
        XCTAssertEqual(decodedAck, ackSuccess)

        let ackFail = SignalEnvelope(
            type: "pair_ack",
            payload: PairAck.failure(reason: .badCode)
        )
        let ackFailData = try encoder.encode(ackFail)
        let decodedAckFail = try decoder.decode(SignalEnvelope<PairAck>.self, from: ackFailData)
        XCTAssertEqual(decodedAckFail, ackFail)
        XCTAssertEqual(decodedAckFail.payload.ok, false)
        XCTAssertEqual(decodedAckFail.payload.reason, .badCode)
    }

    func testErrorPayloadAndFatalFlags() throws {
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()

        let err = ErrorPayload(code: .unsupportedVersion, message: "unsupported proto")
        XCTAssertTrue(err.fatal)
        XCTAssertFalse(ErrorCode.badCode.isFatal)
        XCTAssertFalse(ErrorCode.pairLocked.isFatal)
        XCTAssertFalse(ErrorCode.unknownType.isFatal)
        XCTAssertTrue(ErrorCode.fingerprintMismatch.isFatal)
        XCTAssertTrue(ErrorCode.busy.isFatal)
        XCTAssertTrue(ErrorCode.`internal`.isFatal)

        let data = try encoder.encode(err)
        let decoded = try decoder.decode(ErrorPayload.self, from: data)
        XCTAssertEqual(decoded, err)
    }

    func testSessionStoreIssueValidateExpireAndRevoke() {
        let store = SessionStore()
        let t0 = Date(timeIntervalSince1970: 1_766_822_400)

        let issued = store.issueToken(
            clientId: "client-1",
            clientName: "AuroraX",
            ttlSeconds: 60,
            now: t0
        )
        XCTAssertGreaterThanOrEqual(issued.token.count, 32)

        // Valid before expiry
        let valid = store.validate(token: issued.token, now: t0.addingTimeInterval(30))
        XCTAssertEqual(valid, issued)

        // Unknown token rejected
        XCTAssertNil(store.validate(token: "nonexistent-token", now: t0))

        // Expired token rejected
        XCTAssertNil(store.validate(token: issued.token, now: t0.addingTimeInterval(60)))

        // Non-expiring token (expires_at = 0 semantics) stays valid until revoked
        let persistent = store.issueToken(clientId: "client-2", clientName: "Laptop", ttlSeconds: nil, now: t0)
        XCTAssertEqual(store.validate(token: persistent.token, now: t0.addingTimeInterval(86_400)), persistent)
        store.revoke(token: persistent.token)
        XCTAssertNil(store.validate(token: persistent.token, now: t0.addingTimeInterval(86_400)))
    }

    func testPrimaryLocalIPv4ReturnsNonEmptyAddress() {
        let ip = NetworkInfo.primaryLocalIPv4()
        XCTAssertFalse(ip.isEmpty)
        XCTAssertEqual(ip.split(separator: ".").count, 4, "Expected IPv4 dotted quad, got \(ip)")
    }
}
