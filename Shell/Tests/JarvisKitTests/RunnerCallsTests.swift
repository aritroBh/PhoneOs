import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// What Jarvis hears, and what the phone does, when a call into the runner hangs, comes back too
// late, or is given up (`RunnerCalls`, `GesturePermit`), and that an abandoned call frees the
// runner for the next one (`RunnerServer`).

private let feed = "com.example.feed"

/// A runner with one thread for the phone, as XCTest has: every step waits for the one before,
/// and a step can hang. `verifiesFrontApp`, because a command here has no `expect`.
private final class OneThreadRunner: PhoneRunner {
    enum Step: String { case look, check, gesture, lock, front, picture }

    private let thread = RunnerAsyncGate()
    private let hangs = Mutex<[Step: Latch]>([:])
    /// Steps that began, in order.
    let began = Mutex<[Step]>([])
    /// Commands whose event went out.
    let sent = Mutex<[RunnerCommand]>([])
    let pauses = Mutex<(begun: Int, ended: Int)>((0, 0))
    /// What happens to a hung app when it is left, and how often it was.
    let whenLeft = Mutex<(@Sendable () -> Void)?>(nil)
    let left = Mutex(0)
    /// Before every step, for tests that want steps of random length.
    let before = Mutex<(@Sendable () async -> Void)?>(nil)
    let takesGesturePermit: Bool

    init(asks: Bool = true) { takesGesturePermit = asks }

    var verifiesFrontApp: Bool { true }
    var waitsFor: String? { feed }

    func leaveHungApp() async {
        left.withLock { $0 += 1 }
        whenLeft.withLock { $0 }?()
    }

    /// The next step of this kind does not come back until the latch is released.
    func hang(_ step: Step) -> Latch {
        let latch = Latch()
        hangs.withLock { $0[step] = latch }
        return latch
    }

    func count(_ step: Step) -> Int { began.withLock { $0.filter { $0 == step }.count } }

    private func on<T: Sendable>(_ step: Step, _ work: () throws -> T) async rethrows -> T {
        await thread.acquire()
        if let before = before.withLock({ $0 }) { await before() }
        began.withLock { $0.append(step) }
        if let latch = hangs.withLock({ $0.removeValue(forKey: step) }) { await latch.hang() }
        let result: T
        do { result = try work() } catch {
            await thread.release()
            throw error
        }
        await thread.release()
        return result
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        await on(.look) {}
        return RunnerObservation(
            root: UiNode(role: .application, label: "Feed", value: nil, identifier: nil, placeholder: nil,
                         frame: Rect(x: 0, y: 0, width: 402, height: 874), enabled: true, visible: true, hittable: true,
                         focused: false, selected: false, secure: false, children: []),
            appBundleId: feed, appName: "Feed", screenSize: Size(width: 402, height: 874),
            keyboardVisible: false, orientation: .portrait, deviceLocked: false
        )
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await perform(command, expect: nil) }

    func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        if case .wait(let ms) = command {
            pauses.withLock { $0.begun += 1 }
            defer { pauses.withLock { $0.ended += 1 } }
            try await Task.sleep(for: .milliseconds(Int64(ms)))
            return RunnerResult(ok: true, error: nil)
        }
        await on(.check) {}
        // The permit and the event in one step of the thread, with nothing between them. In a
        // task that does not hear of a cancellation, so that the permit alone has to hold.
        await thread.acquire()
        let went = await Task {
            guard !takesGesturePermit || GesturePermit.take() else { return false }
            sent.withLock { $0.append(command) }
            return true
        }.value
        await thread.release()
        guard went else { return RunnerResult(ok: false, error: "given up") }
        await on(.gesture) {}
        return RunnerResult(ok: true, error: nil)
    }

    func lockState() async throws -> DeviceLockState {
        await on(.lock) {}
        return .unlocked
    }

    func frontBundleId() async throws -> String? {
        await on(.front) {}
        return feed
    }

    func viewerScreenshot() async throws -> CapturedScreenshot? {
        await on(.picture) {}
        return nil
    }
}

private let tap = RunnerCommand.tap(x: 1, y: 2)

private func calls(_ runner: any PhoneRunner, patience: Duration = RunnerCalls.patience) -> RunnerCalls {
    RunnerCalls(runner: runner, readDeadline: JarvisRunnerTiming.serverRead, commandDeadline: JarvisRunnerTiming.serverCommand,
                patience: patience, clock: RunnerUptimeClock.nowMs)
}

