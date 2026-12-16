// swift-tools-version:6.2
import Foundation
import PackageDescription

// Embed Info.plist in the binary so macOS shows our usage strings in the
// System Audio Recording and Microphone permission prompts.
let infoPlist = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent()
    .appendingPathComponent("Info.plist").path

let package = Package(
    name: "notes",
    platforms: [.macOS("14.4")],
    dependencies: [
        // Speaker diarization (milestone 6). Exact version, and only the
        // Diarizer trait: no TTS, no NeMo text engine.
        .package(url: "https://github.com/FluidInference/FluidAudio.git", exact: "0.18.7", traits: ["Diarizer"]),
    ],
    targets: [
        .executableTarget(
            name: "notes",
            dependencies: [.product(name: "FluidAudio", package: "FluidAudio")],
            path: "Sources/notes",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [
                .unsafeFlags([
                    "-Xlinker", "-sectcreate",
                    "-Xlinker", "__TEXT",
                    "-Xlinker", "__info_plist",
                    "-Xlinker", infoPlist,
                ]),
            ]
        ),
        .testTarget(
            name: "notesTests",
            dependencies: ["notes"],
            path: "Tests/notesTests",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
