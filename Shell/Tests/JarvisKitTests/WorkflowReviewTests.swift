import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// The findings of docs/reviews/2026-12-24/skills-workflows.md (WF-1 to WF-16) and what was
// found near them. Each test failed before its fix.

private let utc: Calendar = {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    return calendar
}()

/// Monday 2026-11-23 plus `day` days, `hour:minute` UTC.
private func at(_ hour: Int, _ minute: Int, day: Int = 0) -> LocalTime {
    LocalTime(date: utc.date(from: DateComponents(year: 2026, month: 11, day: 23 + day, hour: hour, minute: minute))!, calendar: utc)
}

private func daily(_ name: String, _ hour: Int, _ minute: Int, _ steps: [StepDraft]? = nil) -> WorkflowDraft {
    WorkflowDraft(name: name, trigger: TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: hour, minute: minute),
                  steps: steps ?? [StepDraft(kind: .notify, text: name.lowercased())])
}

private let long = Date(timeIntervalSince1970: 0)

// MARK: - WF-1

@Suite("The run view can always be left (WF-1)", .timeLimit(.minutes(1)))
@MainActor
struct RunCoverTests {
    /// What the app's model does with the events: the covers, the live run, and whether
    /// something runs.
    @MainActor
    private final class Screen {
        var covers = RunCovers()
        var live = LiveRun()
        let center: TaskCenter

        init(_ center: TaskCenter) {
            self.center = center
            center.observe { [weak self] event in
                guard let self else { return }
                self.covers.apply(event)
                switch event {
                case .sessionStarted(let session): self.live = LiveRun(task: session.text)
                case .session(_, let e): self.live.apply(e)
                case .workflowStarted: self.live = LiveRun()
                case .sessionFinished, .workflowFinished, .sessionRefused, .workflowRefused: break
                }
            }
        }

        var controls: LiveRun.Controls { live.controls(isBusy: center.isBusy) }
    }

    @Test("a workflow that starts over a finished task's result is what the owner sees, and nothing is left without a way out")
    func workflowOverAResult() async throws {
        let h = AppHarness("cover")
        defer { h.cleanUp() }
        let screen = Screen(h.center)
        let note = try h.library.save(WorkflowDraft(name: "Morning note", steps: [StepDraft(kind: .notify, text: "Good morning")]))
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else {
            Issue.record("refused")
            return
        }
        #expect(screen.covers.shown == .task)
        #expect(screen.controls == .stop)
        _ = try await value(of: task, "the task to end")
        #expect(screen.controls == .leave(runAgain: true), "the result cannot be left")

        // The result stays open; the schedule (or an automation, or a paired device) starts one.
        guard case .success(let run) = h.runner.start(id: note.id) else {
            Issue.record("refused")
            return
        }
        #expect(screen.covers.shown == .workflow, "the old result covers the workflow that runs")
        _ = try await value(of: run, "the workflow to end")
        #expect(screen.covers.shown == .workflow)
        #expect(screen.controls == .leave(runAgain: false), "nothing runs, and the run view offers only Stop")
        screen.covers.leave(.workflow)
        #expect(screen.covers.shown == nil, "something comes back after the last view was left")
    }