/// Far away: such a request waits as long as it may.
private let patient = UInt64.max
/// Over in a moment, for a request to something that hangs.
private func impatient() -> UInt64 { RunnerUptimeClock.nowMs() + 30 }

private func isBusy(_ reply: RunnerWireReply, with operation: String) -> Bool {
    if case .busy(operation, feed, _) = reply { true } else { false }
}

@Suite("Calls into the runner", .timeLimit(.minutes(1)))
struct RunnerCallsTests {
    @Test("a look that hangs is answered in time, says which app does not answer and since when, and is not made a second time")
    func lookIsMadeOnce() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.look)
        guard case .busy("snapshot", feed, let forMs) = await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: impatient()) else {
            Issue.record("not busy")
            return
        }
        #expect(forMs >= 20)

        // Jarvis looks again, twice, and the second time the app answers at last.
        #expect(isBusy(await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: impatient()), with: "snapshot"))
        let again = Task { await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient) }
        try await waitUntil { await calls.waiting == 1 }
        latch.release()
        guard case .snapshot(let seen) = await again.value else {
            Issue.record("no look")
            return
        }
        #expect(seen.appBundleId == feed)
        #expect(runner.count(.look) == 1)

        // From then on a look is a new one.
        _ = await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient)
        #expect(runner.count(.look) == 2)
    }

    @Test("a look with a picture is not answered with one without")
    func otherLook() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.look)
        _ = await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: impatient())
        let other = Task { await calls.answer(.snapshot(includeScreenshot: true), notAfterMs: patient) }
        try await waitUntil { await calls.waiting == 1 }
        latch.release()
        _ = await other.value
        #expect(runner.count(.look) == 2)
    }

    @Test("while a call hangs that has used up its time, nothing else reaches the phone, and Jarvis hears so at once", arguments: [
        RunnerWireRequest.lockState, .frontBundleId, .viewerScreenshot, .perform(command: tap, expect: nil),
        .perform(command: .wait(ms: 5), expect: nil),
    ])
    func nothingElse(request: RunnerWireRequest) async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.look)
        _ = await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: impatient())
        // It hangs on the latch, so this comes back only because it does not wait.
        #expect(isBusy(await calls.answer(request, notAfterMs: patient), with: "snapshot"))
        #expect(runner.began.withLock { $0 } == [.look])
        latch.release()
        try await waitUntil { await calls.waitsMs == nil }
        #expect(!isBusy(await calls.answer(request, notAfterMs: patient), with: "snapshot"))
    }

    @Test("a command waits for an earlier call that still has time, and is carried out then")
    func commandWaits() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.lock)
        // The lock watch's question, given up because the model has answered.
        let poll = Task { await calls.answer(.lockState, notAfterMs: patient) }
        try await waitUntil { latch.entered == 1 }
        poll.cancel()
        _ = await poll.value
        let command = Task { await calls.answer(.perform(command: tap, expect: nil), notAfterMs: patient) }
        try await waitUntil { await calls.waiting == 1 }
        #expect(runner.sent.withLock { $0 }.isEmpty)
        latch.release()
        #expect(await command.value == .performed(result: RunnerResult(ok: true, error: nil)))
        #expect(runner.sent.withLock { $0 } == [tap])
    }

    /// The case behind all of this: the checks before a tap hang with the app, Jarvis is told
    /// that nothing happened, and a minute later the app is back.
    @Test("a command whose checks hang is reported as not carried out, and never is")
    func tooLate() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.check)
        let reply = await calls.answer(.perform(command: tap, expect: nil), notAfterMs: impatient())
        guard case .performed(let result) = reply else {
            Issue.record("\(reply)")
            return
        }
        #expect(!result.ok && result.failure == nil)
        #expect(result.error == "not carried out: the phone did not get to tap in time")
        latch.release()
        try await waitUntil { await calls.waitsMs == nil }
        #expect(runner.sent.withLock { $0 }.isEmpty)
    }

    @Test("a command that had begun is reported as unanswered, and the look after it waits until it is over")
    func begun() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let latch = runner.hang(.gesture)
        // Whether it begins in its time is up to the machine; the longest one is enough for any.
        for limit in [30, 300, 3_000, 20_000] as [UInt64] {
            let reply = await calls.answer(.perform(command: tap, expect: nil), notAfterMs: RunnerUptimeClock.nowMs() + limit)
            guard case .performed(let result) = reply else {
                Issue.record("\(reply)")
                return
            }
            let begun = runner.sent.withLock { $0 } == [tap]
            #expect((result.failure == .unanswered) == begun)
            if begun { break }
            try await waitUntil { await calls.waitsMs == nil }
        }
        #expect(latch.entered == 1)

        let look = Task { await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient) }
        try await waitUntil { await calls.waiting == 1 }
        #expect(runner.count(.look) == 0)
        latch.release()
        guard case .snapshot = await look.value else {
            Issue.record("no look")
            return
        }
    }

    @Test("a runner that does not ask for the permit: whoever waits too long is told that nobody knows")
    func doesNotAsk() async throws {
        let runner = OneThreadRunner(asks: false)
        let calls = calls(runner)
        let latch = runner.hang(.check)
        guard case .performed(let result) = await calls.answer(.perform(command: tap, expect: nil), notAfterMs: impatient()) else {
            Issue.record("no result")
            return
        }
        #expect(result.failure == .unanswered)
        latch.release()
        try await waitUntil { runner.sent.withLock { $0 } == [tap] }
    }

    @Test("a command that fails in the runner's own code before its event has not happened; after it nobody knows", arguments: [false, true])
    func throwing(begun: Bool) async throws {
        struct Broken: Error, CustomStringConvertible { var description: String { "broken" } }
        struct Throwing: PhoneRunner {
            let begins: Bool
            var takesGesturePermit: Bool { true }
            func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw Broken() }
            func perform(_ command: RunnerCommand) async throws -> RunnerResult {
                if begins { #expect(GesturePermit.take()) }
                throw Broken()
            }
        }
        let calls = calls(Throwing(begins: begun))
        let expected = begun ? RunnerResult.unanswered("broken") : RunnerResult(ok: false, error: "not carried out: broken")
        #expect(await calls.answer(.perform(command: tap, expect: nil), notAfterMs: patient) == .performed(result: expected))
        #expect(await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient) == .error(message: "broken"))
    }

    // MARK: - Help from outside

    @Test("a call that hangs for too long: the app is left from outside the call, and it comes back", arguments: [
        RunnerWireRequest.snapshot(includeScreenshot: false), .lockState, .stayAwake, .frontBundleId,
    ])
    func leavesTheApp(request: RunnerWireRequest) async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner, patience: .milliseconds(20))
        let latches = [OneThreadRunner.Step.look, .lock, .front].map { runner.hang($0) }
        runner.whenLeft.withLock { $0 = { latches.forEach { $0.release() } } }
        // Without help it would hang on the latch until the test's time is over.
        let reply = await calls.answer(request, notAfterMs: patient)
        #expect(!isBusy(reply, with: request.operationName))
        #expect(runner.left.withLock { $0 } == 1)
    }

    @Test("no app is left for a pause, however long")
    func leavesNoApp() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner, patience: .milliseconds(20))
        _ = await calls.answer(.perform(command: .wait(ms: 100), expect: nil), notAfterMs: patient)
        #expect(runner.left.withLock { $0 } == 0)

    }

    @Test("Jarvis has heard of every call before the app is left for it")
    func patienceIsLast() {
        #expect(RunnerCalls.patience > JarvisRunnerTiming.serverRead + .seconds(5))
        #expect(RunnerCalls.patience > JarvisRunnerTiming.serverCommand + .seconds(5))
    }

    // MARK: - Given up

    @Test("Stop ends a command that has not begun, and a pause; a look goes on for the next one")
    func givenUp() async throws {
        let runner = OneThreadRunner()
        let calls = calls(runner)
        let check = runner.hang(.check)
        let command = Task { await calls.answer(.perform(command: tap, expect: nil), notAfterMs: patient) }
        try await waitUntil { check.entered == 1 }
        command.cancel()
        _ = await command.value
        check.release()
        try await waitUntil { await calls.waitsMs == nil }
        #expect(runner.sent.withLock { $0 }.isEmpty)

        let pause = Task { await calls.answer(.perform(command: .wait(ms: 600_000), expect: nil), notAfterMs: patient) }
        try await waitUntil { runner.pauses.withLock { $0.begun } == 1 }
        pause.cancel()
        _ = await pause.value
        try await waitUntil { await calls.waitsMs == nil }
        #expect(runner.pauses.withLock { $0.ended } == 1)

        let hung = runner.hang(.look)
        let look = Task { await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient) }
        try await waitUntil { hung.entered == 1 }
        look.cancel()
        _ = await look.value
        let next = Task { await calls.answer(.snapshot(includeScreenshot: false), notAfterMs: patient) }
        try await waitUntil { await calls.waiting == 1 }
        hung.release()
        guard case .snapshot = await next.value else {
            Issue.record("no look")
            return
        }
        #expect(runner.count(.look) == 1)
    }

    // MARK: - The permit

    @Test("no event goes out after the time is over, also when nobody was there to give the permit up")
    func permitExpires() {
        let now = Mutex<UInt64>(1_000)
        let permit = GesturePermit(untilMs: 2_000, clock: { now.withLock { $0 } })
        GesturePermit.$current.withValue(permit) {
            #expect(GesturePermit.isOpen && !permit.begun)
            now.withLock { $0 = 2_000 }
            #expect(GesturePermit.take() && permit.begun)
            // The next letter of the same command, after iOS had suspended the runner for a while.
            now.withLock { $0 = 2_001 }
            #expect(!GesturePermit.take() && !GesturePermit.isOpen)
        }
        #expect(permit.giveUp())
        #expect(GesturePermit.take(), "a runner that is called directly has nobody to ask")
    }

    @Test("a cancelled task sends nothing, with a permit and without")
    func cancelledTask() async {
        let permit = GesturePermit(untilMs: .max, clock: { 0 })
        let hold = Latch()
        for permit in [permit, nil] {
            let task = Task {
                await hold.hang()
                return GesturePermit.$current.withValue(permit) { GesturePermit.take() || GesturePermit.isOpen }
            }
            task.cancel()
            hold.release()
            #expect(await !task.value)
        }
        #expect(!permit.begun)
    }

    /// The runner and the one who answers Jarvis meet at every possible moment.
    @Test("whatever the timing: what is reported as not carried out never is, what is reported as done was done once")
    func anyTiming() async throws {
        var generator = SystemRandomNumberGenerator()
        let runner = OneThreadRunner()
        runner.before.withLock {
            $0 = {
                for _ in 0..<Int.random(in: 0..<40) { await Task.yield() }
                if Bool.random() { try? await Task.sleep(for: .microseconds(Int.random(in: 0..<1_500))) }
            }
        }
        let calls = calls(runner)
        var reported: [(command: RunnerCommand, result: RunnerResult?)] = []
        for n in 0..<400 {
            let command = RunnerCommand.tap(x: Double(n), y: 0)
            let task = Task { [limit = UInt64.random(in: 0..<6, using: &generator)] in
                await calls.answer(.perform(command: command, expect: nil), notAfterMs: RunnerUptimeClock.nowMs() + limit)
            }
            if Int.random(in: 0..<4, using: &generator) == 0 { task.cancel() }
            switch await task.value {
            case .performed(let result): reported.append((command, result))
            case .busy: reported.append((command, nil)) // an earlier one was not over yet
            case let other: Issue.record("\(other)")
            }
        }
        try await waitUntil { await calls.waitsMs == nil }
        let sent = runner.sent.withLock { $0 }
        for (command, result) in reported {
            let times = sent.filter { $0 == command }.count
            switch result {
            case let result? where result.ok: #expect(times == 1)
            case let result? where result.failure == .unanswered: #expect(times <= 1)
            default: #expect(times == 0, "\(command) was reported as not carried out")
            }
        }
        // The run is worth something only when it met both ends.
        #expect(reported.contains { $0.result?.ok == true })
        #expect(reported.contains { $0.result?.ok == false })
    }
}

