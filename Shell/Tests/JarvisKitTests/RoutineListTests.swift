import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The owner's list of learned routines (FLOW-15 of the review of 2026-12-24: there was no way to
/// see what Jarvis does without the model, or to be rid of one that does the wrong thing), and what
/// a workflow gets from a learned step (RUN-13).
@Suite("The owner's list of learned tasks", .timeLimit(.minutes(1)))
struct RoutineListTests {
    private static let task = "Turn off Wi-Fi"

    /// The demo phone; `whileItRuns` is waited for before its first command.
    private struct WatchedPhone: PhoneRunner {
        let phone = DemoPhone()
        let whileItRuns: @Sendable () async -> Void

        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            try await phone.snapshot(includeScreenshot: includeScreenshot)
        }

        func perform(_ command: RunnerCommand) async throws -> RunnerResult {
            await whileItRuns()
            return try await phone.perform(command)
        }
    }

    private func coordinator(_ dir: URL, files: any FileLayer = DiskFiles(),
                             demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)? = nil) -> JarvisCoordinator {
        JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, agentBundleIds: [], tools: nil,
                          configuration: DriverConfiguration(), demoDelay: .zero, demoLockedPolls: 0, maxLockedWaitOverrideMs: nil,
                          viewerFrames: ViewerFrameStore(), approvalFrames: ApprovalFrameStore(), demoRunner: demoRunner, files: files)
    }

    private func run(_ coordinator: JarvisCoordinator, task: String = Self.task, skill: SkillContext? = nil) async throws -> RunResult {
        let outcome = await coordinator.run(task: task, settings: JarvisSettings(), skill: skill, human: FakeGate()) { _ in }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            throw CancellationError()
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        return result
    }

    @Test("it says at which words, in which app and what; a forgotten task is the model's again, and the apps the owner allowed stay allowed")
    func seenAndForgotten() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = coordinator(dir)
        #expect(try await coordinator.routines().isEmpty)
        _ = try await run(coordinator)
        #expect(try await run(coordinator).modelCalls == 0)
        let names = Dictionary(uniqueKeysWithValues: coordinator.knownApps.map { ($0.bundleId, $0.name) })
        let routine = try #require(try await coordinator.routines(appNames: names).first)
        #expect(routine.words == Self.task && routine.app == DemoPhone.bundleId && routine.uses == 2 && !routine.retired)
        #expect(routine.steps.count >= 2 && routine.steps.contains { $0.contains("\u{201C}Wi-Fi") }, "\(routine.steps)")

        let allowed = await coordinator.memorySnapshot().approvedApps
        #expect(!allowed.isEmpty)
        try await coordinator.forgetRoutines(["another one"])
        #expect(try await coordinator.routines().count == 1)
        try await coordinator.forgetRoutines([routine.id])
        #expect(try await coordinator.routines().isEmpty)
        #expect(await coordinator.memorySnapshot().approvedApps == allowed)
        #expect(try await run(coordinator).modelCalls > 0, "done as learned although it was forgotten")

        // All there are.
        #expect(try await coordinator.routines().count == 1)
        try await coordinator.forgetAllRoutines()
        #expect(try await coordinator.routines().isEmpty)
    }

    /// A run keeps the memory it began with and saves all of it at its end.
    @Test("a task forgotten while it runs does not come back when the run ends")
    func forgottenDuringARun() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        let forget = Mutex<(@Sendable () async -> Void)?>(nil)
        let coordinator = coordinator(dir) { _, _ in
            WatchedPhone { if let forget = forget.withLock({ $0.take() }) { await forget() } }
        }
        _ = try await run(coordinator)
        forget.withLock {
            $0 = { do { try await coordinator.forgetAllRoutines() } catch { Issue.record(error) } }
        }
        let result = try await run(coordinator)
        #expect(result.modelCalls == 0 && result.memory == .saved && forget.withLock { $0 == nil })
        #expect(try await coordinator.routines().isEmpty)
        // The next run may learn it again: only runs that were going on leave it out.
        _ = try await run(coordinator)
        #expect(try await coordinator.routines().count == 1)
    }

    /// PRIV-4: the dialog said "Jarvis forgets its phrases and how to do it", and the same words
    /// still did what the skill had done. PRIV-7: nor did switching it off change that.
    @Test("what was learned for a skill goes when the skill is deleted or switched off", arguments: [true, false])
    func skillsRoutines(deleted: Bool) async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = coordinator(dir)
        let library = SkillLibrary(fileURL: coordinator.paths.skills)
        _ = try await run(coordinator)
        let id = try #require(try await coordinator.routines().first?.id)
        let skill = try library.promote(flowId: id, memoryJSON: await coordinator.memoryJSON(), name: "Wi-Fi off")
        #expect(try await run(coordinator).modelCalls == 0)

        if deleted {
            try await coordinator.deleteSkill(id: skill.id, from: library)
            #expect(library.skills.isEmpty)
        } else {
            try await coordinator.forgetRoutines(of: skill)
        }
        #expect(try await coordinator.routines().isEmpty)
        #expect(try await run(coordinator).modelCalls > 0, "done as learned although the owner did not want it any more")
    }

    @Test("a skill whose learned way cannot be forgotten is not deleted either")
    func skillStaysOnAFullDisk() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await run(coordinator(dir))
        let full = coordinator(dir, files: FaultyFiles { _, call in if case .write = call { .full } else { nil } })
        let library = SkillLibrary(fileURL: full.paths.skills)
        let id = try #require(try await full.routines().first?.id)
        let skill = try library.promote(flowId: id, memoryJSON: await full.memoryJSON(), name: "Wi-Fi off")
        await #expect(throws: (any Error).self) { try await full.deleteSkill(id: skill.id, from: library) }
        #expect(library.skills.map(\.id) == [skill.id])
        #expect(try await full.routines().count == 1)
    }

    /// The demo's model follows a script. It began at the first step, on the page the learned
    /// steps had already opened.
    @Test("the demo answers its first question a second time too")
    func demoAsksAgain() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = coordinator(dir)
        let first = try await run(coordinator, task: TryIt.task)
        let second = try await run(coordinator, task: TryIt.task)
        #expect(first.outcome.summary.contains(DemoPhone.version) && second.outcome.summary == first.outcome.summary)
        #expect(second.modelCalls == 1 && first.modelCalls > 1)
    }

    @Test("when the file cannot be written the task is still learned, and the owner hears of it")
    func fullDisk() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await run(coordinator(dir))
        let full = coordinator(dir, files: FaultyFiles { _, call in if case .write = call { .full } else { nil } })
        await #expect(throws: (any Error).self) { try await full.forgetAllRoutines() }
        #expect(try await coordinator(dir).routines().count == 1)
    }

    @Test("what an older Jarvis stored and this one does not keep leaves the file at the launch, once")
    func cleanedAtTheLaunch() async throws {
        let dir = scratchDirectory("routine-list")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = coordinator(dir)
        #expect(await coordinator.cleanMemory() == false, "there is no file yet")
        let old = #"{"schema_version":1,"approved_apps":["com.example.net"],"flows":{"flows":[{"id":"x","app_bundle_id":"com.example.net","intent_key":"connect cafenet password swordfish","steps":[{"app_bundle_id":"com.example.net","action":{"type":"open_app","app":"com.example.net"}}]}]}}"#
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(old.utf8).write(to: coordinator.memoryURL)
        // While the phone is locked nothing can be read, and nothing is changed.
        let locked = self.coordinator(dir, files: FaultyFiles { _, call in if case .read = call { .ioError } else { nil } })
        #expect(await locked.cleanMemory() == false)
        #expect(try Data(contentsOf: coordinator.memoryURL) == Data(old.utf8))
        await #expect(throws: (any Error).self) { try await locked.routines() }

        #expect(await coordinator.cleanMemory())
        let cleaned = String(decoding: try Data(contentsOf: coordinator.memoryURL), as: UTF8.self)
        #expect(!cleaned.contains("swordfish") && cleaned.contains("com.example.net"))
        #expect(await coordinator.cleanMemory() == false, "cleaned twice")
    }

    /// "Done (saved routine)." is no answer to "is it off?".
    @Test("a workflow's condition reads what this run found; a step nobody reads is done as learned")
    @MainActor
    func answersForAWorkflow() async throws {
        let h = AppHarness("routine-answers", rules: .init(approve: Set(RiskCategoryOption.allCases.map(\.core) + [.firstUse])))
        defer { h.cleanUp() }
        _ = try await run(h.coordinator)
        let sessions = Mutex<[(wantsAnswer: Bool, modelCalls: Int)]>([])
        h.center.observe { event in
            guard case .sessionFinished(let session, .finished(_, let result)) = event else { return }
            sessions.withLock { $0.append((session.wantsAnswer, result.modelCalls)) }
        }
        let off = StepDraft(kind: .runTask, text: Self.task)
        let reads = StepDraft(kind: .stopUnless, condition: .lastSummaryContains, conditionText: "Wi-Fi")
        let done = StepDraft(kind: .notify, text: "done")
        for (steps, wants) in [([off, reads, done], true), ([off, done], false)] {
            let w = try h.library.save(WorkflowDraft(name: "Off", steps: steps))
            guard case .success(let task) = h.runner.start(id: w.id) else {
                Issue.record("refused")
                return
            }
            let outcome = try await value(of: task, "the run to end")
            #expect(outcome.status == .succeeded, "\(outcome)")
            let session = try #require(sessions.withLock { $0.last })
            #expect(session.wantsAnswer == wants && (session.modelCalls > 0) == wants, "\(session)")
        }
        #expect(sessions.withLock { $0.count } == 2)
    }
}
