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

    @Test("a clock that ran a year ahead and was set right does not stop a schedule for a year", arguments: [2, 40, 365])
    func clockRanAhead(days: Int) async throws {
        let h = AppHarness("sched-ahead", libraryNow: { Self.start })
        defer { h.cleanUp() }
        let w = try daily(h)
        let url = h.coordinator.paths.workflowSchedule
        let scheduler = WorkflowScheduler(library: h.library, stateURL: url)
        #expect(scheduler.due(at: at(days, 7, 30)).count == 1)
        scheduler.markFired(try #require(scheduler.due(at: at(days, 7, 30)).first))
        // The clock is right again: today's minute, just gone, may be the one that ran.
        #expect(scheduler.due(at: at(0, 7, 33)).isEmpty, "ran again minutes after it ran")
        for day in 1...3 {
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

    @Test("random clocks (jumps of minutes to years, both ways, zones, relaunches): no local minute fires twice in a row, and a day after the last jump every schedule runs again")
    func randomClocks() throws {
        let zones = ["UTC", "America/New_York", "Asia/Kolkata", "Pacific/Auckland"].map { TimeZone(identifier: $0)! }
        for seed in 1...60 as ClosedRange<UInt64> {
            var random = Generator(state: seed)
            let h = AppHarness("sched-random-\(seed)", libraryNow: { Self.start })
            defer { h.cleanUp() }
            let hour = Int.random(in: 0..<24, using: &random), minute = Int.random(in: 0..<60, using: &random)
            _ = try daily(h, hour, minute)
            let url = h.coordinator.paths.workflowSchedule
            var scheduler = WorkflowScheduler(library: h.library, stateURL: url)
            var now = Date(timeIntervalSince1970: 1_800_000_000 + Double.random(in: 0..<86_400 * 400, using: &random))
            var zone = zones.randomElement(using: &random)!
            var lastSlot: Int64?
            var fires: [Date] = []
            func check() {
                var calendar = Calendar(identifier: .gregorian)
                calendar.timeZone = zone
                for fire in scheduler.due(at: LocalTime(date: now, calendar: calendar)) {
                    scheduler.markFired(fire)
                    #expect(fire.localSlot != lastSlot, "seed \(seed): the same local minute fired twice, at \(now)")
                    lastSlot = fire.localSlot
                    fires.append(now)
                }
            }
            for _ in 0..<6 {
                switch Int.random(in: 0..<5, using: &random) {
                case 0: now += Double.random(in: -90...90, using: &random) * 60
                case 1: now += Double.random(in: -3...3, using: &random) * 86_400
                case 2: now += Double.random(in: -800...800, using: &random) * 86_400
                case 3: zone = zones.randomElement(using: &random)!
                default: scheduler = WorkflowScheduler(library: h.library, stateURL: url)
                }
                // Half a day of checks, five minutes apart (inside the window).
                for _ in 0..<144 { check(); now += 300 }
            }
            // The clock is right and stays so: after a day nothing of the jumps is left.
            for _ in 0..<(288 + 144) { check(); now += 300 }
            let before = fires.count
            for _ in 0..<(3 * 288) { check(); now += 300 }
            #expect((3...4).contains(fires.count - before), "seed \(seed): \(fires.count - before) runs in three days")
        }
    }
}
