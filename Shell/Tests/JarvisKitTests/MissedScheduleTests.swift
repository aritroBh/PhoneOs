import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A value that closures share. (A `Mutex` as a local is refused by Xcode 26's compiler.)
private final class Shared<Value: Sendable>: Sendable {
    private let value: Mutex<Value>
    init(_ value: Value) { self.value = Mutex(value) }
    func change<Result: Sendable>(_ change: @Sendable (inout Value) -> Result) -> Result { value.withLock { change(&$0) } }
    var now: Value { value.withLock { $0 } }
}

/// A Jarvis whose owner opens it when the test says so.
@MainActor
private final class ScheduledPhone {
    private(set) var app: AppHarness
    private(set) var scheduler: WorkflowScheduler
    let clock = ManualClock()
    var zone: TimeZone
    /// When the workflows are saved.
    let savedAt = Shared(Date(timeIntervalSince1970: 0))
    /// Why no model can run a task.
    var modelProblem: String?
    let gate: StartGate
    /// What the phone's clock shows.
    var now = LocalTime(weekday: .mon, minuteOfDay: 0, epochMinute: 0)

    init(_ name: String, zone: String = "UTC", gate: StartGate? = nil, files: FaultyFiles? = nil) {
        self.zone = TimeZone(identifier: zone)!
        self.gate = gate ?? StartGate()
        let saved = savedAt
        let hears = Hears()
        app = AppHarness("missed-\(name)", libraryNow: { saved.now }, modelProblem: { hears.life?.modelProblem }, gate: self.gate,
                         files: files)
        scheduler = WorkflowScheduler(library: app.library, stateURL: app.coordinator.paths.workflowSchedule, files: app.files, clock: clock)
        hears.life = self
        app.center.observe { event in
            guard let life = hears.life else { return }
            life.scheduler.heard(event, at: life.now)
        }
    }

    private final class Hears { weak var life: ScheduledPhone? }

    /// `day` 0 is Monday 2026-11-23; the hour and minute are the ones of the time zone.
    func time(_ day: Int, _ hour: Int, _ minute: Int = 0) -> LocalTime {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        return LocalTime(date: calendar.date(from: DateComponents(year: 2026, month: 11, day: 23 + day, hour: hour, minute: minute))!, calendar: calendar)
    }

    func save(_ name: String, at time: LocalTime? = nil, days: Set<WeekdayOption> = Set(WeekdayOption.allCases), hour: Int = 7, minute: Int = 30,
              task: String? = nil) throws -> Workflow {
        if let time { saveAt(time) }
        return try app.library.save(WorkflowDraft(name: name, trigger: TriggerDraft(kind: .schedule, days: days, hour: hour, minute: minute),
                                                  steps: [task.map { StepDraft(kind: .runTask, text: $0) } ?? StepDraft(kind: .notify, text: name)]))
    }

    /// From now on the workflows are saved at `time`.
    func saveAt(_ time: LocalTime) {
        let date = Date(timeIntervalSince1970: Double(time.epochMinute) * 60)
        savedAt.change { $0 = date }
    }

    /// Jarvis looks at its schedules. Returns what it started, once that is over.
    @discardableResult
    func look(_ time: LocalTime, waits: Bool = true) async throws -> String? {
        now = time
        clock.advance(by: .seconds(7_200))
        let started = scheduler.tick(at: time, runner: app.runner)
        if waits { try await eventually("the run is over") { !self.app.runner.isRunning && !self.app.center.isBusy } }
        try await eventually("Activity has its lines") { !self.scheduler.isTelling }
        return started
    }

    /// Closed and opened again.
    func relaunch() {
        scheduler = WorkflowScheduler(library: app.library, stateURL: app.coordinator.paths.workflowSchedule, files: app.files, clock: clock)
    }

    var lines: [TaskRecord] { app.history.filter { $0.didNotRun == true } }
    var cards: [String: MissedRun] { scheduler.missedRuns(at: now) }
}

@Suite("GAP-7: a scheduled time that passed without a run is told, and nothing makes up for it", .timeLimit(.minutes(1)))
@MainActor
struct MissedScheduleTests {
    @Test("Jarvis was closed: one line in Activity, a mark on the card, and no run")
    func closed() async throws {
        let life = ScheduledPhone("closed")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        try await life.look(life.time(0, 7))
        #expect(life.lines.isEmpty && life.cards.isEmpty)
        #expect(try await life.look(life.time(0, 9)) == nil, "a missed time was made up for")
        let line = try #require(life.lines.first)
        #expect(line.task == "Morning" && line.summary.hasPrefix("Jarvis was not open at 7:30"), "\(line.summary)")
        #expect(line.closedText == "Did not run" && line.tookText == nil && line.stepsText == nil && line.isWorkflow == true)
        #expect(line.finishedAt == Date(timeIntervalSince1970: Double(life.time(0, 7, 30).epochMinute) * 60), "under the day and time it stands for")
        #expect(life.cards[w.id]?.count == 1 && life.cards[w.id]?.reason == .notOpen)

        // Said once, also to the next launch.
        life.relaunch()
        for minute in [1, 2] { try await life.look(life.time(0, 9, minute)) }
        #expect(life.lines.count == 1 && life.cards[w.id]?.count == 1)

        // The next one runs as usual: the mark goes, the line stays.
        #expect(try await life.look(life.time(1, 7, 30)) == w.id)
        #expect(life.cards.isEmpty)
        #expect(life.lines.map(\.id) == [line.id] && life.app.history.count == 2)
        #expect(life.app.notifier.posted.withLock { $0 } == ["Morning"])
    }

    @Test("two weeks without Jarvis: one line that counts them; the next one missed moves it on")
    func twoWeeks() async throws {
        let life = ScheduledPhone("weeks")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        try await life.look(life.time(0, 7))
        try await life.look(life.time(13, 9))
        #expect(life.lines.map(\.summary).allSatisfy { $0.hasSuffix("It also missed the 13 times before.") }, "\(life.lines.map(\.summary))")
        #expect(life.lines.count == 1 && life.cards[w.id]?.count == 14)
        try await life.look(life.time(14, 9))
        #expect(life.lines.count == 1 && life.cards[w.id]?.count == 15)
        #expect(life.lines[0].finishedAt == Date(timeIntervalSince1970: Double(life.time(14, 7, 30).epochMinute) * 60))
        // After a run a new row of missed ones begins.
        try await life.look(life.time(15, 7, 30))
        try await life.look(life.time(16, 9))
        #expect(life.lines.count == 2 && life.cards[w.id]?.count == 1)
    }

    @Test("many schedules missed at once do not push out what Jarvis did: 20 lines, a mark on every card")
    func many() async throws {
        let life = ScheduledPhone("many")
        defer { life.app.cleanUp() }
        for n in 0..<40 { _ = try life.save("Note \(n)", hour: 7, minute: n) }
        try await life.look(life.time(0, 6))
        try await life.look(life.time(3, 12))
        #expect(life.lines.count == 20 && life.cards.count == 40)
        try await life.look(life.time(3, 12, 1))
        #expect(life.lines.count == 20)
    }

    @Test("something else ran: nothing is said while the time can still be caught up; then it is, with the reason, also after a relaunch")
    func busy() async throws {
        let life = ScheduledPhone("busy")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        let blocker = try life.app.library.save(WorkflowDraft(name: "Blocker", steps: [StepDraft(kind: .wait, waitSeconds: 600)]))
        try await life.look(life.time(0, 7))
        for (day, freeAgain) in [(0, true), (1, false)] {
            let blocking = try life.app.runner.start(id: blocker.id).get()
            #expect(try await life.look(life.time(day, 7, 30), waits: false) == nil)
            #expect(life.lines.isEmpty && life.cards.isEmpty)
            if !freeAgain {
                // Closed at 7:40 behind the other run, opened again in the evening.
                life.relaunch()
                try await life.look(life.time(day, 7, 40), waits: false)
            }
            life.app.runner.cancel()
            _ = try await value(of: blocking, "the other run")
            if freeAgain {
                #expect(try await life.look(life.time(day, 7, 40)) == w.id)
                #expect(life.lines.isEmpty && life.cards.isEmpty)
            }
        }
        life.relaunch()
        try await life.look(life.time(1, 19))
        #expect(life.lines.map(\.summary).allSatisfy { $0.hasPrefix("Something else was running at 7:30") }, "\(life.lines.map(\.summary))")
        #expect(life.lines.count == 1 && life.cards[w.id]?.reason == .busy)
    }

    @Test("no model for as long as it could be caught up; a start refused because something is missing is said at once, and once")
    func missing() async throws {
        let life = ScheduledPhone("missing")
        defer { life.app.cleanUp() }
        let w = try life.save("Lights", task: "Turn off Wi-Fi")
        try await life.look(life.time(0, 7))
        life.modelProblem = "No model is installed."
        try await life.look(life.time(0, 7, 31))
        try await life.look(life.time(0, 7, 46))
        #expect(life.cards[w.id]?.reason == .noModel && life.lines.count == 1)

        life.modelProblem = nil
        life.gate.block = ReadinessBlock(use: .task, missing: [ReadinessRow(id: .runner, title: "Runner", noun: "the runner", purpose: "Taps.",
                                                                            needs: ReadinessNeeds(required: [.task]), state: RunnerCheck.state(.neverStarted))])
        #expect(try await life.look(life.time(1, 7, 30)) == w.id)
        #expect(life.cards[w.id]?.reason == .notReady && life.cards[w.id]?.count == 2, "\(life.cards)")
        try await life.look(life.time(1, 7, 31))
        try await life.look(life.time(1, 9))
        #expect(life.cards[w.id]?.count == 2, "the same time counts twice")
        #expect(life.lines.count == 1 && life.lines[0].summary.hasPrefix("Something Jarvis needs was missing at 7:30"), "\(life.lines.map(\.summary))")
        #expect(life.app.library.workflow(id: w.id)?.runs == 0)
    }

    @Test("missed yesterday, opened inside today's time: yesterday is told and today runs, also when an automation starts it first")
    func yesterdayAndToday() async throws {
        for automation in [false, true] {
            let life = ScheduledPhone("both-\(automation)")
            defer { life.app.cleanUp() }
            let w = try life.save("Morning")
            try await life.look(life.time(0, 7))
            try await life.look(life.time(0, 7, 30))
            life.relaunch()
            if automation {
                try await life.look(life.time(1, 7, 29), waits: false)   // (nothing: day 0 ran)
                life.relaunch()
            }
            if automation {
                // Day 1 is missed. On day 2 the automation is the first to ask.
                life.now = life.time(2, 7, 30)
                _ = try await value(of: try life.app.runner.start(id: w.id, unasked: .shortcut).get(), "the automation's run")
                #expect(try await life.look(life.time(2, 7, 31)) == nil, "the minute ran twice")
            } else {
                #expect(try await life.look(life.time(2, 7, 35)) == w.id)
            }
            #expect(life.lines.count == 1, "automation: \(automation), \(life.lines.map(\.summary))")
            #expect(life.lines.first?.finishedAt == Date(timeIntervalSince1970: Double(life.time(1, 7, 30).epochMinute) * 60))
            #expect(life.cards.isEmpty, "it has run since")
            #expect(life.app.notifier.posted.withLock { $0.count } == 2)
        }
    }

    @Test("Run now takes the mark away once it really starts; the next time runs as usual")
    func runNow() async throws {
        let life = ScheduledPhone("now")
        defer { life.app.cleanUp() }
        let w = try life.save("Lights", task: "Turn off Wi-Fi")
        try await life.look(life.time(0, 7))
        try await life.look(life.time(0, 9))
        #expect(life.cards.count == 1)
        life.gate.block = ReadinessBlock(use: .task, missing: [ReadinessRow(id: .runner, title: "Runner", noun: "the runner", purpose: "Taps.",
                                                                            needs: ReadinessNeeds(required: [.task]), state: RunnerCheck.state(.neverStarted))])
        _ = try await value(of: try life.app.runner.start(id: w.id, unasked: nil).get(), "the refused run")
        #expect(life.cards.count == 1, "a start that came to nothing hides that it did not run")
        life.gate.block = nil
        _ = try await value(of: try life.app.runner.start(id: w.id, unasked: nil).get(), "the run")
        #expect(life.cards.isEmpty)
        #expect(life.lines.count == 1)
        #expect(try await life.look(life.time(1, 7, 30)) == w.id)
        #expect(life.lines.count == 1 && life.cards.isEmpty)
    }

    @Test("times before the workflow was saved, switched on or made again are not its own")
    func changed() async throws {
        let life = ScheduledPhone("changed")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning", at: life.time(0, 8))
        try await life.look(life.time(0, 9))
        #expect(life.lines.isEmpty, "a time before it was saved")
        // Missed on day 1; switched off and on again.
        try await life.look(life.time(1, 9))
        #expect(life.cards.count == 1)
        life.saveAt(life.time(1, 10))
        try life.app.library.setEnabled(false, id: w.id)
        #expect(life.cards.isEmpty, "a workflow that is off has nothing to make up for")
        try await life.look(life.time(3, 9))
        #expect(life.lines.count == 1, "an off workflow missed something")
        life.saveAt(life.time(3, 10))
        try life.app.library.setEnabled(true, id: w.id)
        try await life.look(life.time(3, 11))
        #expect(life.cards.isEmpty && life.lines.count == 1)
        // Missed again: a new row, not the one from before the change.
        try await life.look(life.time(4, 9))
        #expect(life.cards[w.id]?.count == 1 && life.lines.count == 2)
        // Removed, and made again under the same name (and so the same id).
        #expect(try life.app.library.remove(id: w.id))
        try await life.look(life.time(4, 10))
        #expect(life.cards.isEmpty)
        #expect(try life.save("Morning", at: life.time(4, 11)).id == w.id)
        try await life.look(life.time(4, 12))
        #expect(life.cards.isEmpty && life.lines.count == 2)
    }

    @Test("a night that changes the clocks, and a flight: nothing that ran is told as missed")
    func clocks() async throws {
        // New York, 2026-11-01: 2:00 becomes 1:00. Daily 1:30 and 7:30.
        let life = ScheduledPhone("clocks", zone: "America/New_York")
        defer { life.app.cleanUp() }
        let night = try life.save("Night", hour: 1, minute: 30), morning = try life.save("Morning")
        func at(_ iso: String) -> LocalTime {
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = life.zone
            return LocalTime(date: ISO8601DateFormatter().date(from: iso)!, calendar: calendar)
        }
        try await life.look(at("2026-10-31T04:00:00Z"))
        #expect(try await life.look(at("2026-10-31T05:30:00Z")) == night.id)
        #expect(try await life.look(at("2026-10-31T11:30:00Z")) == morning.id)
        #expect(try await life.look(at("2026-11-01T05:30:00Z")) == night.id, "the first 1:30")
        for iso in ["2026-11-01T05:50:00Z", "2026-11-01T06:30:00Z", "2026-11-01T07:20:00Z", "2026-11-01T08:20:00Z"] { try await life.look(at(iso)) }
        #expect(life.lines.isEmpty, "\(life.lines.map(\.summary))")
        #expect(try await life.look(at("2026-11-01T12:30:00Z")) == morning.id, "7:30 in winter time")
        // To Berlin and back within the day: 1:30 and 7:30 come again.
        life.zone = TimeZone(identifier: "Europe/Berlin")!
        for iso in ["2026-11-01T13:00:00Z", "2026-11-01T18:00:00Z"] { try await life.look(at(iso)) }
        life.zone = TimeZone(identifier: "America/New_York")!
        for iso in ["2026-11-01T19:00:00Z", "2026-11-02T04:00:00Z"] { try await life.look(at(iso)) }
        #expect(life.lines.isEmpty && life.cards.isEmpty, "\(life.lines.map(\.summary))")

        // 2027-03-14: 2:00 becomes 3:00. A daily 2:30 runs at 3:00 and is not missed at 3:14.
        let gap = ScheduledPhone("gap", zone: "America/New_York")
        defer { gap.app.cleanUp() }
        let skipped = try gap.save("Skipped", hour: 2, minute: 30)
        try await gap.look(at("2027-03-14T05:00:00Z"))
        try await gap.look(at("2027-03-14T06:59:00Z"))
        let blocker = try gap.app.library.save(WorkflowDraft(name: "Blocker", steps: [StepDraft(kind: .wait, waitSeconds: 600)]))
        let blocking = try gap.app.runner.start(id: blocker.id).get()
        try await gap.look(at("2027-03-14T07:05:00Z"), waits: false)
        try await gap.look(at("2027-03-14T07:14:00Z"), waits: false)
        #expect(gap.lines.isEmpty, "told as missed while it can still run")
        gap.app.runner.cancel()
        _ = try await value(of: blocking, "the other run")
        #expect(try await gap.look(at("2027-03-14T07:14:00Z")) == skipped.id)
        #expect(gap.lines.isEmpty)
    }

    @Test("the date set wrong for a while: no mark for a time that has not been, and the next times are told and run as usual")
    func wrongDate() async throws {
        let life = ScheduledPhone("date")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        try await life.look(life.time(0, 7))
        #expect(try await life.look(life.time(0, 7, 30)) == w.id)
        // Four days ahead for one look, then right again.
        try await life.look(life.time(4, 10))
        try await life.look(life.time(0, 10))
        #expect(life.cards.isEmpty, "a mark for a time that has not been: \(life.cards)")
        #expect(try await life.look(life.time(1, 7, 30)) == w.id)
        try await life.look(life.time(2, 9))
        #expect(life.cards[w.id]?.last == life.time(2, 7, 30).localMinute, "\(life.cards)")
        // Two years behind for one look.
        try await life.look(life.time(-730, 10))
        #expect(life.cards.isEmpty)
        #expect(try await life.look(life.time(3, 7, 30)) == w.id)
        #expect(life.cards.isEmpty)
    }

    @Test("the record: from an older Jarvis, unreadable, damaged, or with a part that cannot be read, nothing is made up")
    func record() async throws {
        let life = ScheduledPhone("record")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        let url = life.app.coordinator.paths.workflowSchedule
        try FileManager.default.createDirectory(at: life.app.dir, withIntermediateDirectories: true)
        // Written before missed times were kept: it ran on day -10 and nobody knows what then was.
        let old = "{\"fired\":{\"\(w.id)\":\(life.time(-10, 7, 30).epochMinute)},\"firedSlot\":{\"\(w.id)\":\(life.time(-10, 7, 30).localMinute)}}"
        try Data(old.utf8).write(to: url)
        life.relaunch()
        try await life.look(life.time(0, 9))
        #expect(life.lines.isEmpty, "times before the first look: \(life.lines.map(\.summary))")

        // It cannot be read for a while: nothing is said and nothing is written; later it is.
        let saved = try Data(contentsOf: url)
        life.app.files.setFault { _, call in if case .read(let name) = call, name.contains("workflow-schedule") { .ioError } else { nil } }
        life.relaunch()
        try await life.look(life.time(1, 9))
        #expect(life.lines.isEmpty && life.scheduler.loadIssue != nil)
        #expect(try Data(contentsOf: url) == saved)
        life.app.files.setFault { _, _ in nil }
        try await life.look(life.time(1, 9, 1))
        #expect(life.lines.count == 1)

        // The part about missed times cannot be read: what ran is known all the same.
        #expect(try await life.look(life.time(2, 7, 30)) == w.id)
        let good = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        var bad = good
        bad["passed"] = ["settled": "yes"]
        try JSONSerialization.data(withJSONObject: bad).write(to: url)
        life.relaunch()
        #expect(life.scheduler.loadIssue == nil)
        #expect(try await life.look(life.time(2, 7, 31)) == nil, "it ran twice")
        #expect(life.lines.count == 1)

        // Damaged: times up to then are not known.
        try Data("{\"fired\":".utf8).write(to: url)
        life.relaunch()
        try await life.look(life.time(5, 9))
        #expect(life.lines.count == 1, "\(life.lines.map(\.summary))")
        try await life.look(life.time(6, 9))
        #expect(life.lines.count == 2)
    }

    @Test("while the workflows cannot be read, nothing is forgotten and nothing is told")
    func workflowsUnreadable() async throws {
        let life = ScheduledPhone("flows")
        defer { life.app.cleanUp() }
        let w = try life.save("Morning")
        try await life.look(life.time(0, 7))
        try await life.look(life.time(0, 9))
        let files = FaultyFiles { _, call in if case .read = call { .ioError } else { nil } }
        let blind = WorkflowScheduler(library: WorkflowLibrary(fileURL: life.app.coordinator.paths.workflows, skills: life.app.skills, files: files),
                                      stateURL: life.app.coordinator.paths.workflowSchedule, clock: life.clock)
        #expect(blind.library.isWriteBlocked)
        let saved = try Data(contentsOf: life.app.coordinator.paths.workflowSchedule)
        _ = blind.tick(at: life.time(1, 9), runner: life.app.runner)
        #expect(try Data(contentsOf: life.app.coordinator.paths.workflowSchedule) == saved, "the missed times were dropped with the list")
        life.relaunch()
        try await life.look(life.time(1, 9, 1))
        #expect(life.cards[w.id]?.count == 2)
    }

    @Test("Jarvis is ended at any step: the next launch has exactly one line, and the mark")
    func killed() async throws {
        // How many file calls the look takes that finds it.
        func run(_ kill: Int?) async throws -> Int {
            struct Calls { var isCounting = false, made = 0 }
            let calls = Shared(Calls())
            let files = FaultyFiles(syncsDisk: false) { _, _ in
                calls.change { c in
                    guard c.isCounting else { return nil }
                    c.made += 1
                    return c.made - 1 == kill ? .kill : nil
                }
            }
            let life = ScheduledPhone("killed-\(kill ?? -1)", files: files)
            defer { life.app.cleanUp() }
            let w = try life.save("Morning")
            try await life.look(life.time(0, 7))
            calls.change { $0.isCounting = true }
            try await life.look(life.time(0, 9))
            calls.change { $0.isCounting = false }
            guard let kill else { return calls.now.made }
            // The next launch, over what is on the disk.
            let next = AppHarness("missed-killed-next", relaunchOf: life.app)
            let scheduler = WorkflowScheduler(library: next.library, stateURL: next.coordinator.paths.workflowSchedule, clock: life.clock)
            for minute in [10, 11] {
                _ = scheduler.tick(at: life.time(0, 9, minute), runner: next.runner)
                try await eventually("Activity has its lines") { !scheduler.isTelling }
            }
            _ = next.coordinator.ledger.records()
            let lines = next.history.filter { $0.didNotRun == true }
            #expect(lines.count == 1, "killed at call \(kill): \(next.history)")
            #expect(scheduler.missedRuns(at: life.time(0, 9, 11))[w.id]?.count == 1, "killed at call \(kill)")
            return 0
        }
        let calls = try await run(nil)
        #expect(calls > 6, "only \(calls) calls: the test kills nothing")
        for call in 0..<calls { _ = try await run(call) }
    }

    @Test("an entry goes through the history file and a backup as it is, and is no task to repeat")
    func entry() throws {
        let run = MissedRun(first: 100, last: 200, count: 2, reason: .busy)
        let entry = TaskRecord.missed(run, workflow: String(repeating: "w", count: 48), name: "Morning", at: Date(timeIntervalSince1970: 1_000))
        let coder = JSONEncoder(), reader = JSONDecoder()
        #expect(try reader.decode(TaskRecord.self, from: coder.encode(entry)) == entry)
        // An older file knows nothing of it.
        var object = try #require(try JSONSerialization.jsonObject(with: coder.encode(entry)) as? [String: Any])
        #expect(object.removeValue(forKey: "didNotRun") != nil)
        #expect(try reader.decode(TaskRecord.self, from: JSONSerialization.data(withJSONObject: object)).closedText == nil)
        #expect(TaskRecord.missed(run, workflow: "w", name: "Morning", at: Date()).id == "missed-w-100")
        #expect(entry.isWorkflow == true, "its name would stand on Ask as a task")
        #expect(entry.facts().map(\.name) == ["When"])
    }

    @Test("the sentences")
    func sentences() {
        let us = Locale(identifier: "en_US")
        // Wednesday 2026-12-09, 7:30.
        let slot = LocalTime.daysFromCivil(year: 2026, month: 12, day: 9) * 1_440 + 450
        func said(_ reason: MissedRun.Reason = .notOpen, count: Int = 1, daysLater: Int64? = nil) -> String {
            MissedRun(first: 0, last: slot, count: count, reason: reason).sentence(today: daysLater.map { slot + $0 * 1_440 }, locale: us)
                .replacingOccurrences(of: "\u{202F}", with: " ")
        }
        #expect(said() == "Jarvis was not open at 7:30 AM.")
        #expect(said(count: 2) == "Jarvis was not open at 7:30 AM. It also missed the time before.")
        #expect(said(count: 14) == "Jarvis was not open at 7:30 AM. It also missed the 13 times before.")
        #expect(said(.busy, daysLater: 0) == "Something else was running at 7:30 AM.")
        #expect(said(.noModel, daysLater: 1) == "No language model was ready yesterday at 7:30 AM.")
        #expect(said(.notReady, daysLater: 3) == "Something Jarvis needs was missing on Wednesday at 7:30 AM.")
        #expect(said(daysLater: 9) == "Jarvis was not open on December 9 at 7:30 AM.")
        #expect(said(daysLater: -1) == "Jarvis was not open at 7:30 AM.", "flew west over the date line")
    }

    @Test("slots and moments: every hour around both clock changes, and the weekdays of 600 days")
    func slots() throws {
        for zone in ["America/New_York", "Europe/Berlin", "Asia/Kolkata", "Pacific/Auckland", "UTC"] {
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = TimeZone(identifier: zone)!
            let start = Date(timeIntervalSince1970: 1_790_000_000 - 1_790_000_000.truncatingRemainder(dividingBy: 1_800))
            let now = LocalTime(date: start, calendar: calendar)
            for half in 0..<(600 * 48) where half % 7 == 0 || half % 48 < 10 {
                let date = start.addingTimeInterval(Double(half) * 1_800)
                let slot = now.slot(ofMinute: Int64(date.timeIntervalSince1970 / 60))
                #expect(slot == LocalTime(date: date, calendar: calendar).localMinute, "\(zone) \(date)")
                // Back again: the moment itself, or the first one that the clock showed so.
                let back = now.date(ofSlot: slot)
                #expect(back == date || now.slot(ofMinute: Int64(back.timeIntervalSince1970 / 60)) == slot && back < date, "\(zone) \(date) \(back)")
            }
        }
        // The core's weekday and the slot's agree.
        let schedule = Schedule(days: [.wed], hour: 7, minute: 30)
        for day in 0..<21 as Range<Int64> {
            let noon = (LocalTime.daysFromCivil(year: 2026, month: 12, day: 9) + day) * 1_440 + 720
            #expect(LocalTime.lastSlot(of: schedule, upTo: noon) == noon - (day % 7) * 1_440 - 270)
        }
    }

    /// Every scheduled time of a life with absences, relaunches, flights and changed clocks. What
    /// ran is never told as missed later (after a flight west a time that was missed can come
    /// again and run), nothing is told twice, and while neither the clock nor the zone changes
    /// nothing is left out.
    @Test("random lives: a time that ran is not told as missed, and none that did not run is left out")
    func randomLives() async throws {
        let zones = ["UTC", "America/New_York", "Asia/Kolkata", "Pacific/Auckland"].map { TimeZone(identifier: $0)! }
        for seed in 1...40 as ClosedRange<UInt64> {
            var random = Generator(state: seed)
            let life = ScheduledPhone("random-\(seed)")
            defer { life.app.cleanUp() }
            life.zone = zones.randomElement(using: &random)!
            let w = try life.save("Daily", hour: Int.random(in: 0..<24, using: &random), minute: Int.random(in: 0..<60, using: &random))
            guard case .schedule(let schedule) = w.trigger else { return }
            func scheduled(upTo slot: Int64) -> Int64 { LocalTime.lastSlot(of: schedule, upTo: slot)! }
            let isSteady = seed % 2 == 0
            var now = Date(timeIntervalSince1970: 1_790_000_000 + Double.random(in: 0..<86_400 * 300, using: &random))
            var ran: Set<Int64> = [], told: Set<Int64> = []
            var first: Int64?
            for _ in 0..<60 {
                var calendar = Calendar(identifier: .gregorian)
                calendar.timeZone = life.zone
                let time = LocalTime(date: now, calendar: calendar)
                first = first ?? time.localMinute
                let ranBefore = ran
                if try await life.look(time) != nil { ran.insert(scheduled(upTo: time.localMinute)) }
                // Each line says its first time in its id and its last one in its date.
                var lines: Set<Int64> = []
                for line in life.lines {
                    let from = try #require(Int64(line.id.dropFirst("missed-\(w.id)-".count)))
                    // (A time that the night skipped is dated an hour later.)
                    var slot = scheduled(upTo: LocalTime(date: line.finishedAt, calendar: calendar).localMinute)
                    while slot >= from {
                        if isSteady { #expect(lines.insert(slot).inserted, "seed \(seed): two lines tell of \(slot)") } else { lines.insert(slot) }
                        slot = scheduled(upTo: slot - 1)
                    }
                }
                if isSteady { #expect(lines.subtracting(told).isDisjoint(with: ranBefore), "seed \(seed): ran, and is told as missed") }
                if let card = life.cards[w.id] { #expect(!ranBefore.contains(card.last), "seed \(seed): the card says that \(card.last) did not run") }
                told = lines
                switch Int.random(in: 0..<8, using: &random) {
                case 0: now += Double.random(in: 1...4, using: &random) * 86_400
                case 1: life.relaunch()
                case 2 where !isSteady: life.zone = zones.randomElement(using: &random)!
                case 3 where !isSteady: now += Double.random(in: -40...40, using: &random) * 60
                default: break
                }
                now += Double.random(in: 60...30_000, using: &random)
            }
            #expect(told.count + ran.count > 10, "seed \(seed): nothing happened")
            guard isSteady, var slot = told.union(ran).max(), let first else { continue }
            while slot > first {
                #expect(told.contains(slot) || ran.contains(slot), "seed \(seed): \(slot) neither ran nor is told")
                slot = scheduled(upTo: slot - 1)
            }
        }
    }
}

/// The same numbers at every run (SplitMix64).
private struct Generator: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}
