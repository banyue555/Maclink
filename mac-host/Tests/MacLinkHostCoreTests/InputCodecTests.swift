import Foundation
import XCTest
@testable import MacLinkHostCore

final class InputCodecTests: XCTestCase {
    private func dataFromHex(_ hex: String) -> Data {
        let cleaned = hex.replacingOccurrences(of: " ", with: "")
        var bytes: [UInt8] = []
        bytes.reserveCapacity(cleaned.count / 2)
        var index = cleaned.startIndex
        while index < cleaned.endIndex {
            let nextIndex = cleaned.index(index, offsetBy: 2)
            let byteString = cleaned[index..<nextIndex]
            bytes.append(UInt8(byteString, radix: 16)!)
            index = nextIndex
        }
        return Data(bytes)
    }

    func testDecodeAndRoundtripKeyPacketMatchesMockHostVector() throws {
        // Cross-checked against mock-host/test/channels.test.ts
        let raw = dataFromHex("01 01 0300 78563412 02 1f e300 5b00 5b00 ffff")
        let decoded = try InputCodec.decode(raw)

        let expected = InputPacket(
            version: 1,
            flags: 3,
            seq: 0x12345678,
            event: .key(KeyEvent(
                action: .repeat,
                modifiers: 0x1f,
                hidUsage: 0x00e3,
                winVk: 0x005b,
                winScancode: 0x005b,
                macKeycode: 0xffff
            ))
        )
        XCTAssertEqual(decoded, expected)
        XCTAssertEqual(InputCodec.encode(decoded), raw)
    }

    func testDecodeAndRoundtripMouseMoveAbsoluteAndRelativeMatchMockHostVectors() throws {
        // Absolute: mode=0, buttons=17, x=0.25, y=0.75
        let absRaw = dataFromHex("0102 0000 01000000 00 00 1100 0000803e 0000403f")
        let absDecoded = try InputCodec.decode(absRaw)
        XCTAssertEqual(
            absDecoded,
            InputPacket(
                version: 1,
                flags: 0,
                seq: 1,
                event: .mouseMove(.absolute(buttons: 17, x: 0.25, y: 0.75))
            )
        )
        XCTAssertEqual(InputCodec.encode(absDecoded), absRaw)

        // Relative: mode=1, buttons=2, dx=-2, dy=256
        let relRaw = dataFromHex("0102 0000 02000000 01 00 0200 feffffff 00010000")
        let relDecoded = try InputCodec.decode(relRaw)
        XCTAssertEqual(
            relDecoded,
            InputPacket(
                version: 1,
                flags: 0,
                seq: 2,
                event: .mouseMove(.relative(buttons: 2, dx: -2, dy: 256))
            )
        )
        XCTAssertEqual(InputCodec.encode(relDecoded), relRaw)
    }

    func testDecodeAndRoundtripMouseButtonMatchesMockHostVector() throws {
        // button=4 (forward), action=1 (up), clicks=2, x=1.0, y=0.5
        let raw = dataFromHex("0103 0000 03000000 04 01 02 00 0000803f 0000003f")
        let decoded = try InputCodec.decode(raw)
        XCTAssertEqual(
            decoded,
            InputPacket(
                version: 1,
                flags: 0,
                seq: 3,
                event: .mouseButton(MouseButtonEvent(
                    button: .forward,
                    action: .up,
                    clicks: 2,
                    x: 1.0,
                    y: 0.5
                ))
            )
        )
        XCTAssertEqual(InputCodec.encode(decoded), raw)
    }

    func testDecodeAndRoundtripScrollMatchesMockHostVector() throws {
        // unit=1 (pixel), flags=1 (natural inverted), dx=-1.0, dy=2.5
        let raw = dataFromHex("0104 0000 04000000 01 01 0000 000080bf 00002040")
        let decoded = try InputCodec.decode(raw)
        let expectedEvent = ScrollEvent(unit: .pixel, flags: 1, dx: -1.0, dy: 2.5)
        XCTAssertTrue(expectedEvent.isNaturalInverted)
        XCTAssertEqual(
            decoded,
            InputPacket(version: 1, flags: 0, seq: 4, event: .scroll(expectedEvent))
        )
        XCTAssertEqual(InputCodec.encode(decoded), raw)
    }

    func testRejectsMalformedAndTruncatedPackets() {
        // Truncated header
        XCTAssertThrowsError(try InputCodec.decode(dataFromHex("01"))) { error in
            XCTAssertEqual(error as? InputCodecError, .truncated(expected: 8, actual: 1))
        }

        // Unsupported version (v=2)
        XCTAssertThrowsError(
            try InputCodec.decode(dataFromHex("0202 0000 00000000 00000000 00000000 00000000"))
        ) { error in
            XCTAssertEqual(error as? InputCodecError, .unsupportedVersion(2))
        }

        // Unknown event type (type=9)
        XCTAssertThrowsError(
            try InputCodec.decode(dataFromHex("0109 0000 00000000"))
        ) { error in
            XCTAssertEqual(error as? InputCodecError, .unknownEventType(9))
        }

        // Wrong length for key packet (17 bytes instead of 18)
        XCTAssertThrowsError(
            try InputCodec.decode(dataFromHex("0101 0000 01000000 00 00 0400 4100 1e00 ff"))
        ) { error in
            XCTAssertEqual(error as? InputCodecError, .invalidLength(eventType: 1, expected: 18, actual: 17))
        }

        // Non-finite float32 (+Infinity) in mouse_move x
        XCTAssertThrowsError(
            try InputCodec.decode(dataFromHex("0102 0000 00000000 00000000 0000807f 00000000"))
        ) { error in
            XCTAssertEqual(error as? InputCodecError, .nonFiniteFloat(name: "x"))
        }

        // Non-zero reserved byte in mouse_button
        XCTAssertThrowsError(
            try InputCodec.decode(dataFromHex("0103 0000 00000000 000000ff 00000000 00000000"))
        ) { error in
            XCTAssertEqual(error as? InputCodecError, .invalidField(name: "reserved", value: 0xff))
        }
    }
}
