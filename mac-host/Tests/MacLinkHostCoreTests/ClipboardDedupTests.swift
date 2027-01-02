import Foundation
import XCTest
@testable import MacLinkHostCore

final class ClipboardDedupTests: XCTestCase {
    func testSHA256HexMatchesStandardVectors() {
        // SHA-256("hello")
        XCTAssertEqual(
            ClipboardDedup.sha256Hex(text: "hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        )

        // PNG 8-byte header signature
        let pngHeader = Data([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
        let expectedPngHash = ClipboardDedup.sha256Hex(data: pngHeader)
        XCTAssertEqual(expectedPngHash.count, 64)
        XCTAssertEqual(ClipboardDedup.sha256Hex(base64PNG: pngHeader.base64EncodedString()), expectedPngHash)
        XCTAssertNil(ClipboardDedup.sha256Hex(base64PNG: "!!!not-base64!!!"))
    }

    func testTextAntiLoopSuppressesEchoAndAllowsDistinctChangesAndABA() {
        let dedup = ClipboardDedup()
        let textA = "MacLink 剪贴板测试 A"
        let hashA = ClipboardDedup.sha256Hex(text: textA)
        let textB = "MacLink 剪贴板测试 B"

        // Mismatched hash from remote is rejected
        XCTAssertFalse(dedup.shouldApplyRemoteText(textA, expectedHash: "0000"))

        // Remote sends A -> should apply locally
        XCTAssertTrue(dedup.shouldApplyRemoteText(textA, expectedHash: hashA))

        // Duplicate remote A is dropped
        XCTAssertFalse(dedup.shouldApplyRemoteText(textA, expectedHash: hashA))

        // Local pasteboard observer sees A caused by our own write -> suppressed (no loop)
        let localA = dedup.shouldSendLocalText(textA)
        XCTAssertFalse(localA.shouldSend)
        XCTAssertEqual(localA.hash, hashA)

        // Distinct local copy B -> passes through
        let localB = dedup.shouldSendLocalText(textB)
        XCTAssertTrue(localB.shouldSend)
        XCTAssertNotEqual(localB.hash, hashA)

        // Same local B again -> deduplicated
        XCTAssertFalse(dedup.shouldSendLocalText(textB).shouldSend)

        // Remote sends A again (A -> B -> A) -> accepted!
        XCTAssertTrue(dedup.shouldApplyRemoteText(textA, expectedHash: hashA))
    }

    func testPNGAntiLoopAndHashValidation() {
        let dedup = ClipboardDedup()
        let png1 = Data([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x01])
        let png2 = Data([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x02])
        let hash1 = ClipboardDedup.sha256Hex(data: png1)

        // Remote PNG 1 accepted
        XCTAssertTrue(dedup.shouldApplyRemotePNG(png1, expectedHash: hash1.uppercased()))

        // Local echo of PNG 1 suppressed
        XCTAssertFalse(dedup.shouldSendLocalPNG(png1).shouldSend)

        // Local PNG 2 passes through
        let res2 = dedup.shouldSendLocalPNG(png2)
        XCTAssertTrue(res2.shouldSend)
        XCTAssertEqual(res2.hash, ClipboardDedup.sha256Hex(data: png2))
    }
}
