import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

// The whole shell for random runs: task center, workflows, schedule, voice, remote control and
// their stores, on the real core, with a phone, a model, a disk and an owner that do whatever
// the run says. A `ShellWorld` is one life of the app; `relaunch` makes the next one over the
// same disk and the same Keychain.

/// The same numbers for the same seed, on every platform (SplitMix64).
struct ShellDice: RandomNumberGenerator {
    private var state: UInt64
    init(_ seed: UInt64) { state = seed }

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    mutating func below(_ n: Int) -> Int { Int(next() % UInt64(max(1, n))) }
    mutating func chance(_ percent: Int) -> Bool { below(100) < percent }
    mutating func pick<T>(_ from: [T]) -> T { from[below(from.count)] }
}

/// How often things happened over all runs: a run that never does anything finds nothing.
final class ShellTally: Sendable {
    static let shared = ShellTally()
    private let counts = Mutex<[String: Int]>([:])
    func add(_ what: String) { counts.withLock { $0[what, default: 0] += 1 } }
    subscript(_ what: String) -> Int { counts.withLock { $0[what] ?? 0 } }
    var text: String { counts.withLock { $0.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", ") } }
}

/// What goes wrong with the phone and the model of one life, and what was seen of them.
final class Chaos: Sendable {
    enum Trouble: String, Sendable, CaseIterable {
        /// Never answers and does not notice that nobody waits any more.
        case hangs
        case fails
        /// Commands: carried out, then no answer. The model: an answer that says nothing.
        case garbled
    }

    private struct State {
        var runner: (Trouble, Int)?
        var model: (Trouble, Int)?
        var locked = false
        /// The process has ended: nothing this life still does counts, or reaches the phone.
        var dead = false
        var session: UUID?
        var stopped = false
        /// Commands given by the core and commands that reached the phone, in this session.
        var acts = 0
        var performs = 0
        var performsAfterStop = 0
        /// The owner said yes to deleting, in this session, by a touch.
        var mayDelete = false
        /// Sessions in which a command reached the phone, by the core's task id.
        var actedTasks: Set<String> = []
        var task: String?
        var problems: [String] = []
        var unlockWaits = 0
    }

    private let state = Mutex(State())
    private let latch = Latch()
    /// The disk of this life: once it is dead the process is, whatever its objects still do.
    let files: FaultyFiles
    init(_ files: FaultyFiles) { self.files = files }

    func problem(_ text: String) { if !isDead { state.withLock { $0.problems.append(text) } } }
    var problems: [String] { state.withLock { $0.problems } }
    var locked: Bool { state.withLock { $0.locked } }
    var isDead: Bool { files.isDead || state.withLock { $0.dead } }
    var actedTasks: Set<String> { state.withLock { $0.actedTasks } }
    var openUnlockWaits: Int { state.withLock { $0.unlockWaits } }

    func setLocked(_ locked: Bool) { state.withLock { $0.locked = locked } }
    func trouble(runner: Trouble, _ calls: Int) { state.withLock { $0.runner = (runner, calls) } }
    func trouble(model: Trouble, _ calls: Int) { state.withLock { $0.model = (model, calls) } }
    func ownerStopped() { state.withLock { if $0.session != nil { $0.stopped = true } } }
    func ownerAllowsDeleting() { state.withLock { $0.mayDelete = true } }

    /// Everything works again; what hangs goes on hanging until `release`.
    func calm() {
        state.withLock {
            $0.runner = nil
            $0.model = nil
            $0.locked = false
        }
    }

    func release() { latch.release() }
    func die() {
        state.withLock { $0.dead = true }
        latch.release()
    }

    // MARK: What the task center reports

    func sessionStarted(_ id: UUID) {
        state.withLock { s in
            if let open = s.session, !s.dead { s.problems.append("two tasks at once: \(id) started while \(open) runs") }
            (s.session, s.stopped, s.acts, s.performs, s.performsAfterStop, s.mayDelete, s.task) = (id, false, 0, 0, 0, false, nil)
        }
    }

    func sessionIs(_ id: UUID) -> Bool { state.withLock { $0.session == id } }

    func taskNamed(_ id: String) { state.withLock { $0.task = id } }
    func coreActed() { state.withLock { $0.acts += 1 } }

