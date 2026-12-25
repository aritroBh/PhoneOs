import Foundation

/// The phone test (docs/PHONE-TEST.md): one step after the other, by itself, until everything is
/// measured or left out.
///
/// - **Every step is written down before it starts and after it ended** (`PhoneTestStore`). Some
///   steps may get Jarvis ended by iOS, and that is their result. When Jarvis starts again it
///   finds the step that was running, says in the record why it ended as far as that can be known
///   (the pulse, MetricKit), and goes on with the next one. A step is never run twice.
/// - **It goes on by itself** when Jarvis was away for a few minutes. After longer, or after a
///   restart of the iPhone, it waits for the owner's touch.
/// - **It touches nothing that matters**: the steps have no other way to the runner than
///   `PhoneTestRunner`.
/// - **What it writes down is bounded by type** (`PhoneTestValue`).
///
/// The steps are in PhoneTestSteps.swift.
@MainActor
public final class PhoneTest {
    public enum Phase: Sendable, Equatable {
        /// Nothing runs. `record` is the last test, if there was one.
        case idle
        case running
        /// The owner has to do something.
        case waiting(PhoneTestInstruction)
        /// A test was cut off some time ago. It goes on when the owner says so (`goOn`).
        case cutOff
    }

    public private(set) var phase = Phase.idle
    public private(set) var record: PhoneTestRecord?
    /// The record or the report could not be saved, in the owner's words.
    public private(set) var problem: String?
    public let pad: PhoneTestPad
    /// Called after every change of the above.
    public var onChange: (@MainActor () -> Void)?

    let ports: PhoneTestPorts
    let pulse: PhoneTestPulse
    private let store: PhoneTestStore
    private let ownPulse: Bool
    /// How long Jarvis may have been away for the test to go on by itself.
    static let goesOnWithin: TimeInterval = 30 * 60
    /// Something that covers Jarvis for less than this is Jarvis on its way to the front or back.
    static let coveredFor: Duration = .seconds(2)

    /// Free memory when this process started, before it did anything.
    let memoryAtLaunch: PhoneTestMemory
    var times = PhoneTestTimes.standard
    private let standard: PhoneTestTimes
    private var loop: Task<Void, Never>?
    /// Where Jarvis is, and since when.
    private(set) var scene = AppScene.front
    private(set) var sceneSinceMs: UInt64 = 0
    var isInFront: Bool { scene == .front }
    /// The model could not be opened: the fixed load does its work.
    var modelFailed = false
    /// What worked last.
    var load: (any PhoneTestLoad)?
    /// The owner touched the instruction's "leave out" button.
    private var leftOut = false
    /// What the test last opened in front of Jarvis, to keep the iPhone awake there.
    var behind: Behind?
    var lastTouchMs: UInt64 = 0
    /// The owner opened Jarvis while it should be behind another app, and when.
    var inFrontSinceMs: UInt64?
    var disturbances = 0
    /// The owner did not go to the Home Screen when asked to.
    var staysInFront = false
    /// The runner did not answer when it was needed last.
    var missedRunner = false
    /// iOS had taken the runner's permission away when the last step ended.
    private var permissionGone = false
    /// The pulse's gaps when the step began, for the steps that need Jarvis awake.
    private var gapsBefore: Int?
    /// So often iOS may put Jarvis to sleep behind another app before the steps that need it awake
    /// there are left out. Each time only the owner can wake it, and twice is an answer.
    static let fallsAsleepAtMost = 2

    enum Behind { case page, home, settings }

    /// `ownPulse`: false when somebody else beats the pulse (tests, whose clock is not real).
    /// `standard`: the times of a run that is not quick.
    public init(ports: PhoneTestPorts, store: PhoneTestStore, ownPulse: Bool = true, standard: PhoneTestTimes = .standard) {
        self.ports = ports
        self.store = store
        self.ownPulse = ownPulse
        self.standard = standard
        pad = PhoneTestPad(clock: ports.clock)
        pulse = PhoneTestPulse(store: store, meters: ports.meters)
        memoryAtLaunch = ports.meters.memory()
    }

    // MARK: - For the app

    public var isRunning: Bool { loop != nil }

