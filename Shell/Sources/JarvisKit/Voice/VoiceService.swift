import Foundation
import JarvisCore

/// Voice on the phone: the core's `JarvisVoice` plus the IO it needs (`VoicePorts`).
///
/// - **The core decides, this carries out.** Every port event, owner action and task event
///   becomes a `VoiceEvent` in one FIFO inbox; each is stepped through the core with the
///   clock's `now`, and its effects are carried out in order (awaiting each port call)
///   before the next event is stepped. Nothing here reads a transcript.
/// - **One entry for tasks.** `StartTask` goes through `startTask` (the app passes the same
///   entry the Ask screen uses, where a phrase starts its workflow or its skill; the default is
///   `TaskCenter.start`) with the origin the core
///   chose: `.voice` without a touch, `.owner` for a transcript confirmed by touch. `StopTask`
///   goes through `stopTask` (the app's Stop path; the default is
///   `TaskCenter.cancelSession`).
/// - **No spoken approval.** Nothing here answers a question: approvals stay with the
///   `HumanPromptBroker` and the owner's touch. While a question is pending, a transcript can
///   only stop the task (the core's decision) or is ignored.
/// - **Stale results are dropped.** Each recognition and each arming of the wake word has an
///   id; events of an earlier one are ignored.
/// - **One microphone.** The lock, the scene and the end of the audio session reach its hardware
///   from here, the lock without waiting for the core. Whether it stays on between two listens is
///   the core's word (`VoiceStatus.keepsMicrophone`).
/// - **Remote control.** Nothing voice-related goes to a paired device: a voice-started task
///   reaches remote control like any task started on the phone (through `TaskCenter`), and
///   this service talks to no hub.
@MainActor
public final class VoiceService {
    /// The transcript row on the phone.
    public struct Transcript: Sendable, Equatable {
        public var text: String
        /// It is the request, not a partial.
        public var isFinal: Bool
        /// It waits for the owner's touch on Start.
        public var needsConfirm: Bool
        /// The last partial taken at the endpoint timeout.
        public var endpointed: Bool

        public init(text: String, isFinal: Bool, needsConfirm: Bool, endpointed: Bool) {
            self.text = text
            self.isFinal = isFinal
            self.needsConfirm = needsConfirm
            self.endpointed = endpointed
        }
    }

    /// Starts a task (`text`, `origin`, and the id of voice's request, which the session must
    /// carry: `TaskCenter.start(_:skill:origin:voiceRequest:)`); returns the refusal when it
    /// did not start. The id stands for the core's request id (passed through as a token
    /// that is never reused, even after `stop()` replaces the core).
    public typealias StartTask = @MainActor (String, TaskOrigin, UInt64) -> TaskCenter.Refusal?
    /// Stops the running task.
    public typealias StopTask = @MainActor () -> Void

