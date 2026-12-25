import Foundation
import JarvisCore

/// Posts a workflow's Notify step. The app's adapter uses local notifications; failing to
/// post does not stop the run (the step's text is also shown in the run view).
public protocol WorkflowNotifier: Sendable {
    func post(_ note: WorkflowNote, workflow: String) async throws
}

/// Drops notifications (tests, previews).
public struct SilentWorkflowNotifier: WorkflowNotifier {
    public init() {}
    public func post(_ note: WorkflowNote, workflow: String) async throws {}
}

/// Drives one `JarvisWorkflowRun` at a time to its end:
///
/// | Effect | What the shell does | Event back |
/// |---|---|---|
/// | `startSession(task, skill)` | `TaskCenter.run` (same entry, policy and gate as Ask) | `sessionFinished(status, summary)` |
/// | `askOwner(question)` | the broker's yes/no prompt, for at most `askLimit` | `ownerAnswered(yes:)`, or `notAnswered` (withdrawn or timed out: the run stops) |
/// | `notify(text, lockedText)` | `WorkflowNotifier.post` | `notified` |
/// | `wait(untilMs)` | sleeps on the monotonic clock, cancellable | `waitElapsed` |
/// | `finished(outcome)` | `recordRun`, an Activity entry grouping the sessions | (none) |
///
/// `cancel()` (or cancelling the task `start` returned) stops the current session, withdraws
/// a question, ends a wait and feeds `cancel` to the run.
@MainActor
public final class WorkflowRunner {
    public enum StepState: Sendable, Equatable {
        case pending, running, done, failed
        /// A "only continue if" step that did not hold: the run stopped here.
        case stoppedHere
    }

    /// What the run is doing now.
    public enum Activity: Sendable, Equatable {
        case starting
        case session(String)
        case asking(String)
        case notifying(String)
        case waiting(untilMs: UInt64)
        case finished
    }

    /// The current run, or the last one.
    public struct Progress: Sendable, Equatable {
        public let runId: String
        public let workflow: Workflow
        public let origin: TaskOrigin
        public var current: Int?
        public var states: [StepState]
        public var activity: Activity
        public var outcome: WorkflowOutcome?
        /// History ids of the sessions the run started, in order.
        public var sessionIds: [String]
        /// Notify texts posted, in order (also shown in the run view).
        public var notes: [String]

        public var isRunning: Bool { outcome == nil }
    }

    /// Why `start` refused.
    public enum StartRefusal: Error, Sendable, Equatable, CustomStringConvertible {
        case alreadyRunning(String)
        case busy(String)
        case notFound(String)
        case core(String)
        /// The owner's rules cannot be used yet (`TaskCenter.Refusal.settingsUnavailable`).
        case settingsUnavailable(String)
        /// A step runs a task and no model can (`TaskCenter.Refusal.modelUnavailable`).
        case modelUnavailable(String)

        public var description: String {
            switch self {
            case .alreadyRunning(let name): "The workflow \u{201C}\(name)\u{201D} is already running; one workflow runs at a time."
            case .busy(let why): why
            case .notFound(let key): "There is no workflow \u{201C}\(key)\u{201D}."
            case .core(let message): message
            case .settingsUnavailable(let why), .modelUnavailable(let why): why
            }
        }
    }

    public let library: WorkflowLibrary
    public let center: TaskCenter
    private let notifier: any WorkflowNotifier
    private let clock: any MonotonicClock
    private let limits: RunLimits?
    private let askTimeout: Duration?
    /// An injected sleep for the Wait step; nil sleeps on the continuous clock.
    private let sleep: (@Sendable (Duration) async throws -> Void)?
    private let wallClock: @Sendable () -> Date

    public private(set) var progress: Progress?
    private var task: Task<WorkflowOutcome, Never>?
    /// Called after every change of `progress`.
    public var onChange: (@MainActor () -> Void)?

