import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("Odd requests", .timeLimit(.minutes(1)))
@MainActor
struct OddRequestTests {
    @Test("nothing visible is nothing to do", arguments: ["", "  \n\t ", "\u{200B}", "\u{200B}\u{2060}\u{FEFF}", "\u{202E}\u{202C}", "\u{00AD}"])
    func nothing(text: String) {
        // A word joiner, a soft hyphen or a direction mark is no white space to Foundation: it
        // started a task, and the model was asked to do "".
        let h = AppHarness("odd-empty")
        defer { h.cleanUp() }
        guard case .failure(let refusal) = h.center.start(text) else { Issue.record("a task of nothing started"); return }
        #expect(refusal == .emptyTask)
        #expect(!h.center.isBusy && h.history.isEmpty)
    }

    @Test("emoji only, one letter, other scripts and stacked accents are requests like any other",
          arguments: ["\u{1F9CA}\u{1F9CA}\u{1F9CA}", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", "x", "\u{0627}\u{0637}\u{0641}\u{0626} Wi-Fi",
                      "Z" + String(repeating: "\u{0301}", count: 300)])
    func short(text: String) async throws {
        let h = AppHarness("odd-short", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start(text) else { Issue.record("refused"); return }
        let outcome = try await value(of: task, "the task").outcome
        #expect(!outcome.summary.isEmpty)
        #expect(h.history.map(\.task) == [text], "the history changed the owner's words")
    }

    @Test("what the model would only read the beginning of is refused with a sentence, whoever asks; the longest that fits runs")
    func long() async throws {
        let h = AppHarness("odd-long", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        for count in [2_001, 100_000, 3_000_000] {
            for origin in [TaskOrigin.owner, .voice, .remote(taskId: 1, deviceId: "d", deviceName: nil)] {
                guard case .failure(let refusal) = h.center.start(String(repeating: "a", count: count), origin: origin) else { Issue.record("\(count) started"); return }
                #expect(refusal == .taskTooLong(count, limit: 2_000))
                #expect(refusal.description == "That is too long for one task: \(count) characters, and Jarvis reads at most 2000. Ask for less at once.")
            }
        }
        #expect(h.files.calls.allSatisfy { !$0.changes }, "a refused request wrote something")
        // Spaces around it do not count.
        guard case .success(let task) = h.center.start("  " + String(repeating: "a", count: 2_000) + "\n") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        #expect(h.history.first?.task.count == 2_000)
    }
}
