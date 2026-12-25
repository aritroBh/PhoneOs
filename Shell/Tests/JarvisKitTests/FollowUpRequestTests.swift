import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// "No, the other Anna": the core tells the model what the owner asked just before when that ended
/// in the last ten minutes. Which requests mean the one before is the core's to say
/// (`jarvis-agent/tests/follow_up.rs`); here it gets what it needs for it: when the owner asked, by
/// a clock that goes on from one run to the next, and nothing for a workflow's step. With the real
/// core.
@Suite("A request that means the one before", .timeLimit(.minutes(1)))
@MainActor
struct FollowUpRequestTests {
    private static let line = "Asked just before: "

    /// A harness whose model says at once that it is done, and what the model was shown.
    private func harness(_ name: String) -> (AppHarness, PromptLog) {
        let log = PromptLog()
        let h = AppHarness(name, demoRunner: { _, _ in PhoneWithApps() }, demoModel: { _ in OpeningModel(opens: nil, log: log) })
        return (h, log)
    }

    private func finish(_ h: AppHarness, _ text: String, _ origin: TaskOrigin = .owner) async throws {
        let run = try h.center.start(text, origin: origin, unasked: origin.unasked).get()
        #expect(try await value(of: run, "the task").outcome.status == .success)
    }

    @Test("the model is told what the owner asked just before, and the history keeps the request as it was typed")
    func theOwner() async throws {
        let (h, prompts) = harness("follow-up")
        defer { h.cleanUp() }
        try await finish(h, "Text Anna I'm late")
        #expect(prompts.all.last?.contains(Self.line) == false)
        try await finish(h, "No, the other Anna")
        let prompt = try #require(prompts.all.last)
        #expect(prompt.hasPrefix("Task: No, the other Anna\nAsked just before: \"Text Anna I'm late\" (done)\n"), "\(prompt)")
        #expect(h.history.first?.task == "No, the other Anna")
        // A request of its own is told nothing.
        try await finish(h, "Turn on Dark Mode")
        #expect(prompts.all.last?.contains(Self.line) == false)
    }

    @Test("a workflow's step was not asked for just now: it is told nothing, and no request is told of it")
    func aWorkflowsStep() async throws {
        let (h, prompts) = harness("follow-up-workflow")
        defer { h.cleanUp() }
        try await finish(h, "Text Anna I'm late")
        let workflow = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Do it again")]))
        let run = try h.runner.start(id: workflow.id, unasked: nil).get()
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(prompts.all.last?.hasPrefix("Task: Do it again\n") == true)
        #expect(prompts.all.last?.contains(Self.line) == false)
        try await finish(h, "Not that one")
        #expect(prompts.all.last?.hasPrefix("Task: Not that one\n") == true)
        #expect(prompts.all.last?.contains(Self.line) == false)
    }

    @Test("nor is one told of what the microphone or a paired device started",
          arguments: [TaskOrigin.voice, .remote(taskId: 1, deviceId: "d", deviceName: "Mac")])
    func notTheOwners(origin: TaskOrigin) async throws {
        let (h, prompts) = harness("follow-up-others")
        defer { h.cleanUp() }
        try await finish(h, "Text Anna I'm late", origin)
        try await finish(h, "No, the other Anna")
        #expect(prompts.all.last?.contains(Self.line) == false)
        // Nor is such a task told of the owner's.
        try await finish(h, "Do it again", origin)
        #expect(prompts.all.last?.contains(Self.line) == false)
    }
}
