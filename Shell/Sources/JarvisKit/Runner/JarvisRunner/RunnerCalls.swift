import Foundation
import JarvisCore

/// Carries requests out on the phone's runner, one call at a time, and answers every request in
/// time, whatever the runner does.
///
/// XCTest does its work on one thread, and a call into it cannot be ended from outside: an app
/// that hangs holds a look or a touch for minutes, and everything behind it. So:
///
/// - **No second call while one has not come back.** Another request waits for it. When that
///   takes too long, the answer is `busy` and says since when.
/// - **A look that took too long is not made again.** The next request for the same look gets the
///   answer of the first one. It is as good as that of any slow look: nothing was done on the
///   phone in between.
/// - **A command that is reported as not carried out never is** (`GesturePermit`). One that had
///   begun is reported as unanswered: it may have happened, so Jarvis looks before anything
///   else.
/// - **When the one who asked is gone** (Stop; Jarvis was closed), his call is given up. A
///   command that has not begun never does, a pause ends, and a look that cannot be ended gives
///   its answer to the next one who looks.
/// - **A call that hangs for longer than anything takes** gets help from outside: the runner
///   brings another app to the front (`PhoneRunner.leaveHungApp`). Until then the owner can do
///   the same by going to the Home Screen.
actor RunnerCalls {
    /// So long a call may hang before the app it waits for is left. Longer than any call that
    /// comes back takes: Jarvis has given up on it 9 s before (`JarvisRunnerTiming`).
    static let patience: Duration = .seconds(25)

    private struct Call {
        let number: UInt64
        let request: RunnerWireRequest
        let sinceMs: UInt64
        /// When its own time is over.
        let untilMs: UInt64
        let permit: GesturePermit
        /// `nil`: a look that was ended before it had an answer.
        let task: Task<RunnerWireReply?, Never>
    }

    private let runner: any PhoneRunner
    private let readDeadline: Duration
    private let commandDeadline: Duration
    private let patience: Duration
    private let clock: @Sendable () -> UInt64
    private var made: UInt64 = 0
    /// The call that has not come back.
    private var current: Call?
    /// How many requests wait for it.
    private(set) var waiting = 0

    init(runner: any PhoneRunner, readDeadline: Duration, commandDeadline: Duration, patience: Duration = RunnerCalls.patience,
         clock: @escaping @Sendable () -> UInt64) {
        self.runner = runner
        self.readDeadline = readDeadline
        self.commandDeadline = commandDeadline
        self.patience = patience
        self.clock = clock
    }

    /// The answer to `request`, shortly before `notAfterMs` at the latest: Jarvis gives the
    /// call up then, and could not tell a refusal from a silence. A cancelled caller is one
    /// that is gone.
    func answer(_ request: RunnerWireRequest, notAfterMs: UInt64) async -> RunnerWireReply {
        // A runner that cannot check `expect` next to the gesture never gets a command that
        // carries one.
        if case .perform(_, let expect?) = request, !runner.verifiesFrontApp {
            return .performed(result: .staleUnreadable(expected: expect.bundleId))
        }
        let nowMs = clock()
        let leftMs = notAfterMs &- min(notAfterMs, nowMs)
        let headStartMs = min(JarvisRunnerTiming.margin.wholeMilliseconds, leftMs / 8)
        let untilMs = nowMs &+ min(leftMs - headStartMs, limit(of: request).wholeMilliseconds)
        while let earlier = current {
            // After a call that was not answered Jarvis looks first, and waits for that look as
            // long as for any. Nothing else is worth more time than the earlier call itself had.
            let patience = request.isLook ? untilMs : min(untilMs, earlier.untilMs)
            waiting += 1
            let back = await isBack(earlier, by: patience)
            waiting -= 1
            guard back else { return busy(with: earlier) }
            if request.isRead, earlier.request == request, let reply = await earlier.task.value { return reply }
        }
        let call = begin(request, untilMs: untilMs)
        if await isBack(call, by: untilMs), let reply = await call.task.value { return reply }
        // Its time is over, or nobody waits for it any more.
        if !request.isRead || Task.isCancelled { call.task.cancel() }
        guard !request.isRead else { return busy(with: call) }
        let name = request.operationName
        return .performed(result: call.permit.giveUp()
            ? .unanswered("\(name) had begun, and the phone did not come back from it in time")
            : RunnerResult(ok: false, error: "not carried out: the phone did not get to \(name) in time"))
    }

    /// How long the call that has not come back has been going on; `nil` when there is none.
    var waitsMs: UInt64? {
        let now = clock()
        return current.map { now &- min(now, $0.sinceMs) }
    }

    private func limit(of request: RunnerWireRequest) -> Duration {
        guard case .perform(let command, _) = request else { return readDeadline }
        guard case .wait(let ms) = command else { return commandDeadline }
        return commandDeadline + .milliseconds(Int64(clamping: ms))
    }

    private func begin(_ request: RunnerWireRequest, untilMs: UInt64) -> Call {
        made &+= 1
        let number = made
        let runner = runner
        let permit = GesturePermit(untilMs: untilMs, begun: !runner.takesGesturePermit, clock: clock)
        let help = Task { [patience] in
            // A pause hangs on nothing.
            if case .perform(.wait, _) = request { return }
            try await Task.sleep(for: patience)
            await runner.leaveHungApp()
        }
        let task = Task {
            let reply = await GesturePermit.$current.withValue(permit) {
                await Self.carryOut(request, on: runner, permit)
            }
            help.cancel()
            if current?.number == number { current = nil }
            return reply
        }
        let call = Call(number: number, request: request, sinceMs: clock(), untilMs: untilMs, permit: permit, task: task)
        current = call
        return call
    }

    /// Waits for `call`: `false` when it has not come back by `untilMs`, or the caller is gone
    /// before it.
    private func isBack(_ call: Call, by untilMs: UInt64) async -> Bool {
        _ = await value(of: call.task, within: .milliseconds(Int64(clamping: untilMs &- min(untilMs, clock()))))
        return current?.number != call.number
    }

    private func busy(with call: Call) -> RunnerWireReply {
        let now = clock()
        return .busy(operation: call.request.operationName, app: runner.waitsFor, forMs: now &- min(now, call.sinceMs))
    }

    private static func carryOut(_ request: RunnerWireRequest, on runner: any PhoneRunner, _ permit: GesturePermit) async -> RunnerWireReply? {
        do {
            switch request {
            case .hello(let version):
                // The server answers it itself: it needs no phone.
                return .hello(protocolVersion: version, runner: "")
            case .snapshot(let includeScreenshot):
                guard let wire = RunnerWireSnapshot(try await runner.snapshot(includeScreenshot: includeScreenshot)) else {
                    return .error(message: "the runner read a text tree; Jarvis's runner serves typed trees only")
                }
                return .snapshot(snapshot: wire)
            case .perform(let command, let expect):
                return .performed(result: try await runner.perform(command, expect: expect))
            case .lockState:
                return .lockState(state: RunnerWireLockState(try await runner.lockState()))
            case .stayAwake:
                return .lockState(state: RunnerWireLockState(try await runner.stayAwake()))
            case .viewerScreenshot:
                return .viewerScreenshot(screenshot: try await runner.viewerScreenshot().map(RunnerWireScreenshot.init))
            case .frontBundleId:
                return .frontBundleId(bundleId: try await runner.frontBundleId())
            }
        } catch {
            let why = String(describing: error)
            if request.isRead { return Task.isCancelled ? nil : .error(message: why) }
            return .performed(result: permit.begun ? .unanswered(why) : RunnerResult(ok: false, error: "not carried out: \(why)"))
        }
    }
}

private extension RunnerWireRequest {
    /// Whether it changes nothing on the phone.
    var isRead: Bool { if case .perform = self { false } else { true } }
    var isLook: Bool { if case .snapshot = self { true } else { false } }
}
