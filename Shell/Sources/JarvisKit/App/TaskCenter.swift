import Foundation
import JarvisCore

/// The workflow run a session belongs to.
public struct WorkflowRunTag: Sendable, Equatable {
    public var runId: String
    public var workflowId: String
    public var name: String
    /// 0-based index of the step that started the session.
    public var step: Int
    /// The workflow came from a file and the owner has not looked at its words (the core's
    /// `startSession` says so): the text of the step is not theirs.
    public var fromFile: Bool
    /// The microphone heard the workflow's phrase, which anybody in the room can say.
    public var startedByVoice: Bool

    public init(runId: String, workflowId: String, name: String, step: Int, fromFile: Bool = false, startedByVoice: Bool = false) {
        self.runId = runId
        self.workflowId = workflowId
        self.name = name
        self.step = step
        self.fromFile = fromFile
        self.startedByVoice = startedByVoice
    }
}

/// Who asked for a task or a workflow.
public enum TaskOrigin: Sendable, Equatable {
    /// The owner on the phone: Ask, Siri/Shortcuts, Run now, a schedule.
    case owner
    /// A paired device; `taskId` is the hub's id for the request.
    case remote(taskId: UInt64, deviceId: String, deviceName: String?)
    /// A step of a workflow run.
    case workflow(WorkflowRunTag)
    /// Heard by the microphone and started without a touch (`VoiceService`, the core's
    /// `TaskOrigin::Voice`): not the owner's words for any gate, as strict as `.remote`. A
    /// transcript the owner confirmed by touch starts as `.owner`.
    case voice

    /// The core's origin flags for `TaskSpec`: whether the text is a paired device's or the
    /// microphone's (either one makes it not the owner's words).
    public var isRemote: Bool { remoteTaskId != nil }
    public var isVoice: Bool { self == .voice }

    /// Whether such a task runs on the owner's own words (the core's
    /// `TaskOrigin::is_owner_words`): typed or confirmed by touch here, or written (or looked at,
    /// when a file brought it) as a workflow's step. Nobody can tell from a voice, or from a paired device, that it is the
    /// owner. A full match, so that a new origin has to choose.
    public var isOwnersWords: Bool {
        switch self {
        case .owner: true
        case .workflow(let tag): !tag.fromFile
        case .remote, .voice: false
        }
    }

    /// A step of a workflow whose words are still a file's (the core's `TaskOrigin::File`).
    public var isFromFile: Bool { workflow?.fromFile ?? false }

    /// Whether what the owner allowed in advance (a question switched off, a tool or a Shortcut
    /// that asks no more) speaks for such a task (SEC-15). A workflow's step is theirs in every
    /// word, and still not their request when only the microphone heard the workflow's phrase.
    public var isOwnersRequest: Bool { isOwnersWords && workflow?.startedByVoice != true }

    public var workflow: WorkflowRunTag? {
        if case .workflow(let tag) = self { return tag }
        return nil
    }

    /// The hub's task id when a paired device asked.
    public var remoteTaskId: UInt64? {
        if case .remote(let id, _, _) = self { return id }
        return nil
    }

    /// The paired device that asked.
    public var remoteDeviceId: String? {
        if case .remote(_, let id, _) = self { return id }
        return nil
    }

    public var remoteDeviceName: String? {
        if case .remote(_, _, let name) = self { return name }
        return nil
    }
}

/// The one entry every task takes, whoever asks: the owner (Ask, Siri, Run now), a workflow
/// step or a paired device. One session at a time, one workflow at a time; observers (the
/// run view, remote control) see every session's events in order on the main actor.
///
/// A session goes through `JarvisCoordinator.run` with the owner's settings, the one
/// `HumanPromptBroker` and the same `OwnerAttention`, so nothing that starts here can skip
/// a confirmation, the first-use question or the lock handling.
@MainActor
public final class TaskCenter {
    /// A session that is running.
    public struct Session: Sendable, Equatable, Identifiable {
        public let id: UUID
        public let text: String
        public let skill: SkillContext?
        public let origin: TaskOrigin
        /// Voice's id for the request this session was started for (the core's `StartTask`
        /// request id, as `VoiceService` passes it through; it reports this session's
        /// events with it); nil for every other start. Only a start with it is the voice
        /// task.
        public let voiceRequest: UInt64?
        /// Something reads the session's summary: the next step of its workflow
        /// (`JarvisWorkflowRun.answerNeeded`).
        public var wantsAnswer = false
        /// What began it when no touch did.
        public let unasked: UnaskedRun?
        /// It means the app in front as it is ("save this page"): Jarvis does not come to the
        /// front first.
        public let onScreen: Bool