    /// Why no task starts now, in the owner's words; `nil` when nothing speaks against it.
    public var refusal: String? { isRunning ? "The phone test is running. Stop it first, or wait until it is done." : nil }

    /// The report of the last test.
    public var report: String? {
        guard let record else { return nil }
        return PhoneTestReport.text(record, pulse: store.loadPulse())
    }

    public var reportURL: URL { store.reportURL }

    /// Jarvis was started. `byRunner`: by the runner, which gave it a key. Called once, before
    /// anything else.
    public func launched(byRunner: Bool) {
        guard let last = store.load() else { return }
        record = last
        guard last.finishedAt == nil else { return changed() }
        let beat = store.loadPulse()
        let now = ports.clock.date()
        change { $0.launches += 1 }
        if let brightness = last.brightness {
            ports.screen.brightness = brightness
            change { $0.brightness = nil }
        }
        let interrupted = last.running
        if interrupted?.id == .runnerStart, byRunner || interrupted?.startedAt.map({ now.timeIntervalSince($0) < Self.goesOnWithin }) ?? false {
            // This is what the step waited for: the runner starts Jarvis to give it a key, or it
            // comes back after iOS had ended Jarvis behind the Home Screen.
            runnerStarted(openedBy: byRunner ? "runner" : "owner")
        } else if let interrupted {
            let ending = PhoneTestEnding(beat: beat, stepStartedAt: interrupted.startedAt, now: now, uptimeMs: ports.clock.nowMs(),
                                         byRunner: byRunner, counted: nil)
            change { record in
                record.change(interrupted.id) {
                    $0.state = .ended
                    $0.ending = ending
                    $0.seconds = ending.afterSeconds
                }
            }
        }
        save()
        pulse.goOn(from: beat)
        ports.runner.goOn(losses: last.runnerLosses, minutes: last.runnerMinutes)
        let restarted = beat.map { ports.clock.nowMs() < $0.uptimeMs } ?? false
        let away = now.timeIntervalSince(beat?.date ?? last.startedAt)
        if restarted || away > Self.goesOnWithin || away < -Self.goesOnWithin {
            phase = .cutOff
            changed()
        } else {
            run()
        }
    }

    /// The owner starts a new test. `ticked`: the ids of the choices they ticked.
    public func start(ticked: Set<String>, quick: Bool = false) {
        guard loop == nil else { return }
        let steps = PhoneTestStepID.plan(ticked: ticked)
        record = PhoneTestRecord(
            startedAt: ports.clock.date(), quick: quick,
            ticked: PhoneTestStepID.choices.map(\.id).filter(ticked.contains), steps: steps
        )
        problem = nil
        (staysInFront, missedRunner, permissionGone, modelFailed) = (false, false, false, false)
        pulse.goOn(from: nil)
        run()
    }

    /// The owner lets a test go on that was cut off.
    public func goOn() {
        guard phase == .cutOff else { return }
        run()
    }

    /// The owner ends the test. What was measured stays, and there is a report.
    public func stop() {
        if let loop {
            loop.cancel()
        } else if phase == .cutOff {
            Task { await finish(stopped: true) }
        }
    }

    /// The owner goes on without what the instruction asks for.
    public func leaveOut() {
        guard case .waiting(let instruction) = phase, instruction.leaveOut != nil else { return }
        leftOut = true
    }

    /// iOS moved Jarvis to the front, behind another app, or put something over it.
    public func moved(to new: AppScene) {
        guard new != scene else { return }
        let now = ports.clock.nowMs()
        if scene == .covered, now &- sceneSinceMs >= Self.coveredFor.wholeMilliseconds, let step = record?.running {
            // What it was cannot be known here; that it was there says that something of iOS's
            // was in the way.
            keep(PhoneTestReading("covered_s", (step.readings.number("covered_s") ?? 0) + Double(now &- sceneSinceMs) / 1_000))
        }
        (scene, sceneSinceMs) = (new, now)
        // Covered, Jarvis is still the app in front.
        pulse.set(behind: new == .background)
        load?.setInFront(new != .background)
    }

    public func memoryWarning() {
        if isRunning { pulse.memoryWarning() }
    }

