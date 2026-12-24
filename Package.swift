// swift-tools-version: 6.0
// SwiftPM 은 레포 최상위의 Package.swift 만 읽는다. 코드는 libraries/swift 에 있다.
import PackageDescription

let package = Package(
    name: "bcode",
    products: [.plugin(name: "Bcode", targets: ["Bcode"])],
    targets: [.plugin(name: "Bcode", capability: .buildTool(), path: "libraries/swift")]
)