        /// Whether it begins on Jarvis's own page. A run that a paired device or a workflow asked
        /// for does not mean what happens to be on the screen, unless the step says so. A typed or
        /// spoken request can ("answer this"), and a typed one begins in Jarvis anyway: one that was
        /// typed to be done next as well, whatever app the task before it left open.
        var startsOnOwnPage: Bool {
            !onScreen && (origin.workflow != nil || origin.isRemote || unasked == .next)
        }
    }

    /// The workflow run holding the slot.
    public struct WorkflowSlot: Sendable, Equatable {
        public let runId: String
        public let workflowId: String
        public let name: String
        /// Who started it (`.owner`, `.remote` or `.voice`).
        public let origin: TaskOrigin
        /// What began it when no touch did.
        public let unasked: UnaskedRun?
        /// Its schedule started it, and has another check left to try it again.
        public let hasAnotherTry: Bool
        /// Voice's id for the request it was started for, as `Session.voiceRequest`: its phrase was
        /// heard, and voice speaks for the whole run.
        public let voiceRequest: UInt64?

        public init(runId: String, workflowId: String, name: String, origin: TaskOrigin, unasked: UnaskedRun?, hasAnotherTry: Bool = false,
                    voiceRequest: UInt64? = nil) {
            self.runId = runId
            self.workflowId = workflowId
            self.name = name
            self.origin = origin
            self.unasked = unasked
            self.hasAnotherTry = hasAnotherTry
            self.voiceRequest = voiceRequest
        }

        /// Whether a start that `block` held back is tried again by itself. Then the owner is not
        /// told of it: there may be nothing to tell.
        public func isTriedAgain(after block: ReadinessBlock) -> Bool { hasAnotherTry && block.mayPass }
    }

    public enum Event: Sendable {
        case sessionStarted(Session)
        case session(Session, RunEvent)
        case sessionFinished(Session, TaskRunOutcome)
        /// Something the task needs is missing: it did not start, and nothing of it ran. No
        /// other event of this session came or comes.
        case sessionRefused(Session, ReadinessBlock)
        case workflowStarted(WorkflowSlot)
        case workflowFinished(WorkflowSlot, WorkflowOutcome)
        /// The same for a workflow.
        case workflowRefused(WorkflowSlot, ReadinessBlock)
    }

    /// Why a start was refused.
    public enum Refusal: Error, Sendable, Equatable, CustomStringConvertible {
        case emptyTask
        /// More characters than the model is shown of a task.
        case taskTooLong(Int, limit: Int)
        case busy
        case workflowRunning(String)
        /// The owner's rules cannot be used yet (unreadable before the first unlock, or
        /// damaged and not yet reviewed); the text says why in plain words.
        case settingsUnavailable(String)
        /// No model can run a task (none is installed, Apple's is switched off); the text
        /// says what to do.
        case modelUnavailable(String)
        /// The words are a workflow's phrase, and the workflow cannot run; the text says why.
        case workflowUnavailable(String)

        public var description: String {
            switch self {
            case .emptyTask: "There is nothing to do."
            case .taskTooLong(let characters, let limit):
                "That is too long for one task: \(characters) characters, and Jarvis reads at most \(limit). Ask for less at once."
            case .busy: "Jarvis is already running a task."
            case .workflowRunning(let name): "The workflow \u{201C}\(name)\u{201D} is running."
            case .settingsUnavailable(let why), .modelUnavailable(let why), .workflowUnavailable(let why): why
            }
        }

        /// Something else runs; nothing is missing.
        var isBusy: Bool {
            switch self {
            case .busy, .workflowRunning: true
            case .emptyTask, .taskTooLong, .settingsUnavailable, .modelUnavailable, .workflowUnavailable: false
            }
        }
    }

    public let coordinator: JarvisCoordinator
    public let broker: HumanPromptBroker
    private let attention: any OwnerAttention
    private let settings: @MainActor () -> JarvisSettings
    private let settingsProblem: @MainActor () -> String?
    private let modelProblem: @MainActor () -> String?
    private let missing: (@MainActor (TaskOrigin, UnaskedRun?) async -> ReadinessBlock?)?

