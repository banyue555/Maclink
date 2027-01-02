import Foundation

/// Typed errors produced when decoding binary input DataChannel packets (docs/protocol.md section 9).
public enum InputCodecError: Error, Equatable, Sendable {
    case truncated(expected: Int, actual: Int)
    case unsupportedVersion(UInt8)
    case unknownEventType(UInt8)
    case invalidLength(eventType: UInt8, expected: Int, actual: Int)
    case invalidField(name: String, value: UInt32)
    case nonFiniteFloat(name: String)
}

public enum KeyAction: UInt8, Equatable, Sendable {
    case down = 0
    case up = 1
    case `repeat` = 2
}

public enum MouseButton: UInt8, Equatable, Sendable {
    case left = 0
    case right = 1
    case middle = 2
    case back = 3
    case forward = 4
}

public enum MouseButtonAction: UInt8, Equatable, Sendable {
    case down = 0
    case up = 1
}

public enum ScrollUnit: UInt8, Equatable, Sendable {
    case line = 0
    case pixel = 1
}

public struct KeyEvent: Equatable, Sendable {
    public let action: KeyAction
    public let modifiers: UInt8
    public let hidUsage: UInt16
    public let winVk: UInt16
    public let winScancode: UInt16
    public let macKeycode: UInt16

    public init(
        action: KeyAction,
        modifiers: UInt8,
        hidUsage: UInt16,
        winVk: UInt16,
        winScancode: UInt16,
        macKeycode: UInt16 = 0xFFFF
    ) {
        self.action = action
        self.modifiers = modifiers
        self.hidUsage = hidUsage
        self.winVk = winVk
        self.winScancode = winScancode
        self.macKeycode = macKeycode
    }
}

public enum MouseMoveEvent: Equatable, Sendable {
    case absolute(buttons: UInt16, x: Float, y: Float)
    case relative(buttons: UInt16, dx: Int32, dy: Int32)
}

public struct MouseButtonEvent: Equatable, Sendable {
    public let button: MouseButton
    public let action: MouseButtonAction
    public let clicks: UInt8
    public let x: Float
    public let y: Float

    public init(
        button: MouseButton,
        action: MouseButtonAction,
        clicks: UInt8,
        x: Float,
        y: Float
    ) {
        self.button = button
        self.action = action
        self.clicks = clicks
        self.x = x
        self.y = y
    }
}

public struct ScrollEvent: Equatable, Sendable {
    public let unit: ScrollUnit
    public let flags: UInt8
    public let dx: Float
    public let dy: Float

    public var isNaturalInverted: Bool {
        (flags & 0x01) != 0
    }

    public init(unit: ScrollUnit, flags: UInt8, dx: Float, dy: Float) {
        self.unit = unit
        self.flags = flags
        self.dx = dx
        self.dy = dy
    }
}

public enum InputEvent: Equatable, Sendable {
    case key(KeyEvent)
    case mouseMove(MouseMoveEvent)
    case mouseButton(MouseButtonEvent)
    case scroll(ScrollEvent)
}

public struct InputPacket: Equatable, Sendable {
    public let version: UInt8
    public let flags: UInt16
    public let seq: UInt32
    public let event: InputEvent

    public init(
        version: UInt8 = UInt8(MacLinkProtocol.version),
        flags: UInt16 = 0,
        seq: UInt32,
        event: InputEvent
    ) {
        self.version = version
        self.flags = flags
        self.seq = seq
        self.event = event
    }
}

/// Binary little-endian codec for the `input` DataChannel (docs/protocol.md section 9).
public enum InputCodec {
    public static let headerSize = 8
    public static let keyPacketSize = 18
    public static let mouseMovePacketSize = 20
    public static let mouseButtonPacketSize = 20
    public static let scrollPacketSize = 20