    /// `sleep` has no closure as its default value on purpose. With Swift 6.3.3 (Xcode 26.6)
    /// an `async` closure written as the default argument of this public init, when the init
    /// is called from another module, aborts the process at the first Wait step ("freed
    /// pointer was not the last allocation" on return from the closure). The same closure
    /// passed by the caller, or a direct `Task.sleep`, is fine; `pause` below does the latter.
    public init(library: WorkflowLibrary, center: TaskCenter, notifier: any WorkflowNotifier = SilentWorkflowNotifier(),
                clock: any MonotonicClock = SystemMonotonicClock(), limits: RunLimits? = nil, askTimeout: Duration? = nil,
                sleep: (@Sendable (Duration) async throws -> Void)? = nil,
                wallClock: @escaping @Sendable () -> Date = Date.init) {
        self.library = library
        self.center = center
        self.notifier = notifier
        self.clock = clock
        self.limits = limits
        self.askTimeout = askTimeout
        self.sleep = sleep
        self.wallClock = wallClock
    }

    public var isRunning: Bool { task != nil }

    /// How long an "Ask you" step waits for the owner, as a question inside a task does. A
    /// question on the screen holds the phone: no task and no other workflow can start
    /// meanwhile. `nil`: as long as the run may still take.
    public var askLimit: Duration? { askTimeout ?? center.coordinator.humanTimeout }

    /// Why no workflow can start now, whichever it is; `nil` when one can.
    var blocked: TaskCenter.Refusal? {
        if task != nil, let running = progress { return .workflowRunning(running.workflow.name) }
        return center.workflowRefusal
    }

    /// Whether `workflow` has to wait for a model: one of its steps runs a task and no model can.
    func waitsForModel(_ workflow: Workflow) -> Bool {
        workflow.runsTasks && center.modelRefusal != nil
    }

    /// Starts workflow `id`. Refused while a workflow or a task runs. `unasked`: what began it
    /// when no touch on this phone did (no default, as for `TaskCenter.start`). `hasAnotherTry`:
    /// the schedule asks, and will again should this start come to nothing. `voiceRequest`: voice's
    /// id for its request when it asks (kept on the slot).
    public func start(id: String, origin: TaskOrigin = .owner, unasked: UnaskedRun?, hasAnotherTry: Bool = false,
                      voiceRequest: UInt64? = nil) -> Result<Task<WorkflowOutcome, Never>, StartRefusal> {
        if task != nil, let running = progress {
            return .failure(.alreadyRunning(running.workflow.name))
        }
        guard let workflow = library.workflow(id: id) else { return .failure(.notFound(id)) }
        let run: JarvisWorkflowRun
        let limits: RunLimits
        do {
            limits = try self.limits ?? defaultRunLimits()
            run = try library.makeRun(id: id, limits: limits)
        } catch {
            return .failure(.core(String(describing: error)))
        }
        let slot = TaskCenter.WorkflowSlot(runId: UUID().uuidString, workflowId: workflow.id, name: workflow.name, origin: origin,
                                           unasked: unasked, hasAnotherTry: hasAnotherTry, voiceRequest: voiceRequest)
        // A workflow that runs tasks needs what a task needs, and is told so before its first
        // step: a note sent or a question asked for a workflow that then cannot go on is worse.
        let looksFirst = center.looksForMissing && workflow.runsTasks
        if let refusal = center.beginWorkflow(slot, needsModel: workflow.runsTasks, announced: !looksFirst) {
            switch refusal {
            case .workflowRunning(let name): return .failure(.alreadyRunning(name))
            case .settingsUnavailable(let why): return .failure(.settingsUnavailable(why))
            case .modelUnavailable(let why): return .failure(.modelUnavailable(why))
            case .emptyTask, .taskTooLong, .busy, .workflowUnavailable: return .failure(.busy(refusal.description))
            }
        }
        let before = progress
        progress = Progress(runId: slot.runId, workflow: workflow, origin: origin, current: nil,
                            states: Array(repeating: .pending, count: workflow.steps.count), activity: .starting,
                            outcome: nil, sessionIds: [], notes: [])
        changed()
        let started = clock.nowMs()
        let task = Task { @MainActor [weak self] () -> WorkflowOutcome in
            guard let self else {
                return WorkflowOutcome(status: .cancelled, stepsRun: 0, summary: "Jarvis went away.", failedStep: nil)
            }
            if looksFirst {
                if let block = await self.center.missingForTask(origin, unasked: unasked) {
                    await self.note(slot, heldBackBy: block)
                    self.refused(slot, block, before: before)
                    return WorkflowOutcome(status: .failed, stepsRun: 0, summary: block.sentence.text, failedStep: nil)
                }
                self.center.announceWorkflow(slot)
            }
            // From here on it runs, and the history has to know if Jarvis is closed meanwhile.
            // Not before the look: a workflow that was refused never ran, and the next launch
            // would tell of it as interrupted. (Not on the main thread: a file is written.)
            let (ledger, entry) = (self.center.coordinator.ledger, TaskRecord.unfinished(workflowRun: slot.runId, name: slot.name, origin: origin, at: self.wallClock()))
            await Task.detached { ledger.open(entry) }.value
            let outcome = await self.drive(run, slot: slot, untilMs: started &+ limits.maxTotalMs)
            await self.finish(slot, outcome: outcome, startedMs: started)
            return outcome
        }
        self.task = task
        return .success(task)
    }

