// swift-tools-version:5.7
import PackageDescription

let package = Package(
  name: "joshua-phone",
  platforms: [.iOS(.v16)],
  products: [.library(name: "joshua-phone", type: .static, targets: ["joshua-phone"])],
  dependencies: [.package(name: "Tauri", path: "../.tauri/tauri-api")],
  targets: [
    .target(name: "joshua-phone", dependencies: [.byName(name: "Tauri")], path: "Sources")
  ]
)