    /// What the core says about the exchange.
    public private(set) var status: VoiceStatus
    /// The transcript row, if one is shown.
    public private(set) var transcript: Transcript?
    /// What stands between the owner and a spoken task (nil until `start()` has read it). Read
    /// again when Jarvis comes to the front, when the settings change and after a failure.
    public private(set) var readiness: VoiceReadiness?
    /// On-device recognition can run here (else nothing listens for the wake word).
    public var isAvailable: Bool { readiness == .ready || readiness == .notAsked }
    /// Why voice does not work now, for the owner: the core failed, the owner wants "Hey
    /// Jarvis" and the phone does not allow it, the audio session was refused, or what
    /// listens fails again and again.
    public var lastError: String? {
        coreError ?? (settings.wakeWord ? unavailability : nil) ?? sessionError ?? listeningError
    }
    private var coreError: String?
    /// Until the session starts again, or the owner comes back.
    private var sessionError: String?
    /// Until the core says that listening works.
    private var listeningError: String?
    private var unavailability: String? {
        guard let readiness, !isAvailable else { return nil }
        return VoiceCheck.state(readiness).sentence.text
    }
    /// What `sessionError` is about, in the words of `ListeningState`.
    private var sessionProblem: ListeningState.Reason?
    /// Why what listened last failed, until something is heard again.
    private var lastFailure: String?
    /// Whether "Hey Jarvis" is heard now, and why not.
    public private(set) var listeningState = ListeningState.notListening(.notYet, again: true)
    /// "Try it": what came of it, until the owner leaves it.
    public private(set) var trial: WakeWordTrial?
    /// The owner has touched "Try it", and has not left it since.
    private var tries = false
    /// It can be tried now.
    public var canTry: Bool { running && status.canTry }
    /// The phone test keeps the wake word off (in `settings`), not the owner.
    public var isPhoneTestRunning = false
    /// The settings the owner chose.
    public private(set) var settings: VoiceSettings
    /// The lines said, in order (the last 50), with their kind.
    public private(set) var spoken: [(text: String, kind: VoiceUtteranceKind)] = []
    /// Final transcripts that reached the core while it said a question was pending (the
    /// UI test's evidence that a spoken "yes" arrived and changed nothing).
    public private(set) var heardWhileQuestionPending = 0
    /// Called after every change.
    public var onChange: (@MainActor () -> Void)?
    /// Where the owner is told, once, that "Hey Jarvis" is not heard behind other apps any more.
    /// `nil`: nobody is told.
    public var notices: OwnerNotices? {
        didSet { notice = notices.map(ListeningNotice.init) }
    }
    private var notice: ListeningNotice?

    private let ports: VoicePorts
    private let center: TaskCenter
    private let clock: any MonotonicClock
    private let tickInterval: Duration?
    private let startTask: StartTask
    private let stopTask: StopTask
    private var core: JarvisVoice
    private var poisoned = false

    private var inbox: [VoiceEvent] = []
    private var working = false
    /// The tasks reading the ports' streams. Made on the first `start()` and kept for the
    /// service's life: every port hands out one stream for its lifetime, and cancelling a
    /// task that iterates an `AsyncStream` finishes that stream for good, so a consumer
    /// cancelled by `stop()` could never be made again. While stopped, what they read is
    /// dropped (`send` steps nothing), and the ids of recognitions and armings are never
    /// reused, so an old core's results are ignored after a restart.
    private var consumers: [Task<Void, Never>] = []
    private var ticker: Task<Void, Never>?
    private var observer: UUID?
    private var running = false
    /// `start()` is waiting for the previous `stop()`'s cleanup.
    private var starting = false
    /// `stop()`'s cleanup (stop the ports, stop speaking, deactivate the audio session):
    /// the next `start()` awaits it before anything is armed, so the deactivation cannot
    /// land after the new core activated the session.
    private var cleanup: Task<Void, Never>?
    /// The step that is being carried out, or the last one.
    private var draining: Task<Void, Never>?

    private var recognitionId: UInt64 = 0
    private var recognizing = false
    private var armId: UInt64 = 0
    private var armed = false
    /// What the active audio session was last activated for (nil: not active).
    private var audioUse: VoiceAudioUse?
    /// Bumped by `stop()` (which replaces the core): effects of a step from before it are not
    /// carried out, and request ids of the old core are not passed to the new one.
    private var generation: UInt64 = 0
    /// What a session's `voiceRequest` stands for: the core (by generation) and its request
    /// id. Tokens are never reused in a service's lifetime, unlike request ids across cores.
    private var tokens: [UInt64: (generation: UInt64, request: UInt64)] = [:]
    private var nextToken: UInt64 = 1
    /// A question of the workflow that voice started is on the phone.
    private var workflowAsks = false
    /// The phone's lock and Jarvis's scene, as last reported (kept while stopped, told to
    /// the core on every `start()`).
    private var locked = false
    private var scene: VoiceScene = .active
    /// The phone was locked since Jarvis was last in front.
    private var wasLocked = false