    @Test("a task that starts over a workflow's outcome is in front; leaving it shows the outcome again")
    func taskOverAnOutcome() async throws {
        let h = AppHarness("cover-2")
        defer { h.cleanUp() }
        let screen = Screen(h.center)
        let w = try h.library.save(WorkflowDraft(name: "Two", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        guard case .success(let run) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        try await eventually("the workflow's session") { h.center.session != nil }
        #expect(screen.covers.shown == .workflow, "a workflow's own session took the workflow's view away")
        _ = try await value(of: run, "the workflow to end")
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else {
            Issue.record("refused")
            return
        }
        #expect(screen.covers.shown == .task)
        _ = try await value(of: task, "the task to end")
        screen.covers.leave(.task)
        #expect(screen.covers.shown == .workflow)
    }

    /// GAP-8: a workflow's page had only the list of the elements, and nothing after a task's end.
    /// One Live view serves the tasks of a workflow and tasks of their own (`RunScreen`); the page
    /// shows it for its own tasks only.
    @Test("a workflow's page shows the task that runs in it, then its replay until the next; no other task, and nothing before a step")
    func liveViewOfAWorkflow() async throws {
        let h = AppHarness("workflow-live")
        defer { h.cleanUp() }
        let screen = RunScreen()
        /// What the page of the workflow shows after each event: the task and how far it is.
        var seen: [String] = []
        h.center.observe { [weak runner = h.runner] event in
            switch event {
            case .sessionStarted(let session):
                screen.reset(to: LiveRun(task: session.text), of: session.origin.workflow?.runId, viewer: LiveViewModel())
            case .session(_, let e): screen.apply(e)
            case .workflowStarted: screen.reset(viewer: LiveViewModel())
            case .sessionFinished, .workflowFinished, .sessionRefused, .workflowRefused: break
            }
            guard let page = runner?.progress else { return }
            let now = screen.belongs(to: page) ? "\(screen.live.task): \(screen.live.result == nil ? "live" : "replay")" : "nothing"
            if seen.last != now { seen.append(now) }
        }
        let steps = ["Turn off Wi-Fi", "Turn on Wi-Fi"]
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runTask, text: steps[0]), StepDraft(kind: .notify, text: "Off"), StepDraft(kind: .runTask, text: steps[1]),
        ]))
        guard case .success(let run) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        _ = try await value(of: run, "the workflow to end")
        #expect(seen.drop { $0 == "nothing" } == steps.flatMap { ["\($0): live", "\($0): replay"] }[...], "\(seen)")
        let page = try #require(h.runner.progress)
        #expect(screen.belongs(to: page) && !screen.timeline.steps.isEmpty, "after the end the last task can be played again")

        // A task of its own over the open outcome is no part of that page, also once it has ended.
        guard case .success(let task) = h.center.start(steps[0]) else {
            Issue.record("refused")
            return
        }
        #expect(screen.live.task == steps[0] && !screen.belongs(to: page))
        _ = try await value(of: task, "the task to end")
        #expect(screen.live.result != nil && !screen.belongs(to: page))

        // The owner left the page, or the workflow runs once more: nothing of the run before.
        screen.reset(to: LiveRun(task: steps[0]), of: page.runId, viewer: LiveViewModel())
        #expect(screen.belongs(to: page))
        screen.reset(viewer: LiveViewModel())
        #expect(!screen.belongs(to: page))
        // A task that ended before its first step has nothing to look at.
        screen.reset(to: LiveRun(task: steps[0]), of: page.runId, viewer: LiveViewModel())
        screen.apply(try #require(TaskRunOutcome.stoppedBeforeStart.endOfNoRun))
        #expect(screen.live.result != nil && !screen.belongs(to: page))
    }

    @Test("a tapped notification brings up what runs, over whatever was left open; a view on its way out keeps its content")
    func shown() {
        var covers = RunCovers()
        #expect(covers.shown == nil)
        covers.show(.task)
        covers.show(.workflow)
        #expect(covers.shown == .workflow && !covers.task, "the open result covers the workflow with the question")
        covers.leave(.workflow)
        #expect(covers.shown == nil && covers.last == .workflow, "the view changes while it goes away")
        covers.show(.task)
        #expect(covers.shown == .task && covers.last == .task)
    }

    /// The run view of a workflow shows what the runner remembers of it. Without that it has
    /// nothing to show and no button.
    @Test("a workflow that did not start leaves the outcome on the screen as it was, with its way out")
    func refusedOverAnOutcome() async throws {
        let gate = StartGate()
        let h = AppHarness("cover-refused", gate: gate)
        defer { h.cleanUp() }
        let screen = Screen(h.center)
        let note = try h.library.save(WorkflowDraft(name: "Morning note", steps: [StepDraft(kind: .notify, text: "Good morning")]))
        let evening = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        _ = try await value(of: h.runner.start(id: note.id).get(), "the first workflow")
        let outcome = try #require(h.runner.progress)
        #expect(!outcome.isRunning)

        // The outcome stays open; a schedule or Siri starts one that needs the runner.
        gate.block = StartGateTests.runnerMissing
        #expect(try await value(of: h.runner.start(id: evening.id).get(), "the refused workflow").status == .failed)
        #expect(screen.covers.shown == .workflow)
        #expect(h.runner.progress == outcome, "the open view lost what it shows: \(String(describing: h.runner.progress))")
        #expect(!h.runner.isRunning)
    }

    @Test("Stop is there exactly while something runs")
    func controls() {
        #expect(LiveRun().controls(isBusy: false) == .leave(runAgain: false))
        #expect(LiveRun().controls(isBusy: true) == .stop)
        // Started, and the first event is not there yet.
        #expect(LiveRun(task: "Turn off Wi-Fi").controls(isBusy: true) == .stop)
        // The run ended without a word (its events were lost): the owner still gets out.
        var lost = LiveRun(task: "Turn off Wi-Fi")
        lost.status = .driving
        #expect(lost.controls(isBusy: false) == .leave(runAgain: true))
    }
}

// MARK: - A start that comes to nothing

@Suite("A workflow that does not start because something is missing", .timeLimit(.minutes(1)))
@MainActor
struct RefusedWorkflowTests {
    @Test("nothing of it is in Activity, also not after Jarvis was closed and opened again")
    func leavesNothing() async throws {
        let h = AppHarness("refused-leaves-nothing", gate: StartGate(StartGateTests.runnerMissing))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        #expect(try await value(of: h.runner.start(id: w.id).get(), "the refused workflow").status == .failed)
        #expect(h.history.isEmpty)
        h.kill()
        let relaunched = AppHarness("refused-leaves-nothing", relaunchOf: h)
        #expect(relaunched.history.isEmpty, "a workflow that never began is listed: \(relaunched.history.map(\.summary))")
    }

    @Test("closed while Jarvis still looks: nothing ran, so nothing is listed")
    func closedWhileLooking() async throws {
        let looking = Latch()
        let h = AppHarness("refused-closed", gate: StartGate(hang: looking))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let run = try h.runner.start(id: w.id).get()
        try await waitUntil { looking.entered == 1 }
        h.kill()
        let relaunched = AppHarness("refused-closed", relaunchOf: h)
        #expect(relaunched.history.isEmpty, "\(relaunched.history.map(\.summary))")
        run.cancel()
        looking.release()
        _ = try await value(of: run, "the first process's run")
    }

    @Test("cut off after it began, it is listed as interrupted, as before")
    func cutOff() async throws {
        let h = AppHarness("refused-cut-off", gate: StartGate())
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .wait, waitSeconds: 600), StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
        ]))
        let run = try h.runner.start(id: w.id).get()
        try await eventually("the wait") { if case .waiting? = h.runner.progress?.activity { true } else { false } }
        h.kill()
        let relaunched = AppHarness("refused-cut-off", relaunchOf: h)
        #expect(relaunched.history.map(\.task) == ["Evening"])
        #expect(!relaunched.runner.isRunning && !relaunched.center.isBusy, "something runs by itself after a restart")
        h.runner.cancel()
        _ = try await value(of: run, "the first process's run")
    }
}

// MARK: - WF-4

@Suite("One run for one scheduled minute, whoever starts it (WF-4)", .timeLimit(.minutes(1)))
@MainActor
struct OneRunPerMinuteTests {
    private final class Now: Sendable {
        let time: Mutex<LocalTime>
        init(_ time: LocalTime) { self.time = Mutex(time) }
        func set(_ new: LocalTime) { time.withLock { $0 = new } }
        var value: LocalTime { time.withLock { $0 } }
    }

