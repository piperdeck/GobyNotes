// swift-tools-version: 6.0
import PackageDescription

let settings: [SwiftSetting] = [.swiftLanguageMode(.v5)]

let package = Package(
    name: "Goby",
    platforms: [.macOS(.v14)],
    // Updates from GitHub Releases (specs/initiatives/ota-updates.md).
    dependencies: [.package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0")],
    targets: [
        // The note model, parsers and engines, with nothing but Foundation, to share with an iOS app.
        // The Rust core (core/, specs/initiatives/rust-core.md): `core/scripts/build.sh mac` builds the XCFramework and
        // generates GobyRust's Swift.
        .binaryTarget(name: "GobyCoreFFI", path: "../../core/build/apple/GobyCoreFFI.xcframework"),
        .target(name: "GobyRust", dependencies: ["GobyCoreFFI"], swiftSettings: settings),
        // The model; its notes' files are read and written by the core.
        .target(name: "GobyCore", dependencies: ["GobyRust"], swiftSettings: settings),
        // Goby Server sync, on the core: the account, the connection, and the store as the core's host.
        .target(name: "GobySync", dependencies: ["GobyCore", "GobyRust"], swiftSettings: settings),
        .target(name: "GobyKit", dependencies: ["GobyCore", "GobySync", "GobyRust", .product(name: "Sparkle", package: "Sparkle")], swiftSettings: settings),
        .executableTarget(name: "Goby", dependencies: ["GobyKit"], swiftSettings: settings),
        // Editor and storage checks: `swift run GobyChecks`
        .executableTarget(name: "GobyChecks", dependencies: ["GobyCore", "GobyKit", "GobySync", "GobyRust"],
                          swiftSettings: settings),
    ]
)