    public private(set) var session: Session? { didSet { isStopping = isStopping && isBusy } }
    public private(set) var workflow: WorkflowSlot? { didSet { isStopping = isStopping && isBusy } }
    /// Somebody stopped what runs, and it has not ended yet.
    public private(set) var isStopping = false
    /// Somebody stopped what ran last, perhaps when its result was there already: then it ended as
    /// it would have without that.
    private(set) var wasStopped = false
    private var sessionTask: Task<TaskRunOutcome, Never>?
    /// The last session and the last workflow run the observers were told of.
    private var announcedSession: UUID?
    private var announcedWorkflow: String?
    /// Waited for by every run before the first thing that can bring another app to the front
    /// (`BackgroundRunning` sets it).
    var beforeLeaving: (@MainActor @Sendable () async -> Void)?
    /// Asked by every run that no touch began, and by every run that goes on after the owner had
    /// the phone, right before it looks at the screen: tells the owner and returns when they had
    /// the time to stop it (`Entrance.tellFirst`). `nil`: nobody is told, and nothing waits.
    var tellFirst: (@MainActor @Sendable (UnaskedRun) async -> Told)?
    /// Called right before a run opens Jarvis's own app (`Entrance.opensItself`).
    var opensItself: (@MainActor @Sendable () async -> Void)?

    /// A run that is over, before anybody has been told.
    enum Ending: Sendable {
        /// A task that is not a workflow's.
        case task(Session, TaskRunOutcome)
        case workflow(WorkflowSlot, WorkflowOutcome)
    }

    /// Waited for before the end of a run is announced, while it still counts as running
    /// (`BackgroundRunning` sets it): Jarvis's own page can come to the front with the result.
    var beforeEnding: (@MainActor @Sendable (Ending) async -> Void)?
    private var observers: [UUID: @MainActor (Event) -> Void] = [:]
    private var observerOrder: [UUID] = []

    /// `settingsProblem` says why the owner's rules cannot be used (`SettingsGate.refusal`);
    /// while it returns a text, every session and workflow start is refused with it, so no
    /// task runs under defaults because the rules could not be read.
    ///
    /// `modelProblem` says why no model can run a task (`PhoneModels.refusal`); while it
    /// returns a text, every session and every workflow with a task in it is refused with it,
    /// before anything happens.
    ///
    /// `missing` looks at everything a task needs (`ReadinessList.block(for: .task)`), the model
    /// included, and says what is missing. It is asked at every start, whoever asked for the
    /// task and whatever began it, before anything of it runs or shows; what was true a minute
    /// ago does not count.
    /// With it `modelProblem` refuses no start (the owner would hear of the model alone, and
    /// without a button); schedules still wait for it (`modelRefusal`). `nil`: nothing is looked at.
    public init(coordinator: JarvisCoordinator, broker: HumanPromptBroker, attention: any OwnerAttention = NoOwnerAttention(),
                settings: @escaping @MainActor () -> JarvisSettings,
                settingsProblem: @escaping @MainActor () -> String? = { nil },
                modelProblem: @escaping @MainActor () -> String? = { nil },
                missing: (@MainActor (TaskOrigin, UnaskedRun?) async -> ReadinessBlock?)? = nil) {
        self.coordinator = coordinator
        self.broker = broker
        self.attention = attention
        self.settings = settings
        self.settingsProblem = settingsProblem
        self.modelProblem = modelProblem
        self.missing = missing
        // What an earlier launch did not live to finish goes into the history, before anything
        // new can start. Nothing of it is started again.
        coordinator.ledger.recover()
    }

    public var isBusy: Bool { session != nil || workflow != nil }

    /// Whether the owner set `app` to "Step by step" or "Denied" themselves: what a task says about
    /// it then stays in Jarvis.
    func isStrict(about app: String) -> Bool {
        switch settings().trust(for: app) {
        case .stepByStep, .denied: true
        case .trusted, .guarded, nil: false
        }
    }

    /// Who asked for what runs now. `nil` while nothing does, and while Jarvis still looks
    /// whether something a start needs is missing: that start holds the slot, but no observer
    /// was told of it, and it may come to nothing.
    public var runningOrigin: TaskOrigin? {
        if let workflow { return announcedWorkflow == workflow.runId ? workflow.origin : nil }
        if let session { return announcedSession == session.id ? session.origin : nil }
        return nil
    }

    /// Registers `handler` for every event, in registration order. Returns a token for
    /// `stopObserving`.
    @discardableResult
    public func observe(_ handler: @escaping @MainActor (Event) -> Void) -> UUID {
        let id = UUID()
        observers[id] = handler
        observerOrder.append(id)
        return id
    }

    public func stopObserving(_ id: UUID) {
        observers[id] = nil
        observerOrder.removeAll { $0 == id }
    }

    private func emit(_ event: Event) {
        for id in observerOrder {
            observers[id]?(event)
        }
    }

    // MARK: - Sessions

