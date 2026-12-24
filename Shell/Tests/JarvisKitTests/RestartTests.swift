import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Jarvis is killed while something runs, and opened again: what the owner finds, and that
// nothing goes on by itself. A kill ends every file call of the old process (`AppHarness.kill`),
// the relaunch is a new harness over the same folder.

/// The demo phone, counting the commands that reach it while the process that sent them lives
/// (after a `kill` the old objects still run in the test's memory; a real process does not).
private final class CountingPhone: PhoneRunner {
    private let inner: DemoPhone
    private let process: FaultyFiles?
    let commands: Counter

    final class Counter: Sendable {
        private let count = Mutex(0)
        var value: Int { count.withLock { $0 } }
        func add() { count.withLock { $0 += 1 } }
    }

    init(_ commands: Counter, of process: FaultyFiles? = nil) {
        inner = DemoPhone(delay: .zero, lockedPolls: 0)
        self.commands = commands
        self.process = process
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { try await inner.snapshot(includeScreenshot: includeScreenshot) }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        if process?.isDead != true { commands.add() }
        return try await inner.perform(command)
    }
    func lockState() async throws -> DeviceLockState { try await inner.lockState() }
    func frontBundleId() async throws -> String? { try await inner.frontBundleId() }
}

@Suite("After a restart: nothing goes on by itself, and the history says what happened", .timeLimit(.minutes(1)))
@MainActor
struct RestartTests {
    /// How many steps the file of the running task tells of.
    private func stepsOnFile(_ h: AppHarness) -> Int {
        let running = h.coordinator.paths.running
        // Not the second file of a save that is still going on.
        let files = (try? FileManager.default.contentsOfDirectory(at: running, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)) ?? []
        let steps = files.compactMap { try? JSONValue(parsing: Data(contentsOf: $0))["steps"]?.numberValue }
        return Int(steps.max() ?? 0)
    }

    @Test("killed in the middle of a task, at a question: one \"interrupted\" entry with what was asked and how far it got; no command, no question")
    func taskInterrupted() async throws {
        // The delete confirmation stays open: the task is in the middle.
        let h = AppHarness("restart-task", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start("Delete my account") else { Issue.record("refused"); return }
        try await eventually("the delete question") { h.owner.confirmCategories.contains(.delete) }
        // The question can be up a moment before the task's file tells of the step.
        try await eventually("the step on file") { stepsOnFile(h) > 0 }
        h.kill()
        _ = try await value(of: task, "the killed task")
        #expect(TaskHistoryStore(fileURL: h.coordinator.paths.history).read() == .missing, "the dead process wrote its history")

        let commands = CountingPhone.Counter()
        let again = AppHarness("restart-task", demoRunner: { _, _ in CountingPhone(commands) }, relaunchOf: h)
        let record = try #require(again.history.first, "nothing in the history says that a task ran")
        #expect(again.history.count == 1)
        #expect(record.task == "Delete my account")
        #expect(record.status == .interrupted)
        #expect(record.closedWhileRunning == true)
        #expect(record.summary.contains("nothing goes on by itself"), "\(record.summary)")
        #expect(record.steps > 0 && record.apps == [DemoPhone.bundleId], "how far it got: \(record)")
        // Nothing runs, nothing is asked, the phone is not touched.
        #expect(!again.center.isBusy && again.center.broker.pending == nil)
        #expect(commands.value == 0)
        #expect(again.owner.seen.withLock { $0.isEmpty })

        // A third launch adds nothing; a new start runs as usual.
        let third = AppHarness("restart-task", relaunchOf: h)
        #expect(third.history == [record])
        guard case .success(let next) = third.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        #expect(try await value(of: next, "the new task").outcome.status == .success)
        #expect(third.history.map(\.status) == [.success, .interrupted])
    }

    @Test("killed in a workflow, before, between and during its sessions: one entry groups them, and no later step runs")
    func workflowInterrupted() async throws {
        let h = AppHarness("restart-flow", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
            StepDraft(kind: .runTask, text: "Delete my account"),
            StepDraft(kind: .notify, text: "must not come"),
        ], onFailure: .continue))
        guard case .success(let run) = h.runner.start(id: w.id) else { Issue.record("refused"); return }
        try await eventually("the second session's question") { h.owner.confirmCategories.contains(.delete) }
        h.kill()
        _ = try await value(of: run, "the killed workflow")

        let again = AppHarness("restart-flow", relaunchOf: h)
        let entry = try #require(again.history.first { $0.isWorkflow == true }, "the workflow is not in the history: its finished session shows nowhere")
        #expect(entry.status == .interrupted && entry.closedWhileRunning == true)
        #expect(entry.workflowName == "Evening")
        let sessions = again.history.filter(\.isWorkflowSession)
        #expect(sessions.map(\.status).sorted { $0.rawValue < $1.rawValue } == [.interrupted, .success])
        #expect(entry.sessionIds?.count == 2 && Set(entry.sessionIds ?? []) == Set(sessions.map(\.id)))
        #expect(entry.steps == 2)
        #expect(again.runner.progress == nil && !again.runner.isRunning && !again.center.isBusy)
        #expect(again.notifier.posted.withLock { $0.isEmpty })
        #expect(h.notifier.posted.withLock { $0.isEmpty })

        // Killed before the first session: the entry is there, with no session.
        let early = AppHarness("restart-flow-early", rules: ScriptedOwner.Rules(yes: nil))
        defer { early.cleanUp() }
        let asks = try early.library.save(WorkflowDraft(name: "Asks", steps: [StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .notify, text: "no")]))
        guard case .success(let waiting) = early.runner.start(id: asks.id) else { Issue.record("refused"); return }
        try await eventually("the question") { early.center.broker.pending != nil }
        early.kill()
        _ = try await value(of: waiting, "the killed workflow")
        let after = AppHarness("restart-flow-early", relaunchOf: early)
        #expect(after.history.map(\.status) == [.interrupted])
        #expect(after.history.first?.sessionIds == [])
        #expect(after.center.broker.pending == nil, "the question of the dead run is open")
    }

    @Test("a task that ended and was saved stays what it was, wherever its end was cut off")
    func killedAtEveryStepOfTheEnd() async throws {
        // How many file calls a whole run makes.
        let whole = AppHarness("restart-count")
        defer { whole.cleanUp() }
        guard case .success(let counted) = whole.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: counted, "the counted run")
        let calls = whole.files.calls.count
        #expect(calls > 5)

        var actedAt = 0
        for step in 0..<calls {
            let files = FaultyFiles(.kill, at: step)
            let commands = CountingPhone.Counter()
            let h = AppHarness("restart-step-\(step)", demoRunner: { _, _ in CountingPhone(commands, of: files) }, files: files)
            defer { h.cleanUp() }
            guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
            _ = try await value(of: task, "the run killed at call \(step)")
            let acted = commands.value > 0
            actedAt += acted ? 1 : 0
            let again = AppHarness("restart-step", relaunchOf: h)
            let history = again.history
            #expect(history.count <= 1, "call \(step): \(history)")
            if acted { #expect(history.count == 1, "call \(step) of \(whole.files.calls[step]): the task acted and is not in the history") }
            #expect(history.allSatisfy { $0.status == .success || $0.closedWhileRunning == true }, "call \(step): \(history)")
            // The relaunch works, and the entries of both runs are there once.
            guard case .success(let next) = again.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
            #expect(try await value(of: next, "the run after").outcome.status == .success, "call \(step)")
            #expect(again.history.count == history.count + 1, "call \(step)")
        }
        #expect(actedAt > 5, "the kills came before the task did anything: \(whole.files.calls)")
    }
}
