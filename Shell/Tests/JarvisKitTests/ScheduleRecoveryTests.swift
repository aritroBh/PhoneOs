import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

private let utc: Calendar = {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    return calendar
}()

/// Monday 2026-11-23 plus `day` days, `hour:minute` UTC.
private func at(_ day: Int, _ hour: Int, _ minute: Int) -> LocalTime {
    LocalTime(date: utc.date(from: DateComponents(year: 2026, month: 11, day: 23 + day, hour: hour, minute: minute))!, calendar: utc)
}

@Suite("Schedules when the record cannot be saved, and when the clock was wrong", .timeLimit(.minutes(1)))
@MainActor
struct ScheduleRecoveryTests {
    private nonisolated static let start = Date(timeIntervalSince1970: 0)

    private func daily(_ h: AppHarness, _ hour: Int = 7, _ minute: Int = 30) throws -> Workflow {
        try h.library.save(WorkflowDraft(name: "Daily", trigger: TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: hour, minute: minute),
                                         steps: [StepDraft(kind: .notify, text: "daily")], onFailure: .stop))
    }

    @Test("a full disk: a run that could not be recorded never runs twice; it waits, says why, and runs once there is room")
    func recordNotSaved() async throws {
        let h = AppHarness("sched-full", libraryNow: { Self.start })
        defer { h.cleanUp() }
        let w = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        h.files.setFault { _, call in if case .write(let name) = call, name.contains("workflow-schedule") { .full } else { nil } }
        let first = WorkflowScheduler(library: h.library, stateURL: url, files: h.files)
        _ = first.tick(at: at(0, 7, 30), runner: h.runner)
        try await eventually("a run, if one started") { !h.runner.isRunning }
        // Jarvis is closed and opened again inside the window.
        let second = WorkflowScheduler(library: h.library, stateURL: url, files: h.files)
        _ = second.tick(at: at(0, 7, 35), runner: h.runner)
        try await eventually("a run, if one started") { !h.runner.isRunning }
        #expect(h.notifier.posted.withLock { $0.count } <= 1, "the same scheduled minute ran twice")
        #expect(second.problem?.contains("No space left") == true, "nobody is told why the schedule waits: \(second.problem ?? "nil")")

        h.files.setFault { _, _ in nil }
        #expect(second.tick(at: at(0, 7, 40), runner: h.runner) == w.id, "it did not run once there was room")
        try await eventually("the run") { !h.runner.isRunning }
        #expect(second.problem == nil)
        #expect(second.tick(at: at(0, 7, 41), runner: h.runner) == nil)
        #expect(h.notifier.posted.withLock { $0 } == ["daily"])
        #expect(WorkflowScheduler(library: h.library, stateURL: url).due(at: at(0, 7, 42)).isEmpty)
    }

    @Test("there is room again after the time for a missed run is over: nothing is on hold, and nothing says so (START-5)")
    func holdEnds() async throws {
        let h = AppHarness("sched-hold", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        h.files.setFault { _, call in if case .write(let name) = call, name.contains("workflow-schedule") { .full } else { nil } }
        let s = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule, files: h.files)
        #expect(s.tick(at: at(0, 7, 30), runner: h.runner) == nil)
        #expect(s.problem != nil)
        #expect(s.tick(at: at(0, 7, 50), runner: h.runner) == nil)
        #expect(s.problem != nil, "there is still no room")
        h.files.setFault { _, _ in nil }
        #expect(s.tick(at: at(0, 8, 0), runner: h.runner) == nil)
        #expect(s.problem == nil, "it says so until the next run: \(s.problem ?? "")")
    }

    @Test("the runner did not answer at the minute of a schedule: it is tried again, also after a relaunch, runs once, and not after the window (TIME-12)")
    func silentRunner() async throws {
        func block(_ runner: RunnerReadiness) -> ReadinessBlock {
            ReadinessBlock(use: .task, missing: [ReadinessRow(id: .runner, title: "Runner", noun: "the runner", purpose: "Taps.",
                                                              needs: ReadinessNeeds(required: [.task]), state: RunnerCheck.state(runner))])!
        }
        // (the runner at 7:30, the minute from which it answers, the minute in which the workflow
        // starts)
        for (runner, answers, runs) in [(RunnerReadiness.silent, 31, 31), (.stuck, 40, 40), (.silent, 41, 41), (.silent, 99, nil), (.notRunning, 31, nil)]
            as [(RunnerReadiness, Int, Int?)] {
            let gate = StartGate(block(runner))
            let h = AppHarness("sched-silent", rules: ScriptedOwner.Rules(approve: [.firstUse]), libraryNow: { Self.start }, gate: gate)
            defer { h.cleanUp() }
            let w = try h.library.save(WorkflowDraft(name: "Wi-Fi", trigger: TriggerDraft(kind: .schedule, days: [.mon], hour: 7, minute: 30),
                                                     steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
            let url = h.coordinator.paths.workflowSchedule
            var now = at(0, 7, 30)
            var s = WorkflowScheduler(library: h.library, stateURL: url)
            h.center.observe { s.heard($0, at: now) }
            var began: [Int] = []
            for minute in 30..<60 {
                now = at(0, 7, minute)
                if minute == answers { gate.block = nil }
                let looked = gate.block == nil
                if s.tick(at: now, runner: h.runner) == w.id, looked { began.append(minute) }
                try await eventually("the start to come to its end") { !h.runner.isRunning && !h.center.isBusy }
                // Closed and opened again now and then: nothing of it is lost, and nothing doubled.
                if minute % 10 == 9 { s = WorkflowScheduler(library: h.library, stateURL: url) }
            }
            #expect(began == (runs.map { [$0] } ?? []), "\(runner), answers from 7:\(answers): started at \(began)")
            #expect(h.library.workflow(id: w.id)?.runs == (runs == nil ? 0 : 1))
        }
    }

    @Test("a damaged record, and Jarvis is ended (or the disk is full) before the new one is written: what ran does not run again (START-6)",
          arguments: [FaultyFiles.Fault.kill, .full])
    func damagedThenEnded(fault: FaultyFiles.Fault) async throws {
        let h = AppHarness("sched-damaged-end", libraryNow: { Self.start })
        defer { h.cleanUp() }
        let w = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        #expect(WorkflowScheduler(library: h.library, stateURL: url).tick(at: at(0, 7, 30), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        try Data("damaged".utf8).write(to: url)

        // The next launch finds it, sets it aside and cannot write the new one.
        let found = utc.date(from: DateComponents(year: 2026, month: 11, day: 23, hour: 7, minute: 32))!
        let failing = FaultyFiles { _, call in if case .write = call { fault } else { nil } }
        _ = WorkflowScheduler(library: h.library, stateURL: url, files: failing, now: { found })
        #expect(!FileManager.default.fileExists(atPath: url.path), "it was written all the same")

        let next = WorkflowScheduler(library: h.library, stateURL: url)
        #expect(next.due(at: at(0, 7, 33)).isEmpty, "the run of 7:30 comes a second time")
        // Closed once more, and on the next day as always.
        let last = WorkflowScheduler(library: h.library, stateURL: url)
        #expect(last.due(at: at(0, 7, 34)).isEmpty)
        #expect(last.due(at: at(1, 7, 30)).map(\.workflow.id) == [w.id])
    }

    @Test("a workflow is recorded as fired before its first step, so a kill in it cannot repeat it")
    func recordedBeforeTheRun() async throws {
        let h = AppHarness("sched-order", rules: ScriptedOwner.Rules(yes: nil), libraryNow: { Self.start })
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Asks", trigger: TriggerDraft(kind: .schedule, days: [.mon], hour: 7, minute: 30),
                                                 steps: [StepDraft(kind: .askOwner, text: "Go on?")], onFailure: .stop))
        let url = h.coordinator.paths.workflowSchedule
        let scheduler = WorkflowScheduler(library: h.library, stateURL: url, files: h.files)
        #expect(scheduler.tick(at: at(0, 7, 30), runner: h.runner) == w.id)
        let onDisk = WorkflowScheduler(library: h.library, stateURL: url)
        #expect(onDisk.due(at: at(0, 7, 31)).isEmpty, "the run goes on and the disk does not know that it fired")
        try await eventually("the question") { h.center.broker.pending != nil }
        h.kill()
        let again = AppHarness("sched-order", libraryNow: { Self.start }, relaunchOf: h)
        let relaunched = WorkflowScheduler(library: again.library, stateURL: url)
        #expect(relaunched.tick(at: at(0, 7, 35), runner: again.runner) == nil, "the interrupted workflow was started again by itself")
        #expect(relaunched.tick(at: at(7, 7, 30), runner: again.runner) == w.id, "next week's run is lost")
        again.runner.cancel()
    }

    @Test("a clock that ran ahead (a day, a year) and was set right does not stop a schedule", arguments: [1, 2, 40, 365])
    func clockRanAhead(days: Int) async throws {
        let h = AppHarness("sched-ahead", libraryNow: { Self.start })
        defer { h.cleanUp() }
        let w = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        let clock = ManualClock()
        let scheduler = WorkflowScheduler(library: h.library, stateURL: url, clock: clock)
        #expect(scheduler.due(at: at(days, 7, 30)).count == 1)
        scheduler.markFired(try #require(scheduler.due(at: at(days, 7, 30)).first))
        // The clock is right again: today's minute, just gone, may be the one that ran.
        #expect(scheduler.due(at: at(0, 7, 33)).isEmpty, "ran again minutes after it ran")
        for day in 1...3 {
            clock.advance(by: .seconds(86_400))
            let fire = scheduler.due(at: at(day, 7, 30))
            #expect(fire.map(\.workflow.id) == [w.id], "day \(day): blocked by a minute \(days) days away")
            fire.forEach { scheduler.markFired($0) }
            #expect(scheduler.due(at: at(day, 7, 31)).isEmpty)
        }
        // The same after a relaunch right after the correction.
        let other = AppHarness("sched-ahead-2", libraryNow: { Self.start })
        defer { other.cleanUp() }
        _ = try daily(other)
        let otherURL = other.coordinator.paths.workflowSchedule
        let before = WorkflowScheduler(library: other.library, stateURL: otherURL)
        before.markFired(try #require(before.due(at: at(days, 7, 30)).first))
        let relaunched = WorkflowScheduler(library: other.library, stateURL: otherURL)
        #expect(relaunched.due(at: at(0, 7, 33)).isEmpty)
        #expect(relaunched.due(at: at(1, 7, 30)).count == 1)
    }

    @Test("the date was set ahead by exactly the time to the next run: that run is not lost (WF-22)", arguments: [false, true])
    func aheadByOneRun(weekly: Bool) async throws {
        let h = AppHarness("sched-one-run", libraryNow: { Self.start })
        defer { h.cleanUp() }
        let days: Set<WeekdayOption> = weekly ? [.mon] : Set(WeekdayOption.allCases), next = weekly ? 7 : 1
        let w = try h.library.save(WorkflowDraft(name: "Due", trigger: TriggerDraft(kind: .schedule, days: days, hour: 7, minute: 30),
                                                 steps: [StepDraft(kind: .notify, text: "due")], onFailure: .stop))
        let url = h.coordinator.paths.workflowSchedule
        for relaunched in [false, true] {
            let clock = ManualClock()
            var scheduler = WorkflowScheduler(library: h.library, stateURL: url, clock: clock)
            // The date is set ahead for a game; the workflow runs; the date is set back.
            scheduler.markFired(try #require(scheduler.due(at: at(next, 7, 30)).first))
            if relaunched { scheduler = WorkflowScheduler(library: h.library, stateURL: url, clock: clock) }
            #expect(scheduler.due(at: at(0, 7, 32)).isEmpty, "ran again two minutes after it ran")
            clock.advance(by: .seconds(86_400 * next))
            #expect(scheduler.due(at: at(next, 7, 30)).map(\.workflow.id) == [w.id], "the next run is lost")
            try FileManager.default.removeItem(at: url)
        }
    }

    @Test("Jarvis stayed closed since the clock was set right and is opened in the very minute: it runs, once; opened later it does not guess", arguments: [2, 365])
    func firstCheckInTheMinute(days: Int) async throws {
        let h = AppHarness("sched-first-check", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        for (first, count) in [(at(1, 7, 30), 1), (at(1, 7, 31), 0)] {
            let wrong = WorkflowScheduler(library: h.library, stateURL: url)
            wrong.markFired(try #require(wrong.due(at: at(days, 7, 30)).first))
            let scheduler = WorkflowScheduler(library: h.library, stateURL: url)
            let fires = scheduler.due(at: first)
            #expect(fires.count == count)
            fires.forEach { scheduler.markFired($0) }
            #expect(scheduler.due(at: at(1, 7, 32)).isEmpty)
            try FileManager.default.removeItem(at: url)
        }
    }

    @Test("a right clock is set back for some minutes and put right: the workflow that ran at its minute does not run again", arguments: [90, 1_440, 1_441, 2_880])
    func setBackForAMoment(minutes: Int) async throws {
        let h = AppHarness("sched-moment", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let clock = ManualClock()
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule, clock: clock)
        scheduler.markFired(try #require(scheduler.due(at: at(9, 7, 30)).first))
        clock.advance(by: .seconds(60))
        let back = LocalTime(date: Date(timeIntervalSince1970: Double(at(9, 7, 31).epochMinute - Int64(minutes)) * 60), calendar: utc)
        #expect(scheduler.due(at: back).isEmpty, "the clock was set back by \(minutes) minutes, and it ran at once")
        clock.advance(by: .seconds(300))
        #expect(scheduler.due(at: at(9, 7, 36)).isEmpty, "ran twice within six minutes")
        clock.advance(by: .seconds(86_400))
        #expect(scheduler.due(at: at(10, 7, 30)).count == 1, "the next day's run is lost")
    }

    @Test("the date is put right in the very minute in which it ran: not again seconds later")
    func putRightInTheMinute() async throws {
        let h = AppHarness("sched-same-minute", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let clock = ManualClock()
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule, clock: clock)
        scheduler.markFired(try #require(scheduler.due(at: at(1, 7, 30)).first))
        clock.advance(by: .seconds(20))
        #expect(scheduler.due(at: at(0, 7, 30)).isEmpty)
        clock.advance(by: .seconds(86_400))
        #expect(scheduler.due(at: at(1, 7, 30)).count == 1)
    }

    @Test("a workflow saved with a new time runs at it, however soon after its last run")
    func savedAgain() async throws {
        let now = Mutex(Self.start)
        let h = AppHarness("sched-new-time", libraryNow: { now.withLock { $0 } })
        defer { h.cleanUp() }
        let w = try daily(h)
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule, clock: ManualClock())
        scheduler.markFired(try #require(scheduler.due(at: at(0, 7, 30)).first))
        now.withLock { $0 = Date(timeIntervalSince1970: Double(at(0, 7, 31).epochMinute) * 60) }
        var draft = WorkflowDraft(workflow: w)
        draft.trigger.minute = 33
        _ = try h.library.save(draft)
        #expect(scheduler.due(at: at(0, 7, 33)).count == 1, "the owner tries the new time and nothing happens")
    }

    @Test("an ordinary correction of the clock (minutes) never makes a minute run twice", arguments: [1, 3, 20, 59])
    func smallCorrections(minutes: Int) async throws {
        let h = AppHarness("sched-corrected", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let clock = ManualClock()
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule, clock: clock)
        scheduler.markFired(try #require(scheduler.due(at: at(0, 7, 30)).first))
        // Only the recorded minute, not the hour, keeps it from running again.
        clock.advance(by: .seconds(7_200))
        // Set back by some minutes, the same minute comes again.
        let back = 7 * 60 + 30 - minutes
        for minute in back...(7 * 60 + 50) {
            #expect(scheduler.due(at: at(0, minute / 60, minute % 60)).isEmpty, "ran again at \(minute / 60):\(minute % 60)")
        }
        clock.advance(by: .seconds(86_400))
        #expect(scheduler.due(at: at(1, 7, 30)).count == 1)
    }

    @Test("a workflow saved while the clock ran ahead runs at its minute once the clock is right, and is not caught up")
    func savedAhead() async throws {
        let ahead = Double(at(365, 9, 0).epochMinute) * 60
        let h = AppHarness("sched-saved-ahead", libraryNow: { Date(timeIntervalSince1970: ahead) })
        defer { h.cleanUp() }
        let w = try daily(h)
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule)
        // When it was really saved is not known: no catching up.
        #expect(scheduler.due(at: at(0, 7, 33)).isEmpty)
        #expect(scheduler.due(at: at(1, 7, 30)).map(\.workflow.id) == [w.id], "waits a year for the day it was \"saved\"")
    }

    @Test("a record found damaged while the clock ran ahead does not stop every schedule for a year")
    func damagedAhead() async throws {
        let h = AppHarness("sched-damaged-ahead", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        try Data("{".utf8).write(to: url)
        let ahead = Double(at(365, 9, 0).epochMinute) * 60
        _ = WorkflowScheduler(library: h.library, stateURL: url, now: { Date(timeIntervalSince1970: ahead) })
        let scheduler = WorkflowScheduler(library: h.library, stateURL: url)
        #expect(scheduler.due(at: at(1, 7, 30)).count == 1)
    }

    @Test("a record found damaged while the clock was a day ahead does not hold the next day's run back")
    func damagedOneDayAhead() async throws {
        let h = AppHarness("sched-damaged-day", libraryNow: { Self.start })
        defer { h.cleanUp() }
        _ = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        try Data("{".utf8).write(to: url)
        // Tuesday 08:00 by the clock; it is Monday 08:00.
        let ahead = Double(at(1, 8, 0).epochMinute) * 60
        let scheduler = WorkflowScheduler(library: h.library, stateURL: url, now: { Date(timeIntervalSince1970: ahead) })
        #expect(scheduler.due(at: at(0, 8, 1)).isEmpty)
        #expect(scheduler.due(at: at(1, 7, 30)).count == 1, "Tuesday's run waits for the minute the record was found damaged")
    }

    /// Small, seeded, reproducible.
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

    /// Before WF-22 no local minute ran twice in a row, whatever the clock did. That cost a run
    /// when the date had been set ahead by exactly the time to it. Now a minute that ran while
    /// the clock was more than an hour ahead of what it was set back to does not count.
    @Test("random clocks (jumps of minutes to years, both ways, zones, relaunches): no local minute fires twice in a row unless the clock was set back by more than an hour in between, and a day after the last jump every schedule runs again")
    func randomClocks() throws {
        let zones = ["UTC", "America/New_York", "Asia/Kolkata", "Pacific/Auckland"].map { TimeZone(identifier: $0)! }
        for seed in 1...60 as ClosedRange<UInt64> {
            var random = Generator(state: seed)
            let h = AppHarness("sched-random-\(seed)", libraryNow: { Self.start })
            defer { h.cleanUp() }
            let hour = Int.random(in: 0..<24, using: &random), minute = Int.random(in: 0..<60, using: &random)
            _ = try daily(h, hour, minute)
            let url = h.coordinator.paths.workflowSchedule
            let clock = ManualClock()
            var scheduler = WorkflowScheduler(library: h.library, stateURL: url, clock: clock)
            var now = Date(timeIntervalSince1970: 1_800_000_000 + Double.random(in: 0..<86_400 * 400, using: &random))
            var zone = zones.randomElement(using: &random)!
            var lastSlot: Int64?
            var fires: [Date] = []
            // The earliest time the clock showed since the last run.
            var earliest = now
            // Real time of the last run, forgotten by a relaunch.
            var ranAtMs: UInt64?
            func check() {
                var calendar = Calendar(identifier: .gregorian)
                calendar.timeZone = zone
                earliest = min(earliest, now)
                for fire in scheduler.due(at: LocalTime(date: now, calendar: calendar)) {
                    scheduler.markFired(fire)
                    let setBack = fires.last.map { $0.timeIntervalSince(earliest) > 3_600 } ?? false
                    #expect(fire.localSlot != lastSlot || setBack, "seed \(seed): the same local minute fired twice, at \(now)")
                    if let ranAtMs { #expect(clock.nowMs() - ranAtMs >= 3_600_000, "seed \(seed): ran twice within an hour, at \(now)") }
                    lastSlot = fire.localSlot
                    fires.append(now)
                    earliest = now
                    ranAtMs = clock.nowMs()
                }
                now += 300
                clock.advance(by: .seconds(300))
            }
            for _ in 0..<6 {
                switch Int.random(in: 0..<5, using: &random) {
                case 0: now += Double.random(in: -90...90, using: &random) * 60
                case 1: now += Double.random(in: -3...3, using: &random) * 86_400
                case 2: now += Double.random(in: -800...800, using: &random) * 86_400
                case 3: zone = zones.randomElement(using: &random)!
                default:
                    scheduler = WorkflowScheduler(library: h.library, stateURL: url, clock: clock)
                    ranAtMs = nil
                }
                // Half a day of checks, five minutes apart (inside the window).
                for _ in 0..<144 { check() }
            }
            // The clock is right and stays so: after a day nothing of the jumps is left.
            for _ in 0..<(288 + 144) { check() }
            let before = fires.count
            for _ in 0..<(3 * 288) { check() }
            #expect((3...4).contains(fires.count - before), "seed \(seed): \(fires.count - before) runs in three days")
        }
    }
}
