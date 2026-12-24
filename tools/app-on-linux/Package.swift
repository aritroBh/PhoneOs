// swift-tools-version:6.0
import PackageDescription

// See README.md. The modules named like Apple's hold stand-ins: this package is for Linux only.
let package = Package(
    name: "app",
    dependencies: [.package(name: "JarvisKit", path: "../../Shell")],
    targets: [
        .target(name: "SwiftUI"),
        .target(name: "UIKit"),
        .target(name: "UserNotifications"),
        .executableTarget(
            name: "app",
            dependencies: ["SwiftUI", "UIKit", "UserNotifications",
                           .product(name: "JarvisKit", package: "JarvisKit"), .product(name: "JarvisCore", package: "JarvisKit")],
            // As project.yml sets it for the app.
            swiftSettings: [.enableExperimentalFeature("StrictConcurrency")]
        ),
    ],
    swiftLanguageModes: [.v5]
)