    /// Runs workflow `id` to the end (App Intent, remote requests that wait).
    public func run(id: String, origin: TaskOrigin = .owner, unasked: UnaskedRun?) async -> Result<WorkflowOutcome, StartRefusal> {
        switch start(id: id, origin: origin, unasked: unasked) {
        case .failure(let refusal): return .failure(refusal)
        case .success(let task): return .success(await task.value)
        }
    }

    /// Stops the run: the current session, a question or a wait, then the run itself.
    public func cancel() {
        guard let task else { return }
        task.cancel()
        center.cancelSession()
        center.broker.cancelAll()
    }

    // MARK: - The loop

    /// A wait at least this long gives the phone back to the owner: the next task is one that
    /// nobody has just asked for, whatever began the workflow. (A shorter one waits for a page.)
    private static let givesThePhoneBackMs: UInt64 = 60_000

    /// `untilMs`: when the time a run may take is up. That time leaves out what a task's own
    /// time leaves out: waiting for the owner to unlock, and being suspended by iOS. The core
    /// is given a clock without it.
    private func drive(_ run: JarvisWorkflowRun, slot: TaskCenter.WorkflowSlot, untilMs: UInt64) async -> WorkflowOutcome {
        var event: WorkflowEvent = .start
        var leftOutMs: UInt64 = 0
        // Why the owner has not just touched the phone for the next task. A task that ran has
        // told them, and an answer to a question is a touch.
        var unasked = slot.unasked
        // Whether the last task was in an app that the owner is strict about.
        var answerIsPrivate = false
        while true {
            if Task.isCancelled { event = .cancel }
            let effect: WorkflowEffect
            do {
                let nowMs = clock.nowMs() &- leftOutMs
                let next = event
                effect = try library.skills.withStore { try run.step(nowMs: nowMs, event: next, skills: $0) }
            } catch {
                // A protocol error cannot happen with this loop; a poisoned run ends here.
                let message = CoreErrorMessage(error).message
                return (try? run.finish(nowMs: clock.nowMs() &- leftOutMs))
                    ?? WorkflowOutcome(status: .failed, stepsRun: 0, summary: "The workflow run failed: \(message)", failedStep: nil)
            }
            moveTo((try? run.currentStep()).flatMap { $0 }.map(Int.init))
            switch effect {
            case .finished(let outcome):
                return outcome
            case .startSession(let text, let skill, let onScreen, let fromFile):
                setActivity(.session(text))
                let tag = WorkflowRunTag(runId: slot.runId, workflowId: slot.workflowId, name: slot.name,
                                         step: progress?.current ?? 0, fromFile: fromFile, startedByVoice: slot.origin.isVoice)
                let began = clock.nowMs()
                // Not known: then the end is read, which costs one model call at most.
                let wantsAnswer = (try? run.answerNeeded()) ?? true
                let ended = await center.run(text, skill: skill, origin: .workflow(tag), wantsAnswer: wantsAnswer,
                                             unasked: unasked, onScreen: onScreen)
                switch ended {
                case .failure(let refusal):
                    markCurrent(.failed)
                    event = .sessionFinished(status: .failed, summary: refusal.description)
                case .success(let outcome):
                    if case .finished(let spec, let result) = outcome {
                        progress?.sessionIds.append(spec.id)
                        unasked = nil
                        answerIsPrivate = result.apps.contains(where: center.isStrict(about:))
                    }
                    let o = outcome.outcome
                    markCurrent(o.status == .success ? .done : .failed)
                    event = .sessionFinished(status: o.status, summary: o.summary)
                    let took = clock.nowMs() &- began
                    leftOutMs &+= took > o.durationMs ? took - o.durationMs : 0
                }
            case .askOwner(let question):
                setActivity(.asking(question))
                let (yes, suspendedMs) = await answer(to: question, untilMs: untilMs &+ leftOutMs)
                leftOutMs &+= suspendedMs
                if Task.isCancelled {
                    event = .cancel
                } else if let yes {
                    unasked = nil
                    markCurrent(.done)
                    event = .ownerAnswered(yes: yes, text: yes ? "yes" : "no")
                } else {
                    event = .notAnswered
                }
            case .notify(let text, let lockedText):
                setActivity(.notifying(text))
                progress?.notes.append(text)
                // Jarvis itself says all of it, above; a notification not what a strict app said.
                let note = answerIsPrivate ? WorkflowNote(lockedText ?? text) : WorkflowNote(text, openText: lockedText)
                try? await notifier.post(note, workflow: slot.name)
                markCurrent(.done)
                event = .notified
            case .wait(let runMs):
                let untilMs = runMs &+ leftOutMs
                setActivity(.waiting(untilMs: untilMs))
                let now = clock.nowMs()
                if untilMs > now, untilMs - now >= Self.givesThePhoneBackMs, unasked == nil { unasked = .goingOn }
                do {
                    if untilMs > now { try await pause(.milliseconds(Int64(clamping: untilMs - now))) }
                    markCurrent(.done)
                    event = .waitElapsed
                } catch {
                    event = .cancel
                }
            }
        }
    }

