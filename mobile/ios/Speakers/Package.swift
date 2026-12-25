// swift-tools-version: 6.2
import PackageDescription

// A package of its own for two reasons: an Xcode project cannot turn off the parts of FluidAudio that Hushpen does not
// use, and FluidAudio's type names stay out of the app, where the Rust core has some of the same.
let package = Package(
    name: "Speakers",
    platforms: [.iOS(.v18), .macOS(.v15)],
    products: [.library(name: "Speakers", targets: ["Speakers"])],
    dependencies: [
        .package(url: "https://github.com/FluidInference/FluidAudio.git", exact: "0.18.8", traits: ["Diarizer"]),
    ],
    targets: [
        .target(name: "Speakers", dependencies: [.product(name: "FluidAudio", package: "FluidAudio")]),
    ]
)