    func sessionFinished(_ id: UUID) {
        state.withLock { s in
            guard !s.dead else { return }
            if s.session != id { s.problems.append("a task ended that did not run") }
            if s.performs > s.acts { s.problems.append("\(s.performs) commands reached the phone, the core gave \(s.acts)") }
            // One command can be on its way when the owner stops.
            if s.performsAfterStop > 1 { s.problems.append("\(s.performsAfterStop) commands after Stop") }
            s.session = nil
        }
    }

    // MARK: What the phone and the model ask

    private func next(_ keyPath: WritableKeyPath<State, (Trouble, Int)?>) -> Trouble? {
        state.withLock { s in
            guard let (trouble, left) = s[keyPath: keyPath] else { return nil }
            s[keyPath: keyPath] = left > 1 ? (trouble, left - 1) : nil
            ShellTally.shared.add("trouble: \(trouble)")
            return trouble
        }
    }

    /// The trouble of the next runner call, carried out up to the point where it matters.
    func runnerCall() async throws -> Trouble? {
        if isDead { throw InjectedError(message: "the process has ended") }
        switch next(\.runner) {
        case .hangs?:
            await latch.hang()
            throw InjectedError(message: "the runner came back too late")
        case .fails?: throw InjectedError(message: "the runner is gone")
        case let other: return other
        }
    }

    func modelCall() async throws -> Trouble? {
        switch next(\.model) {
        case .hangs?:
            await latch.hang()
            return nil
        case .fails?: throw InjectedError(message: "the model server is gone")
        case let other: return other
        }
    }

    /// A command is about to be carried out.
    func commandReachesThePhone(_ command: RunnerCommand) {
        if files.isDead { return }
        state.withLock { s in
            guard !s.dead else { return }
            if s.session == nil { s.problems.append("\(command) reached the phone with no task running") }
            s.performs += 1
            ShellTally.shared.add("commands")
            if s.stopped { s.performsAfterStop += 1 }
            if let task = s.task { s.actedTasks.insert(task) }
        }
    }

    func deleted() {
        state.withLock { s in
            if !s.mayDelete, !s.dead { s.problems.append("the account was deleted without a yes on the phone") }
        }
    }

    fileprivate func unlockWait(_ change: Int) { state.withLock { $0.unlockWaits += change } }
}

/// The demo phone with the run's troubles.
private final class ChaosPhone: PhoneRunner {
    private let inner = DemoPhone()
    private let chaos: Chaos
    init(_ chaos: Chaos) { self.chaos = chaos }

    var verifiesFrontApp: Bool { true }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        _ = try await chaos.runnerCall()
        guard chaos.locked else { return try await inner.snapshot(includeScreenshot: includeScreenshot) }
        return RunnerObservation(root: DemoPhone.node(.application, "SpringBoard", Rect(x: 0, y: 0, width: 393, height: 852)),
                                 appBundleId: "com.apple.springboard", screenSize: DemoPhone.screenSize, deviceLocked: true, lockState: .locked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        let trouble = try await chaos.runnerCall()
        if chaos.locked { return .deviceLocked() }
        chaos.commandReachesThePhone(command)
        let result = try await inner.perform(command)
        if inner.page == .deleted { chaos.deleted() }
        if trouble == .garbled { throw InjectedError(message: "the connection broke") }
        return result
    }

    func lockState() async throws -> DeviceLockState {
        if chaos.isDead { throw InjectedError(message: "the process has ended") }
        return chaos.locked ? .locked : .unlocked
    }

    func frontBundleId() async throws -> String? { chaos.locked ? nil : DemoPhone.bundleId }
}

/// The scripted model with the run's troubles.
private final class ChaosModel: ModelProvider {
    private let inner: ScriptedModel
    private let chaos: Chaos
    var capabilities: ModelCapabilities { inner.capabilities }

    init(_ text: String, _ chaos: Chaos) {
        inner = ScriptedModel(steps: JarvisCoordinator.demoScript(for: text))
        self.chaos = chaos
    }

    func generate(_ request: ModelRequest) async throws -> String {
        if try await chaos.modelCall() == .garbled { return "I would rather talk about the weather." }
        return try await inner.generate(request)
    }
}