    /// The owner's answer to `question`; `nil` when there is none within `askLimit` or within
    /// the time the run has left (an answer after that could only end it as failed). The
    /// question then leaves the screen. The time iOS keeps Jarvis suspended meanwhile (a long
    /// call) is not the owner's: it does not count, and is returned.
    private func answer(to question: String, untilMs: UInt64) async -> (yes: Bool?, suspendedMs: UInt64) {
        let nowMs = clock.nowMs()
        let left = Duration.milliseconds(Int64(clamping: untilMs > nowMs ? untilMs - nowMs : 0))
        let limit = askLimit.map { min($0, left) } ?? left
        let broker = center.broker
        let watch = SuspensionWatch(clock: clock)
        let beat = StrictTimer("jarvis.workflow-question", every: watch.beat) { watch.check() }
        defer { beat.cancel() }
        let yes = try? await IORace<Bool>().run(kind: .answer, timeout: limit, suspendedMs: { watch.check().totalMs }) {
            try await broker.askYesNo(question)
        }
        return (yes, watch.check().totalMs)
    }

    /// The Wait step's sleep; throws when the run is cancelled.
    private func pause(_ duration: Duration) async throws {
        if let sleep {
            try await sleep(duration)
        } else {
            try await Task.sleep(for: duration)
        }
    }

