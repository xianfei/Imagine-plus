// swift-tools-version: 6.2
import Foundation
import PackageDescription

let packageDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().path
let libsDir = "\(packageDir)/Libs"

let package = Package(
    name: "ImagineMac",
    platforms: [
        .macOS(.v26),
    ],
    products: [
        .executable(name: "ImagineMac", targets: ["ImagineMac"]),
    ],
    targets: [
        .testTarget(name: "ImagineMacTests", dependencies: ["ImagineMac"]),
        .target(
            name: "CImagineFFI",
            path: "Sources/CImagineFFI",
            publicHeadersPath: "include"
        ),
        .executableTarget(
            name: "ImagineMac",
            dependencies: ["CImagineFFI"],
            path: "Sources/ImagineMac",
            linkerSettings: [
                .unsafeFlags(["-L\(libsDir)", "-limagine_ffi"]),
                .linkedLibrary("c++"),
                .linkedLibrary("z"),
                .linkedLibrary("iconv"),
                .linkedFramework("AppKit"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("CoreImage"),
                .linkedFramework("ImageIO"),
                .linkedFramework("UniformTypeIdentifiers"),
            ]
        ),
    ]
)
