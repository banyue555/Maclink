// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "MacLinkHost",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(
            name: "MacLinkHostCore",
            targets: ["MacLinkHostCore"]
        ),
        .executable(
            name: "MacLinkHostCLI",
            targets: ["MacLinkHostCLI"]
        )
    ],
    targets: [
        .target(
            name: "MacLinkHostCore",
            path: "Sources/MacLinkHostCore"
        ),
        .executableTarget(
            name: "MacLinkHostCLI",
            dependencies: ["MacLinkHostCore"],
            path: "Sources/MacLinkHostCLI"
        ),
        .testTarget(
            name: "MacLinkHostCoreTests",
            dependencies: ["MacLinkHostCore"],
            path: "Tests/MacLinkHostCoreTests"
        )
    ]
)
