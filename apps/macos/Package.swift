// swift-tools-version: 6.0
import PackageDescription

let settings: [SwiftSetting] = [.swiftLanguageMode(.v5)]

let package = Package(
    name: "Stickler",
    platforms: [.macOS(.v14)],
    dependencies: [
        // 0.7.2 plus Cursor(bytes:), from our fork through .swiftpm/configuration/mirrors.json (see CLAUDE.md).
        .package(url: "https://github.com/automerge/automerge-swift", revision: "72d288c81f7f93fffc77910a8ad8b92884afd1f2"),
        .package(url: "https://github.com/automerge/automerge-repo-swift", exact: "0.3.2"),
    ],
    targets: [
        // The note model, parsers and engines, with nothing but Foundation, to share with an iOS app.
        .target(name: "SticklerCore", swiftSettings: settings),
        // Stickler Server sync: the note ↔ Automerge document mapping (format/SyncFormat.md), the API and the engine.
        .target(name: "SticklerSync", dependencies: ["SticklerCore", .product(name: "Automerge", package: "automerge-swift"),
                                                     .product(name: "AutomergeRepo", package: "automerge-repo-swift")], swiftSettings: settings),
        // The Rust core (core/, specs/initiatives/rust-core.md): `core/scripts/build.sh mac` builds the XCFramework and
        // generates SticklerRust's Swift. Only the checks use it so far.
        .binaryTarget(name: "SticklerCoreFFI", path: "../../core/build/apple/SticklerCoreFFI.xcframework"),
        .target(name: "SticklerRust", dependencies: ["SticklerCoreFFI"], swiftSettings: settings),
        .target(name: "SticklerKit", dependencies: ["SticklerCore", "SticklerSync"], swiftSettings: settings),
        .executableTarget(name: "Stickler", dependencies: ["SticklerKit"], swiftSettings: settings),
        // Editor and storage checks: `swift run SticklerChecks`
        .executableTarget(name: "SticklerChecks", dependencies: ["SticklerCore", "SticklerKit", "SticklerSync", "SticklerRust"], exclude: ["Info.plist"],
                          swiftSettings: settings, linkerSettings: [
                              // automerge-repo-swift's logger force-unwraps Bundle.main.bundleIdentifier, which a bare tool lacks.
                              .unsafeFlags(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist",
                                            "-Xlinker", "Sources/SticklerChecks/Info.plist"]),
                          ]),
    ]
)
