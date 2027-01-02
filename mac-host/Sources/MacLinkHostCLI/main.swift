import Dispatch
import Foundation
import MacLinkHostCore

let printOnce = CommandLine.arguments.contains("--print-once")
let ip = NetworkInfo.primaryLocalIPv4()
let port = MacLinkProtocol.defaultPort
let pairingCode = PairingCodeGenerator.generate()

print("============================================================")
print("MacLink macOS Host (M2-01 Skeleton) v\(MacLinkProtocol.appVersion) [proto=\(MacLinkProtocol.version)]")
print("Listen address : \(ip):\(port)")
print("Signal endpoint: ws://\(ip):\(port)\(MacLinkProtocol.signalPath)")
print("mDNS service   : \(MacLinkProtocol.mdnsServiceType)")
print("Pairing code   : \(pairingCode)  (fresh per launch)")
print("------------------------------------------------------------")
print("Notice: This is the M2-01 Swift skeleton. ScreenCaptureKit,")
print("VideoToolbox H.264, WebRTC, and CGEvent injection are planned")
print("for M2-03 through M2-06.")
print("============================================================")
fflush(stdout)

if printOnce {
    exit(0)
}

print("Running in skeleton idle mode. Press Ctrl+C to exit (or pass --print-once).")
fflush(stdout)
dispatchMain()
