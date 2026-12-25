import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// GAP-16, battery: what starts by itself does not empty the phone. With the real workflow runner,
/// scheduler, notices and core.
@Suite("A nearly empty battery", .timeLimit(.minutes(1)))
@MainActor
struct BatteryRuleTests {
    private nonisolated static func battery(_ percent: Int?, _ power: DeviceState.Power = .battery, saves: Bool = false) -> DeviceState {
        DeviceState(batteryPercent: percent, power: power, lowPowerMode: saves, freeBytes: 1, totalBytes: 2)
    }

    private nonisolated static func phone(_ device: DeviceState) -> InMemoryNativePhone {
        var state = InMemoryNativePhone.State()
        state.device = device
        return InMemoryNativePhone(state)
    }

    @Test("below ten percent without a charger nothing begins that a time or an automation starts; everything else does")
    func rule() async {
        let states: [(DeviceState, low: Bool)] = [
            (Self.battery(9), true), (Self.battery(0), true), (Self.battery(9, saves: true), true), (Self.battery(10), false), (Self.battery(64), false),
            (Self.battery(9, .charging), false), (Self.battery(9, .full), false), (Self.battery(9, .unknown), false), (Self.battery(nil), false),
        ]
        let tag = WorkflowRunTag(runId: "r", workflowId: "w", name: "Evening", step: 1)
        for (state, low) in states {
            #expect(BatteryRule.isLow(state) == low, "\(state)")
            for unasked in [nil] + UnaskedRun.allCases.map(Optional.some) {
                let block = await BatteryRule.block(.owner, unasked, device: Self.phone(state))
                #expect((block != nil) == (low && (unasked == .schedule || unasked == .shortcut)), "\(state), \(String(describing: unasked))")
                #expect(block?.isLowBattery ?? true && block?.mayPass != true)
                // A workflow that has begun goes on, whatever its next step finds.
                #expect(await BatteryRule.block(.workflow(tag), unasked, device: Self.phone(state)) == nil)
            }
        }
    }

    @Test("Ask has one line about it, and none when all is well")
    func line() {
        #expect(BatteryRule.line(Self.battery(7))?.contains("7 percent") == true)
        #expect(BatteryRule.line(Self.battery(7, saves: true)) == BatteryRule.line(Self.battery(7)))
        #expect(BatteryRule.line(Self.battery(64, saves: true))?.contains("Low Power Mode") == true)
        #expect(BatteryRule.line(Self.battery(7, .charging)) == nil && BatteryRule.line(Self.battery(64)) == nil && BatteryRule.line(Self.battery(nil)) == nil)
    }

    /// Monday 2026-11-23, 7:30 UTC, `minutes` later.
    private func time(_ minutes: Int) -> LocalTime {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return LocalTime(date: Date(timeIntervalSince1970: 1_795_419_000 + Double(minutes) * 60), calendar: calendar)
    }

    private func lines(_ h: BackgroundHarness) -> [TaskRecord] { h.app.history.filter { $0.didNotRun == true } }