    /// Starts `text` (under `skill`) for `origin`. Refused while the owner's rules cannot be
    /// used, while a session runs, while a workflow runs unless the session is one of its
    /// steps, and while no model can run it. The returned task ends after
    /// `.sessionFinished` went to every observer. `voiceRequest`: voice's id for its request
    /// when voice asks (kept on the session). `unasked`: what began it when no touch on this
    /// phone did. It has no default: whoever forgets it would start a run as the owner's own tap.
    /// `onScreen`: it means the app in front (`Session.onScreen`). `wantsAnswer`: see `Session`.
    ///
    /// When something the task needs is missing, the observers get `.sessionRefused` in place of
    /// every other event, and the returned task ends with `.notStarted` and the sentence that
    /// says what it is. The session holds its slot while Jarvis looks (a second start is
    /// refused as busy).
    public func start(_ text: String, skill: SkillContext? = nil, origin: TaskOrigin = .owner,
                      voiceRequest: UInt64? = nil, wantsAnswer: Bool = false, unasked: UnaskedRun?, onScreen: Bool = false)
        -> Result<Task<TaskRunOutcome, Never>, Refusal> {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if let refusal = Self.refusal(ofWords: trimmed) { return .failure(refusal) }
        if let why = settingsProblem() { return .failure(.settingsUnavailable(why)) }
        guard session == nil else { return .failure(.busy) }
        if let workflow, origin.workflow?.runId != workflow.runId {
            return .failure(.workflowRunning(workflow.name))
        }
        if missing == nil, let why = modelProblem() { return .failure(.modelUnavailable(why)) }
        let current = Session(id: UUID(), text: trimmed, skill: skill, origin: origin, voiceRequest: voiceRequest,
                              wantsAnswer: wantsAnswer, unasked: unasked, onScreen: onScreen)
        session = current
        if workflow == nil { wasStopped = false }
        let task: Task<TaskRunOutcome, Never>
        if let missing {
            task = Task { @MainActor [weak self] () -> TaskRunOutcome in
                if let block = await missing(origin, unasked) {
                    self?.sessionRefused(current, block)
                    return .notStarted(block.sentence.text)
                }
                guard let run = self?.begin(current) else { return .notStarted("Jarvis went away.") }
                // Stop pressed while Jarvis looked reaches the run like a stop at any other time.
                return await withTaskCancellationHandler { await run.value } onCancel: { run.cancel() }
            }
        } else {
            task = begin(current)
        }
        sessionTask = task
        return .success(task)
    }

    /// Why these words are no task. One rule for whoever asks, the one a paired device's text has:
    /// something visible, and not more than the model gets to read (the rest was cut off without a
    /// word).
    static func refusal(ofWords words: String) -> Refusal? {
        switch try? remoteTaskProblem(text: words) {
        case .empty?: .emptyTask
        case .tooLong(let characters, let limit)?: .taskTooLong(Int(clamping: characters), limit: Int(clamping: limit))
        case nil: nil
        }
    }

    /// Announces `current` and runs it to its end.
    private func begin(_ current: Session) -> Task<TaskRunOutcome, Never> {
        announcedSession = current.id
        emit(.sessionStarted(current))

        // Events arrive on the driver's executor; a stream keeps their order on the way to
        // the main actor (separate Tasks per event would not).
        let (events, sink) = AsyncStream.makeStream(of: RunEvent.self)
        let consumer = Task { @MainActor [weak self] in
            for await event in events {
                self?.emit(.session(current, event))
            }
        }
        let coordinator = coordinator
        let broker = broker
        let attention = attention
        let settings = settings()
        let beforeLeaving = beforeLeaving
        let entrance = Entrance(unasked: current.unasked, startsOnOwnPage: current.startsOnOwnPage, meansFrontApp: current.onScreen,
                                tellFirst: tellFirst, opensItself: opensItself)
        return Task { @MainActor [weak self] () -> TaskRunOutcome in
            let outcome = await coordinator.run(task: current.text, settings: settings, skill: current.skill, origin: current.origin,
                                                wantsAnswer: current.wantsAnswer, human: broker, attention: attention,
                                                beforeLeaving: beforeLeaving, entrance: entrance) { _ = sink.yield($0) }
            sink.finish()
            await consumer.value
            if current.origin.workflow == nil { await self?.beforeEnding?(.task(current, outcome)) }
            self?.sessionEnded(current, outcome)
            return outcome
        }
    }