    public static func decode(_ data: Data) throws -> InputPacket {
        let bytes = [UInt8](data)
        guard bytes.count >= headerSize else {
            throw InputCodecError.truncated(expected: headerSize, actual: bytes.count)
        }

        let version = bytes[0]
        guard version == UInt8(MacLinkProtocol.version) else {
            throw InputCodecError.unsupportedVersion(version)
        }

        let rawType = bytes[1]
        let flags = readUInt16LE(bytes, offset: 2)
        let seq = readUInt32LE(bytes, offset: 4)

        switch rawType {
        case 1:
            guard bytes.count == keyPacketSize else {
                throw InputCodecError.invalidLength(
                    eventType: rawType,
                    expected: keyPacketSize,
                    actual: bytes.count
                )
            }
            guard let action = KeyAction(rawValue: bytes[8]) else {
                throw InputCodecError.invalidField(name: "action", value: UInt32(bytes[8]))
            }
            let modifiers = bytes[9]
            let hidUsage = readUInt16LE(bytes, offset: 10)
            let winVk = readUInt16LE(bytes, offset: 12)
            let winScancode = readUInt16LE(bytes, offset: 14)
            let macKeycode = readUInt16LE(bytes, offset: 16)
            return InputPacket(
                version: version,
                flags: flags,
                seq: seq,
                event: .key(KeyEvent(
                    action: action,
                    modifiers: modifiers,
                    hidUsage: hidUsage,
                    winVk: winVk,
                    winScancode: winScancode,
                    macKeycode: macKeycode
                ))
            )

        case 2:
            guard bytes.count == mouseMovePacketSize else {
                throw InputCodecError.invalidLength(
                    eventType: rawType,
                    expected: mouseMovePacketSize,
                    actual: bytes.count
                )
            }
            let mode = bytes[8]
            let reserved = bytes[9]
            guard reserved == 0 else {
                throw InputCodecError.invalidField(name: "reserved", value: UInt32(reserved))
            }
            let buttons = readUInt16LE(bytes, offset: 10)
            switch mode {
            case 0:
                let x = readFloat32LE(bytes, offset: 12)
                let y = readFloat32LE(bytes, offset: 16)
                guard x.isFinite else { throw InputCodecError.nonFiniteFloat(name: "x") }
                guard y.isFinite else { throw InputCodecError.nonFiniteFloat(name: "y") }
                return InputPacket(
                    version: version,
                    flags: flags,
                    seq: seq,
                    event: .mouseMove(.absolute(buttons: buttons, x: x, y: y))
                )
            case 1:
                let dx = readInt32LE(bytes, offset: 12)
                let dy = readInt32LE(bytes, offset: 16)
                return InputPacket(
                    version: version,
                    flags: flags,
                    seq: seq,
                    event: .mouseMove(.relative(buttons: buttons, dx: dx, dy: dy))
                )
            default:
                throw InputCodecError.invalidField(name: "mode", value: UInt32(mode))
            }

        case 3:
            guard bytes.count == mouseButtonPacketSize else {
                throw InputCodecError.invalidLength(
                    eventType: rawType,
                    expected: mouseButtonPacketSize,
                    actual: bytes.count
                )
            }
            guard let button = MouseButton(rawValue: bytes[8]) else {
                throw InputCodecError.invalidField(name: "button", value: UInt32(bytes[8]))
            }
            guard let action = MouseButtonAction(rawValue: bytes[9]) else {
                throw InputCodecError.invalidField(name: "action", value: UInt32(bytes[9]))
            }
            let clicks = bytes[10]
            let reserved = bytes[11]
            guard reserved == 0 else {
                throw InputCodecError.invalidField(name: "reserved", value: UInt32(reserved))
            }
            let x = readFloat32LE(bytes, offset: 12)
            let y = readFloat32LE(bytes, offset: 16)
            guard x.isFinite else { throw InputCodecError.nonFiniteFloat(name: "x") }
            guard y.isFinite else { throw InputCodecError.nonFiniteFloat(name: "y") }
            return InputPacket(
                version: version,
                flags: flags,
                seq: seq,
                event: .mouseButton(MouseButtonEvent(
                    button: button,
                    action: action,
                    clicks: clicks,
                    x: x,
                    y: y
                ))
            )

        case 4:
            guard bytes.count == scrollPacketSize else {
                throw InputCodecError.invalidLength(
                    eventType: rawType,
                    expected: scrollPacketSize,
                    actual: bytes.count
                )
            }
            guard let unit = ScrollUnit(rawValue: bytes[8]) else {
                throw InputCodecError.invalidField(name: "unit", value: UInt32(bytes[8]))
            }
            let scrollFlags = bytes[9]
            let reserved = readUInt16LE(bytes, offset: 10)
            guard reserved == 0 else {
                throw InputCodecError.invalidField(name: "reserved", value: UInt32(reserved))
            }
            let dx = readFloat32LE(bytes, offset: 12)
            let dy = readFloat32LE(bytes, offset: 16)
            guard dx.isFinite else { throw InputCodecError.nonFiniteFloat(name: "dx") }
            guard dy.isFinite else { throw InputCodecError.nonFiniteFloat(name: "dy") }
            return InputPacket(
                version: version,
                flags: flags,
                seq: seq,
                event: .scroll(ScrollEvent(unit: unit, flags: scrollFlags, dx: dx, dy: dy))
            )

        default:
            throw InputCodecError.unknownEventType(rawType)
        }
    }