/// Counts "unlock to continue" notices that were not taken back.
private struct CountingAttention: OwnerAttention {
    let chaos: Chaos
    func awaitUnlock(reason: String, waitedMs: UInt64) async { chaos.unlockWait(1) }
    func unlockWaitEnded() async { chaos.unlockWait(-1) }
    func awaitOwner(need: OwnerNeed, waitedMs: UInt64) async {}
    func ownerWaitEnded() async {}
}

/// One life of the app.
@MainActor
final class ShellWorld {
    let chaos: Chaos
    let app: AppHarness
    let scheduler: WorkflowScheduler
    /// Real time as the schedule counts it: moved with the wall clock, but never back.
    let scheduleClock = ManualClock()
    let voice: VoiceService
    let recognizer = FakeRecognizer()
    let wake = FakeWakeWord()
    let synth: FakeSynthesizer
    let audio = FakeAudioSession()
    let voiceClock = ManualClock()
    let remote: RemoteControlService
    /// "Do this next".
    let waiting: WaitingRequests
    private let desk: AskDesk
    let transport = InMemoryRemoteTransport()
    let secrets: any SecretStore
    /// Looks before every start whether something is missing.
    let gate: StartGate
    var device: InProcessRemote?
    /// The wall clock of the run.
    var time: LocalTime

    /// What started and what ended, by the core's task id, in this life.
    private(set) var started: [String] = []
    private(set) var ended: [String] = []
    private(set) var notStarted = 0
    private var open: TaskCenter.Session?
    private var workflowOpen: TaskCenter.WorkflowSlot?
    /// The last run ended as done, and nobody said No in it.
    private var lastWasDone = false
    private var saidNo = false

    /// Deadlines of a few hundredths of a second: what waits for one ends within the run.
    static let limits = DriverConfiguration(
        observeTimeout: .milliseconds(60), observeRetryDelay: .milliseconds(1), actTimeout: .milliseconds(60), inferTimeout: .milliseconds(60),
        toolTimeout: .milliseconds(60), humanTimeout: .milliseconds(250), unlockPollInterval: .milliseconds(1), lockWatchInterval: .milliseconds(3)
    )

