import Foundation
import Testing
@testable import JarvisKit

/// Another app or a page can hand Jarvis a link. The app itself compiles on a Mac only, so what
/// it takes in is read from its source here: one place, two kinds of link and a file, and none
/// of them can start a task or answer a question.
@Suite("Links into the app")
struct LinkEntryTests {
    private static let shell = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    private func sources() throws -> [(name: String, lines: [String])] {
        let folders = ["App/Jarvis", "App/JarvisShared", "App/JarvisActivity"].map { Self.shell.appendingPathComponent($0) }
        return try folders.flatMap { folder in
            let files = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
            return try files.filter { $0.pathExtension == "swift" }.map { file in
                (file.lastPathComponent, try String(contentsOf: file, encoding: .utf8).split(separator: "\n").map(String.init))
            }
        }
    }

    @Test("one place takes links in, and nothing takes in an activity or a link in another way")
    func onePlace() throws {
        let files = try sources()
        #expect(files.count > 30, "the app's sources were not found under \(Self.shell.path)")
        // Every way iOS has of handing a link or a hand-over to an app.
        let ways = ["onOpenURL", "openURLContexts", "open url:", "handleOpen", "userActivity", "UserActivity", "webpageURL", "handlesExternalEvents"]
        let found = files.flatMap { file in
            file.lines.filter { line in
                !line.trimmingCharacters(in: .whitespaces).hasPrefix("//") && ways.contains { line.contains($0) }
            }.map { "\(file.name): \($0.trimmingCharacters(in: .whitespaces))" }
        }
        #expect(found == ["AppModel+Background.swift: .onOpenURL { model.opened(url: $0) }"])
    }

    @Test("that place knows a file, the widget's two links and a Shortcut's answer, and no more")
    func whatItDoes() throws {
        let lines = try #require(try sources().first { $0.name == "AppModel+Background.swift" }).lines
        let start = try #require(lines.firstIndex { $0.contains("func opened(url: URL) {") })
        let body = lines[(start + 1)...].prefix { $0 != "    }" }.map { $0.trimmingCharacters(in: .whitespaces) }
        // The file part came with backups ("Open in Jarvis"; before, files did nothing). A file
        // only opens the restore sheet, which changes nothing before the owner's touches on it
        // (`BackupRestoreTests`).
        #expect(body == ["if url.isFileURL { openBackup(url) } else if let entry = AskEntry(url: url) { open(entry) } else { native.returns.receive(url) }"])
        let backup = try #require(try sources().first { $0.name == "AppModel+Backup.swift" }).lines
        let opens = try #require(backup.firstIndex { $0.contains("func openBackup(_ file: URL) {") })
        #expect(backup[(opens + 1)...].prefix { $0 != "    }" }.last?.trimmingCharacters(in: .whitespaces) == "openedBackup = restoring(.success(file))")
        // A page cannot open the widget's links: their scheme is not registered. Of its own
        // scheme only an answer that is waited for counts (`ShortcutToolTests`).
        #expect(AskEntry.allCases.allSatisfy { $0.url.scheme != ShortcutReturns.scheme })
        for link in ["jarvis-return://type", "jarvis-return://talk", "jarvis-return://ask?task=buy", "jarvis-return://shortcut/approve", "https://example.com/ask"] {
            let url = try #require(URL(string: link))
            #expect(AskEntry(url: url) == nil && !ShortcutReturns().receive(url), "\(link)")
        }
    }

    @Test("the app registers one scheme with iOS, and no web address")
    func registered() throws {
        let project = try String(contentsOf: Self.shell.appendingPathComponent("project.yml"), encoding: .utf8)
            .split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.hasPrefix("#") }
        let at = project.indices.filter { project[$0] == "CFBundleURLSchemes:" }
        #expect(at.count == 1)
        let schemes = project[((at.first ?? 0) + 1)...].prefix { $0.hasPrefix("- ") }
        #expect(Array(schemes) == ["- \(ShortcutReturns.scheme)"])
        #expect(!project.contains { $0.contains("associated-domains") || $0.contains("applinks:") })
    }
}