// MARK: - Over the connection

/// A connection that learns of its peer's end only from a read, as one of Network.framework
/// does. The in-memory one knows it at once.
private final class LateStream: RunnerByteStream {
    let inner: InMemoryRunnerStream
    private let ended = Mutex(false)

    init(_ inner: InMemoryRunnerStream) { self.inner = inner }

    var isKnownClosed: Bool { ended.withLock { $0 } }
    func write(_ bytes: Data) async throws { try await inner.write(bytes) }

    func read() async throws -> Data? {
        let bytes = try await inner.read()
        if bytes == nil { ended.withLock { $0 = true } }
        return bytes
    }

    func close() async {
        ended.withLock { $0 = true }
        await inner.close()
    }
}

private final class LatePort: RunnerConnector {
    let server: RunnerServer
    let connections = Mutex(0)

    init(_ server: RunnerServer) { self.server = server }

    func connect() async throws -> any RunnerByteStream {
        connections.withLock { $0 += 1 }
        let (near, far) = InMemoryRunnerPipe.make()
        await server.accept(LateStream(far))
        return LateStream(near)
    }
}

@Suite("A call that Jarvis gives up frees the runner", .timeLimit(.minutes(1)))
struct AbandonedCallTests {
    private let key = Data(repeating: 0x21, count: 32)