    /// iOS closes Jarvis.
    public func closing() {
        guard isRunning else { return }
        pulse.closing()
        if let brightness = record?.brightness { ports.screen.brightness = brightness }
    }

    // MARK: - The run

    private func run() {
        guard loop == nil, let record else { return }
        times = record.quick ? .quick : standard
        phase = .running
        moved(to: ports.screen.scene)
        if ownPulse { pulse.start() }
        loop = Task { await self.takeSteps() }
        changed()
    }

    private func takeSteps() async {
        ports.screen.stayAwake(true)
        // iOS may ask here, once: without notifications nobody is called back when Jarvis ends.
        // Not in the short run: nobody is there to answer.
        if record?.quick == false { await ports.notices.ask() }
        ports.sound.hold()
        if record?.exits == nil {
            let counts = await ports.exits.counts() ?? PhoneTestExitCounts()
            change { $0.exits = counts }
        } else {
            await explainEndings()
        }
        while !Task.isCancelled, let step = record?.next {
            await take(step.id)
        }
        await finish(stopped: Task.isCancelled)
    }

    /// Runs one step. It does not begin before it is written down.
    private func take(_ id: PhoneTestStepID) async {
        let began = ports.clock.nowMs()
        leftOut = false
        change { record in
            record.change(id) {
                $0.state = .running
                $0.begun += 1
                $0.startedAt = ports.clock.date()
            }
        }
        pulse.set(step: id)
        pulse.beat()
        guard save() else {
            // Without the record a kill would leave nothing, and the step would run again and
            // again. The rest is left out.
            loop?.cancel()
            return change { $0.change(id) { $0.state = .failed; $0.problem = .failed } }
        }
        changed()
        var state = PhoneTestRecord.Step.State.done
        var why: PhoneTestProblem?
        disturbances = 0
        inFrontSinceMs = nil
        let sleptThrough = record?.steps.filter { $0.problem == .fellAsleep }.count ?? 0
        gapsBefore = id.runsBehind && id != .lock && id != .night ? pulse.totals.gaps : nil
        do {
            if id.runsBehind, id != .lock, sleptThrough >= Self.fallsAsleepAtMost { throw PhoneTestProblem.fellAsleep }
            if id.needsRunner { try await needRunner() }
            try await body(of: id)
        } catch let problem as PhoneTestProblem {
            why = problem
            state = switch problem {
            case .noRunner, .permissionGone, .noModel, .notInThisBuild, .notAllowed, .notNeeded, .stopped, .leftOut: .skipped
            case .tookTooLong, .notThere, .refused, .fellAsleep, .tooLittleMemory, .failed: .failed
            }
        } catch is CancellationError {
            (state, why) = (.skipped, .stopped)
        } catch {
            (state, why) = (.failed, .failed)
        }
        gapsBefore = nil
        pad.show(.hidden)
        let contact = ports.runner.contact
        // The step in which iOS took it away, not all those that miss it afterwards.
        let lost = contact.permissionGone && !permissionGone
        permissionGone = contact.permissionGone
        change { record in
            record.runnerLosses = contact.losses
            record.runnerMinutes = PhoneTestValue.rounded(contact.minutes)
            // Said once, with whichever look came first.
            for lack in PhoneTestRunner.Lack.allCases where contact.lacks.contains(lack) {
                record.change(.runnerLink) { $0.readings.keep(PhoneTestReading(lack.word, true)) }
            }
            record.change(id) {
                if lost { $0.readings.keep(PhoneTestReading("permission_gone", true)) }
                $0.state = state
                $0.problem = why
                $0.seconds = PhoneTestValue.rounded(Double(ports.clock.nowMs() &- began) / 1_000)
            }
        }
        if phase != .running { phase = .running }
        save()
        changed()
    }

    private func finish(stopped: Bool) async {
        change { record in
            for step in record.steps where !step.state.isOver {
                record.change(step.id) {
                    $0.state = .skipped
                    $0.problem = .stopped
                }
            }
            record.finishedAt = ports.clock.date()
        }
        pulse.set(step: nil)
        pulse.beat()
        pulse.stop()
        pad.show(.hidden)
        if let brightness = record?.brightness {
            ports.screen.brightness = brightness
            change { $0.brightness = nil }
        }
        await ports.activity.end()
        await ports.model()?.finish()
        await ports.fixedLoad.finish()
        ports.sound.letGo()
        await ports.notices.removeBanner()
        ports.screen.stayAwake(false)
        await explainEndings()
        save()
        saveReport()
        // The owner finds the report on the screen, or is called to it.
        if !stopped, !isInFront, (try? await ports.runner.openJarvis()) == nil {
            await ports.notices.call(.done)
        }
        loop = nil
        phase = .idle
        changed()
    }

