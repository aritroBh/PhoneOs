import Foundation
import Testing

/// The app compiles on a Mac only. This is one of its rules that a text search can check here.
@Suite("Icon sources")
struct IconSourceTests {
    @Test("no two icons have the same symbol: two cases of an enum cannot have one value, and it does not compile")
    func symbols() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis/Design/JarvisIcon.swift")
        let source = try String(contentsOf: file, encoding: .utf8)
        var names: [String: [String]] = [:]
        for match in source.matches(of: /(?m)^\s*case (\w+) = "([^"]+)"/) { names[String(match.2), default: []].append(String(match.1)) }
        #expect(names.count > 20, "the enum is written in another way now")
        #expect(names.filter { $0.value.count > 1 }.isEmpty)
    }
}
