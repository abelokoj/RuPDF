// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "RuPDF",
    platforms: [
        .iOS(.v14),
        .macOS(.v12),
    ],
    products: [
        .library(
            name: "RuPDF",
            targets: ["RuPDF"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "CRuPDF",
            path: "RuPDF.xcframework"
        ),
        .target(
            name: "RuPDF",
            dependencies: ["CRuPDF"],
            path: "Sources/RuPDF"
        ),
    ]
)
