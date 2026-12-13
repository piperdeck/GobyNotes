// swift-tools-version: 6.0
import PackageDescription

let settings: [SwiftSetting] = [.swiftLanguageMode(.v5)]

let package = Package(
    name: "Stickler",
    platforms: [.macOS(.v14)],
    targets: [
        // The note model, parsers and engines, with nothing but Foundation, to share with an iOS app.
        // The Rust core (core/, specs/initiatives/rust-core.md): `core/scripts/build.sh mac` builds the XCFramework and
        // generates SticklerRust's Swift.
        .binaryTarget(name: "SticklerCoreFFI", path: "../../core/build/apple/SticklerCoreFFI.xcframework"),
        .target(name: "SticklerRust", dependencies: ["SticklerCoreFFI"], swiftSettings: settings),
        // The model; its notes' files are read and written by the core.
        .target(name: "SticklerCore", dependencies: ["SticklerRust"], swiftSettings: settings),
        // Stickler Server sync, on the core: the account, the connection, and the store as the core's host.
        .target(name: "SticklerSync", dependencies: ["SticklerCore", "SticklerRust"], swiftSettings: settings),
        .target(name: "SticklerKit", dependencies: ["SticklerCore", "SticklerSync", "SticklerRust"], swiftSettings: settings),
        .executableTarget(name: "Stickler", dependencies: ["SticklerKit"], swiftSettings: settings),
        // Editor and storage checks: `swift run SticklerChecks`
        .executableTarget(name: "SticklerChecks", dependencies: ["SticklerCore", "SticklerKit", "SticklerSync", "SticklerRust"],
                          swiftSettings: settings),
    ]
)