    /// Runs a session to the end (a workflow step). Cancelling the calling task stops the
    /// session.
    public func run(_ text: String, skill: SkillContext?, origin: TaskOrigin, wantsAnswer: Bool = false, unasked: UnaskedRun?,
                    onScreen: Bool = false) async -> Result<TaskRunOutcome, Refusal> {
        switch start(text, skill: skill, origin: origin, wantsAnswer: wantsAnswer, unasked: unasked, onScreen: onScreen) {
        case .failure(let refusal):
            return .failure(refusal)
        case .success(let task):
            let outcome = await withTaskCancellationHandler {
                await task.value
            } onCancel: {
                task.cancel()
            }
            return .success(outcome)
        }
    }

    private func sessionEnded(_ ended: Session, _ outcome: TaskRunOutcome) {
        guard session?.id == ended.id else { return }
        session = nil
        sessionTask = nil
        broker.cancelAll()
        emit(.sessionFinished(ended, outcome))
    }

    private func sessionRefused(_ refused: Session, _ block: ReadinessBlock) {
        guard session?.id == refused.id else { return }
        session = nil
        sessionTask = nil
        emit(.sessionRefused(refused, block))
    }

    /// Stops the running session (the driver delivers Cancel to the core at once).
    public func cancelSession() {
        isStopping = isBusy
        if isBusy { wasStopped = true }
        sessionTask?.cancel()
        broker.cancelAll()
    }

    // MARK: - Workflows

    /// Why no workflow can start now (one runs, a task runs, the owner's rules cannot be
    /// used); `nil` when one can.
    public var workflowRefusal: Refusal? {
        if let why = settingsProblem() { return .settingsUnavailable(why) }
        if let workflow { return .workflowRunning(workflow.name) }
        return session == nil ? nil : .busy
    }

    /// Why no task can start now for want of a model; `nil` when one can.
    public var modelRefusal: Refusal? { modelProblem().map(Refusal.modelUnavailable) }

    /// Takes the workflow slot (refused while anything runs, while the owner's rules cannot
    /// be used, and, when the workflow `needsModel` for one of its steps, while no model can
    /// run a task: it would stop halfway). With `announced` false the observers hear of it only
    /// from `announceWorkflow` or `refuseWorkflow`: the runner first looks whether something is
    /// missing, the model included.
    public func beginWorkflow(_ slot: WorkflowSlot, needsModel: Bool = false, announced: Bool = true) -> Refusal? {
        if let refusal = workflowRefusal { return refusal }
        if needsModel, missing == nil, let refusal = modelRefusal { return refusal }
        workflow = slot
        wasStopped = false
        if announced { announceWorkflow(slot) }
        return nil
    }

    /// Whether starts look for what is missing at all.
    var looksForMissing: Bool { missing != nil }

    /// What a task for `origin` lacks now.
    func missingForTask(_ origin: TaskOrigin, unasked: UnaskedRun?) async -> ReadinessBlock? {
        await missing?(origin, unasked)
    }

    func announceWorkflow(_ slot: WorkflowSlot) {
        guard workflow?.runId == slot.runId else { return }
        announcedWorkflow = slot.runId
        emit(.workflowStarted(slot))
    }

    /// Gives the slot back: something the workflow's tasks need is missing.
    func refuseWorkflow(_ slot: WorkflowSlot, _ block: ReadinessBlock) {
        guard workflow?.runId == slot.runId else { return }
        workflow = nil
        emit(.workflowRefused(slot, block))
    }

    /// Gives the slot back and reports the outcome.
    public func endWorkflow(_ slot: WorkflowSlot, outcome: WorkflowOutcome) {
        guard workflow?.runId == slot.runId else { return }
        workflow = nil
        emit(.workflowFinished(slot, outcome))
    }
}

extension TaskRunOutcome {
    /// The core's outcome; a run that could not start reads as Failed with the reason, and one that
    /// was stopped before it began as stopped, like one that was stopped a moment later.
    public var outcome: Outcome {
        switch self {
        case .finished(_, let result): result.outcome
        case .notStarted(let why): Outcome(status: .failed, summary: why, steps: 0, durationMs: 0)
        case .stoppedBeforeStart: Outcome(status: .cancelled, summary: "Stopped before it began.", steps: 0, durationMs: 0)
        }
    }

    /// The last event of a run that never began: nothing else tells the run view of its end.
    /// `nil` when the run itself has reported it.
    public var endOfNoRun: RunEvent? {
        if case .finished = self { return nil }
        let outcome = outcome
        return .update(.finished(RunResult(
            outcome: outcome, endReason: outcome.status == .cancelled ? .cancelled : .sessionFinished,
            memory: .unavailable(outcome.summary), effectCount: 0, modelCalls: 0
        )))
    }
}