    private func scheduler(_ h: AppHarness, _ now: Now, file: Bool = true, clock: any MonotonicClock = SystemMonotonicClock()) -> WorkflowScheduler {
        let scheduler = WorkflowScheduler(library: h.library, stateURL: file ? h.coordinator.paths.workflowSchedule : nil, files: h.files, clock: clock)
        h.center.observe { scheduler.heard($0, at: now.value) }
        return scheduler
    }

    private func run(_ h: AppHarness, _ id: String, origin: TaskOrigin = .owner) async throws {
        guard case .success(let task) = h.runner.start(id: id, origin: origin) else {
            Issue.record("refused")
            return
        }
        _ = try await value(of: task, "the run to end")
    }

    @Test("started by an automation, a phrase, Run now or a paired device in its minute: the schedule does not start it again")
    func startedByOthers() async throws {
        for origin in [TaskOrigin.owner, .remote(taskId: 1, deviceId: "d", deviceName: "Mac")] {
            let h = AppHarness("one-run", libraryNow: { long })
            defer { h.cleanUp() }
            let w = try h.library.save(daily("Morning", 7, 30))
            let now = Now(at(7, 30))
            let s = scheduler(h, now)
            try await run(h, w.id, origin: origin)
            #expect(s.tick(at: at(7, 31), runner: h.runner) == nil, "the same minute ran twice")
            // Jarvis is opened later, inside the window.
            let relaunched = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule)
            #expect(relaunched.tick(at: at(7, 33), runner: h.runner) == nil, "the same minute ran twice after a relaunch")
            #expect(relaunched.tick(at: at(7, 30, day: 1), runner: h.runner) == w.id, "the next day's run is lost")
            try await eventually("the next day's run") { !h.runner.isRunning }
        }
    }

    @Test("Run now after the owner's own task held the schedule back: one run")
    func runNowInsideTheWindow() async throws {
        let h = AppHarness("one-run-held", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0))
        let blocker = try h.library.save(WorkflowDraft(name: "Blocker", steps: [StepDraft(kind: .wait, waitSeconds: 600)]))
        let now = Now(at(8, 0))
        let s = scheduler(h, now)
        guard case .success(let blocking) = h.runner.start(id: blocker.id) else {
            Issue.record("refused")
            return
        }
        #expect(s.tick(at: at(8, 0), runner: h.runner) == nil)
        h.runner.cancel()
        _ = try await value(of: blocking, "the blocker to end")
        now.set(at(8, 5))
        try await run(h, w.id)
        #expect(s.tick(at: at(8, 6), runner: h.runner) == nil, "Run now and the schedule both ran it")
    }

    @Test("a run by hand before the minute, or of another workflow, takes nothing from the schedule")
    func earlierRunsDoNotCount() async throws {
        let h = AppHarness("one-run-early", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 7, 30))
        let other = try h.library.save(daily("Other", 7, 30))
        let now = Now(at(7, 20))
        let s = scheduler(h, now)
        try await run(h, w.id)
        now.set(at(7, 30))
        try await run(h, other.id)
        #expect(s.tick(at: at(7, 30), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        #expect(s.tick(at: at(7, 31), runner: h.runner) == nil)
        #expect(h.notifier.posted.withLock { $0 } == ["morning", "other", "morning"])
    }

    @Test("the automation comes seconds after the schedule started it: it is told so, also after a relaunch; a run by hand is not held against it")
    func automationAfterTheSchedule() async throws {
        let h = AppHarness("one-run-reverse", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0))
        let now = Now(at(8, 0))
        let s = scheduler(h, now)
        #expect(s.externalRefusal(w, at: at(8, 0)) == nil, "refused before anything ran")
        #expect(s.tick(at: at(8, 0), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        #expect(s.externalRefusal(w, at: at(8, 0)) == .startedBySchedule(workflow: "Morning"), "the automation runs it a second time")
        let relaunched = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule)
        #expect(relaunched.externalRefusal(w, at: at(8, 1)) != nil)
        // A few minutes later it is the owner's wish: an automation comes at its minute.
        #expect(s.externalRefusal(w, at: at(8, 5)) == nil, "the owner starts the shortcut by hand and nothing happens")
        #expect(s.externalRefusal(w, at: at(8, 30)) == nil)
        // The next day the automation is first, then the owner asks Siri for it again.
        now.set(at(8, 0, day: 1))
        #expect(s.externalRefusal(w, at: at(8, 0, day: 1)) == nil)
        try await run(h, w.id)
        #expect(s.externalRefusal(w, at: at(8, 5, day: 1)) == nil, "a run the owner asked for blocks the next one")
    }

    @Test("Jarvis was opened late and caught up: what counts is when the schedule really started it")
    func automationAfterACatchUp() async throws {
        let h = AppHarness("one-run-late", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0))
        let s = scheduler(h, Now(at(8, 14)))
        #expect(s.tick(at: at(8, 14), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        // A phone unlocked a moment ago starts both at once.
        #expect(s.externalRefusal(w, at: at(8, 14)) == .startedBySchedule(workflow: "Morning"))
        #expect(s.externalRefusal(w, at: at(8, 16)) != nil, "outside the window of the schedule, and just after its run")
        #expect(s.externalRefusal(w, at: at(8, 20)) == nil)
    }

    @Test("the schedule's start came to nothing because something is missing: nobody is told that it ran, and the automation may try", arguments: [false, true])
    func automationAfterARefusedStart(relaunched: Bool) async throws {
        let gate = StartGate(StartGateTests.runnerMissing)
        let h = AppHarness("one-run-refused", libraryNow: { long }, gate: gate)
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0, [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let now = Now(at(8, 0))
        var s = scheduler(h, now)
        #expect(s.tick(at: at(8, 0), runner: h.runner) == w.id)
        try await eventually("the refusal") { !h.runner.isRunning }
        #expect(h.library.workflow(id: w.id)?.runs == 0)
        if relaunched { s = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule) }
        #expect(s.externalRefusal(w, at: at(8, 0)) == nil, "the owner is told that it ran")
        // The owner heard of it once, not at every check.
        #expect(s.tick(at: at(8, 1), runner: h.runner) == nil)
        #expect(gate.asked.count == 1)
    }

    @Test("Run now that came to nothing says nothing about the schedule's own run a minute before")
    func refusedByHandAfterTheSchedule() async throws {
        let gate = StartGate()
        let h = AppHarness("one-run-refused-by-hand", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]), libraryNow: { long }, gate: gate)
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0, [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let now = Now(at(8, 0))
        let s = scheduler(h, now)
        #expect(s.tick(at: at(8, 0), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        #expect(h.library.workflow(id: w.id)?.runs == 1)
        gate.block = StartGateTests.runnerMissing
        now.set(at(8, 1))
        try await run(h, w.id)
        #expect(s.externalRefusal(w, at: at(8, 1)) != nil, "the automation runs it a second time")
    }

    @Test("the schedule, a phrase, Siri and a paired device at the same moment: one run, and the others are told", arguments: [true, false])
    func allAtOnce(scheduleFirst: Bool) async throws {
        let h = AppHarness("one-run-all", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 7, 30, [StepDraft(kind: .notify, text: "morning"), StepDraft(kind: .wait, waitSeconds: 1)]))
        let now = Now(at(7, 30))
        let s = scheduler(h, now)
        let remote = TaskOrigin.remote(taskId: 7, deviceId: "d", deviceName: "Mac")
        // One after the other on the main actor, with nothing in between.
        let ticked = scheduleFirst ? s.tick(at: at(7, 30), runner: h.runner) : nil
        let others = [TaskOrigin.owner, remote, .owner].map { h.runner.start(id: w.id, origin: $0) }
        let late = scheduleFirst ? nil : s.tick(at: at(7, 30), runner: h.runner)
        let started = others.filter { if case .success = $0 { true } else { false } }.count
        #expect((ticked == nil ? 0 : 1) + started == 1, "\(started) others started beside the schedule's \(ticked ?? "none")")
        #expect(late == nil)
        for case .failure(let refusal) in others {
            #expect(refusal == .alreadyRunning("Morning"), "\(refusal)")
        }
        try await eventually("the run") { !h.runner.isRunning }
        for minute in 31..<45 {
            #expect(s.tick(at: at(7, minute), runner: h.runner) == nil, "started again at 7:\(minute)")
        }
        #expect(h.notifier.posted.withLock { $0 } == ["morning"])
        #expect(h.library.workflow(id: w.id)?.runs == 1)
    }

    @Test("an automation ran it, then the owner flies west: the same local time does not come twice")
    func flyingWest() async throws {
        func local(_ hourUTC: Int, _ minute: Int, day: Int = 0, _ zone: String) -> LocalTime {
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = TimeZone(identifier: zone)!
            return LocalTime(date: utc.date(from: DateComponents(year: 2026, month: 11, day: 23 + day, hour: hourUTC, minute: minute))!, calendar: calendar)
        }
        let h = AppHarness("one-run-west", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 8, 0))
        // 08:00 in Berlin is 07:00 UTC; 08:00 in New York is 13:00 UTC.
        let now = Now(local(7, 0, "Europe/Berlin"))
        let clock = ManualClock()
        let s = scheduler(h, now, clock: clock)
        try await run(h, w.id)
        clock.advance(by: .seconds(6 * 3_600))
        #expect(s.tick(at: local(13, 0, "America/New_York"), runner: h.runner) == nil, "08:00 of the same day ran twice")
        clock.advance(by: .seconds(86_400))
        #expect(s.tick(at: local(13, 0, day: 1, "America/New_York"), runner: h.runner) == w.id)
    }

    @Test("a full disk: a run that others started is remembered all the same")
    func fullDisk() async throws {
        let h = AppHarness("one-run-full", libraryNow: { long })
        defer { h.cleanUp() }
        let w = try h.library.save(daily("Morning", 7, 30))
        let now = Now(at(7, 30))
        let s = scheduler(h, now)
        h.files.setFault { _, call in if case .write(let name) = call, name.contains("workflow-schedule") { .full } else { nil } }
        try await run(h, w.id)
        h.files.setFault { _, _ in nil }
        #expect(s.tick(at: at(7, 32), runner: h.runner) == nil, "ran twice because the record could not be written")
        // There was room at that check: the disk knows it too.
        let relaunched = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule)
        #expect(relaunched.tick(at: at(7, 34), runner: h.runner) == nil, "ran twice after a relaunch")
    }
}

