import Foundation
import PackagePlugin

@main
struct Bcode: BuildToolPlugin {
    func createBuildCommands(context: PluginContext, target: Target) throws -> [Command] {
        let bcode = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appending(path: "bin/bcode")
        // 고친 파일이 이 target 밖에 있어도 검사해야 하므로 빌드할 때마다 도는 prebuildCommand 를 쓴다.
        return [.prebuildCommand(
            displayName: "구조 검사",
            executable: bcode,
            arguments: ["check", "--lang", "swift", "--config", try config(above: context.package.directoryURL).path],
            outputFilesDirectory: context.pluginWorkDirectoryURL)]
    }

    private func config(above package: URL) throws -> URL {
        var folder = package.standardizedFileURL
        while true {
            let file = folder.appending(path: "archcheck.toml")
            if FileManager.default.fileExists(atPath: file.path) { return file }
            if folder.path == "/" { throw NoConfig(package: package.path) }
            folder.deleteLastPathComponent()
        }
    }
}

struct NoConfig: Error, CustomStringConvertible {
    let package: String
    var description: String { "구조를 검사하지 못했습니다. \(package) 와 그 위 폴더에 archcheck.toml 이 없습니다." }
}
