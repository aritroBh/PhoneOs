import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Whether a run may say that Jarvis has learned its task.
///
/// APP-8 (review of 2026-12-24): the result card said so after every success with a model call,
/// also after runs that saved nothing.
@Suite("What a run has taught Jarvis", .timeLimit(.minutes(1)))
struct LearnedRoutineTests {
    /// Runs the demo's Wi-Fi task, every question approved.
    private func run(_ coordinator: JarvisCoordinator, origin: TaskOrigin = .owner) async throws -> RunResult {
        let owner = ScriptedOwner(.init(approve: Set(RiskCategoryOption.allCases.map(\.core) + [.firstUse])))
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), origin: origin, human: owner.broker) { _ in }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            throw CancellationError()
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        return result
    }

    @Test("the owner's own task is learned once; repeating it teaches nothing new")
    func ownTask() async throws {
        let dir = scratchDirectory("learned")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let first = try await run(coordinator)
        #expect(first.modelCalls > 0 && first.learned)
        #expect(await coordinator.memorySnapshot().flows.count == 1)
        let again = try await run(coordinator)
        #expect(again.modelCalls == 0 && !again.learned)
    }

    @Test("a task heard by voice or sent by a device succeeds and teaches nothing",
          arguments: [TaskOrigin.voice, .remote(taskId: 1, deviceId: "d", deviceName: "Mac")])
    func notTheOwnersWords(origin: TaskOrigin) async throws {
        let dir = scratchDirectory("learned")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let result = try await run(coordinator, origin: origin)
        // What the card asked before: true here, although nothing was learned.
        #expect(result.outcome.status == .success && result.modelCalls > 0)
        #expect(!result.learned)
        #expect(await coordinator.memorySnapshot().flows.isEmpty)
    }

    private static func memory(_ flows: String...) -> String { #"{"flows":{"flows":[\#(flows.joined(separator: ","))]}}"# }
    private static func flow(_ id: String, successes: Int, failures: Int = 0, used: Int = 1, retired: Bool = false) -> String {
        #"{"id":"\#(id)","intent_key":"\#(id)","steps":[],"successes":\#(successes),"failures":\#(failures),"last_used_ms":\#(used),"retired":\#(retired)}"#
    }

    @Test("told from the memory before and after", arguments: [
        ("", memory(flow("a", successes: 1)), true, "the first one"),
        (memory(flow("a", successes: 1)), memory(flow("a", successes: 1)), false, "untouched"),
        (memory(flow("a", successes: 1)), memory(flow("a", successes: 2, used: 9)), false, "repeated"),
        (memory(flow("a", successes: 4)), memory(flow("a", successes: 4, failures: 1, used: 9)), false, "repeated, and it went wrong"),
        (memory(flow("a", successes: 4, failures: 5, retired: true)), memory(flow("a", successes: 1, used: 9)), true, "learned again"),
        (memory(flow("a", successes: 3)), memory(flow("a", successes: 3), flow("b", successes: 1, used: 9)), true, "a second one"),
        (memory(flow("a", successes: 1)), "", false, "an empty memory"),
        ("not json", "not json", false, "not a memory at all"),
    ])
    func beforeAndAfter(before: String, after: String, learned: Bool, what: String) {
        #expect(LearnedRoutine.wasRecorded(from: before, to: after) == learned, "\(what)")
    }
}
