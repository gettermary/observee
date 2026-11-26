// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "observee",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "observee", targets: ["observee"]),
    ],
    targets: [
        // Everything except the entry point, so tests can import it.
        .target(name: "ObserveeKit"),
        .executableTarget(name: "observee", dependencies: ["ObserveeKit"]),
        // A small app with known controls for end-to-end checks (scripts/e2e.sh). Not shipped.
        .executableTarget(name: "ObserveeFixture"),
        .testTarget(name: "ObserveeKitTests", dependencies: ["ObserveeKit"]),
    ]
)
