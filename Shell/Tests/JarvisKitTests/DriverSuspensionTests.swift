import Foundation
import JarvisCore
import Synchronization
import Testing
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import JarvisKit

/// The fake Settings phone, with something that happens in the middle of a call: `at` names
/// the call ("snapshot 2", "command 1"), `then` what happens there.
private final class EventfulPhone: PhoneRunner {
    let inner = FakePhone()
    private let at: String
    private let happens: @Sendable () async -> Void
    private let counts = Mutex<[String: Int]>([:])
    /// Everything asked of the phone, in order.
    let log = Mutex<[String]>([])

    init(at: String, then happens: @escaping @Sendable () async -> Void) {
        self.at = at
        self.happens = happens
    }

    private func meet(_ call: String) async {
        let n = counts.withLock { c -> Int in
            c[call, default: 0] += 1
            return c[call]!
        }
        log.withLock { $0.append("\(call) \(n)") }
        if at == "\(call) \(n)" { await happens() }
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let seen = try await inner.snapshot(includeScreenshot: includeScreenshot)
        await meet("snapshot")
        return seen
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        // As the real clients do it, right before the bytes leave.
        try CommandPermit.check()
        await meet("command")
        return try await inner.perform(command)
    }

    func frontBundleId() async throws -> String? {
        await meet("front")
        return settingsBundle
    }

    func lockState() async throws -> DeviceLockState { .unlocked }

    /// Whether a command was carried out with no snapshot begun after `event` and before it.
    func snapshotsBefore(command n: Int) -> Int {
        log.withLock { log in
            let end = log.firstIndex(of: "command \(n)") ?? log.endIndex
            return log[..<end].filter { $0.hasPrefix("snapshot") }.count
        }
    }
}

/// iOS suspended Jarvis in the middle of a run: the clock of the watch jumps, as the phone's
/// does while the process stands still.
@Suite("Driver: suspended in the middle", .timeLimit(.minutes(1)))
struct DriverSuspensionTests {
    static let beat: Duration = .milliseconds(5)