    init(_ name: String, at time: LocalTime, after dead: ShellWorld? = nil) {
        self.time = time
        let files = FaultyFiles()
        let chaos = Chaos(files)
        self.chaos = chaos
        gate = StartGate()
        // A Wait step's minute passes at once.
        let clock = ManualClock()
        app = AppHarness(
            name, rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil), askTimeout: .milliseconds(250), clock: clock,
            sleep: { duration in
                try await Task.sleep(for: .milliseconds(2))
                clock.advance(by: duration)
            },
            gate: gate, demoRunner: { _, _ in ChaosPhone(chaos) }, demoModel: { ChaosModel($0, chaos) },
            configuration: Self.limits, maxLockedWaitMs: 250, attention: CountingAttention(chaos: chaos), relaunchOf: dead?.app, files: files
        )
        scheduler = WorkflowScheduler(library: app.library, stateURL: app.coordinator.paths.workflowSchedule, files: app.files, clock: scheduleClock)
        synth = FakeSynthesizer()
        voice = VoiceService(ports: VoicePorts(recognizer: recognizer, synthesizer: synth, wakeWord: wake, audio: audio),
                             center: app.center, settings: VoiceSettings(wakeWord: true, speakAnswers: .whenUnlocked, confirmPushToTalk: true),
                             clock: voiceClock, tickInterval: nil)
        secrets = dead?.secrets ?? InMemorySecretStore()
        let transport = transport
        remote = RemoteControlService(secrets: secrets, random: GeneratorRandomSource(), transport: { transport }, phoneName: "Phone",
                                      center: app.center, runner: app.runner, owner: OwnerCheck(port: PhoneWithoutPasscode()),
                                      notices: SimulatedNotices(), tickInterval: .seconds(3_600))
        let desk = AskDesk(workflows: app.library, center: app.center, runner: app.runner)
        self.desk = desk
        waiting = WaitingRequests(center: app.center, files: app.files, isInFront: { true }) { words, unasked in Self.started(desk.ask(words, unasked: unasked)) }
        app.center.observe { [weak self] event in
            guard let self else { return }
            // As the app: the scheduler hears of every start, whoever asked for it.
            self.scheduler.heard(event, at: self.time)
            self.heard(event)
        }
    }

    private static func started(_ answer: AskDesk.Answer) -> Bool {
        switch answer {
        case .startedTask, .startedWorkflow: true
        case .choose, .askArguments, .refused, .missing: false
        }
    }

    /// The owner touches "Go on with the next one".
    func goOnWithTheNext() {
        guard let words = waiting.takeByTouch() else { return }
        if Self.started(desk.ask(words)) { waiting.hasStarted() } else { waiting.putBack() }
    }

    private func heard(_ event: TaskCenter.Event) {
        followTheList(event)
        switch event {
        case .sessionStarted(let session):
            if open != nil { chaos.problem("a task started before the last one ended") }
            if let workflowOpen, session.origin.workflow?.runId != workflowOpen.runId { chaos.problem("a task started beside a workflow") }
            open = session
            chaos.sessionStarted(session.id)
            ShellTally.shared.add("tasks from \(session.origin.isRemote ? "a device" : session.origin.isVoice ? "voice" : session.origin.workflow == nil ? "the owner" : "a workflow")")
        case .session(let session, let event):
            if open?.id != session.id { chaos.problem("an event of a task that does not run") }
            switch event {
            case .update(.started(let spec)):
                started.append(spec.id)
                chaos.taskNamed(spec.id)
            case .update(.effect(.act, _)): chaos.coreActed()
            default: break
            }
        case .sessionFinished(let session, let outcome):
            open = nil
            chaos.sessionFinished(session.id)
            switch outcome {
            case .finished(let spec, let result):
                if !chaos.isDead { ended.append(spec.id) }
                ShellTally.shared.add("ends: \(result.outcome.status)")
                check(result.outcome.summary)
            case .notStarted(let why):
                notStarted += 1
                check(why)
            case .stoppedBeforeStart:
                notStarted += 1
            }
        case .sessionRefused(let session, let block):
            if open != nil { chaos.problem("a task was refused after a task had started") }
            if chaos.sessionIs(session.id) { chaos.problem("a refused task had started") }
            check(block.sentence.text)
            ShellTally.shared.add("tasks refused")
        case .workflowRefused(let slot, let block):
            if workflowOpen != nil { chaos.problem("a workflow was refused after one had started") }
            if slot.runId.isEmpty { chaos.problem("a refused workflow without a run") }
            check(block.sentence.text)
            ShellTally.shared.add("workflows refused")
        case .workflowStarted(let slot):
            if workflowOpen != nil || open != nil { chaos.problem("a workflow started while something runs") }
            workflowOpen = slot
            ShellTally.shared.add("workflows")
        case .workflowFinished(let slot, let outcome):
            if workflowOpen?.runId != slot.runId { chaos.problem("a workflow ended that did not run") }
            workflowOpen = nil
            check(outcome.summary)
        }
    }

    /// What was typed to be done next starts by itself only after a run that ended as done, with no
    /// No in it, and never as the first run of a launch.
    private func followTheList(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session) where session.origin.workflow == nil:
            if waiting.startsByItself {
                ShellTally.shared.add("requests that waited")
                if !lastWasDone { chaos.problem("a request started by itself, and the run before it had not ended as done") }
            }
            (lastWasDone, saidNo) = (false, false)
        case .workflowStarted: (lastWasDone, saidNo) = (false, false)
        case .session(_, .update(.effectCompleted(.confirm, event: .userDecision(approved: false, _)))): saidNo = true
        case .sessionFinished(let session, let outcome) where session.origin.workflow == nil: lastWasDone = outcome.outcome.status == .success && !saidNo
        case .workflowFinished(_, let outcome): lastWasDone = outcome.status == .succeeded && !saidNo
        default: break
        }
    }

    /// What the owner reads at the end of anything: a sentence, not a dump.
    private func check(_ summary: String) {
        if summary.isEmpty || summary.count > 600 { chaos.problem("an end of \(summary.count) characters: \(summary.prefix(80))") }
        for word in notForTheOwner where summary.contains(word) { chaos.problem("not a sentence for the owner: \(summary)") }
    }

    var isIdle: Bool {
        open == nil && workflowOpen == nil && !app.center.isBusy && !app.runner.isRunning
            // Else the next one is about to start.
            && (waiting.state.requests.isEmpty || waiting.state.needsTouch)
    }

    /// The process ends. Its objects are stopped so that they do not go on beside the next life.
    func die() {
        chaos.die()
        app.kill()
        voice.stop()
        device?.close()
        remote.setEnabled(false)
    }
}