    /// `tickInterval` nil: no timer (tests call `tick()`).
    public init(ports: VoicePorts, center: TaskCenter, settings: VoiceSettings? = nil,
                clock: (any MonotonicClock)? = nil, tickInterval: Duration? = .milliseconds(200),
                startTask: StartTask? = nil, stopTask: StopTask? = nil) {
        let settings = settings ?? defaultVoiceSettings()
        self.ports = ports
        self.center = center
        self.settings = settings
        self.clock = clock ?? SystemMonotonicClock()
        self.tickInterval = tickInterval
        self.startTask = startTask ?? { [center] text, origin, request in
            switch center.start(text, origin: origin, voiceRequest: request, unasked: origin.unasked) {
            case .success: nil
            case .failure(let refusal): refusal
            }
        }
        self.stopTask = stopTask ?? { [center] in center.cancelSession() }
        // Voice stays off until `start()` has learned that recognition is available.
        var off = settings
        off.wakeWord = false
        core = JarvisVoice(settings: off)
        status = Self.nothing
    }

    /// The state of a core that has not begun.
    private static let nothing = VoiceStatus(
        phase: .idle, wakeArmed: false, recognizing: false, speaking: false, otherTaskRunning: false,
        interrupted: false, keepsMicrophone: false, needsOwner: false, triesAgain: false, canTry: false, trying: false
    )

    /// Nothing is waiting to be stepped or carried out (tests wait for it).
    public var isSettled: Bool { !working && inbox.isEmpty }

    /// Push to talk can be offered: this phone recognises speech by itself. Where the owner has
    /// not allowed it, the button says so when it is touched.
    public var canPushToTalk: Bool { !poisoned && readiness != nil && readiness != .notOnThisPhone }

    // MARK: - Lifecycle