    /// Asks MetricKit about the steps in which Jarvis ended and that it has not explained yet. It
    /// often knows only the day after; the app calls this at every start for that reason.
    public func explainEndings() async {
        guard var record, record.steps.contains(where: { $0.ending != nil && $0.ending?.bySystem == nil }) else { return }
        guard let counts = await ports.exits.counts() else { return }
        let new = counts - (record.exits ?? PhoneTestExitCounts())
        guard new != PhoneTestExitCounts() else { return }
        for step in record.steps {
            guard var ending = step.ending, ending.bySystem == nil else { continue }
            ending.bySystem = ending.counted(in: new)
            record.change(step.id) { $0.ending = ending }
        }
        record.exits = counts
        self.record = record
        save()
        if record.finishedAt != nil { saveReport() }
        changed()
    }

    // MARK: - For the steps

    /// Writes down what a step measured, at once: whatever comes next may be the end.
    func keep(_ readings: PhoneTestReading..., in id: PhoneTestStepID? = nil) { keep(readings, in: id) }

    func keep(_ readings: [PhoneTestReading], in id: PhoneTestStepID? = nil) {
        guard let id = id ?? record?.running?.id, !readings.isEmpty else { return }
        change { record in
            record.change(id) { step in
                for reading in readings { step.readings.keep(reading) }
            }
        }
        save()
        changed()
    }

    /// The one way a step waits. It ends early when the test is stopped, and it notices when iOS
    /// had put Jarvis to sleep: what a step measured across that is worth nothing.
    func pause(_ duration: Duration) async throws {
        var left = duration
        while left > .zero {
            let part = min(left, .seconds(1))
            try await ports.clock.sleep(for: part)
            left -= part
            if let gapsBefore, pulse.totals.gaps > gapsBefore { throw PhoneTestProblem.fellAsleep }
        }
        try Task.checkCancellation()
    }

    /// Waits until `condition` holds, at most for `limit`; whether it did. When the first try alone
    /// took that long there is a second one: a slow look tells of a screen that was there before.
    func wait(_ limit: Duration, every: Duration = .milliseconds(100), until condition: () async throws -> Bool) async throws -> Bool {
        let began = ports.clock.nowMs()
        var tries = 0
        while true {
            if try await condition() { return true }
            tries += 1
            guard tries == 1 || ports.clock.nowMs() &- began < limit.wholeMilliseconds else { return false }
            try await pause(every)
        }
    }

    /// Shows what the owner has to do and waits for `condition`. Throws `leftOut` when they go on
    /// without it, `tookTooLong` when `limit` is over.
    func ask(_ instruction: PhoneTestInstruction, limit: Duration, until condition: () async throws -> Bool) async throws {
        leftOut = false
        phase = .waiting(instruction)
        changed()
        defer {
            if phase == .waiting(instruction) { phase = .running }
            changed()
        }
        let done = try await wait(limit, every: .milliseconds(250)) {
            if self.leftOut { throw PhoneTestProblem.leftOut }
            return try await condition()
        }
        if !done { throw PhoneTestProblem.tookTooLong }
    }

    /// Changes the record in memory.
    func change(_ change: (inout PhoneTestRecord) -> Void) {
        guard var record else { return }
        change(&record)
        self.record = record
    }

    @discardableResult
    func save() -> Bool {
        guard let record else { return true }
        do {
            try store.save(record)
            problem = nil
            return true
        } catch {
            problem = "The test could not be saved. Is there room on this iPhone?"
            return false
        }
    }

    private func saveReport() {
        guard let report else { return }
        do {
            try store.saveReport(report)
        } catch {
            problem = problem ?? "The report could not be saved. It is still here on the screen."
        }
    }

    private func changed() { onChange?() }
}