    /// Runs the Wi-Fi task. `watchClock` jumps when the test suspends the process; the core's
    /// clock is the same one, as in the app.
    private func run(
        _ phone: any PhoneRunner, clock: ManualClock, gate: FakeGate = FakeGate(), model: FakeModel = FakeModel(),
        humanTimeout: Duration? = .seconds(600), maxMinutes: UInt64 = 10, maxLockedWaitMs: UInt64 = 1_800_000,
        beat: Duration = beat, beforeLeaving: (@Sendable () async -> Void)? = nil
    ) async throws -> (RunResult, [DriverUpdate]) {
        let config = try SessionConfigBuilder.make(
            capabilities: model.capabilities,
            knownApps: [AppInfo(bundleId: settingsBundle, name: "Settings")],
            adjustPolicy: { policy in
                policy.firstUseApproval = false
                policy.maxDurationMs = maxMinutes * 60_000
                policy.maxLockedWaitMs = maxLockedWaitMs
            }
        )
        let deps = DriverDependencies(
            runner: phone, model: model, tools: ToolRegistry(), human: gate, memory: RecordingMemory(),
            screenshots: ScreenshotStore(), clock: clock, suspension: SuspensionWatch(clock: clock, beat: beat),
            beforeLeaving: beforeLeaving
        )
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "gap", text: "Turn off Wi-Fi"), memoryJSON: "", dependencies: deps,
            configuration: DriverConfiguration(observeRetryDelay: .milliseconds(1), humanTimeout: humanTimeout,
                                               unlockPollInterval: .milliseconds(1), lockWatchInterval: .milliseconds(20))
        )
        let collector = Task { () -> [DriverUpdate] in
            var all: [DriverUpdate] = []
            for await update in driver.updates { all.append(update) }
            return all
        }
        let result = await driver.run()
        return (result, await collector.value)
    }

    private func notes(_ updates: [DriverUpdate]) -> [String] {
        updates.compactMap { if case .note(let n) = $0, n.contains("suspended") { n } else { nil } }
    }

    /// Looks before the first command when nothing happens: one to decide on, one after the
    /// approval (every action on a screen read as text is asked).
    static let looksBeforeFirstCommand = 2

    @Test("without a suspension nothing changes")
    func undisturbed() async throws {
        let clock = ManualClock()
        let phone = EventfulPhone(at: "never") {}
        let (result, updates) = try await run(phone, clock: clock)
        #expect(result.outcome.status == .success)
        #expect(notes(updates).isEmpty)
        #expect(phone.snapshotsBefore(command: 1) == Self.looksBeforeFirstCommand)
    }

    /// What keeps Jarvis running behind another app is waited for, once.
    @Test("nothing is done to the phone before Jarvis is ready to leave the front")
    func readyBeforeLeaving() async throws {
        let clock = ManualClock()
        let phone = EventfulPhone(at: "never") {}
        let (result, _) = try await run(phone, clock: clock) { phone.log.withLock { $0.append("ready") } }
        #expect(result.outcome.status == .success)
        let log = phone.log.withLock { $0 }
        #expect(log.filter { $0 == "ready" }.count == 1, "\(log)")
        let ready = try #require(log.firstIndex(of: "ready"))
        #expect(!log[..<ready].contains { $0.hasPrefix("command") }, "\(log)")
        #expect(log[..<ready].contains("snapshot 1"), "it does not hold up the first look")
        #expect(log.contains("command 2"))
    }

    /// Longer than the task's time budget (10 min) and shorter than the owner's limit (30 min),
    /// at every kind of moment: the run goes on, on a fresh look, and finishes.
    @Test("the run goes on with a fresh look", arguments: ["snapshot 1", "snapshot 2", "command 1", "command 2", "front 2"])
    func goesOn(at moment: String) async throws {
        let clock = ManualClock()
        let phone = EventfulPhone(at: moment) { clock.advance(by: .seconds(900)) }
        let (result, updates) = try await run(phone, clock: clock)
        #expect(result.outcome.status == .success, "\(result.outcome)")
        #expect(result.endReason == .sessionFinished)
        #expect(phone.inner.page == .wifiOff)
        #expect(notes(updates) == ["Jarvis was suspended for 15 minutes. It looks at the screen again before it goes on."])
        // The suspended time is not the task's.
        #expect(result.outcome.durationMs < 60_000, "\(result.outcome.durationMs)")
    }

    /// Between the decision and the wire lies a read of the runner (the app in front): a
    /// command decided before the suspension must not leave after it.
    @Test("a command decided before the suspension is not sent after it")
    func outdatedCommand() async throws {
        let clock = ManualClock()
        let phone = EventfulPhone(at: "front 1") { clock.advance(by: .seconds(60)) }
        let (result, _) = try await run(phone, clock: clock)
        #expect(result.outcome.status == .success, "\(result.outcome)")
        let log = phone.log.withLock { $0 }
        let gap = try #require(log.firstIndex(of: "front 1"))
        let first = try #require(log.firstIndex { $0.hasPrefix("command") })
        #expect(log[gap..<first].contains { $0.hasPrefix("snapshot") }, "acted on the old screen: \(log)")
        #expect(phone.inner.commands.count == 2, "nothing was sent twice: \(phone.inner.commands)")
    }

    /// The answer came before the suspension, the core hears it after: it must not count as a
    /// fresh look.
    @Test("a look from before the suspension is not taken for a fresh one")
    func oldLook() async throws {
        let clock = ManualClock()
        let phone = EventfulPhone(at: "snapshot 1") { clock.advance(by: .seconds(60)) }
        let model = FakeModel()
        _ = try await run(phone, clock: clock, model: model)
        #expect(phone.snapshotsBefore(command: 1) == Self.looksBeforeFirstCommand + 1, "\(phone.log.withLock { $0 })")
        #expect(model.callCount == 3, "the model saw the old screen: \(model.callCount) calls")
    }

    /// The model's server may be gone after the suspension, and its own time limit (3 min) far
    /// away: the call is given up at once and made again on the screen as it is now.
    @Test("a model call that never comes back is given up")
    func modelHangs() async throws {
        let clock = ManualClock()
        let latch = Latch()
        defer { latch.release() }
        let model = FakeModel { request, call in
            if call == 1 {
                clock.advance(by: .seconds(60))
                await latch.hang()
            }
            return try await wifiOffScript(request, call)
        }
        let phone = EventfulPhone(at: "never") {}
        let (result, updates) = try await run(phone, clock: clock, model: model)
        #expect(result.outcome.status == .success, "\(result.outcome)")
        #expect(phone.snapshotsBefore(command: 1) == Self.looksBeforeFirstCommand + 1)
        #expect(!updates.contains { $0.isIOFailure }, "not a failure of the model")
    }

    /// TIME-3 (docs/reviews/2026-12-24/time-limits.md): iOS may deliver the timer late while the
    /// model computes. Every finished reply was thrown away then, and computed again.
    @Test("a late timer is no suspension while the model says that it works")
    func lateTimer() async throws {
        let clock = ManualClock()
        let model = FakeModel { request, call in
            // A reply that takes 19 s, without one beat of the timer.
            for _ in 0..<19 {
                clock.advance(by: .seconds(1))
                WorkBeat.current?()
            }
            return try await wifiOffScript(request, call)
        }
        let (result, updates) = try await run(EventfulPhone(at: "never") {}, clock: clock, model: model, beat: .seconds(3_600))
        #expect(result.outcome.status == .success, "\(result.outcome)")
        #expect(model.callCount == 3, "computed again: \(model.callCount) calls")
        #expect(notes(updates).isEmpty)
    }

    /// The same without a word from the model (a server's answer is waited for): each time the
    /// step begins anew, no step is counted and no time runs. It went on for 999 replies.
    @Test("a run that is suspended in every step ends the third time, and says why")
    func neverAStep() async throws {
        let clock = ManualClock()
        let model = FakeModel { request, call in
            clock.advance(by: .seconds(19))
            return try await wifiOffScript(request, call)
        }
        let phone = EventfulPhone(at: "never") {}
        let (result, updates) = try await run(phone, clock: clock, model: model)
        #expect(result.outcome.status == .interrupted, "\(result.outcome)")
        #expect(result.endReason == .sessionFinished)
        #expect(model.callCount == SessionDriver.mostFruitlessSuspensions)
        #expect(result.outcome.summary == "Stopped: iOS suspended Jarvis 3 times in a row before it could finish the next step. "
            + "Nothing went wrong with the task; run it again, with Jarvis open if it happens again.")
        #expect(result.outcome.durationMs < 60_000, "\(result.outcome.durationMs)")
        #expect(phone.inner.commands.isEmpty)
        #expect(!updates.contains { if case .awaitingUnlock = $0 { true } else { false } }, "nobody is asked to unlock")
    }

    @Test("suspensions between which steps are done do not end the run, however many there are")
    func stepsInBetween() async throws {
        let clock = ManualClock()
        let model = FakeModel { request, call in
            // Twice in every step; the third reply counts.
            if call % 3 != 0 { clock.advance(by: .seconds(60)) }
            return try await wifiOffScript(request, call)
        }
        let phone = EventfulPhone(at: "never") {}
        let (result, updates) = try await run(phone, clock: clock, model: model)
        #expect(result.outcome.status == .success, "\(result.outcome)")
        #expect(model.callCount == 9 && notes(updates).count == 6, "\(model.callCount) calls, \(notes(updates).count) suspensions")
        #expect(phone.inner.page == .wifiOff)
    }

    /// A question stays open: the owner who opens Jarvis from the notification answers what
    /// they see. Its time limit counts the time Jarvis ran.
    @Test("an open question survives, and its time limit does not run while Jarvis is suspended")
    func questionStays() async throws {
        let clock = ManualClock()
        let gate = FakeGate()
        // The owner answers a moment after Jarvis woke; the limit is shorter than the suspension.
        gate.beforeConfirm = {
            clock.advance(by: .seconds(900))
            try? await Task.sleep(for: .milliseconds(100))
        }
        let phone = EventfulPhone(at: "never") {}
        let (result, updates) = try await run(phone, clock: clock, gate: gate, humanTimeout: .seconds(5))
        #expect(result.outcome.status == .success, "\(result.outcome)")
        #expect(gate.confirms.count == 2, "each question was asked once: \(gate.confirms.map(\.summary))")
        #expect(!notes(updates).isEmpty)
        // And before the approved action runs, the core looks at the screen.
        let log = phone.log.withLock { $0 }
        let first = try #require(log.firstIndex(of: "command 1"))
        #expect(log[..<first].filter { $0.hasPrefix("snapshot") }.count == Self.looksBeforeFirstCommand, "\(log)")
    }

    @Test("a question's time limit still ends it when Jarvis runs")
    func questionTimesOut() async throws {
        let clock = ManualClock()
        let latch = Latch()
        defer { latch.release() }
        let (result, _) = try await run(EventfulPhone(at: "never") {}, clock: clock,
                                        gate: FakeGate(confirmReply: .hang(latch)), humanTimeout: .milliseconds(50))
        #expect(result.outcome.status != .success)
    }

    /// As long as the owner lets a task wait for an unlock, and no longer: hours later a task
    /// does not start driving the phone by itself.
    @Test("a suspension past the owner's limit ends the run as interrupted, in its own words")
    func tooLong() async throws {
        let clock = ManualClock()
        // The look after the first command.
        let phone = EventfulPhone(at: "snapshot 3") { clock.advance(by: .seconds(3 * 3_600)) }
        let (result, updates) = try await run(phone, clock: clock)
        #expect(result.outcome.status == .interrupted, "\(result.outcome)")
        #expect(result.outcome.summary == "Stopped: iOS suspended Jarvis for 3 hours in the middle of the task "
            + "(the limit is 30 minutes). Nothing went wrong with the task; run it again.")
        #expect(phone.inner.commands.count == 1, "nothing more was done: \(phone.inner.commands)")
        // Nobody is asked to unlock a phone that is not locked.
        #expect(!updates.contains { if case .awaitingUnlock = $0 { true } else { false } })
    }

    @Test("while waiting for an unlock the suspended time counts towards the owner's limit")
    func suspendedWhileLocked() async throws {
        let clock = ManualClock()
        let phone = LockablePhone(locked: true)
        let task = Task { try await run(phone, clock: clock) }
        try await waitUntil { phone.snapshotState.polls >= 2 }
        clock.advance(by: .seconds(3_600))
        let (result, _) = try await task.value
        #expect(result.outcome.status == .interrupted, "\(result.outcome)")
        #expect(phone.inner.commands.isEmpty)
    }

    @Test("stopped by the owner right after waking: stopped, not resumed")
    func cancelledAfterwards() async throws {
        let clock = ManualClock()
        let latch = Latch()
        defer { latch.release() }
        let gate = FakeGate(confirmReply: .hang(latch))
        let task = Task { try await run(EventfulPhone(at: "never") {}, clock: clock, gate: gate) }
        try await waitUntil { !gate.confirms.isEmpty }
        clock.advance(by: .seconds(60))
        task.cancel()
        let (result, _) = try await task.value
        #expect(result.outcome.status == .cancelled)
        #expect(result.endReason == .cancelled)
    }

    @Test("the watch: counts what nobody ran through, and only that")
    func watch() {
        let clock = ManualClock()
        clock.advance(by: .seconds(500))
        let watch = SuspensionWatch(clock: clock)
        #expect(watch.check() == .init())
        for _ in 0..<30 {
            clock.advance(by: .seconds(1))
            watch.check()
        }
        clock.advance(by: .seconds(10))
        #expect(watch.check().count == 0, "ten seconds are not past the threshold")
        clock.advance(by: .milliseconds(10_001))
        #expect(watch.check() == .init(count: 1, totalMs: 10_001))
        clock.advance(by: .seconds(3_600))
        #expect(watch.check() == .init(count: 2, totalMs: 3_610_001))
        clock.advance(by: .seconds(3_600))
        watch.start()
        #expect(watch.check() == .init(), "the time before the start is nobody's")
    }

    /// TIME-6 (docs/reviews/2026-12-24/time-limits.md): after a suspension of twenty minutes the
    /// question stayed open for twenty more, whatever part of its ten minutes was used up.
    @Test("a wait goes on for the rest of its time, not for as long as the suspension was", arguments: [100, 590] as [UInt64])
    func restOfTheTime(usedBefore: UInt64) async throws {
        let clock = ManualClock()
        let began = clock.nowMs()
        let suspended = Mutex<UInt64>(0)
        let sleeps = Mutex<[Duration]>([])
        // Suspended for 1,200 s in the first sleep, and for eight hours in the second.
        let gaps: [(after: UInt64, for: UInt64)] = [(usedBefore, 1_200), (1, 8 * 3_600)]
        try await RunningTime.wait(
            .seconds(600), suspendedMs: { suspended.withLock { $0 } * 1_000 },
            elapsed: { .milliseconds(Int64(clock.nowMs())) },
            sleep: { asked in
                let number = sleeps.withLock { sleeps in
                    sleeps.append(asked)
                    return sleeps.count
                }
                // A sleep counts on while the process stands still: it ends when both are over.
                let seconds = asked.wholeMilliseconds / 1_000
                guard number <= gaps.count else { return clock.advance(by: asked) }
                let gap = gaps[number - 1]
                clock.advance(by: .seconds(Int64(max(seconds, gap.after + gap.for))))
                suspended.withLock { $0 += gap.for }
            }
        )
        let ran = (clock.nowMs() - began) / 1_000 - suspended.withLock { $0 }
        #expect(ran == 600, "the owner had \(ran) s of the 600")
        #expect(sleeps.withLock { $0 } == [.seconds(600), .seconds(600 - Int64(usedBefore)), .seconds(600 - Int64(usedBefore) - 1)])
    }

    @Test("times in words", arguments: [
        (45_000, "45 seconds"), (119_999, "119 seconds"), (120_000, "2 minutes"), (900_000, "15 minutes"),
        (7_199_999, "119 minutes"), (7_200_000, "2 hours"), (1_000, "1 second"),
    ] as [(UInt64, String)])
    func words(ms: UInt64, text: String) {
        #expect(SessionDriver.spoken(ms: ms) == text)
    }
}

