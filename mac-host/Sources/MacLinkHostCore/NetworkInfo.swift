import Darwin
import Foundation

/// Discovers local IPv4 addresses on macOS via getifaddrs with loopback fallback.
public enum NetworkInfo {
    public struct InterfaceAddress: Equatable {
        public let name: String
        public let ip: String

        public init(name: String, ip: String) {
            self.name = name
            self.ip = ip
        }
    }

    public static func localIPv4Addresses() -> [InterfaceAddress] {
        var ifaddrPointer: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddrPointer) == 0, let firstAddr = ifaddrPointer else {
            return []
        }
        defer { freeifaddrs(ifaddrPointer) }

        var results: [InterfaceAddress] = []
        var cursor: UnsafeMutablePointer<ifaddrs>? = firstAddr
        while let current = cursor {
            let interface = current.pointee
            let flags = interface.ifa_flags
            let isUp = (flags & UInt32(IFF_UP)) != 0
            let isLoopback = (flags & UInt32(IFF_LOOPBACK)) != 0

            if isUp && !isLoopback, let addrPtr = interface.ifa_addr, addrPtr.pointee.sa_family == UInt8(AF_INET) {
                var sin = addrPtr.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { $0.pointee }
                var buffer = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
                if inet_ntop(AF_INET, &sin.sin_addr, &buffer, socklen_t(INET_ADDRSTRLEN)) != nil {
                    let ip = String(cString: buffer)
                    let name = String(cString: interface.ifa_name)
                    results.append(InterfaceAddress(name: name, ip: ip))
                }
            }
            cursor = interface.ifa_next
        }
        return results
    }

    public static func primaryLocalIPv4() -> String {
        let candidates = localIPv4Addresses()
        // Prefer standard Ethernet/Wi-Fi interfaces (en0, en1, ...) with non-link-local IPv4
        if let preferred = candidates.first(where: { $0.name.hasPrefix("en") && !$0.ip.hasPrefix("169.254.") }) {
            return preferred.ip
        }
        if let nonLinkLocal = candidates.first(where: { !$0.ip.hasPrefix("169.254.") }) {
            return nonLinkLocal.ip
        }
        if let first = candidates.first {
            return first.ip
        }
        return "127.0.0.1"
    }
}
