import Foundation
import JarvisCore
import Synchronization

/// The IO the driver performs on the core's behalf.
public struct DriverDependencies: Sendable {
    /// The phone actuator.
    public var runner: any PhoneRunner
    /// The model backend.
    public var model: any ModelProvider
    /// Native tools.
    public var tools: any ToolHost
    /// The owner (confirmations, questions).
    public var human: any HumanGate
    /// Where the memory JSON goes at the end of the run.
    public var memory: any MemoryPersisting
    /// Where screenshots are kept for the model (share it with the model backend).
    public var screenshots: ScreenshotStore
    /// Reaches the owner when the phone must be unlocked.
    public var attention: any OwnerAttention
    /// Timestamps for the core's events.
    public var clock: any MonotonicClock
    /// Where the Live view's frames go when `DriverConfiguration.viewerScreenshots` is on
    /// (keyed by `ViewerFrameKey(taskId:observation:)`); `nil` keeps none.
    public var viewerFrames: ViewerFrameStore?
    /// Where the approval sheet's real-screen frame goes when
    /// `DriverConfiguration.approvalScreenshots` is on (one frame, held only while the owner
    /// is asked); `nil` keeps none.
    public var approvalFrames: ApprovalFrameStore?
    /// Notices that iOS suspended Jarvis in the middle of the run.
    public var suspension: SuspensionWatch
    /// Called with every update before the driver goes on, for someone who puts them in line
    /// with what the model or the runner report themselves. `SessionDriver.updates` then stays
    /// empty.
    public var onUpdate: (@Sendable (DriverUpdate) -> Void)?
    /// Waited for once, before the first thing that can bring another app to the front (a
    /// command or a tool): what keeps Jarvis running there has to be in place.
    public var beforeLeaving: (@Sendable () async -> Void)?
    /// How the run takes the phone: whether the owner is told first, and whether it begins on
    /// Jarvis's own page.
    public var entrance: Entrance

    /// Bundles the dependencies; the clock defaults to the system's monotonic clock.
    public init(
        runner: any PhoneRunner,
        model: any ModelProvider,
        tools: any ToolHost,
        human: any HumanGate,
        memory: any MemoryPersisting,
        screenshots: ScreenshotStore,
        attention: any OwnerAttention = NoOwnerAttention(),
        clock: any MonotonicClock = SystemMonotonicClock(),
        viewerFrames: ViewerFrameStore? = nil,
        approvalFrames: ApprovalFrameStore? = nil,
        suspension: SuspensionWatch = SuspensionWatch(),
        onUpdate: (@Sendable (DriverUpdate) -> Void)? = nil,
        beforeLeaving: (@Sendable () async -> Void)? = nil,
        entrance: Entrance = Entrance()
    ) {
        self.runner = runner
        self.model = model
        self.tools = tools
        self.human = human
        self.memory = memory
        self.screenshots = screenshots
        self.attention = attention
        self.clock = clock
        self.viewerFrames = viewerFrames
        self.approvalFrames = approvalFrames
        self.suspension = suspension
        self.onUpdate = onUpdate
        self.beforeLeaving = beforeLeaving
        self.entrance = entrance
    }
}

