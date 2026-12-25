import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Something a task needs is missing: whoever starts it hears one sentence, and nothing of the
/// task runs (F3). On the demo backend with the real core.
@Suite("A start with something missing", .timeLimit(.minutes(1)))
@MainActor
struct StartGateTests {
    static let runnerMissing = ReadinessBlock(use: .task, missing: [
        ReadinessRow(id: .runner, title: "Runner", noun: "the runner", purpose: "Taps.", needs: ReadinessNeeds(required: [.task]),
                     state: RunnerCheck.state(.notRunning)),
    ])!
    static let sentence = "The runner is not running."

    /// A phone that counts what is asked of it.
    private final class CountingDemo: PhoneRunner {
        let calls = Mutex(0)
        private let inner = DemoPhone()

        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            calls.withLock { $0 += 1 }
            return try await inner.snapshot(includeScreenshot: includeScreenshot)
        }

        func perform(_ command: RunnerCommand) async throws -> RunnerResult {
            calls.withLock { $0 += 1 }
            return try await inner.perform(command)
        }

        func lockState() async throws -> DeviceLockState {
            calls.withLock { $0 += 1 }
            return try await inner.lockState()
        }
    }

    /// The names of the events an app got, in order.
    @MainActor
    private final class Seen {
        var names: [String] = []

        init(_ center: TaskCenter) {
            center.observe { [weak self] event in
                let name = switch event {
                case .sessionStarted: "started"
                case .session: "event"
                case .sessionFinished: "finished"
                case .sessionRefused(_, let block): "refused: \(block.sentence)"
                case .workflowStarted: "workflow started"
                case .workflowFinished: "workflow finished"
                case .workflowRefused(_, let block): "workflow refused: \(block.sentence)"
                }
                if self?.names.last != name { self?.names.append(name) }
            }
        }
    }

    @Test("a task: one refusal, no other event, no call to the phone, no history; the next start looks again")
    func task() async throws {
        let phone = CountingDemo()
        let gate = StartGate(Self.runnerMissing)
        let app = AppHarness("gate-task", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), gate: gate,
                             demoRunner: { _, _ in phone })
        defer { app.cleanUp() }
        let seen = Seen(app.center)
        let refused = try app.center.start("Turn off Wi-Fi").get()
        #expect(app.center.isBusy, "a second start could slip in while Jarvis looks")
        #expect(seen.names.isEmpty, "the task was announced before Jarvis had looked")
        #expect(try await value(of: refused, "the refused start") == .notStarted(Self.sentence))
        #expect(seen.names == ["refused: \(Self.sentence)"])
        #expect(phone.calls.withLock { $0 } == 0)
        #expect(app.history.isEmpty)
        #expect(app.owner.seen.withLock { $0.isEmpty })
        #expect(!app.center.isBusy)

        gate.block = nil // the owner started the runner
        let run = try app.center.start("Turn off Wi-Fi").get()
        let outcome = try await value(of: run, "the run")
        #expect(outcome.outcome.status == .success)
        #expect(seen.names == ["refused: \(Self.sentence)", "started", "event", "finished"])
        #expect(gate.asked == [.owner, .owner], "a start did not look for itself")
        #expect(app.history.count == 1)
    }

    @Test("stop pressed while Jarvis looks stops the task")
    func stopWhileLooking() async throws {
        let looking = Latch()
        let gate = StartGate(hang: looking)
        let app = AppHarness("gate-stop", rules: ScriptedOwner.Rules(approve: []), gate: gate)
        defer { app.cleanUp() }
        let run = try app.center.start("Turn off Wi-Fi").get()
        try await waitUntil { looking.entered == 1 }
        #expect(throws: TaskCenter.Refusal.busy) { try app.center.start("Something else").get() }
        app.center.cancelSession()
        looking.release()
        #expect(try await value(of: run, "the stopped run").outcome.status == .cancelled)
        #expect(!app.center.isBusy)
    }

    @Test("a workflow that runs a task: refused before its first step, so nothing is sent or asked")
    func workflow() async throws {
        let gate = StartGate(Self.runnerMissing)
        let app = AppHarness("gate-workflow", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), gate: gate)
        defer { app.cleanUp() }
        let seen = Seen(app.center)
        let evening = try app.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(), steps: [
            StepDraft(kind: .notify, text: "Starting"), StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
        ]))
        let refused = try app.runner.start(id: evening.id).get()
        let outcome = try await value(of: refused, "the refused workflow")
        #expect(outcome.status == .failed)
        #expect(outcome.summary == Self.sentence)
        #expect(seen.names == ["workflow refused: \(Self.sentence)"])
        #expect(app.notifier.posted.withLock { $0.isEmpty })
        #expect(app.history.isEmpty)
        #expect(app.library.workflow(id: evening.id)?.runs == 0, "a workflow that did not run counts as run")
        #expect(app.runner.progress == nil && !app.runner.isRunning && !app.center.isBusy)

        gate.block = nil
        let run = try app.runner.start(id: evening.id).get()
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(app.notifier.posted.withLock { $0 } == ["Starting"])
        #expect(seen.names.dropFirst().first == "workflow started")
    }

    /// TIME-12 of the review of 2026-12-24: a runner that was only busy for a few seconds cost a
    /// scheduled workflow the run of that day.
    @Test("a schedule whose runner is only busy tries again quietly while its window is open, and then says it")
    func schedule() async throws {
        func runner(_ state: RunnerReadiness) -> ReadinessBlock {
            ReadinessBlock(use: .task, missing: [ReadinessRow(id: .runner, title: "Runner", noun: "the runner", purpose: "Taps.",
                                                              needs: ReadinessNeeds(required: [.task]), state: RunnerCheck.state(state))])!
        }
        let gate = StartGate(runner(.stuck))
        // Saved long ago: a minute from before that is not caught up.
        let longAgo: @Sendable () -> Date = { Date(timeIntervalSince1970: 0) }
        let app = AppHarness("gate-schedule", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), libraryNow: longAgo, gate: gate)
        defer { app.cleanUp() }
        let setup = SetupService(checks: [], progress: SetupProgress(phase: .finished), phone: PhoneVersion([27]))
        // Mondays at 22:00: something for the phone, and a reminder that needs no runner.
        let plan = TriggerDraft(kind: .schedule, days: [.mon], hour: 22, minute: 0)
        let evening = try app.library.save(WorkflowDraft(name: "Evening", trigger: plan, steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let water = try app.library.save(WorkflowDraft(name: "Water", trigger: plan, steps: [StepDraft(kind: .notify, text: "Drink")]))
        let scheduler = WorkflowScheduler(library: app.library, catchUpMinutes: 15)
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC")!
        func at(_ minutes: Int) -> LocalTime {
            LocalTime(date: utc.date(from: DateComponents(year: 2026, month: 12, day: 21, hour: 22, minute: minutes))!, calendar: utc)
        }
        var now = at(0)
        app.center.observe { event in
            scheduler.heard(event, at: now)
            setup.taskEvent(event)
        }
        /// One check of the schedules, to the end of what it started.
        func check(_ minutes: Int) async throws -> String? {
            now = at(minutes)
            let started = scheduler.tick(at: now, runner: app.runner)
            try await eventually("the start is over") { !app.center.isBusy && !app.runner.isRunning }
            return started
        }
        var started: [String?] = []
        for minutes in [0, 0, 1] { started.append(try await check(minutes)) }
        #expect(Set(started.prefix(2)) == [evening.id, water.id], "the busy runner held up a workflow that needs none")
        #expect(started[2] == evening.id)
        #expect(app.notifier.posted.withLock { $0 } == ["Drink"])
        #expect(setup.refusedStarts == 0, "the owner was told although there was another try")

        // It answers again: the run of that day is not lost, and there is one.
        gate.block = nil
        #expect(try await check(2) == evening.id)
        #expect(app.library.workflow(id: evening.id)?.runs == 1)
        #expect(try await check(3) == nil)

        // A runner that never comes back is said at the last check, and one that was never
        // started at once: waiting does not help there.
        for (state, tries) in [(RunnerReadiness.stuck, 15), (.neverStarted, 1)] {
            let app = AppHarness("gate-schedule-\(tries)", libraryNow: longAgo, gate: StartGate(runner(state)))
            defer { app.cleanUp() }
            let workflow = try app.library.save(WorkflowDraft(name: "Evening", trigger: plan, steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
            let scheduler = WorkflowScheduler(library: app.library, catchUpMinutes: 15)
            let setup = SetupService(checks: [], progress: SetupProgress(phase: .finished), phone: PhoneVersion([27]))
            app.center.observe { event in
                scheduler.heard(event, at: now)
                setup.taskEvent(event)
            }
            var made = 0
            for minutes in 0...16 {
                now = at(minutes)
                if scheduler.tick(at: now, runner: app.runner) == workflow.id { made += 1 }
                try await eventually("the start is over") { !app.center.isBusy && !app.runner.isRunning }
            }
            #expect(made == tries, "\(state)")
            #expect(setup.refusedStarts == 1, "\(state)")
        }
    }

    /// `modelProblem` alone would refuse at once and name the model only; the owner would fix
    /// that and be told about the runner next.
    @Test("a missing model is said by the same look as everything else, in one sentence")
    func oneVoice() async throws {
        let model = ReadinessRow(id: .model, title: "Model", noun: "a model", purpose: "Thinks.", needs: ReadinessNeeds(required: [.task]),
                                 state: ModelCheck.state(.none))
        let gate = StartGate(ReadinessBlock(use: .task, missing: Self.runnerMissing.missing + [model]))
        let app = AppHarness("gate-one-voice", modelProblem: { "No model is installed yet." }, gate: gate)
        defer { app.cleanUp() }
        let seen = Seen(app.center)
        let both = "Two things are missing: the runner and a model."
        #expect(try await value(of: app.center.start("Turn off Wi-Fi").get(), "the refused start") == .notStarted(both))
        let evening = try app.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(), steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        #expect(try await value(of: app.runner.start(id: evening.id).get(), "the refused workflow").summary == both)
        #expect(seen.names == ["refused: \(both)", "workflow refused: \(both)"])
        // A schedule still waits for a model instead of being refused at its minute.
        #expect(app.runner.waitsForModel(evening))
    }

    @Test("a workflow without a task needs neither runner nor model")
    func workflowWithoutATask() async throws {
        let gate = StartGate(Self.runnerMissing)
        let app = AppHarness("gate-reminder", gate: gate)
        defer { app.cleanUp() }
        let water = try app.library.save(WorkflowDraft(name: "Water", trigger: TriggerDraft(), steps: [StepDraft(kind: .notify, text: "Drink")]))
        #expect(try await value(of: app.runner.start(id: water.id).get(), "the reminder").status == .succeeded)
        #expect(gate.asked.isEmpty)
    }

    @Test("on the lock screen: a start that came to nothing shows no activity and keeps nothing awake")
    func background() async throws {
        let gate = StartGate(Self.runnerMissing)
        let h = BackgroundHarness("gate-background", rules: .init(approve: [.firstUse, .systemSetting]), gate: gate)
        defer { h.cleanUp() }
        _ = try await value(of: h.app.center.start("Turn off Wi-Fi").get(), "the refused start")
        let evening = try h.app.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(), steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        _ = try await value(of: h.app.runner.start(id: evening.id).get(), "the refused workflow")
        try await h.settle()
        #expect(h.screen.now.starts == 0 && h.screen.now.history.isEmpty)
        #expect(h.running.currentRun == nil)
        #expect(h.phone.now.log.isEmpty, "it made a sound: \(h.phone.now.log)")
        try await h.expectReleased("a refused start")

        gate.block = nil
        _ = try await value(of: h.app.center.start("Turn off Wi-Fi").get(), "the run")
        try await h.settle()
        #expect(h.screen.now.starts == 1)
    }

    @Test("a Shortcut gets the sentence as its answer; on the lock screen it names nothing")
    func shortcut() async throws {
        let app = AppHarness("gate-shortcut", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), gate: StartGate(Self.runnerMissing))
        defer { app.cleanUp() }
        let seen = Seen(app.center)
        try app.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(kind: .external, key: "evening"), steps: [
            StepDraft(kind: .notify, text: "Starting"), StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
        ]))
        let desk = ExternalDesk(workflows: app.library, center: app.center, runner: app.runner,
                                scheduler: WorkflowScheduler(library: app.library, catchUpMinutes: 15))
        let task = await desk.ask("Turn off Wi-Fi", limit: .seconds(30))
        let workflow = await desk.runWorkflow("evening", limit: .seconds(30))
        #expect(task.text(phoneLocked: false) == Self.sentence)
        #expect(workflow.text(phoneLocked: false) == "Evening: \(Self.sentence)")
        #expect(task.reply(phoneLocked: false, mayReadAnswers: false).dialog == Self.sentence, "Siri may say what is missing: it is no answer")
        for answer in [task, workflow] {
            let words = answer.text(phoneLocked: true)
            #expect(words.contains("Unlock the phone and open Jarvis to see why."), "\(words)")
            #expect(!words.contains("runner") && !words.contains("Evening"), "\(words)")
        }
        #expect(seen.names == ["refused: \(Self.sentence)", "workflow refused: \(Self.sentence)"])
        #expect(app.history.isEmpty && app.notifier.posted.withLock { $0.isEmpty })
    }

    /// The words of a result go to a device that may see what Jarvis sees; any other one
    /// learns that the task failed, as for every result.
    @Test("a paired device is told the sentence; a start by the owner that came to nothing is not reported to it")
    func remote() async throws {
        let r = RemoteHarness("gate-remote", gate: StartGate(Self.runnerMissing))
        defer { r.cleanUp() }
        let paired = try await r.pairDevice()
        var permissions = try newDeviceRemotePermissions()
        permissions.seeScreenText = true
        try r.service.setPermissions(deviceId: try #require(paired.deviceId), permissions)
        try paired.send(.subscribe)
        let mark = paired.messages.count
        let own = try r.base.center.start("Turn off Wi-Fi").get()
        _ = try await value(of: own, "the owner's start")
        try paired.send(.startTask(text: "Turn off Wi-Fi"))
        let answer = try await paired.waitForMessage(after: mark) { if case .finished = $0 { true } else { false } }
        guard case .finished(let status, let summary) = answer else { return }
        #expect(status == .failed)
        #expect(summary == Self.sentence)
        let finished = paired.messages.dropFirst(mark).filter { if case .finished = $0 { true } else { false } }
        #expect(finished.count == 1, "the device heard of the owner's start: \(finished)")
    }

    @Test("by voice: Jarvis says where the reason is, starts nothing, and listens for the next request")
    func voice() async throws {
        let gate = StartGate(Self.runnerMissing)
        let h = VoiceHarness("gate-voice", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), settings: wakeOn(), gate: gate)
        defer { h.cleanUp() }
        let seen = Seen(h.app.center)
        await h.service.start()
        try await eventually("the wake word is armed") { h.wake.armed != nil }
        h.wake.hear("Hey Jarvis, turn off Wi-Fi")
        try await eventually("the refusal is said") { !h.synth.texts.isEmpty && h.service.isSettled }
        #expect(h.synth.texts == ["I cannot start yet. The reason is on your phone."])
        #expect(seen.names == ["refused: \(Self.sentence)"])
        #expect(h.specs.isEmpty)
        #expect(h.service.status.phase == .idle)

        // The same words once the runner is there.
        gate.block = nil
        h.pass(6_000)
        try await eventually("the wake word is armed again") { h.wake.armed != nil && h.service.isSettled }
        h.wake.hear("Hey Jarvis, turn off Wi-Fi")
        try await eventually("the task started") { h.specs.count == 1 }
        try await eventually("the task ends") { h.app.center.session == nil }
    }
}
