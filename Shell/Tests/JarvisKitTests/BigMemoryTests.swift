import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// A learned routine as the file holds it.
private func routine(_ n: Int, steps: Int, name: String = "Turn on") -> String {
    let step = #"{"fingerprint":123456789,"role":"button","label":"\#(name)","app_bundle_id":"com.example.app","action":{"type":"tap"},"#
        + #""screen_hash_before":987654321,"place":"com.example.app"}"#
    return #"{"id":"r\#(n)","app_bundle_id":"com.example.app","intent_key":"routine number \#(n)","steps":["#
        + Array(repeating: step, count: steps).joined(separator: ",") + #"],"successes":3,"failures":0,"last_used_ms":5,"retired":false}"#
}

private func memory(routines: [String] = [], more: String = "") -> String {
    #"{"schema_version":1,"approved_apps":["com.apple.Preferences"],"flows":{"flows":["# + routines.joined(separator: ",") + "]}" + more + "}"
}

private func times(_ text: String, _ bytes: Int) -> String { String(repeating: text, count: bytes / text.utf8.count) }

@Suite("A memory file of 50 MB", .serialized, .timeLimit(.minutes(1)))
@MainActor
struct BigMemoryTests {
    private static let size = 50_000_000

    /// Runs a task over `file` as the memory and returns what the file holds afterwards.
    private func runTask(over file: String, _ name: String) async throws -> (h: AppHarness, after: String) {
        let h = AppHarness("big-memory", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        try FileManager.default.createDirectory(at: h.dir, withIntermediateDirectories: true)
        try Data(file.utf8).write(to: h.coordinator.memoryURL)
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { throw InjectedError(message: "refused") }
        #expect(try await value(of: task, name).outcome.status == .success, "\(name)")
        return (h, try String(contentsOf: h.coordinator.memoryURL, encoding: .utf8))
    }

    @Test("one text of 50 MB: the task runs, everything else is kept, and the file is small again")
    func longTexts() async throws {
        let small = routine(1, steps: 3)
        for (name, file) in [
            // What a page could make an earlier version write.
            ("a control with a name of 50 MB", memory(routines: [small, routine(2, steps: 1, name: times("Buy now ", Self.size))])),
            ("a field of a later version", memory(routines: [small], more: #","later":""# + times("x", Self.size) + "\"")),
        ] {
            let (h, after) = try await runTask(over: file, name)
            defer { h.cleanUp() }
            #expect(after.utf8.count < 100_000, "\(name): \(after.utf8.count) bytes afterwards")
            #expect(after.contains("routine number 1") && after.contains("com.apple.Preferences"), "\(name): something else was lost")
            #expect(SetAsideNotices(paths: h.coordinator.paths).unseen().isEmpty, "\(name)")
        }
    }

    @Test("millions of entries, brackets or nothing readable: set aside before it is read, the owner is told, the task runs")
    func millionsOfEntries() async throws {
        for (name, file) in [
            ("a list of six million objects", memory(more: #","later":["# + times(#"{"a":1},"#, Self.size) + "0]")),
            ("a log of 800,000 tasks", memory(more: #","log":{"entries":["# + times(#"{"task":"t","outcome":"success","summary":"Done"},"#, Self.size) + "{}]}")),
            ("brackets", times("[", Self.size)),
            ("zeros", times("\0", Self.size)),
        ] {
            let (h, after) = try await runTask(over: file, name)
            defer { h.cleanUp() }
            #expect(after.utf8.count < 100_000, "\(name): \(after.utf8.count) bytes afterwards")
            let notices = SetAsideNotices(paths: h.coordinator.paths).unseen()
            #expect(notices.count == 1 && notices[0].text.contains("What Jarvis had learned"), "\(name): \(notices)")
            let kept = try #require(notices.first?.id)
            let size = try FileManager.default.attributesOfItem(atPath: h.dir.appendingPathComponent(kept).path)[.size] as? NSNumber
            #expect(size?.intValue == file.utf8.count, "\(name): the file was not kept whole")
        }
    }

    @Test("the most Jarvis can have learned is read; what stands inside a text does not count")
    func counting() {
        let log = Array(repeating: #"{"task":"t","steps":["# + Array(repeating: #"{"action":"tap","app":"a","ok":true}"#, count: 100).joined(separator: ",")
            + #"],"outcome":"success","summary":"s","started_ms":1,"finished_ms":2,"lock_waits":0,"locked_ms":0}"#, count: 100).joined(separator: ",")
        // 200,000 values in 200 routines: more the core does not store, however long they are.
        let full = memory(routines: (0..<200).map { routine($0, steps: 110) }, more: #","log":{"entries":["# + log + "]}")
        #expect(MemorySnapshot(json: full).flows.count == 200 && MemorySnapshot(json: full).log.count == 100)
        #expect(!FileMemoryStore.holdsMoreValues(than: FileMemoryStore.maxValues / 2, Data(full.utf8)))

        func more(than limit: Int, _ text: String) -> Bool { FileMemoryStore.holdsMoreValues(than: limit, Data(text.utf8)) }
        #expect(!more(than: 3, #"{"a":[1,2]}"#) && more(than: 2, #"{"a":[1,2]}"#))
        #expect(!more(than: 1, #"{"a":"[1,2,{\"b\\\",3]"}"#), "brackets and commas of a text count")
        #expect(more(than: 1, #"{"a":"x\\","b":1}"#), "a text that ends in a backslash hides what follows it")
        #expect(!more(than: 0, ""))
    }
}