// MARK: - WF-6

@Suite("A new condition looks at what stands before it")
struct ConditionPresetTests {
    private let ask = StepDraft(kind: .askOwner, text: "Text Sam that I walk?")
    private let task = StepDraft(kind: .runTask, text: "Text Sam I'm walking")
    /// As "Add step" makes it, before the owner chose what it looks at.
    private let condition = StepDraft(kind: .stopUnless)

    private func conditions(_ steps: [StepDraft]) -> [Condition] {
        WorkflowDraft(name: "W", steps: steps).coreSteps.compactMap { if case .stopUnless(let c) = $0 { c } else { nil } }
    }

    @Test("below a question it looks at the answer, below a task at its result")
    func preset() {
        #expect(conditions([task, ask, condition, task]) == [.ownerSaidYes], "the owner says No and the task runs")
        #expect(conditions([ask, condition, task]) == [.ownerSaidYes])
        #expect(conditions([ask, StepDraft(kind: .notify, text: "ok"), StepDraft(kind: .wait), condition, task]) == [.ownerSaidYes])
        #expect(conditions([ask, task, condition, task]) == [.lastSucceeded])
        #expect(conditions([StepDraft(kind: .runSkill, skillId: "s"), condition, task]) == [.lastSucceeded])
        // A second condition below the first looks at the same step.
        #expect(conditions([task, ask, condition, condition, task]) == [.ownerSaidYes, .ownerSaidYes])
        #expect(conditions([condition, task]) == [.lastSucceeded])
    }