    private func client(_ runner: any PhoneRunner,
                        configuration: RunnerServer.Configuration = RunnerServer.Configuration()) -> (JarvisRunnerClient, LatePort) {
        let port = LatePort(RunnerServer(runner: runner, key: Redacted(key), random: GeneratorRandomSource(), configuration: configuration))
        return (JarvisRunnerClient(connector: port, keySource: FixedRunnerKeySource(key), random: GeneratorRandomSource()), port)
    }

    /// Before, the runner went on with the pause, turned the next task away as busy, and that
    /// task ended with "Could not read the screen".
    @Test("Stop in the middle of a pause: the next task has the runner at once")
    func stopDuringPause() async throws {
        let runner = OneThreadRunner()
        let (client, _) = client(runner)
        let pause = Task { try await client.perform(.wait(ms: 600_000)) }
        try await waitUntil { runner.pauses.withLock { $0.begun } == 1 }
        pause.cancel()
        await #expect(throws: CancellationError.self) { try await pause.value }
        // The pause is ten minutes long, so this comes back only when it was ended.
        #expect(try await client.snapshot(includeScreenshot: false).appBundleId == feed)
        #expect(runner.pauses.withLock { $0.ended } == 1)
    }

    /// Before: a failed step. The lock watch's question was still on its way when the model's
    /// answer came, and a command got one try.
    @Test("a command right after a question that was given up is carried out, once")
    func commandAfterAbandonedPoll() async throws {
        let runner = OneThreadRunner()
        let (client, port) = client(runner)
        let latch = runner.hang(.lock)
        let poll = Task { try await client.lockState() }
        try await waitUntil { latch.entered == 1 }
        poll.cancel()
        _ = try? await poll.value
        let command = Task { try await client.perform(.launchApp(bundleId: feed)) }
        try await waitUntil { await port.server.calls.waiting == 1 }
        latch.release()
        #expect(try await command.value.ok)
        #expect(runner.sent.withLock { $0 } == [.launchApp(bundleId: feed)])
    }