    public static func encode(_ packet: InputPacket) -> Data {
        var bytes: [UInt8] = []
        bytes.reserveCapacity(20)

        let rawType: UInt8
        switch packet.event {
        case .key: rawType = 1
        case .mouseMove: rawType = 2
        case .mouseButton: rawType = 3
        case .scroll: rawType = 4
        }

        bytes.append(packet.version)
        bytes.append(rawType)
        appendUInt16LE(&bytes, packet.flags)
        appendUInt32LE(&bytes, packet.seq)

        switch packet.event {
        case .key(let key):
            bytes.append(key.action.rawValue)
            bytes.append(key.modifiers)
            appendUInt16LE(&bytes, key.hidUsage)
            appendUInt16LE(&bytes, key.winVk)
            appendUInt16LE(&bytes, key.winScancode)
            appendUInt16LE(&bytes, key.macKeycode)

        case .mouseMove(.absolute(let buttons, let x, let y)):
            bytes.append(0)
            bytes.append(0)
            appendUInt16LE(&bytes, buttons)
            appendFloat32LE(&bytes, x)
            appendFloat32LE(&bytes, y)

        case .mouseMove(.relative(let buttons, let dx, let dy)):
            bytes.append(1)
            bytes.append(0)
            appendUInt16LE(&bytes, buttons)
            appendInt32LE(&bytes, dx)
            appendInt32LE(&bytes, dy)

        case .mouseButton(let btn):
            bytes.append(btn.button.rawValue)
            bytes.append(btn.action.rawValue)
            bytes.append(btn.clicks)
            bytes.append(0)
            appendFloat32LE(&bytes, btn.x)
            appendFloat32LE(&bytes, btn.y)

        case .scroll(let scroll):
            bytes.append(scroll.unit.rawValue)
            bytes.append(scroll.flags)
            appendUInt16LE(&bytes, 0)
            appendFloat32LE(&bytes, scroll.dx)
            appendFloat32LE(&bytes, scroll.dy)
        }

        return Data(bytes)
    }

    private static func readUInt16LE(_ bytes: [UInt8], offset: Int) -> UInt16 {
        UInt16(bytes[offset]) | (UInt16(bytes[offset + 1]) << 8)
    }

    private static func readUInt32LE(_ bytes: [UInt8], offset: Int) -> UInt32 {
        UInt32(bytes[offset])
            | (UInt32(bytes[offset + 1]) << 8)
            | (UInt32(bytes[offset + 2]) << 16)
            | (UInt32(bytes[offset + 3]) << 24)
    }

    private static func readInt32LE(_ bytes: [UInt8], offset: Int) -> Int32 {
        Int32(bitPattern: readUInt32LE(bytes, offset: offset))
    }

    private static func readFloat32LE(_ bytes: [UInt8], offset: Int) -> Float {
        Float(bitPattern: readUInt32LE(bytes, offset: offset))
    }

    private static func appendUInt16LE(_ bytes: inout [UInt8], _ value: UInt16) {
        bytes.append(UInt8(truncatingIfNeeded: value))
        bytes.append(UInt8(truncatingIfNeeded: value >> 8))
    }

    private static func appendUInt32LE(_ bytes: inout [UInt8], _ value: UInt32) {
        bytes.append(UInt8(truncatingIfNeeded: value))
        bytes.append(UInt8(truncatingIfNeeded: value >> 8))
        bytes.append(UInt8(truncatingIfNeeded: value >> 16))
        bytes.append(UInt8(truncatingIfNeeded: value >> 24))
    }

    private static func appendInt32LE(_ bytes: inout [UInt8], _ value: Int32) {
        appendUInt32LE(&bytes, UInt32(bitPattern: value))
    }

    private static func appendFloat32LE(_ bytes: inout [UInt8], _ value: Float) {
        appendUInt32LE(&bytes, value.bitPattern)
    }
}