    @Test("it follows the steps while the owner moves them, until the owner chooses")
    func followsTheSteps() {
        var draft = WorkflowDraft(name: "W", steps: [task, condition, ask, task])
        #expect(draft.condition(ofStep: 1) == .lastSucceeded)
        draft.moveStep(at: 1, by: 1)
        #expect(draft.condition(ofStep: 2) == .ownerSaidYes)
        draft.steps[2].condition = .lastSucceeded
        #expect(draft.condition(ofStep: 2) == .lastSucceeded)
        draft.steps.swapAt(0, 1)
        #expect(draft.coreSteps[2] == .stopUnless(condition: .lastSucceeded), "what the owner chose was changed")
    }

    @Test("a saved condition stays what it is, whatever stands before it")
    func savedStays() {
        for saved in [Condition.lastSucceeded, .ownerSaidYes, .lastSummaryContains(text: "rain")] {
            let workflow = Workflow(id: "w", name: "W", enabled: true, trigger: .manual, steps: [
                .askOwner(question: "Go?"), .stopUnless(condition: saved), .runTask(text: "Go"),
            ], onFailure: .stop, createdMs: 0, updatedMs: 0, runs: 0, lastRunMs: nil, lastOutcome: nil)
            #expect(WorkflowDraft(workflow: workflow).coreSteps == workflow.steps)
        }
    }

    @Test("\u{201C}start with the app that is open\u{201D} is saved with the step and is off for every other one")
    func onScreen() {
        let steps = [StepDraft(kind: .runTask, text: "Save this page", onScreen: true), StepDraft(kind: .runSkill, skillId: "s", onScreen: true),
                     StepDraft(kind: .runTask, text: "Check the weather"), StepDraft(kind: .notify, text: "hi", onScreen: true)]
        let core = WorkflowDraft(name: "W", steps: steps).coreSteps
        #expect(core == [.runTask(text: "Save this page", onScreen: true), .runSkill(skillId: "s", args: [:], onScreen: true),
                         .runTask(text: "Check the weather"), .notify(text: "hi")])
        #expect(core.map(StepDraft.init).map(\.onScreen) == [true, true, false, false])
        #expect(StepDraft(kind: .runTask, text: "x") != StepDraft(kind: .runTask, text: "x", onScreen: true), "the form would not see the change")
    }

    @Test("out of range, and a step that is no condition: no crash")
    func bounds() {
        let draft = WorkflowDraft(name: "W", steps: [ask])
        for index in [-1, 0, 1, 99] { _ = draft.condition(ofStep: index) }
    }
}

@Suite("A question nobody answers ends (WF-6)", .timeLimit(.minutes(1)))
@MainActor
struct UnansweredQuestionTests {
    private let door = [
        StepDraft(kind: .askOwner, text: "Lock the front door?"),
        StepDraft(kind: .stopUnless, condition: .ownerSaidYes),
        StepDraft(kind: .runTask, text: "Lock the front door"),
    ]

    @Test("nobody answers: after the limit the run stops there, the question leaves the screen and the phone is free")
    func nobodyAnswers() async throws {
        let h = AppHarness("ask-silent", rules: ScriptedOwner.Rules(yes: nil), askTimeout: .milliseconds(50))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Door", steps: door))
        guard case .success(let task) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        let outcome = try await value(of: task, "the question to end by itself")
        #expect(outcome.status == .stopped, "\(outcome)")
        #expect(outcome.summary.contains("not answered"), "the owner reads that they said no: \(outcome.summary)")
        #expect(h.runner.progress?.states == [.stoppedHere, .pending, .pending])
        #expect(!h.center.isBusy, "the phone is still held")
        #expect(h.center.broker.pending == nil, "the question is still on screen")
        // A Yes that comes too late does nothing.
        let question = try #require(h.owner.seen.withLock { $0.last })
        #expect(!h.center.broker.answerYesNo(question.id, yes: true))
        #expect(h.history.filter(\.isWorkflowSession).isEmpty, "the door task ran")
    }

    @Test("no answer and no condition: the next step does not run all the same")
    func nobodyAnswersNoCondition() async throws {
        let h = AppHarness("ask-silent-plain", rules: ScriptedOwner.Rules(yes: nil), askTimeout: .milliseconds(50))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Report", steps: [
            StepDraft(kind: .askOwner, text: "Send the report?"), StepDraft(kind: .notify, text: "sent"),
        ], onFailure: .continue))
        guard case .success(let task) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        #expect(try await value(of: task, "the question to end by itself").status == .stopped)
        #expect(h.notifier.posted.withLock { $0 }.isEmpty, "nobody said yes, and it went on")
    }

    @Test("an answer in time counts as before")
    func answered() async throws {
        let h = AppHarness("ask-answered", rules: ScriptedOwner.Rules(yes: true), askTimeout: .seconds(30))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Ask", steps: [door[0], door[1], StepDraft(kind: .notify, text: "went on")]))
        guard case .success(let task) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        #expect(try await value(of: task, "the run to end").status == .succeeded)
        #expect(h.notifier.posted.withLock { $0 } == ["went on"])
    }

    @Test("the question is never asked for longer than the run has left: a Yes that would only end the run is not waited for")
    func notLongerThanTheRun() async throws {
        // The run may take 40 ms; the question alone could wait 30 s.
        let h = AppHarness("ask-budget", rules: ScriptedOwner.Rules(yes: nil),
                           limits: RunLimits(maxSteps: 24, maxTotalMs: 40, maxWaitMs: 40), askTimeout: .seconds(30))
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Door", steps: door))
        guard case .success(let task) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        let outcome = try await value(of: task, "the question to end with the run's time")
        #expect(outcome.status == .stopped || outcome.status == .failed, "\(outcome)")
        #expect(!h.center.isBusy && h.center.broker.pending == nil)
    }

    @Test("the app's limit is the one of a question inside a task")
    func sameLimitAsInATask() {
        let h = AppHarness("ask-limit")
        defer { h.cleanUp() }
        #expect(h.runner.askLimit == DriverConfiguration().humanTimeout)
        #expect(h.runner.askLimit == .seconds(600))
    }
}

