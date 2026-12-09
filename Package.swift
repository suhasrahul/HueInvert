// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "HueInvert",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "HueInvert",
            path: "Sources/HueInvert",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [
                .linkedFramework("ScreenCaptureKit"),
                .linkedFramework("Metal"),
                .linkedFramework("Carbon"),
            ]
        ),
        .testTarget(
            name: "HueInvertTests",
            dependencies: ["HueInvert"],
            path: "Tests/HueInvertTests",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
