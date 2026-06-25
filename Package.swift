// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "LogPouch",
    platforms: [.iOS(.v13)],
    products: [
        .library(name: "LogPouch", targets: ["LogPouch"]),
    ],
    targets: [
        .binaryTarget(
            name: "LogPouchCore",
            path: "ios/Binary/LogPouchCore.xcframework"
        ),
        .target(
            name: "LogPouch",
            dependencies: ["LogPouchCore"],
            path: "ios/Sources/LogPouch"
        ),
        .testTarget(
            name: "LogPouchTests",
            dependencies: ["LogPouch"],
            path: "ios/Tests/LogPouchTests"
        ),
    ]
)