// MARK: - WF-5

@Suite("Skills: slots that went (WF-5)", .timeLimit(.minutes(1)))
struct SkillReviewTests {
    private func library() -> SkillLibrary {
        SkillLibrary(fileURL: scratchDirectory("skill-review").appendingPathComponent("skills.json"))
    }

    @Test("a {slot} that is removed or renamed takes its value with it")
    func removedSlot() throws {
        let library = library()
        defer { try? FileManager.default.removeItem(at: library.fileURL.deletingLastPathComponent()) }
        let made = try library.save(SkillDraft(name: "Lights out", triggers: ["lights out", "text {who} goodnight"]))
        var draft = SkillDraft(skill: made)
        draft.triggers = ["lights out"]
        #expect(try library.save(draft).params.isEmpty)
        guard case .run = try library.route("lights out") else {
            Issue.record("asks for a value that no phrase has: \(try library.route("lights out"))")
            return
        }
        // Renamed, eight times over: the skill can still be saved.
        for name in ["a", "b", "c", "d", "e", "f", "g", "h", "message"] {
            draft.triggers = ["text mom {\(name)}"]
            #expect(try library.save(draft).params.map(\.name) == [name])
        }
        guard case .run(_, let context) = try library.route("text mom good night") else {
            Issue.record("the renamed slot does not fill: \(try library.route("text mom good night"))")
            return
        }
        #expect(context.args == ["message": "good night"])
    }