    /// An automation came for nothing because of the battery: nobody was there, so Activity says it.
    /// (Of a time of the schedule the scheduler says it.) Written before anyone hears of the end, and
    /// not on the main thread.
    private func note(_ slot: TaskCenter.WorkflowSlot, heldBackBy block: ReadinessBlock) async {
        guard block.isLowBattery, slot.unasked != .schedule else { return }
        let entry = TaskRecord.heldBack(workflowRun: slot.runId, name: slot.name, summary: block.sentence.text, at: wallClock())
        await Task.detached { [ledger = center.coordinator.ledger] in ledger.add([entry]) }.value
    }

    /// The run did not begin: nothing in the history, and what there was to show before it is
    /// shown again. The outcome of the last run may still be open on the screen.
    private func refused(_ slot: TaskCenter.WorkflowSlot, _ block: ReadinessBlock, before: Progress?) {
        progress = before
        task = nil
        center.refuseWorkflow(slot, block)
        changed()
    }

    private func finish(_ slot: TaskCenter.WorkflowSlot, outcome: WorkflowOutcome, startedMs: UInt64) async {
        if var p = progress, p.runId == slot.runId {
            for i in p.states.indices where p.states[i] == .running {
                p.states[i] = outcome.status == .succeeded || outcome.status == .completedWithFailures ? .done : .failed
            }
            passSilently(&p, before: Int(outcome.stepsRun))
            if let failed = outcome.failedStep.map(Int.init), p.states.indices.contains(failed) {
                p.states[failed] = .failed
            }
            if outcome.status == .stopped, outcome.stepsRun > 0 {
                let at = Int(outcome.stepsRun) - 1
                if p.states.indices.contains(at) { p.states[at] = .stoppedHere }
            }
            p.outcome = outcome
            p.activity = .finished
            p.current = nil
            progress = p
        }
        let record = TaskRecord(
            workflowRun: slot.runId, name: slot.name, outcome: outcome, sessionIds: progress?.sessionIds ?? [],
            durationMs: Int(clamping: clock.nowMs() &- startedMs), requestedBy: slot.origin.remoteDeviceName,
            heardByVoice: slot.origin.isVoice, finishedAt: wallClock()
        )
        // Both write whole files: not on the main thread. Waited for before anyone hears of the
        // end, so whoever looks then finds the run saved.
        let library = library
        let ledger = center.coordinator.ledger
        await Task.detached {
            try? library.recordRun(id: slot.workflowId, outcome: outcome)
            ledger.close(record)
        }.value
        await center.beforeEnding?(.workflow(slot, outcome))
        task = nil
        center.endWorkflow(slot, outcome: outcome)
        changed()
    }

    // MARK: - Progress

    private func moveTo(_ index: Int?) {
        guard var p = progress else { return }
        if let index {
            passSilently(&p, before: index)
            for i in p.states.indices where i < index && p.states[i] == .running { p.states[i] = .done }
            if p.states.indices.contains(index), p.states[index] == .pending { p.states[index] = .running }
        }
        p.current = index
        progress = p
        changed()
    }

    /// The steps before `index` that the run passed without asking the shell for anything: an
    /// "only continue if" that held, or a step that failed before it began (its skill is off
    /// or gone, the wait does not fit) in a workflow that goes on after failures.
    private func passSilently(_ p: inout Progress, before index: Int) {
        for i in p.states.indices where i < index && p.states[i] == .pending {
            p.states[i] = p.workflow.steps[i].kind == .stopUnless ? .done : .failed
        }
    }

    private func markCurrent(_ state: StepState) {
        guard var p = progress, let i = p.current, p.states.indices.contains(i) else { return }
        p.states[i] = state
        progress = p
        changed()
    }

    private func setActivity(_ activity: Activity) {
        progress?.activity = activity
        changed()
    }

    private func changed() { onChange?() }
}

extension Workflow {
    /// Whether a step runs a task on the phone, which needs a runner and a model (as opposed to
    /// only asking, notifying, waiting).
    var runsTasks: Bool {
        steps.contains { step in
            switch step {
            case .runSkill, .runTask: true
            default: false
            }
        }
    }
}