/// The two real clients ask `CommandPermit` right before a command's bytes leave.
@Suite("Runner clients: outdated commands", .timeLimit(.minutes(1)))
struct OutdatedCommandClientTests {
    /// Counts what reaches the wire.
    private final class CountingTransport: HTTPTransport {
        let methods = Mutex<[String]>([])
        func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
            let body = request.httpBody.flatMap { try? JSONValue(parsing: $0) }
            methods.withLock { $0.append(body?["method"]?.stringValue ?? "?") }
            let answer = Data(#"{"jsonrpc":"2.0","id":1,"result":{"system":{"screen_locked":false,"foreground_app":"com.apple.Preferences"}}}"#.utf8)
            return (answer, HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
    }

    @Test("the text runner's client sends no outdated command, and still reads")
    func loopCtrl() async throws {
        let transport = CountingTransport()
        let runner = LockCheckingRunner(LoopCtrlRunner(transport: transport))
        // Valid until the lock was read, outdated after it: the read is on the wire, the tap is not.
        let current = Mutex(true)
        await #expect(throws: CommandOutdated.self) {
            try await CommandPermit.$stillCurrent.withValue({ current.withLock { $0 } }) {
                _ = try await runner.lockState()
                current.withLock { $0 = false }
                _ = try await runner.perform(.tap(x: 1, y: 2))
            }
        }
        #expect(transport.methods.withLock { $0 } == ["device_info", "device_info"])
        _ = try await runner.perform(.tap(x: 1, y: 2))
        #expect(transport.methods.withLock { $0 }.contains("tap"))
    }
}