    @Test("a value left behind by an earlier version goes at the next save; one declared on purpose stays")
    func leftBehind() throws {
        let library = library()
        defer { try? FileManager.default.removeItem(at: library.fileURL.deletingLastPathComponent()) }
        // As the earlier version left it: "who" without a slot, required, without a description.
        let json = #"""
        {"schema_version":1,"skills":[{"id":"lights-out","name":"Lights out","kind":"written","triggers":["lights out"],
        "params":[{"name":"who","description":"","required":true},{"name":"room","description":"Which room","required":true},
                  {"name":"colour","description":"","required":false}]}]}
        """#
        try FileManager.default.createDirectory(at: library.fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(json.utf8).write(to: library.fileURL)
        let loaded = SkillLibrary(fileURL: library.fileURL)
        let saved = try loaded.save(SkillDraft(skill: try #require(loaded.skill(id: "lights-out"))))
        #expect(saved.params.map(\.name) == ["room", "colour"])
    }
}

// MARK: - WF-8, WF-10, WF-11, WF-13

@Suite("Workflows: saving, finding and showing them (WF-8, WF-10, WF-11, WF-13)", .timeLimit(.minutes(1)))
@MainActor
struct WorkflowReviewTests {
    @Test("saving again after a save that failed makes one workflow")
    func savedTwice() throws {
        let h = AppHarness("save-twice")
        defer { h.cleanUp() }
        h.files.setFault { _, call in if case .write = call { .full } else { nil } }
        let draft = daily("Morning", 7, 30)
        #expect(throws: WorkflowLibraryError.self) { try h.library.save(draft) }
        #expect(h.library.due(at: at(7, 30), windowMinutes: 1).isEmpty, "a workflow that could not be saved runs")
        h.files.setFault { _, _ in nil }
        try h.library.save(draft)
        #expect(h.library.workflows.map(\.id) == ["morning"])
    }

    @Test("another skill for a step: the old skill's values neither fail the step nor are they lost before saving")
    func anotherSkill() throws {
        let h = AppHarness("other-skill")
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello"]))
        try h.skills.save(SkillDraft(name: "Lights out", triggers: ["lights out"]))
        var draft = WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runSkill, skillId: "text-someone", args: ["who": "Sam"])])
        draft.steps[0].skillId = "lights-out"
        #expect(h.library.warnings(for: draft).isEmpty, "\(h.library.warnings(for: draft))")
        let saved = try h.library.save(draft)
        #expect(saved.steps == [.runSkill(skillId: "lights-out", args: [:])])
        #expect(h.library.warnings(for: saved).isEmpty)
        // The owner goes back before saving: what they typed is still there.
        draft.steps[0].skillId = "text-someone"
        #expect(try h.library.save(draft).steps == [.runSkill(skillId: "text-someone", args: ["who": "Sam"])])
        // A skill that is gone keeps the step's values: nothing says that they are wrong.
        draft.steps[0].skillId = "gone"
        #expect(try h.library.save(draft).steps == [.runSkill(skillId: "gone", args: ["who": "Sam"])])
    }

    @Test("a {slot} removed from a skill: editing the workflow that filled it repairs the step")
    func slotRemovedLater() throws {
        let h = AppHarness("slot-later")
        defer { h.cleanUp() }
        let skill = try h.skills.save(SkillDraft(name: "Lights out", triggers: ["lights out", "text {who} goodnight"]))
        let saved = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runSkill, skillId: skill.id, args: ["who": "Sam"]),
        ]))
        var edit = SkillDraft(skill: skill)
        edit.triggers = ["lights out"]
        try h.skills.save(edit)
        #expect(!h.library.warnings(for: saved).isEmpty, "nobody is told that the step fails now")
        let again = try h.library.save(WorkflowDraft(workflow: saved))
        #expect(h.library.warnings(for: again).isEmpty, "\(h.library.warnings(for: again))")
    }

    // Until ENT-1 (docs/reviews/2026-12-24/entrances.md) these workflows started by hand and were
    // found all the same. By its name or id only one with a schedule or a key is now (what becomes
    // of the others: `ExternalNameTests`), so they have a schedule here. What is found first has
    // not changed.
    @Test("Shortcuts finds the workflow that is on: by key, then by name, then by id")
    func find() throws {
        let h = AppHarness("find")
        defer { h.cleanUp() }
        let note = [StepDraft(kind: .notify, text: "x")]
        func found(_ key: String) -> Workflow? { if case .starts(let workflow) = h.library.find(key) { workflow } else { nil } }
        var off = daily("Morning", 7, 30)
        off.enabled = false
        try h.library.save(off)
        try h.library.save(daily("Morning", 7, 30))
        #expect(found("Morning")?.id == "morning-2")
        #expect(found(" morning ")?.id == "morning-2", "the id of the one that is off hides the one that is on")
        // Renamed: the old name is only the id now, and another workflow has it as its name.
        var renamed = WorkflowDraft(workflow: try h.library.save(daily("Evening", 19, 0)))
        renamed.name = "Late evening"
        try h.library.save(renamed)
        #expect(found("evening")?.id == "evening")
        try h.library.save(daily("Evening", 19, 0))
        #expect(found("evening")?.name == "Evening", "an id nobody sees comes before the name")
        // The key comes first.
        try h.library.save(WorkflowDraft(name: "By key", trigger: TriggerDraft(kind: .external, key: "evening"), steps: note))
        #expect(found("Evening")?.name == "By key")
        // Switched off counts as not there.
        var alone = daily("Off", 9, 0)
        alone.enabled = false
        try h.library.save(alone)
        #expect(h.library.find("Off") == .unknown)
        #expect(h.library.find("  ") == .unknown)
    }

    @Test("a workflow edited, switched off or deleted while it runs: this run goes to its end as it began, and is in Activity")
    func changedWhileItRuns() async throws {
        for change in ["edit", "switch off", "delete"] {
            // The question stays up while the owner changes the workflow.
            let h = AppHarness("changed-\(change.prefix(4))", rules: ScriptedOwner.Rules(yes: nil))
            defer { h.cleanUp() }
            let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
                StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .stopUnless, condition: .ownerSaidYes),
                StepDraft(kind: .notify, text: "old"),
            ]))
            guard case .success(let task) = h.runner.start(id: w.id) else {
                Issue.record("refused")
                return
            }
            try await eventually("the question") { h.center.broker.pending != nil }
            switch change {
            case "edit":
                var draft = WorkflowDraft(workflow: w)
                draft.steps = [StepDraft(kind: .notify, text: "new")]
                try h.library.save(draft)
            case "switch off": try h.library.setEnabled(false, id: w.id)
            default: try h.library.remove(id: w.id)
            }
            let question = try #require(h.center.broker.pending)
            #expect(h.center.broker.answerYesNo(question.id, yes: true))
            #expect(try await value(of: task, "the run to end").status == .succeeded, "\(change)")
            #expect(h.notifier.posted.withLock { $0 } == ["old"], "\(change)")
            #expect(h.runner.progress?.states == [.done, .done, .done], "\(change)")
            #expect(h.history.first?.task == "Evening" && h.history.first?.status == .success, "\(change)")
            #expect(h.library.workflow(id: w.id)?.runs == (change == "delete" ? nil : 1), "\(change)")
        }
    }

    @Test("a task step that is refused in the middle of a run (the rules cannot be read any more) is shown as failed")
    func refusedStep() async throws {
        let locked = Mutex(false)
        let h = AppHarness("refused-step", settingsProblem: { locked.withLock { $0 } ? "Jarvis cannot read your rules yet." : nil })
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Go on", steps: [
            StepDraft(kind: .notify, text: "first"), StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
            StepDraft(kind: .runTask, text: "Turn on Bluetooth"), StepDraft(kind: .notify, text: "last"),
        ], onFailure: .continue))
        h.runner.onChange = { if h.runner.progress?.notes.isEmpty == false { locked.withLock { $0 = true } } }
        guard case .success(let task) = h.runner.start(id: w.id) else {
            Issue.record("refused")
            return
        }
        let outcome = try await value(of: task, "the run to end")
        h.runner.onChange = nil
        #expect(outcome.status == .completedWithFailures, "\(outcome)")
        #expect(h.runner.progress?.states == [.done, .failed, .failed, .done])
    }

    @Test("going on after a failure: every step that failed is shown as failed, first or last")
    func failedSteps() async throws {
        let h = AppHarness("failed-steps")
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Off", triggers: ["off now"], enabled: false))
        let off = StepDraft(kind: .runSkill, skillId: "off"), gone = StepDraft(kind: .runSkill, skillId: "gone")
        let done = StepDraft(kind: .notify, text: "done")
        let holds = StepDraft(kind: .stopUnless, condition: .lastSummaryContains, conditionText: "gone")
        for (steps, states) in [
            ([off, gone, done], [.failed, .failed, .done]),
            ([done, off, gone], [.done, .failed, .failed]),
            ([off, gone, holds, done], [.failed, .failed, .done, .done]),
            ([off, gone], [.failed, .failed]),
        ] as [([StepDraft], [WorkflowRunner.StepState])] {
            let w = try h.library.save(WorkflowDraft(name: "Go on", steps: steps, onFailure: .continue))
            guard case .success(let task) = h.runner.start(id: w.id) else {
                Issue.record("refused")
                return
            }
            let outcome = try await value(of: task, "the run to end")
            #expect(outcome.status == .completedWithFailures)
            #expect(h.runner.progress?.states == states, "\(steps.map(\.kind))")
        }
    }
}

// MARK: - Answers to Siri and Shortcuts

@Suite("What Siri and an automation are answered", .timeLimit(.minutes(1)))
struct ExternalAnswerTests {
    @Test("a locked phone names nothing: no workflow, no task, no result, no reason")
    func locked() {
        let words = ["Morning", "Text Mom that I am late", "Mom", "late"]
        let summary = "Done. Text Mom that I am late"
        for answer in [
            ExternalAnswer.refused(StandingProblem("The workflow \u{201C}Morning\u{201D} is already running; one workflow runs at a time.")),
            .unknown("Morning"), .startedBySchedule(workflow: "Morning"),
            .running(workflow: "Morning"), .running(workflow: nil),
            .ended(workflow: "Morning", summary: summary, succeeded: true), .ended(workflow: "Morning", summary: summary, succeeded: false),
            .ended(workflow: nil, summary: summary, succeeded: true), .ended(workflow: nil, summary: summary, succeeded: false),
        ] {
            let text = answer.text(phoneLocked: true)
            #expect(!text.isEmpty)
            for word in words { #expect(!text.contains(word), "on the lock screen: \(text)") }
        }
        // Its own schedule has started it: nothing went wrong.
        #expect(ExternalAnswer.startedBySchedule(workflow: "Morning").text(phoneLocked: true) == "Its schedule has started it already.")
        // Whether it went well is said.
        #expect(ExternalAnswer.ended(workflow: nil, summary: summary, succeeded: true).text(phoneLocked: true)
                != ExternalAnswer.ended(workflow: nil, summary: summary, succeeded: false).text(phoneLocked: true))
    }

    @Test("an unlocked phone tells what happened, as before")
    func unlocked() {
        #expect(ExternalAnswer.refused(StandingProblem("Why.")).text(phoneLocked: false) == "Why.")
        #expect(ExternalAnswer.unknown("Morning").text(phoneLocked: false) == "There is no workflow \u{201C}Morning\u{201D} (or it is off).")
        #expect(ExternalAnswer.startedBySchedule(workflow: "Morning").text(phoneLocked: false).hasPrefix("\u{201C}Morning\u{201D} was already started by its schedule"))
        #expect(ExternalAnswer.running(workflow: "Morning").text(phoneLocked: false) == "Morning is still running in Jarvis.")
        #expect(ExternalAnswer.running(workflow: nil).text(phoneLocked: false) == "Jarvis is still working on it.")
        #expect(ExternalAnswer.ended(workflow: "Morning", summary: "Done.", succeeded: true).text(phoneLocked: false) == "Morning: Done.")
        #expect(ExternalAnswer.ended(workflow: nil, summary: "It is off.", succeeded: false).text(phoneLocked: false) == "It is off.")
    }
}

// MARK: - WF-15, WF-16

@Suite("Times on the wall clock and other calendars (WF-15, WF-16)", .timeLimit(.minutes(1)))
struct WorkflowTimeTests {
    private func calendar(_ zone: String, _ identifier: Calendar.Identifier = .gregorian) -> Calendar {
        var calendar = Calendar(identifier: identifier)
        calendar.timeZone = TimeZone(identifier: zone)!
        return calendar
    }

    /// The text for the next run of a schedule, as the list makes it.
    private func text(_ hour: Int, _ minute: Int, _ days: [Weekday], now: DateComponents, in calendar: Calendar) throws -> String {
        let date = try #require(calendar.date(from: now))
        let minutes = try scheduleMinutesUntilNext(
            schedule: Schedule(days: days, hour: UInt8(hour), minute: UInt8(minute)),
            weekday: LocalTime(date: date, calendar: calendar).weekday, minuteOfDay: LocalTime(date: date, calendar: calendar).minuteOfDay)
        // A narrow no-break space stands before AM and PM.
        return NextRunText.format(minutes: minutes, now: date, calendar: calendar, locale: Locale(identifier: "en_US"))
            .replacingOccurrences(of: "\u{202F}", with: " ")
    }

    @Test("the next run is told at the schedule's own time, also across a clock change")
    func nextRun() throws {
        let everyDay: [Weekday] = [.mon, .tue, .wed, .thu, .fri, .sat, .sun]
        let newYork = calendar("America/New_York")
        // The clocks go forward in the night to 2026-03-08, back in the night to 2026-11-01.
        let march = DateComponents(year: 2026, month: 3, day: 7, hour: 20), october = DateComponents(year: 2026, month: 10, day: 31, hour: 20)
        #expect(try text(7, 30, everyDay, now: march, in: newYork) == "tomorrow 7:30 AM")
        #expect(try text(7, 30, everyDay, now: october, in: newYork) == "tomorrow 7:30 AM")
        #expect(try text(7, 30, [.wed], now: march, in: newYork) == "Wednesday 7:30 AM")
        #expect(try text(23, 30, everyDay, now: march, in: newYork) == "today 11:30 PM")
        // 02:30 does not exist on 2026-03-08: the scheduler runs it at 03:00.
        #expect(try text(2, 30, everyDay, now: march, in: newYork) == "tomorrow 3:00 AM")
        #expect(try text(7, 30, everyDay, now: march, in: calendar("Asia/Kolkata")) == "tomorrow 7:30 AM")
    }

    @Test("every day has its own number in every calendar the phone can be set to", arguments: [
        Calendar.Identifier.gregorian, .buddhist, .japanese, .republicOfChina, .persian, .hebrew, .islamicUmmAlQura, .indian, .coptic, .chinese,
    ])
    func localDays(identifier: Calendar.Identifier) throws {
        let plain = calendar("Asia/Bangkok"), own = calendar("Asia/Bangkok", identifier)
        // Two years around 29 February 2028.
        let start = try #require(plain.date(from: DateComponents(year: 2027, month: 3, day: 1, hour: 8)))
        var previous: LocalTime?
        for day in 0..<731 {
            let date = start.addingTimeInterval(Double(day) * 86_400)
            let time = LocalTime(date: date, calendar: own)
            #expect(time == LocalTime(date: date, calendar: plain), "\(date)")
            if let previous { #expect(time.localDay == previous.localDay + 1, "\(date)") }
            previous = time
        }
    }
}