    /// Starts listening to the ports and the task center, learns whether recognition is
    /// available, and hands the core the owner's settings (arming the wake word when it is
    /// on).
    public func start() async {
        guard !running, !starting else { return }
        if let cleanup {
            // The previous `stop()`'s port calls finish first (M4). A `stop()` meanwhile
            // cancels this start (`starting` is cleared).
            starting = true
            let generation = self.generation
            await cleanup.value
            guard starting, generation == self.generation else { return }
            starting = false
            self.cleanup = nil
        }
        running = true
        if consumers.isEmpty {
            consume(ports.recognizer.events()) { $0.recognized($1) }
            consume(ports.wakeWord.events()) { $0.wake($1) }
            consume(ports.synthesizer.events()) { service, id in service.send(.speechFinished(utteranceId: id)) }
            consume(ports.audio.events()) { $0.audio($1) }
            if let microphone = ports.microphone { consume(microphone.events()) { $0.microphone($1) } }
        }
        observer = center.observe { [weak self] event in self?.taskEvent(event) }
        // The core starts unlocked and active: tell it what the app reported (before
        // anything can be armed).
        send(.lockChanged(locked: locked))
        send(.sceneChanged(scene: scene))
        if center.session != nil || center.workflow != nil {
            // A task that runs already is one started elsewhere (this core issued no
            // request yet).
            send(.task(event: .started))
        }
        let generation = self.generation
        let ready = await ports.recognizer.readiness()
        // A `stop()` meanwhile; when a `start()` followed it, that one goes on instead of this.
        guard running, generation == self.generation else { return }
        readiness = ready
        send(.settingsChanged(settings: effective(settings)))
        if let tickInterval {
            ticker = Task { @MainActor [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: tickInterval)
                    if Task.isCancelled { return }
                    self?.tick()
                }
            }
        }
        changed()
    }

    /// Stops everything: nothing listens or speaks afterwards, no event is stepped and no
    /// port is driven until `start()`. The core starts over (a fresh `JarvisVoice` that
    /// knows nothing is armed, listening or speaking), so a later `start()` arms the wake
    /// word again; a task still running then is "started elsewhere" to it (its sessions'
    /// tokens belong to the old core and are reported without a request id).
    public func stop() {
        if starting {
            // A `start()` waiting for the previous cleanup: it does not go on.
            starting = false
            generation &+= 1
            return
        }
        guard running else { return }
        running = false
        generation &+= 1
        inbox.removeAll()
        ticker?.cancel()
        ticker = nil
        // The consumers are kept (see `consumers`).
        if let observer { center.stopObserving(observer) }
        observer = nil
        if !poisoned {
            var off = settings
            off.wakeWord = false
            core = JarvisVoice(settings: off)
        }
        status = Self.nothing
        let ports = ports
        let (recognition, arming, wasRecognizing, wasArmed) = (recognitionId, armId, recognizing, armed)
        recognizing = false
        armed = false
        audioUse = nil
        (sessionError, sessionProblem) = (nil, nil)
        (listeningError, lastFailure) = (nil, nil)
        (trial, tries) = (nil, false)
        // Tracked, after any earlier cleanup: `start()` awaits it.
        let previous = cleanup
        cleanup = Task {
            await previous?.value
            await Self.allOff(ports, recognition: wasRecognizing ? recognition : nil, arming: wasArmed ? arming : nil)
        }
        transcript = nil
        changed()
    }

    /// Nothing listens, nothing is said, and the audio session is given up.
    private static func allOff(_ ports: VoicePorts, recognition: UInt64?, arming: UInt64?) async {
        if let recognition { await ports.recognizer.stop(id: recognition) }
        if let arming { await ports.wakeWord.disarm(id: arming) }
        await ports.synthesizer.stopSpeaking()
        await giveUpAudio(ports)
    }

    /// Whether `stop()` came in the middle of a step. Its clean-up can have been quicker than
    /// what was being carried out, so everything is switched off once more; the events of a
    /// later `start()` wait until that is done.
    private func stopped(since generation: UInt64) async -> Bool {
        guard generation != self.generation else { return false }
        await Self.allOff(ports, recognition: recognitionId, arming: armId)
        return true
    }

    /// Waits until `stop()`'s port calls are done, and the step it came in the middle of (tests).
    public func waitForCleanup() async {
        await cleanup?.value
        await draining?.value
    }

    private func consume<Element: Sendable>(_ stream: AsyncStream<Element>,
                                            _ handle: @escaping @MainActor (VoiceService, Element) -> Void) {
        consumers.append(Task { @MainActor [weak self] in
            for await element in stream {
                guard let self else { return }
                handle(self, element)
            }
        })
    }

    // MARK: - The owner

    /// The mic button: pressed starts listening, released ends the request.
    public func pushToTalk(pressed: Bool) {
        guard canPushToTalk || !pressed else { return }
        send(.pushToTalk(pressed: pressed))
    }

    /// Start on the transcript row, with the text as it stands (possibly edited).
    public func confirmTranscript(_ text: String) {
        send(.transcriptConfirmed(text: text))
    }

    /// The transcript row dismissed.
    public func discardTranscript() {
        send(.transcriptDiscarded)
    }

    /// "Try it" in Control: until it is over "Hey Jarvis" is only reported, and nothing starts.
    /// `false`: the owner has seen enough, or left the page.
    public func tryWakeWord(_ on: Bool) {
        tries = on
        if !on { trial = nil }
        send(.tryWakeWord(on: on))
        changed()
    }

    private func followTrial() {
        guard tries else { return }
        if !status.trying {
            trial?.isOn = false
        } else if trial?.isOn != true {
            trial = WakeWordTrial()
        }
    }

    /// The owner changed the voice settings.
    public func setSettings(_ settings: VoiceSettings) {
        self.settings = settings
        send(.settingsChanged(settings: effective(settings)))
        lookAgain()
        changed()
    }

    /// The phone locked or unlocked. Kept while the service is stopped and told to the core
    /// on `start()` (the app reports the lock state at launch, before starting).
    public func setLocked(_ locked: Bool) {
        self.locked = locked
        wasLocked = wasLocked || locked
        // At once: the core hears of it after what it is just doing.
        ports.microphone?.setLocked(locked)
        send(.lockChanged(locked: locked))
    }

    /// Jarvis came to the front or left it: `true` is `.active`, `false` `.background`.
    /// Kept while the service is stopped, like the lock.
    public func setForeground(_ active: Bool) {
        setScene(active ? .active : .background)
    }

    /// Jarvis's scene, from the app's scene phase: `.active`; `.inactive` while covered (a
    /// permission alert, Control Centre, Notification Centre, the App Switcher: the
    /// microphone stays on and the stop words work, but a hands-free request starts nothing
    /// and gets no reply, and no answer is read); `.background`. Kept while the service is
    /// stopped, like the lock.
    public func setScene(_ scene: VoiceScene) {
        self.scene = scene
        let isBehind = scene == .background
        if !isBehind { wasLocked = locked }
        ports.microphone?.setBehindAnotherApp(isBehind)
        ports.wakeWord.setBehindAnotherApp(isBehind)
        send(.sceneChanged(scene: scene))
        guard scene == .active, running else { return }
        // The core tries anew what the audio session was refused for.
        (sessionError, sessionProblem) = (nil, nil)
        lookAgain()
    }

    /// The scene last reported.
    public var currentScene: VoiceScene { scene }

    /// Time passed (the timer calls it; tests call it after moving their clock).
    public func tick() {
        followWorkflowQuestion()
        send(.tick)
    }

    /// The owner may have allowed or refused something in Settings, and the language's model may
    /// have come or gone.
    private func lookAgain() {
        guard running else { return }
        let generation = self.generation
        Task { @MainActor [weak self] in
            guard let ready = await self?.ports.recognizer.readiness(), let self,
                  self.running, generation == self.generation, ready != self.readiness else { return }
            let listened = self.isAvailable
            self.readiness = ready
            if self.isAvailable != listened { self.send(.settingsChanged(settings: self.effective(self.settings))) }
            self.changed()
        }
    }

    private func effective(_ settings: VoiceSettings) -> VoiceSettings {
        var s = settings
        if !isAvailable { s.wakeWord = false }
        return s
    }

    // MARK: - Port events

    private func recognized(_ event: SpeechRecognitionEvent) {
        switch event {
        case .partial(let id, let text):
            guard recognizing, id == recognitionId else { return }
            send(.partialTranscript(text: text))
        case .final(let id, let text):
            guard recognizing, id == recognitionId else { return }
            recognizing = false
            sendFinal(text)
        case .failed(let id, let reason):
            guard recognizing, id == recognitionId else { return }
            recognizing = false
            lastFailure = reason
            send(.recognizerFailed(reason: reason))
            lookAgain()
        }
    }

    private func wake(_ event: WakeWordEvent) {
        switch event {
        case .detected(let id, let sure):
            guard armed, id == armId else { return }
            send(.wakeDetected(sure: sure))
        case .partial(let id, let text):
            guard armed, id == armId else { return }
            send(.partialTranscript(text: text))
        case .final(let id, let text):
            guard armed, id == armId else { return }
            sendFinal(text)
        case .failed(let id, let reason):
            guard armed, id == armId else { return }
            armed = false
            lastFailure = reason
            send(.recognizerFailed(reason: reason))
            lookAgain()
        }
    }

    private func sendFinal(_ text: String) {
        if case .taskRunning(questionPending: true) = status.phase { heardWhileQuestionPending += 1 }
        send(.finalTranscript(text: text))
    }

    private func audio(_ event: AudioSessionEvent) {
        switch event {
        case .interruptionBegan:
            audioUse = nil
            // iOS has stopped the hardware; it is not started again before the core asks for it.
            ports.microphone?.close()
            send(.audioInterrupted(began: true, shouldResume: false))
        case .interruptionEnded(let shouldResume): send(.audioInterrupted(began: false, shouldResume: shouldResume))
        case .routeChanged: send(.routeChanged)
        }
    }

    private func microphone(_ event: MicrophoneEvent) {
        switch event {
        case .lost: send(.microphoneLost)
        }
    }

    /// Voice needs the audio session no longer: the hardware stops first.
    private static func giveUpAudio(_ ports: VoicePorts) async {
        if let microphone = ports.microphone {
            microphone.close()
            await microphone.settle()
        }
        await ports.audio.deactivate()
    }

    // MARK: - Task events

    private func taskEvent(_ event: TaskCenter.Event) {
        // A workflow is one task to voice: its start and its end bracket the steps. (Its questions:
        // `followWorkflowQuestion`.)
        switch event {
        case .sessionStarted(let session):
            guard session.origin.workflow == nil else { return }
            report(session.voiceRequest, .started)
        case .session(let session, .update(let update)):
            guard session.origin.workflow == nil else { return }
            switch update {
            case .confirmationPending, .questionPending:
                report(session.voiceRequest, .waitingForApproval)
            case .effectCompleted(.confirm, _), .effectCompleted(.askUser, _):
                report(session.voiceRequest, .approvalAnswered)
            default:
                break
            }
        case .session:
            break
        case .sessionFinished(let session, let outcome):
            guard session.origin.workflow == nil else { return }
            report(session.voiceRequest, Self.taskEnd(outcome.outcome))
        case .sessionRefused(let session, _):
            // Only voice's own request waits for this answer; it was never said to have
            // started. What is missing stands on the phone, and that is what is said.
            if let request = session.voiceRequest { report(request, .notReady) }
        case .workflowRefused(let slot, _):
            if let request = slot.voiceRequest { report(request, .notReady) }
        case .workflowStarted(let slot):
            report(slot.voiceRequest, .started)
        case .workflowFinished(let slot, let outcome):
            switch outcome.status {
            case .succeeded: report(slot.voiceRequest, .finishedOk(answer: nil))
            case .completedWithFailures: report(slot.voiceRequest, .finishedInPart)
            case .stopped, .cancelled: report(slot.voiceRequest, .stopped)
            case .failed, .blocked, .interrupted: report(slot.voiceRequest, .failed)
            }
        }
    }

    /// A workflow that voice started waits for the owner's touch: a question of one of its steps,
    /// or an "Ask you" step, which belongs to no task and is found only by looking.
    private func followWorkflowQuestion() {
        let request = center.workflow?.voiceRequest
        let asks = request != nil && center.broker.pending != nil
        guard asks != workflowAsks else { return }
        workflowAsks = asks
        if let request { report(request, asks ? .waitingForApproval : .approvalAnswered) }
    }

    /// An event of what runs, with the core's id when it was started for a request of voice's
    /// (only then can the core take it for the voice task).
    private func report(_ request: UInt64?, _ event: VoiceTaskEvent) {
        let token = request.flatMap { tokens[$0] }
        switch event {
        case .finishedOk, .finishedInPart, .failed, .stopped, .startRefused, .notReady:
            if let request { tokens[request] = nil }
        default:
            break
        }
        if let token, token.generation == generation {
            send(.requestTask(request: token.request, event: event))
        } else {
            send(.task(event: event))
        }
    }

    /// The core's outcome as a voice task event; the summary is the answer.
    static func taskEnd(_ outcome: Outcome) -> VoiceTaskEvent {
        switch outcome.status {
        case .success: .finishedOk(answer: outcome.summary.isEmpty ? nil : outcome.summary)
        case .cancelled: .stopped
        case .failed, .blocked, .interrupted: .failed
        }
    }

    // MARK: - The inbox

    private func send(_ event: VoiceEvent) {
        // Stopped: nothing is stepped (and so no port is driven) until `start()`.
        guard !poisoned, running else { return }
        inbox.append(event)
        guard !working else { return }
        working = true
        draining = Task { @MainActor [weak self] in await self?.drain() }
    }

    private func drain() async {
        while !inbox.isEmpty {
            let generation = self.generation
            let event = inbox.removeFirst()
            if case .pushToTalk(pressed: true) = event {
                // iOS's two questions come before the core counts the seconds of the request.
                await ports.recognizer.prepare()
                guard running, generation == self.generation else { continue }
            }
            let effects: [VoiceEffect]
            do {
                effects = try core.step(nowMs: clock.nowMs(), event: event)
            } catch {
                await poison(error)
                break
            }
            // The core activates one session for listening and speaking; which of the two
            // this step is about says its other effects.
            let listens = effects.contains { $0.usesMicrophone }
            var refused = false
            for effect in effects {
                // `stop()` while this step's effects were carried out: the rest are dropped.
                guard running, generation == self.generation else { break }
                // Without the audio session nothing listens and nothing is said.
                if refused, effect.needsAudioSession { continue }
                if await !perform(effect, listens: listens) { refused = true }
                if await stopped(since: generation) { break }
            }
            guard generation == self.generation else { continue }
            if let use = audioUse, use != .speaking, use != listening {
                // The owner changed whether Jarvis listens over other apps.
                await activateAudio(for: listening)
                if await stopped(since: generation) { continue }
            }
            if let now = try? core.status() { status = now }
            ports.microphone?.keepOn(status.keepsMicrophone)
            followTrial()
            // The row lives as long as its exchange: a row waiting for a touch only while the
            // core is Confirming, any row only while an exchange is open.
            if case .confirming = status.phase {
            } else if transcript?.needsConfirm == true || status.phase == .idle {
                transcript = nil
            }
            changed()
        }
        working = false
    }

    /// False when the audio session was refused.
    private func perform(_ effect: VoiceEffect, listens: Bool) async -> Bool {
        if effect.usesMicrophone, audioUse == .speaking {
            // The session was activated for speech only; the microphone needs more.
            guard await activateAudio(for: listening) else { return false }
        }
        switch effect {
        case .armWakeWord:
            armId &+= 1
            armed = true
            await ports.wakeWord.arm(id: armId)
        case .disarmWakeWord:
            armed = false
            await ports.wakeWord.disarm(id: armId)
        case .startRecognizer:
            recognitionId &+= 1
            recognizing = true
            await ports.recognizer.start(id: recognitionId)
        case .finishRecognizer:
            await ports.recognizer.finish(id: recognitionId)
        case .stopRecognizer:
            recognizing = false
            await ports.recognizer.stop(id: recognitionId)
        case .playCue(let cue):
            await ports.synthesizer.playCue(cue == .listening ? .listening : .ended)
        case .speak(let id, let text, let kind):
            spoken.append((text, kind))
            if spoken.count > 50 { spoken.removeFirst(spoken.count - 50) }
            await ports.synthesizer.speak(text, id: id)
        case .stopSpeaking:
            await ports.synthesizer.stopSpeaking()
        case .showTranscript(let text, let isFinal, let needsConfirm, let endpointed):
            transcript = Transcript(text: text, isFinal: isFinal, needsConfirm: needsConfirm, endpointed: endpointed)
        case .clearTranscript:
            transcript = nil
        case .startTask(let text, let origin, let request):
            // The origin is the core's: voice without a touch, the owner's words only for a
            // transcript confirmed by touch. The request id goes with the session, so its
            // events (and this refusal) say which start they belong to.
            let token = nextToken
            nextToken &+= 1
            tokens[token] = (generation, request)
            let refusal = startTask(text, origin == .phone ? .owner : .voice, token)
            if let refusal {
                tokens[token] = nil
                let busy = if case .busy = refusal { true } else if case .workflowRunning = refusal { true } else { false }
                send(.requestTask(request: request, event: .startRefused(busy: busy)))
            }
        case .stopTask:
            stopTask()
        case .activateAudioSession:
            return await activateAudio(for: listens ? listening : .speaking)
        case .retryAudioSession:
            // Nobody has asked for it just now: the owner's music goes on.
            if listening == .listening, await ports.audio.isOtherAudioPlaying() {
                refuseAudio("Another app is playing sound. Voice is paused.", .otherSound)
                return false
            }
            return await activateAudio(for: listens ? listening : .speaking)
        case .deactivateAudioSession:
            audioUse = nil
            await Self.giveUpAudio(ports)
        case .listeningFailed(let reason):
            listeningError = reason
        case .listeningWorks:
            listeningError = nil
        case .wakeWordHeard(let sure):
            trial?.times += 1
            trial?.wasClear = sure
        }
        return true
    }

    /// What the microphone needs the audio session for, by the owner's settings.
    private var listening: VoiceAudioUse {
        settings.listensBehindOtherApps ? .listeningBesideOthers : .listening
    }

    /// False when it was refused, and when `stop()` came before it was there.
    @discardableResult
    private func activateAudio(for use: VoiceAudioUse) async -> Bool {
        let generation = self.generation
        do {
            try await ports.audio.activate(for: use)
            guard generation == self.generation else { return false }
            audioUse = use
            (sessionError, sessionProblem) = (nil, nil)
            return true
        } catch {
            guard generation == self.generation else { return false }
            refuseAudio("The audio session could not start (\(error)). Voice is paused.", .refused)
            return false
        }
    }

    /// (Only while a step's effects are carried out.) The core hears of it before anything else:
    /// until then it believes that something listens.
    private func refuseAudio(_ why: String, _ problem: ListeningState.Reason) {
        audioUse = nil
        (sessionError, sessionProblem) = (why, problem)
        inbox.insert(.audioRefused, at: 0)
    }

    /// The core caught a panic: voice is off for good in this run.
    private func poison(_ error: any Error) async {
        poisoned = true
        inbox.removeAll()
        coreError = "Voice stopped after an internal error (\(CoreErrorMessage(error).message))."
        if recognizing { await ports.recognizer.stop(id: recognitionId) }
        if armed { await ports.wakeWord.disarm(id: armId) }
        recognizing = false
        armed = false
        audioUse = nil
        await ports.synthesizer.stopSpeaking()
        await Self.giveUpAudio(ports)
        transcript = nil
    }

    private func changed() {
        look()
        followNotice()
        onChange?()
    }

    /// What is true now, for the line in Control.
    private func look() {
        let missing = readiness == nil ? nil : unavailability
        let failure = (listeningError ?? lastFailure).map { reason in
            reason == MicrophoneRefusal.otherApp ? ListeningState.Reason.otherApp : .failed(reason)
        }
        let isGone = status.interrupted || status.needsOwner || sessionProblem != nil
        listeningState = ListeningState(ListeningState.Facts(
            isOn: settings.wakeWord || isPhoneTestRunning, isPhoneTest: isPhoneTestRunning, status: status,
            microphone: ports.microphone?.now, isLocked: locked,
            // (Once it was given up behind another app, it begins again only in front.)
            isShut: scene == .background && (!settings.listensBehindOtherApps || status.needsOwner), missing: missing, broken: coreError,
            problem: sessionProblem ?? failure, isInCall: isGone && ports.isInCall()
        ))
        if listeningState.hears { lastFailure = nil }
    }

    private func followNotice() {
        guard let notice, running else { return }
        notice.follow(ListeningNotice.Look(
            isSeen: scene != .background,
            isExpected: settings.listensBehindOtherApps && isAvailable && !wasLocked,
            isBusy: center.isBusy,
            listens: status.wakeArmed || status.recognizing || status.keepsMicrophone,
            needsOwner: status.needsOwner
        ), atMs: clock.nowMs())
    }
}

extension VoiceEffect {
    /// Starts something that listens.
    var usesMicrophone: Bool {
        switch self {
        case .armWakeWord, .startRecognizer: true
        default: false
        }
    }

    /// Listens, or makes a sound that belongs to it.
    var needsAudioSession: Bool {
        switch self {
        case .armWakeWord, .startRecognizer, .speak, .playCue(cue: .listening): true
        default: false
        }
    }
}