    @Test("Stop while the runner still checks: the tap does not come later")
    func stopBeforeTheTap() async throws {
        let runner = OneThreadRunner()
        let (client, port) = client(runner)
        let latch = runner.hang(.check)
        let command = Task { try await client.perform(tap) }
        try await waitUntil { latch.entered == 1 }
        command.cancel()
        _ = try? await command.value
        // The runner's end sees it too, and only then does the app answer again.
        try await waitUntil { await !port.server.isServing }
        latch.release()
        #expect(try await client.snapshot(includeScreenshot: false).appBundleId == feed)
        #expect(runner.sent.withLock { $0 }.isEmpty)
    }

    @Test("a look that hangs and is given up: the next look gets its answer, over a new connection")
    func lookAfterStop() async throws {
        let runner = OneThreadRunner()
        let (client, port) = client(runner)
        let latch = runner.hang(.look)
        let first = Task { try await client.snapshot(includeScreenshot: false) }
        try await waitUntil { latch.entered == 1 }
        first.cancel()
        _ = try? await first.value
        let next = Task { try await client.snapshot(includeScreenshot: false) }
        try await waitUntil { await port.server.calls.waiting == 1 }
        latch.release()
        #expect(try await next.value.appBundleId == feed)
        #expect(runner.count(.look) == 1)
        #expect(port.connections.withLock { $0 } == 2)
    }

    @Test("busy reaches Jarvis as that: a look fails with the app and the time, a command certainly did not happen, and the status is \"Stuck\"")
    func busy() async throws {
        let runner = OneThreadRunner()
        let (client, _) = client(runner, configuration: RunnerServer.Configuration(readDeadline: .milliseconds(30)))
        let latch = runner.hang(.look)
        do {
            _ = try await client.snapshot(includeScreenshot: false)
            Issue.record("no error")
        } catch JarvisRunnerError.busy(let operation, let app, let since) {
            #expect(operation == "snapshot" && app == feed && since >= .milliseconds(20))
        }
        do {
            _ = try await client.perform(tap)
            Issue.record("no error")
        } catch let error as CommandNotSent {
            guard case JarvisRunnerError.busy = error.underlying else { Issue.record("\(error)"); return }
        }
        #expect(await RunnerWatch(probe: { _ = try await client.frontBundleId() }).look() == .stuck)
        #expect(client.isConnected, "a runner that says it is busy is there")
        latch.release()
    }
}
