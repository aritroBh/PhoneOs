import Foundation
import Testing
@testable import JarvisKit

@Suite("About Jarvis")
struct AboutJarvisTests {
    @Test("the version names the commit when the build knows it")
    func version() {
        func words(_ info: [String: Any]?) -> String { JarvisBuild(info: info).words }
        #expect(words(["CFBundleShortVersionString": "0.1.0", "JarvisCommit": "e7bf508+"]) == "0.1.0 (e7bf508+)")
        #expect(words(["CFBundleShortVersionString": "0.1.0", "JarvisCommit": " "]) == "0.1.0")
        #expect(words(["CFBundleShortVersionString": "0.1.0", "JarvisCommit": "$(JARVIS_COMMIT)"]) == "0.1.0")
        #expect(words(["CFBundleShortVersionString": "0.1.0"]) == "0.1.0")
        #expect(words(nil) == "unknown")
    }

    /// The file the app carries.
    private func shipped() throws -> [OpenSourcePart] {
        let shell = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent()
        return try OpenSourcePart.list(from: Data(contentsOf:
            shell.appendingPathComponent("App/Jarvis/Resources/open-source.json")))
    }

    @Test("every part comes with its licence and the address of its source")
    func parts() throws {
        let parts = try shipped()
        #expect(parts.contains { $0.name == "Rust standard library" })
        // The network behind "Hey Jarvis" is no Rust package: it is listed by hand.
        #expect(parts.contains { $0.name == "LiveKit WakeWord" && $0.licence == "Apache-2.0" })
        #expect(Set(parts.map(\.id)).count == parts.count)
        for part in parts {
            #expect(!part.version.isEmpty && !part.licence.isEmpty, "\(part.id)")
            #expect(URL(string: part.source)?.scheme == "https", "\(part.id): \(part.source)")
            #expect(part.text.count > 100, "\(part.id)")
        }
    }
}