    @Test("a schedule: one notification, one line in Activity, the card's Run now works, and with the charger the next one runs")
    func schedule() async throws {
        let phone = Self.phone(Self.battery(8))
        // Saved long ago: a minute from before that is not caught up.
        let h = BackgroundHarness("battery-schedule", libraryNow: { Date(timeIntervalSince1970: 0) }, device: phone)
        defer { h.cleanUp() }
        let daily = TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: 7, minute: 30)
        let w = try h.app.library.save(WorkflowDraft(name: "Morning", trigger: daily, steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let clock = ManualClock()
        let scheduler = WorkflowScheduler(library: h.app.library, stateURL: h.app.coordinator.paths.workflowSchedule, files: h.app.files, clock: clock)
        var now = time(-30)
        h.app.center.observe { scheduler.heard($0, at: now) }
        func look(_ minutes: Int) async throws -> String? {
            let next = time(minutes)
            clock.advance(by: .seconds((next.epochMinute - now.epochMinute) * 60))
            now = next
            let started = scheduler.tick(at: now, runner: h.app.runner)
            // (The owner has a few seconds to stop one that begins.)
            while h.app.center.isBusy || h.app.runner.isRunning || scheduler.isTelling { try await h.beat() }
            return started
        }
        _ = try await look(-30)
        h.leave()
        for minutes in 0...14 { _ = try await look(minutes) }
        try await h.settle()
        #expect(h.app.coordinator.ledger.records().allSatisfy { $0.didNotRun == true }, "it began")
        #expect(lines(h).count == 1 && lines(h)[0].task == "Morning" && lines(h)[0].summary.hasPrefix("The battery was below 10 percent at 7:30"), "\(lines(h))")
        try await eventually("the notification") { h.notices.now.shown == [.lowBattery] }
        #expect(h.notices.now.alerts == [.lowBattery], "told \(h.notices.now.alerts.count) times")
        #expect(scheduler.missedRuns(at: now)[w.id]?.reason == .lowBattery, "no Run now on the card")
        for word in ["Morning", "Wi-Fi"] { #expect(!OwnerNotice.lowBattery.text.contains(word)) }

        // Back in Jarvis the notification goes. By hand it runs, with the battery as it is.
        h.open()
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        let byHand = try await value(of: try h.app.runner.start(id: w.id, unasked: nil).get(), "the run by hand")
        #expect(byHand.status == .succeeded && scheduler.missedRuns(at: now).isEmpty)

        phone.change { $0.device.power = .charging }
        #expect(try await look(1_440) == w.id)
        #expect(h.app.history.filter { $0.isWorkflow == true && $0.status == .success }.count == 2 && lines(h).count == 1)
    }

    @Test("an automation: the same, and Shortcuts gets the reason")
    func automation() async throws {
        let h = BackgroundHarness("battery-automation", device: Self.phone(Self.battery(3)))
        defer { h.cleanUp() }
        let w = try h.app.library.save(WorkflowDraft(name: "Leaving", trigger: TriggerDraft(kind: .external, key: "leaving"),
                                                     steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        let scheduler = WorkflowScheduler(library: h.app.library, stateURL: h.app.coordinator.paths.workflowSchedule, files: h.app.files, clock: ManualClock())
        h.app.center.observe { [self] in scheduler.heard($0, at: time(0)) }
        h.leave()
        let desk = ExternalDesk(workflows: h.app.library, center: h.app.center, runner: h.app.runner, scheduler: scheduler, now: { [self] in time(0) })
        let answer = await desk.runWorkflow("leaving", limit: .seconds(20))
        #expect("\(answer)".contains("The battery is below 10 percent"), "\(answer)")
        #expect(lines(h).map(\.task) == ["Leaving"] && h.app.history.count == 1)
        #expect(lines(h).first?.summary == "The battery is below 10 percent and no charger is connected. You can start it by hand.")
        try await eventually("the notification") { h.notices.now.alerts == [.lowBattery] }
        #expect(try await value(of: try h.app.runner.start(id: w.id, unasked: nil).get(), "the run by hand").status == .succeeded)
    }

    @Test("a workflow without a task, and what the owner, Siri, a device or the voice starts, begins with one percent left")
    func beginsAlways() async throws {
        let h = AppHarness("battery-begins", device: Self.phone(Self.battery(1)))
        defer { h.cleanUp() }
        let note = try h.library.save(WorkflowDraft(name: "Note", steps: [StepDraft(kind: .notify, text: "Good night")]))
        #expect(await h.runner.run(id: note.id, unasked: .schedule) == .success(try #require(h.runner.progress?.outcome)))
        #expect(h.notifier.posted.withLock { $0 } == ["Good night"])
        for (origin, unasked) in [(TaskOrigin.owner, UnaskedRun?.none), (.owner, .siri), (.owner, .next), (.voice, .voice),
                                  (.remote(taskId: 1, deviceId: "d", deviceName: "Mac"), .device)] {
            let run = try h.center.start("Turn off Wi-Fi", origin: origin, unasked: unasked).get()
            #expect(try await value(of: run, "the task").outcome.status == .success, "\(origin)")
        }
    }
}