/// Runs one Jarvis session: feeds the core's effects to the IO dependencies and their
/// results back to the core as events until the core reports `Effect.finished`.
///
/// - Every IO failure becomes the matching failure event (`observeFailed` after the
///   observe retries, `modelFailed`, a failed `actResult` / `toolResult`, a declined
///   `userDecision`); see the README's table. Nothing throws out of `run()`. A command or a
///   tool that got no answer is reported as unknown, not as failed: it may have happened.
/// - Locked phone (docs/ARCHITECTURE.md, *Locked phone*): a locked snapshot goes to the core
///   as a locked observation and a locked refusal as `RunnerFailure.deviceLocked`; a lock
///   noticed while waiting for the model, a tool or the owner (`lockWatchInterval`) abandons
///   that wait with `Event.deviceLocked`. `Effect.awaitUnlock` tells `OwnerAttention` once
///   per wait, then polls `PhoneRunner.lockState()` every `unlockPollInterval` and answers
///   `tick` (still locked), `deviceUnlocked`, or a fresh observation when the runner cannot
///   tell. Cancellation works throughout.
/// - What only the owner can do (*Signing in*): `Effect.awaitOwner` is answered `tick` after
///   `ownerPollInterval`; the core looks and asks for the next wait, until the owner has done
///   it. `OwnerAttention` hears of it once, when the wait has lasted `ownerNoticeAfter`.
/// - **Suspended in the middle** (iOS stopped the process and let it go on later,
///   `SuspensionWatch`): what was decided before is not acted on. An observation, a model
///   call, a command or a tool in flight is given up at once, no command leaves the process
///   that was decided before the suspension, and the core is told as after a lock it missed
///   (`Event.deviceUnlocked`): it looks at the screen first. A question to the owner stays
///   open, since the core looks again after every answer. The time suspended does not count
///   against the task's time budget or the owner's time to answer; a suspension as long as the
///   owner lets a task wait for an unlock (`Policy.maxLockedWaitMs`) ends the run as
///   Interrupted, so an old task does not start driving the phone hours later. So does the
///   third suspension in a row without a step done in between: each one throws away what was
///   going on, no step is counted and no time runs, and the run would never come to an end.
/// - Each IO has a deadline (`DriverConfiguration`).
/// - `cancel()`, or cancelling the task that runs `run()`, delivers `Event.cancel` promptly,
///   also while an IO is in flight (the IO is abandoned).
/// - The memory JSON from `JarvisSession.finish()` is handed to `MemoryPersisting.save`
///   exactly once, on every exit path.
/// - `run()` may be called more than once and concurrently: the session runs once, and
///   every call returns that run's result.
///
/// `JarvisSession.step` is synchronous and fast, so it is called directly on the actor.
public actor SessionDriver {
    private enum Phase {
        case idle
        case running
        case finished(RunResult)
    }

    /// Progress, effects, results, pending confirmations and the final result of the run.
    /// Ends after `.finished`. Single consumer (an `AsyncStream`).
    public nonisolated let updates: AsyncStream<DriverUpdate>

    private let session: JarvisSession
    private let task: TaskSpec
    private let deps: DriverDependencies
    private let configuration: DriverConfiguration
    private let continuation: AsyncStream<DriverUpdate>.Continuation

    private var phase = Phase.idle
    private var waiters: [CheckedContinuation<RunResult, Never>] = []
    private var cancelRequested = false
    private var stopReason: EndReason?
    private var cancelInFlightIO: (@Sendable () -> Void)?
    private var lastObservationIssue: String?
    private var waitingForUnlock = false
    private var isReadyToLeave = false
    /// The session waits for something only the owner can do (its looks in between included).
    private var waitingForOwner = false
    /// `OwnerAttention` was told of that wait.
    private var ownerWasTold = false
    // Guard against a runner whose lock answers contradict (refuses a command as locked,
    // answers `lockState()` unlocked): a wait that ended under `shortUnlockWait` followed
    // within `suspectWindow` by another wait needs two consecutive unlocked polls
    // the strict gap (`lockWatchInterval`, at least 250 ms) apart before it may end. Real (continuous) time, not the core's clock.
    private let wallClock = ContinuousClock()
    private var unlockWaitStartedAt: ContinuousClock.Instant?
    private var lastUnlockWaitEnd: (at: ContinuousClock.Instant, length: Duration)?
    private var strictUnlockWait = false
    private static let shortUnlockWait: Duration = .seconds(1)
    private static let suspectWindow: Duration = .seconds(10)
    /// A look that failed only after this share (one n-th) of `observeTimeout` is not
    /// repeated by the driver: a runner that hangs would cost every deadline three times.
    private static let slowLookShare = 4
    /// The number of the effect being carried out (names the Live view's frames).
    private var currentEffectNumber = 0
    /// A Live view frame of the last observation, kept only once the core's answer to that
    /// observation is known not to be an unlock wait.
    private var pendingViewerFrame: (key: ViewerFrameKey, frame: CapturedScreenshot)?
    /// A failed Live view capture was reported (`.note`, once per run).
    private var viewerFailureNoted = false
    /// The last observation the core was given, with the number of the effect that took
    /// it and whether the core asked pixels with it: what a confirmation is computed from
    /// (memory only; replaced by the next one).
    private var lastObservation: (number: Int, observation: RunnerObservation, coreAsked: Bool)?
    /// Stale-screen guard, layer 2: every command's `expect` is checked against the
    /// runner's front app before it is sent.
    private let frontGuard = FrontAppGuard()

    // Taking the phone (`Entrance`).
    /// Why the owner has to be told before the next look.
    private var owed: UnaskedRun?
    /// The phone was locked when the run last came to its entrance (`enter`).
    private var foundLocked = false
    /// The core was given a look at an unlocked phone: from here on the app in front is where the
    /// run has got to, and Jarvis's own page has no business there.
    private var hasLooked = false

    // Suspended in the middle of the run.
    /// The watch's reading when the core last decided: with a later count, what it decided on
    /// is old.
    private var decidedAt = SuspensionWatch.Reading()
    /// Time spent suspended, left out of the times the core is given.
    private var excludedMs: UInt64 = 0
    /// Gives up the IO in flight when its result would be old (`IOKind.isOldAfterSuspension`).
    private var abandonInFlightIO: (@Sendable () -> Void)?
    /// Why the suspensions end the run, on the tick that is due.
    private enum Ending {
        /// One was longer than `maxSuspendedMs`.
        case tooLong(ms: UInt64)
        /// So many came in a row, and no step was done in between.
        case tooOften(Int)
    }
    private var ending: Ending?
    private var endingTickIsDue = false
    private let maxSuspendedMs: UInt64
    /// Suspensions that threw work away since the core's step `step`.
    private var fruitless = (suspensions: 0, step: UInt32(0))
    /// Two can happen to a run that goes on afterwards: a call, and the way back into the task. A
    /// third time in the same step, there is no reason to expect better of a fourth.
    static let mostFruitlessSuspensions = 3
    /// Added to the time the core is given once the run has to end: past the owner's limit for a
    /// locked phone, whatever that is.
    private var pastTheLimitMs: UInt64 = 0
    /// The memory the run began with, to tell what it added.
    private let memoryAtStart: String

    /// Creates the session. Throws when the core rejects `memoryJSON` (corrupt or from an
    /// incompatible core); quarantine that memory and retry with `""` (fresh memory).
    ///
    /// Build `config` from the core's defaults (`SessionConfigBuilder`), never with the
    /// generated memberwise initialiser.
    public init(
        config: SessionConfig,
        task: TaskSpec,
        memoryJSON: String,
        dependencies: DriverDependencies,
        configuration: DriverConfiguration = DriverConfiguration()
    ) throws {
        self.session = try JarvisSession(config: config, task: task, memoryJson: memoryJSON)
        self.task = task
        self.deps = dependencies
        self.configuration = configuration
        self.maxSuspendedMs = config.policy.maxLockedWaitMs
        self.memoryAtStart = memoryJSON
        self.owed = dependencies.entrance.unasked
        let (stream, continuation) = AsyncStream.makeStream(
            of: DriverUpdate.self,
            bufferingPolicy: .bufferingNewest(max(1, configuration.updateBufferSize))
        )
        self.updates = stream
        self.continuation = continuation
    }

    /// Runs the session to the end and returns how it ended. Never throws; IO errors and
    /// cancellation are part of the result.
    public func run() async -> RunResult {
        switch phase {
        case .finished(let result):
            return result
        case .running:
            return await withCheckedContinuation { waiters.append($0) }
        case .idle:
            phase = .running
        }
        let result = await drive()
        phase = .finished(result)
        let waiting = waiters
        waiters = []
        waiting.forEach { $0.resume(returning: result) }
        return result
    }

    /// Stops the run: `Event.cancel` goes to the core as soon as possible (an IO in flight
    /// is abandoned). Before `run()` it makes the run end immediately as cancelled.
    public func cancel() {
        cancelRequested = true
        cancelInFlightIO?()
    }

    // MARK: - The loop

    private func drive() async -> RunResult {
        let beat = watchForSuspension()
        defer { beat.cancel() }
        emit(.started(task))
        var event = Event.start
        var effectCount = 0
        /// Without the polls of an unlock wait, and without a wait for the owner and its looks.
        /// How long those last is the policy's, and the core keeps to it; the limit here is for a
        /// core that never comes to an end.
        var countedEffects = 0
        /// The effect before this one was a wait for the owner: a look now is that wait's.
        var ownerAwaited = false
        var modelCalls = 0
        var outcome: Outcome?
        var timing = RunTiming()
        let runStart = wallClock.now
        while outcome == nil {
            if stopReason == nil, cancelRequested || Task.isCancelled {
                stopReason = .cancelled
            }
            if stopReason != nil {
                event = .cancel
            }
            let deliveredCancel = event == .cancel
            let parsedRunnerText = if case .observedRunnerText = event { true } else { false }
            let stepStart = wallClock.now
            let effect = namingTheEnd(namingTheSuspension(session.step(nowMs: coreNowMs(), event: event)))
            let stepTook = wallClock.now - stepStart
            effectCount += 1
            switch effect {
            case .awaitUnlock, .awaitOwner: break
            case .observe where ownerAwaited: break
            default: countedEffects += 1
            }
            ownerAwaited = if case .awaitOwner = effect { true } else { false }
            currentEffectNumber = effectCount
            let progress = try? session.progress()
            keepOrDropViewerFrame(answeredWith: effect, hidden: progress?.screenHidden ?? true)
            if parsedRunnerText { reportObservationIssue() }
            emit(.effect(effect, number: effectCount))
            if let progress { emit(.progress(progress)) }
            if case .awaitUnlock = effect {} else { await endUnlockWait() }
            if progress?.ownerNeed == nil { await endOwnerWait() }
            if case .finished(let finished) = effect {
                timing.add(effect, number: effectCount, core: stepTook, io: .zero, sinceStart: wallClock.now - runStart, sent: false)
                outcome = finished
                break
            }
            if deliveredCancel {
                // The core honours Cancel in every state; this is a backstop only.
                outcome = Outcome(
                    status: .cancelled,
                    summary: "The core did not finish after Cancel.",
                    steps: (try? session.progress().step) ?? 0,
                    durationMs: 0
                )
                break
            }
            if countedEffects >= configuration.maxEffects {
                stopReason = .effectLimitReached(effectCount)
                continue
            }
            if case .infer = effect { modelCalls += 1 }
            let ioStart = wallClock.now
            let next = await perform(effect)
            let ioEnd = wallClock.now
            timing.add(effect, number: effectCount, core: stepTook, io: ioEnd - ioStart, sinceStart: ioEnd - runStart,
                       sent: Self.carriedOut(effect, next))
            emit(.effectCompleted(effect, event: next))
            // Read right before the core decides: a suspension after this point is seen by the
            // next command (`CommandPermit`) or here again.
            let before = decidedAt
            decidedAt = deps.suspension.check()
            event = decidedAt.count == before.count
                ? next
                : afterSuspension(ofMs: decidedAt.totalMs &- before.totalMs, during: effect, answered: next)
        }
        jarvisRests()
        await endUnlockWait()
        await endOwnerWait()
        let (memory, learned) = await persistMemory()
        let result = RunResult(
            outcome: outcome ?? Outcome(status: .failed, summary: "No outcome.", steps: 0, durationMs: 0),
            endReason: stopReason ?? .sessionFinished,
            memory: memory,
            learned: learned,
            effectCount: effectCount,
            modelCalls: modelCalls,
            timing: timing
        )
        emit(.finished(result))
        continuation.finish()
        return result
    }

    /// Whether `effect` was a command to the phone (a pause is none) that was carried out.
    private static func carriedOut(_ effect: Effect, _ answer: Event) -> Bool {
        guard case .act(let command, _) = effect, case .actResult(let result) = answer else { return false }
        if case .wait = command { return false }
        return result.ok
    }

    /// Carries out one effect and returns the event for the core. Never throws.
    private func perform(_ effect: Effect) async -> Event {
        switch effect {
        case .observe(let screenshot):
            if let instead = await enter() { return instead }
            var event = await observe(screenshot: screenshot)
            if foundLocked, sawUnlockedPhone {
                // Unlocked between the two: nobody was told, and the look read whatever the owner
                // is at. It does not count. (Once: the two may go on contradicting each other.)
                if let instead = await enter() { return instead }
                event = await observe(screenshot: screenshot)
            }
            if sawUnlockedPhone { hasLooked = true }
            return event
        case .infer(let request):
            return await infer(request)
        case .act(let command, let expect):
            await getReadyToLeave()
            return await act(command, expect: expect)
        case .callTool(let call):
            await getReadyToLeave()
            return await callTool(call)
        case .confirm(let request):
            return await confirm(request)
        case .askUser(let question):
            return await ask(question)
        case .awaitUnlock(let reason, let waitedMs):
            return await awaitUnlock(reason: reason, waitedMs: waitedMs)
        case .awaitOwner(let need, _, _, let reason, let waitedMs):
            return await awaitOwner(need: need, reason: reason, waitedMs: waitedMs)
        case .finished:
            return stop(.cancelled) // unreachable: the loop ends on .finished
        }
    }

    // MARK: - Taking the phone

    /// Before a look: tells the owner when nobody has just touched the phone for this run, and
    /// brings Jarvis's own page to the front when the run does not mean the app that is there.
    ///
    /// What the look finds decides everything after it. When Jarvis could not come to the front,
    /// the app in front is read and counts as read: leaving it asks as always.
    ///
    /// Returns an event only in place of the look: the run was stopped, or the phone locked.
    private func enter() async -> Event? {
        foundLocked = false
        guard entersFirst else { return nil }
        let runner = deps.runner
        // On a locked phone nobody can be told and no app opens. The look says so to the core,
        // and after the unlock this comes again.
        let lock = try? await io(.lockState, configuration.observeTimeout) { try await runner.lockState() }
        if cancelRequested || Task.isCancelled { return stop(.cancelled) }
        if lock == .locked {
            foundLocked = true
            return nil
        }
        if let why = owed, let instead = await tell(why) { return instead }
        return beginsOnOwnPage ? await comeForward() : nil
    }

    /// Whether something comes before the next look.
    private var entersFirst: Bool { beginsOnOwnPage || (owed != nil && deps.entrance.tellFirst != nil) }

    private var beginsOnOwnPage: Bool {
        deps.entrance.startsOnOwnPage && deps.entrance.ownBundleId != nil && !hasLooked
    }

    /// Asks `Entrance.tellFirst` until the owner was told. Returns an event in place of the look
    /// when nobody could be told, or when the run was stopped meanwhile.
    private func tell(_ why: UnaskedRun) async -> Event? {
        guard let tellFirst = deps.entrance.tellFirst else { return nil }
        // Jarvis's own page can tell when no notification may be shown. Once, and not over the
        // screen that the run is about.
        var mayComeForward = deps.entrance.startsOnOwnPage || hasLooked
        while true {
            let answer: Watched<Told>
            do {
                answer = try await ioWatchingLock(.attention, nil) { await tellFirst(why) }
            } catch {
                return stop(.cancelled) // nothing else ends a wait without a deadline
            }
            guard case .value(let told) = answer, told != .notNow else { return lockDetected(.attention) }
            // With no way left to tell them the run goes on: they allow no notifications.
            guard told == .needsOwnPage, mayComeForward else { break }
            mayComeForward = false
            if let instead = await comeForward() { return instead }
        }
        owed = nil
        return nil
    }

    /// Opens Jarvis's own app unless it is in front. Not one of the core's steps: it reads
    /// nothing, and the model did not choose the moment.
    private func comeForward() async -> Event? {
        guard let own = deps.entrance.ownBundleId else { return nil }
        let runner = deps.runner
        let front = try? await io(.observe, configuration.observeTimeout) { try await runner.frontBundleId() }
        if cancelRequested || Task.isCancelled { return stop(.cancelled) }
        guard front.flatMap({ $0 }) != own else { return nil }
        await deps.entrance.opensItself?()
        let answer = await act(.launchApp(bundleId: own), expect: nil)
        if answer == .cancel { return answer }
        if case .actResult(let result) = answer, !result.ok, result.failure != .deviceLocked {
            emit(.note("Jarvis could not come to the front (\(result.error ?? "no reason given")). It begins with the app that is open."))
        }
        return nil
    }

    /// Whether the effect being carried out has read the screen of an unlocked phone.
    private var sawUnlockedPhone: Bool {
        guard let last = lastObservation else { return false }
        return last.number == currentEffectNumber && !last.observation.deviceLocked
    }

    /// The owner has the phone, or had it: they are told before the run goes on.
    private func owesWord() {
        if owed == nil { owed = .goingOn }
    }

    private func getReadyToLeave() async {
        guard !isReadyToLeave else { return }
        isReadyToLeave = true
        await deps.beforeLeaving?()
    }

    /// `forViewer`: the observation answers `Effect.observe` (not an unlock-wait poll), so
    /// the Live view may get a frame of it.
    private func observe(screenshot: Bool, forViewer: Bool = true) async -> Event {
        let runner = deps.runner
        let attempts = max(1, configuration.observeAttempts)
        var lastError = "no attempt made"
        for attempt in 1...attempts {
            let began = wallClock.now
            do {
                // Exactly what the core asked for, whatever the Live view option says.
                let observation = try await io(.observe, configuration.observeTimeout) {
                    try await runner.snapshot(includeScreenshot: screenshot)
                }
                for note in observation.notes { emit(.note(note)) }
                let ref = screenshot ? observation.screenshot.map { deps.screenshots.store($0) } : nil
                let event = observation.event(screenshot: ref)
                lastObservation = (currentEffectNumber, observation, screenshot)
                if forViewer {
                    await captureViewerFrame(of: observation, coreAsked: screenshot)
                }
                return event
            } catch let error where isOurCancellation(error) {
                return stop(.cancelled)
            } catch is Suspended {
                return .observeFailed(reason: Self.givenUp)
            } catch {
                lastError = describe(error)
                // Trying again at once helps against a connection that broke. After a look
                // that took a good part of its deadline to fail it only makes the owner wait
                // for that deadline again: the core looks again itself, and counts.
                let slow = wallClock.now - began >= configuration.observeTimeout / Self.slowLookShare
                let retry = attempt < attempts && !slow
                emit(.ioFailed(.observe, message: lastError, willRetry: retry))
                guard retry else { break }
                let delay = configuration.observeRetryDelay
                do {
                    try await io(.observe, nil) { try await Task.sleep(for: delay) }
                } catch {
                    if isOurCancellation(error) { return stop(.cancelled) }
                    if error is Suspended { return .observeFailed(reason: Self.givenUp) }
                }
            }
        }
        // The core counts unreadable screens itself (`max_consecutive_failures`) and
        // finishes Failed; while it waits for an unlock it does not count them.
        return .observeFailed(reason: lastError)
    }

    private func infer(_ request: ModelRequest) async -> Event {
        let model = deps.model
        let watch = deps.suspension
        do {
            let watched = try await WorkBeat.$current.withValue({ watch.check() }) {
                try await ioWatchingLock(.infer, configuration.inferTimeout) {
                    try await model.generate(request)
                }
            }
            guard case .value(let text) = watched else { return lockDetected(.infer) }
            return .modelOutput(output: ModelOutput(text: text))
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch is Suspended {
            return .modelFailed(error: Self.givenUp)
        } catch {
            let message = describe(error)
            emit(.ioFailed(.infer, message: message, willRetry: false))
            return .modelFailed(error: message)
        }
    }

    private func act(_ command: RunnerCommand, expect: CommandExpect?) async -> Event {
        let runner = deps.runner
        let frontGuard = frontGuard
        let (watch, decided) = (deps.suspension, decidedAt.count)
        do {
            // Asked again by the runner's client right before the command leaves.
            let checked = try await CommandPermit.$stillCurrent.withValue({ watch.check().count == decided }) {
                try CommandPermit.check()
                return try await io(.act, configuration.actTimeout) {
                    try await frontGuard.perform(command, expect: expect, on: runner)
                }
            }
            if let note = checked.note { emit(.note(note)) }
            return .actResult(result: checked.result)
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch is Suspended {
            // It had left already, so it may have happened. The core hears of a missed lock
            // instead and looks again (`afterSuspension`); this is what the owner sees.
            return .actResult(result: .unanswered(Self.givenUp))
        } catch let error as CommandOutdated {
            return .actResult(result: RunnerResult(ok: false, error: describe(error)))
        } catch {
            // No answer is not a "no": the command may have reached the phone before the
            // runner went silent. The core tells the model so and does not count on it.
            let message = describe(error)
            emit(.ioFailed(.act, message: message, willRetry: false))
            // Only an error that says so means that nothing left this phone's app.
            guard error is CommandNotSent else { return .actResult(result: .unanswered(message)) }
            return .actResult(result: RunnerResult(ok: false, error: message))
        }
    }

    private func callTool(_ call: ToolCall) async -> Event {
        let tools = deps.tools
        do {
            let watched = try await ioWatchingLock(.tool, configuration.toolTimeout) {
                await tools.execute(call)
            }
            guard case .value(let result) = watched else { return lockDetected(.tool) }
            return .toolResult(result: result)
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch is Suspended {
            return .toolResult(result: ToolResult(ok: false, output: "", error: Self.unansweredTool(Self.givenUp), unanswered: true))
        } catch {
            // As for a command: a tool that did not answer may have done it, and may go on.
            let message = describe(error)
            emit(.ioFailed(.tool, message: message, willRetry: false))
            return .toolResult(result: ToolResult(ok: false, output: "", error: message, unanswered: true))
        }
    }

    /// Asks the owner, with the approval sheet's frame held for exactly as long as the
    /// question is open: whatever resolves it (a decision, a timeout, a decline by error,
    /// a lock, cancellation), the frame is removed before the core hears the answer. The
    /// store names the open question (the evaluated observation, no pixels) for as long, so
    /// the sheet never shows a picture computed for another question.
    ///
    /// Twenty-fourth review (F2): nothing between the question and the owner's decision
    /// reads the app in front — no snapshot, no screenshot (a look is something the place
    /// looked at can see, and the moment of a question is the model's). The only runner call
    /// while the question is open is the lock watch (`lockWatchInterval`, `lockState()`),
    /// which reads no app's tree (docs/ARCHITECTURE.md, *Swift shell*).
    private func confirm(_ request: ConfirmRequest) async -> Event {
        let question = lastObservation.map { ViewerFrameKey(taskId: task.id, observation: $0.number) }
        if let question { deps.approvalFrames?.beginQuestion(question) }
        let held = holdApprovalFrame()
        let event = await askToConfirm(request)
        if let question { deps.approvalFrames?.endQuestion(question) }
        if let held { deps.approvalFrames?.remove(held) }
        return event
    }

    private func askToConfirm(_ request: ConfirmRequest) async -> Event {
        emit(.confirmationPending(request))
        let human = deps.human
        do {
            let watched = try await ioWatchingLock(.confirm, configuration.humanTimeout) {
                try await human.decide(request)
            }
            // A lock while the owner decides: the core asks again after the unlock.
            guard case .value(let decision) = watched else { return lockDetected(.confirm) }
            // Review pass 35 (F4): where it was answered (a remote answer is never kept).
            return .userDecision(approved: decision.approved, byPhone: decision.byPhone)
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch {
            let message = describe(error)
            emit(.ioFailed(.confirm, message: message, willRetry: false))
            // Nobody is there: the run ends, as after a question without an answer. Told as a
            // decline the history said "the owner declined", and the model went on to its next
            // question, which held the phone for another ten minutes.
            if case DriverIOError.timedOut = error { return stop(.noAnswer(message)) }
            // No decision is a decline: a risky action never runs without a yes.
            return .userDecision(approved: false, byPhone: false)
        }
    }

    private func ask(_ question: String) async -> Event {
        emit(.questionPending(question))
        let human = deps.human
        do {
            let watched = try await ioWatchingLock(.answer, configuration.humanTimeout) {
                try await human.answer(question)
            }
            guard case .value(let answer) = watched else { return lockDetected(.answer) }
            return .userAnswer(text: answer)
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch {
            // An invented or empty answer could mislead the model; stop instead.
            let message = describe(error)
            emit(.ioFailed(.answer, message: message, willRetry: false))
            return stop(.noAnswer(message))
        }
    }

    // MARK: - Locked phone

    private func awaitUnlock(reason: String, waitedMs: UInt64) async -> Event {
        // Not a locked phone: the run ends here (`afterSuspension`), nobody is asked to unlock.
        if endsAfterThisTick() { return .tick }
        emit(.awaitingUnlock(reason: reason, waitedMs: waitedMs))
        if !waitingForUnlock {
            waitingForUnlock = true
            owesWord()
            let now = wallClock.now
            unlockWaitStartedAt = now
            if let last = lastUnlockWaitEnd, last.length < Self.shortUnlockWait,
               now - last.at < Self.suspectWindow {
                strictUnlockWait = true
            }
            await tellOwner { await $0.awaitUnlock(reason: reason, waitedMs: waitedMs) }
        }
        let delay = configuration.unlockPollInterval
        do {
            try await io(.awaitUnlock, nil) { try await Task.sleep(for: delay) }
        } catch {
            if isOurCancellation(error) { return stop(.cancelled) }
        }
        let runner = deps.runner
        let state: DeviceLockState
        do {
            state = try await io(.lockState, configuration.observeTimeout) { try await runner.lockState() }
        } catch let error where isOurCancellation(error) {
            return stop(.cancelled)
        } catch {
            emit(.ioFailed(.lockState, message: describe(error), willRetry: false))
            state = .unknown
        }
        switch state {
        case .locked:
            return .tick
        case .unlocked:
            guard strictUnlockWait else { return .deviceUnlocked }
            // Strict wait: a second unlocked answer, at least the gap (`lockWatchInterval`,
            // 250 ms minimum) after the first, inside this one step (no effect per poll).
            let gap = max(configuration.lockWatchInterval ?? .milliseconds(250), .milliseconds(250))
            do {
                try await io(.awaitUnlock, nil) { try await Task.sleep(for: gap) }
            } catch {
                if isOurCancellation(error) { return stop(.cancelled) }
            }
            let again: DeviceLockState
            do {
                again = try await io(.lockState, configuration.observeTimeout) { try await runner.lockState() }
            } catch let error where isOurCancellation(error) {
                return stop(.cancelled)
            } catch {
                emit(.ioFailed(.lockState, message: describe(error), willRetry: false))
                again = .unknown
            }
            return again == .unlocked ? .deviceUnlocked : .tick
        // The runner cannot tell: a fresh observation answers (locked: keep waiting). No
        // Live view frame while the session waits for an unlock.
        case .unknown:
            let event = await observe(screenshot: false, forViewer: false)
            // Unlocked. When something comes before the next look, the core asks for that look.
            return entersFirst && sawUnlockedPhone ? .deviceUnlocked : event
        }
    }

    // MARK: - What only the owner can do

    /// Waits until the next look. What ends the wait is the core's to see: it asks for a look
    /// on every tick, and for the next wait while there is still something for the owner to do.
    private func awaitOwner(need: OwnerNeed, reason: String, waitedMs: UInt64) async -> Event {
        if !waitingForOwner { jarvisRests() }
        waitingForOwner = true
        emit(.awaitingOwner(need: need, reason: reason, waitedMs: waitedMs))
        if !ownerWasTold, waitedMs >= configuration.ownerNoticeAfter.wholeMilliseconds {
            ownerWasTold = true
            await tellOwner { await $0.awaitOwner(need: need, waitedMs: waitedMs) }
        }
        let delay = configuration.ownerPollInterval
        do {
            try await io(.awaitOwner, nil) { try await Task.sleep(for: delay) }
        } catch {
            if isOurCancellation(error) { return stop(.cancelled) }
        }
        return .tick
    }

    /// Tells the runner that Jarvis's silence means nothing from here on (`PhoneRunner`). Nobody
    /// waits for its answer.
    private func jarvisRests() {
        let runner = deps.runner
        Task { await runner.jarvisRests() }
    }

    private func endOwnerWait() async {
        guard waitingForOwner else { return }
        waitingForOwner = false
        emit(.ownerWaitEnded)
        guard ownerWasTold else { return }
        ownerWasTold = false
        await tellOwner { await $0.ownerWaitEnded() }
    }

    // MARK: - Suspended in the middle

    /// The IO in flight was given up because Jarvis was suspended during it.
    private struct Suspended: Error {}

    private static let givenUp = "given up: Jarvis was suspended meanwhile"

    /// Calls the watch at its beat while the run goes on, and gives up the IO in flight as
    /// soon as a suspension was noticed (whoever noticed it first).
    private func watchForSuspension() -> StrictTimer {
        let watch = deps.suspension
        watch.start()
        decidedAt = watch.check()
        let seen = Mutex(decidedAt.count)
        return StrictTimer("jarvis.suspension", every: watch.beat) { [weak self] in
            let count = watch.check().count
            let isNew = seen.withLock { seen in
                defer { seen = count }
                return count != seen
            }
            if isNew { Task { await self?.giveUpInFlightIO() } }
        }
    }

    /// Only an IO that was decided before the suspension: when the run noticed it first and has
    /// gone on, what is in flight now is new.
    private func giveUpInFlightIO() {
        guard deps.suspension.check().count != decidedAt.count else { return }
        abandonInFlightIO?()
    }

    /// The time the core is given: the clock without the time Jarvis was suspended.
    private func coreNowMs() -> UInt64 {
        let now = deps.clock.nowMs()
        return (now > excludedMs ? now - excludedMs : 0) &+ pastTheLimitMs
    }

    /// What the core is told when Jarvis was suspended for `ms` while `effect` was carried
    /// out, in place of `answer`.
    private func afterSuspension(ofMs ms: UInt64, during effect: Effect, answered answer: Event) -> Event {
        if answer == .cancel { return answer }
        // The Live view keeps no picture of a screen the core never decided on.
        pendingViewerFrame = nil
        emit(.note("Jarvis was suspended for \(Self.spoken(ms: ms)). It looks at the screen again before it goes on."))
        switch effect {
        case .awaitUnlock, .awaitOwner:
            // The owner's limit for this wait is real time: the core counts it on this tick,
            // and the phone (its lock, its screen) is read again after it.
            return .tick
        case .confirm, .askUser:
            // The owner has answered: whatever the time in between, they want it to go on,
            // and the core looks at the screen before it acts on the answer.
            excludedMs &+= ms
            return answer
        case .observe, .infer, .act, .callTool, .finished:
            excludedMs &+= ms
            owesWord()
            let step = (try? session.progress().step) ?? fruitless.step
            if step != fruitless.step { fruitless = (0, step) }
            fruitless.suspensions += 1
            if ms >= maxSuspendedMs {
                ending = .tooLong(ms: ms)
            } else if fruitless.suspensions >= Self.mostFruitlessSuspensions {
                ending = .tooOften(fruitless.suspensions)
            } else {
                return .deviceUnlocked
            }
            endingTickIsDue = true
            return .deviceLocked
        }
    }

    /// The second half of ending a run that the suspensions end: the core has been told of a
    /// lock and waits; the next tick is past the owner's limit, and it finishes Interrupted.
    private func endsAfterThisTick() -> Bool {
        guard endingTickIsDue else { return false }
        endingTickIsDue = false
        pastTheLimitMs = maxSuspendedMs &+ 1
        return true
    }

    /// The core knows only of a lock: the outcome of a run that the suspensions ended says what
    /// happened instead, and how long the task itself took.
    private func namingTheSuspension(_ effect: Effect) -> Effect {
        guard let ending, case .finished(var outcome) = effect, outcome.status == .interrupted else { return effect }
        outcome.summary = switch ending {
        case .tooLong(let ms):
            "Stopped: iOS suspended Jarvis for \(Self.spoken(ms: ms)) in the middle of the task "
                + "(the limit is \(Self.spoken(ms: maxSuspendedMs))). Nothing went wrong with the task; run it again."
        case .tooOften(let times):
            "Stopped: iOS suspended Jarvis \(times) times in a row before it could finish the next step. "
                + "Nothing went wrong with the task; run it again, with Jarvis open if it happens again."
        }
        outcome.durationMs = outcome.durationMs > pastTheLimitMs ? outcome.durationMs - pastTheLimitMs : 0
        return .finished(outcome: outcome)
    }

    /// To the core every stop is the owner's "Stop". Of a run the driver ended by itself the
    /// outcome says what happened, and it is a failure: a workflow that goes on after a failed
    /// step goes on, nobody stopped it.
    private func namingTheEnd(_ effect: Effect) -> Effect {
        guard case .finished(var outcome) = effect, outcome.status == .cancelled else { return effect }
        switch stopReason {
        case .noAnswer?:
            outcome.summary = "Jarvis asked you something and got no answer, so it stopped."
        case .effectLimitReached(let count)?:
            outcome.summary = "Jarvis stopped: the task came to no end (\(count) steps of work)."
        case .cancelled?, .sessionFinished?, nil:
            return effect
        }
        outcome.status = .failed
        return .finished(outcome: outcome)
    }

    static func spoken(ms: UInt64) -> String {
        let seconds = ms / 1_000
        let (n, unit) = seconds < 120 ? (seconds, "second") : seconds < 7_200 ? (seconds / 60, "minute") : (seconds / 3_600, "hour")
        return "\(n) \(unit)\(n == 1 ? "" : "s")"
    }

    // MARK: - Live view frames

    /// The Live view's store when the option is on and the store takes frames now.
    private var activeViewerFrames: ViewerFrameStore? {
        guard configuration.viewerScreenshots, let store = deps.viewerFrames, store.isEnabled else { return nil }
        return store
    }

    /// Takes the Live view's pixels of `observation`, best effort, after the observation
    /// succeeded: never changes the event the core gets, never retried, its own deadline,
    /// every error ignored (one note per run). Fail closed on the lock: only for an
    /// observation the runner reported unlocked, outside unlock waits, and only when the
    /// runner still reports unlocked after the capture. The frame is held until the core's
    /// answer to this observation is known (`keepOrDropViewerFrame`).
    private func captureViewerFrame(of observation: RunnerObservation, coreAsked: Bool) async {
        pendingViewerFrame = nil
        guard activeViewerFrames != nil, !waitingForUnlock, !waitingForOwner, observation.isKnownUnlocked else { return }
        let runner = deps.runner
        // Pixels the core asked for are reused: no second capture.
        let reused = coreAsked ? observation.screenshot : nil
        if coreAsked && reused == nil { return }
        let key = ViewerFrameKey(taskId: task.id, observation: currentEffectNumber)
        do {
            let frame = try await io(.viewerScreenshot, configuration.viewerScreenshotTimeout) { () -> CapturedScreenshot? in
                let taken: CapturedScreenshot?
                if let reused {
                    taken = reused
                } else {
                    taken = try await runner.viewerScreenshot()
                }
                guard let frame = taken else { return nil }
                // The phone may have locked since the observation: then nothing is kept.
                guard try await runner.lockState() == .unlocked else { return nil }
                return frame
            }
            if let frame { pendingViewerFrame = (key, frame) }
        } catch let error where isOurCancellation(error) {
            return
        } catch {
            guard !viewerFailureNoted else { return }
            viewerFailureNoted = true
            emit(.note("Live view: the real screen could not be captured (\(describe(error))); the wireframe is shown instead."))
        }
    }

    /// The core answered the last observation with `effect`: a held Live view frame is kept
    /// unless that answer is a wait for the owner, or the core shows that screen to nobody
    /// (`hidden`: an app on "Never" that was open, Jarvis's own page, a password), or the option
    /// was turned off meanwhile.
    private func keepOrDropViewerFrame(answeredWith effect: Effect, hidden: Bool) {
        guard let pending = pendingViewerFrame else { return }
        pendingViewerFrame = nil
        guard !hidden, Self.viewerFrameSurvives(answer: effect) else { return }
        activeViewerFrames?.put(pending.frame, for: pending.key)
    }

    /// Whether a Live view frame of an observation is kept when the core answers that
    /// observation with `answer`: never when the answer is an unlock wait, nor when it is a wait
    /// for the owner (the picture shows Face ID, a purchase, or a password being typed).
    static func viewerFrameSurvives(answer: Effect) -> Bool {
        switch answer {
        case .awaitUnlock, .awaitOwner: false
        default: true
        }
    }

    // MARK: - Approval frames

    /// The approval store when the option is on and the store takes frames now.
    private var activeApprovalFrames: ApprovalFrameStore? {
        guard configuration.approvalScreenshots, let store = deps.approvalFrames, store.accepts else { return nil }
        return store
    }

    /// Puts the real-screen frame of the observation the confirmation was computed from into
    /// the approval store when there is one; returns its key when one was kept. Twenty-fourth
    /// review (F2): only pixels that same observation already carried because the core asked
    /// for them (captured by the runner in the same snapshot call as the evaluated tree) — no
    /// runner call here, no capture or tree read at question time, and no Live view frame
    /// (taken after that tree read). Otherwise the sheet shows the wireframe drawn from the
    /// evaluated observation's tree (`JarvisViewer.approvalTarget()`), labelled as such; what
    /// protects the action is the core's look after the approval (digest, target and gate
    /// re-checked), not the picture. Fail closed: only after an observation the runner
    /// reported unlocked, never in an unlock wait.
    private func holdApprovalFrame() -> ViewerFrameKey? {
        guard let store = activeApprovalFrames, !waitingForUnlock, let last = lastObservation,
              last.observation.isKnownUnlocked, last.coreAsked,
              let own = last.observation.screenshot else { return nil }
        let key = ViewerFrameKey(taskId: task.id, observation: last.number)
        return store.put(own, for: key) ? key : nil
    }

    private func endUnlockWait() async {
        guard waitingForUnlock else { return }
        waitingForUnlock = false
        let now = wallClock.now
        lastUnlockWaitEnd = (now, now - (unlockWaitStartedAt ?? now))
        strictUnlockWait = false
        emit(.unlockWaitEnded)
        await tellOwner { await $0.unlockWaitEnded() }
    }

    /// Calls `OwnerAttention` with a short deadline, outside the run's cancellation (so a
    /// cancelled run still clears its "unlock to continue" notice).
    private func tellOwner(_ call: @escaping @Sendable (any OwnerAttention) async -> Void) async {
        let attention = deps.attention
        await Task.detached {
            try? await IORace<Void>().run(kind: .attention, timeout: .seconds(5)) { await call(attention) }
        }.value
    }

    private func lockDetected(_ kind: IOKind) -> Event {
        emit(.lockDetected(kind))
        return .deviceLocked
    }

    private enum Watched<T: Sendable>: Sendable {
        case value(T)
        case locked
    }

    /// `io`, raced against the runner reporting a lock (polled every
    /// `lockWatchInterval`): the wait for the model, a tool or the owner is abandoned when
    /// the phone locks, and the core gets `Event.deviceLocked` in its place.
    private func ioWatchingLock<T: Sendable>(
        _ kind: IOKind,
        _ timeout: Duration?,
        _ operation: @escaping @Sendable () async throws -> T
    ) async throws -> Watched<T> {
        guard let interval = configuration.lockWatchInterval else {
            return .value(try await io(kind, timeout, operation))
        }
        if cancelRequested || Task.isCancelled { throw CancellationError() }
        let race = IORace<Watched<T>>()
        cancelInFlightIO = { race.cancel() }
        if kind.isOldAfterSuspension { abandonInFlightIO = { race.fail(Suspended()) } }
        defer { (cancelInFlightIO, abandonInFlightIO) = (nil, nil) }
        let runner = deps.runner
        // Only for Jarvis's own work: while the owner is waited for, the phone may lock itself.
        let isWork = kind == .infer || kind == .tool
        let watcher = Task {
            while !Task.isCancelled {
                do { try await Task.sleep(for: interval) } catch { return }
                let state = isWork ? try? await runner.stayAwake() : try? await runner.lockState()
                if state == .locked {
                    race.resolve(.locked)
                    return
                }
            }
        }
        defer { watcher.cancel() }
        return try await race.run(kind: kind, timeout: timeout, suspendedMs: suspendedMs) {
            .value(try await operation())
        }
    }

    // MARK: - Helpers

    /// Runs `operation` with a deadline, abandonable by `cancel()` and task cancellation.
    private func io<T: Sendable>(
        _ kind: IOKind,
        _ timeout: Duration?,
        _ operation: @escaping @Sendable () async throws -> T
    ) async throws -> T {
        if cancelRequested || Task.isCancelled { throw CancellationError() }
        let race = IORace<T>()
        cancelInFlightIO = { race.cancel() }
        if kind.isOldAfterSuspension { abandonInFlightIO = { race.fail(Suspended()) } }
        defer { (cancelInFlightIO, abandonInFlightIO) = (nil, nil) }
        return try await race.run(kind: kind, timeout: timeout, suspendedMs: suspendedMs, operation)
    }

    /// For the deadlines: they count the time Jarvis ran, so the owner's time to answer does
    /// not run out while iOS keeps Jarvis suspended.
    private var suspendedMs: @Sendable () -> UInt64 {
        { [watch = deps.suspension] in watch.check().totalMs }
    }

    /// A `CancellationError` caused by `cancel()` or task cancellation (an IO that throws
    /// `CancellationError` on its own is an ordinary failure).
    private func isOurCancellation(_ error: any Error) -> Bool {
        error is CancellationError && (cancelRequested || Task.isCancelled)
    }

    /// Records why the driver stops the session and returns the event that stops it.
    private func stop(_ reason: EndReason) -> Event {
        if stopReason == nil { stopReason = reason }
        return .cancel
    }

    private func reportObservationIssue() {
        guard let issue = (try? session.lastObservationIssue()) ?? nil, issue != lastObservationIssue else {
            return
        }
        lastObservationIssue = issue
        emit(.note(issue))
    }

    /// `finish()` once, then one `save`, in a detached task so a cancelled run still saves.
    /// `learned`: what was saved holds a routine recorded in this run.
    private func persistMemory() async -> (status: MemorySaveStatus, learned: Bool) {
        let json: String
        do {
            json = try session.finish()
        } catch {
            return (.unavailable(describe(error)), false)
        }
        let persister = deps.memory
        let timeout = configuration.memorySaveTimeout
        let save = Task.detached { () -> MemorySaveStatus in
            do {
                try await IORace<Void>().run(kind: .saveMemory, timeout: timeout) {
                    try await persister.save(json)
                }
                return .saved
            } catch {
                return .saveFailed(String(describing: error))
            }
        }
        let status = await save.value
        if case .saveFailed(let message) = status {
            emit(.ioFailed(.saveMemory, message: message, willRetry: false))
        }
        return (status, status == .saved && LearnedRoutine.wasRecorded(from: memoryAtStart, to: json))
    }

    private func emit(_ update: DriverUpdate) {
        if let onUpdate = deps.onUpdate { onUpdate(update) } else { continuation.yield(update) }
    }

    /// What the model is told when a tool got no answer (`message`: why).
    static func unansweredTool(_ message: String) -> String {
        "no answer, so it may have happened; check before you do it again (\(message))"
    }

    private func describe(_ error: any Error) -> String {
        String(describing: error)
    }
}
