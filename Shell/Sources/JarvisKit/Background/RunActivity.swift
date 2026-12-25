import Foundation
import JarvisCore

// The Live Activity of a run: what it shows (`RunActivityState`), how the run's events become
// that (`RunActivityTracker`) and when iOS is told (`RunActivityController`). The views are in
// `App/JarvisActivity`.

/// Everything the Live Activity shows. Anyone who sees the locked phone reads it, so there is
/// no field for the task's words, a question, screen text or an answer: none can get there.
public struct RunActivityState: Sendable, Equatable {
    public enum Phase: String, Sendable, Equatable, CaseIterable {
        case working
        /// The model rests so that iOS lets Jarvis go on behind another app (`ModelPause`).
        case resting
        /// The same, and more of it, because the iPhone is hot.
        case cooling
        /// A question to the owner is open (an approval or an answer).
        case needsOK
        /// The phone must be unlocked.
        case needsUnlock
        /// The next step is one only the owner can do (Face ID, a password, a purchase): that it
        /// is, not which.
        case needsYou
        case done
        case stopped
        case failed

        public var isOver: Bool {
            switch self {
            case .working, .resting, .cooling, .needsOK, .needsUnlock, .needsYou: false
            case .done, .stopped, .failed: true
            }
        }
    }

    public var phase: Phase
    /// The step the run is at; 0 while there is none to show.
    public var step: Int
    /// The most steps it may take.
    public var maxSteps: Int
    /// The app Jarvis works in, only with the owner's setting, and only by a name from the
    /// owner's own list or Jarvis's (`name(ofApp:settings:knownApps:)`).
    public var appName: String?

    public init(phase: Phase, step: Int = 0, maxSteps: Int = 0, appName: String? = nil) {
        self.phase = phase
        self.step = step
        self.maxSteps = maxSteps
        self.appName = appName
    }

    /// A name longer than this is cut: the activity has one line for it.
    static let longestAppName = 30

    /// The name to show for `bundleId`: the owner's name for it in Apps, else Jarvis's own list.
    /// `nil` for any other app: the name such an app gives itself is text from the phone's
    /// screen, and it could say anything.
    public static func name(ofApp bundleId: String, settings: JarvisSettings, knownApps: [AppInfo]) -> String? {
        let owners = settings.appTrust
            .filter { bundleId == $0.bundleIdPrefix || bundleId.hasPrefix($0.bundleIdPrefix + ".") }
            .max { $0.bundleIdPrefix.count < $1.bundleIdPrefix.count }?.name
        guard let name = owners ?? knownApps.first(where: { $0.bundleId == bundleId })?.name else { return nil }
        let line = name.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return line.isEmpty ? nil : String(line.prefix(longestAppName))
    }
}

/// Turns the events of what runs into `RunActivityState`. One run is what the owner started: a
/// task, or a workflow with all its tasks.
public struct RunActivityTracker: Sendable, Equatable {
    /// Names the run (Stop carries it back); `nil` before the first one.
    public private(set) var run: String?
    /// When it began.
    public private(set) var startedAt = Date()
    /// How it ended, once it has.
    public private(set) var ended: RunActivityState.Phase?
    /// The run waits for the owner to unlock the phone.
    public private(set) var awaitingUnlock = false
    /// The run waits for something only the owner can do.
    public private(set) var awaitingOwner = false
    /// The app the current task works in.
    public private(set) var bundleId: String?
    private var step = 0
    private var maxSteps = 0

    public init() {}

    private init(run: String) { self.run = run }

    /// `maxSteps`: the owner's limit for a task.
    public mutating func apply(_ event: TaskCenter.Event, maxSteps limit: Int) {
        switch event {
        case .workflowStarted(let slot):
            self = RunActivityTracker(run: slot.runId)
        case .sessionStarted(let session):
            if session.origin.workflow == nil { self = RunActivityTracker(run: session.id.uuidString) }
            (step, maxSteps) = (0, limit)
        case .session(_, .update(let update)):
            switch update {
            case .progress(let progress):
                step = Int(progress.step)
                if let app = progress.app { bundleId = app }
            case .awaitingUnlock:
                awaitingUnlock = true
            case .unlockWaitEnded:
                awaitingUnlock = false
            case .awaitingOwner:
                awaitingOwner = true
            case .ownerWaitEnded:
                awaitingOwner = false
            case .finished:
                (awaitingUnlock, awaitingOwner) = (false, false)
            default:
                break
            }
        case .session:
            // The prompt and the model's reply: never read here.
            break
        case .sessionFinished(let session, let outcome):
            (awaitingUnlock, awaitingOwner) = (false, false)
            bundleId = nil
            if session.origin.workflow == nil {
                ended = Self.phase(outcome.outcome.status)
            } else {
                // Between two tasks of a workflow there is no step to count.
                (step, maxSteps) = (0, 0)
            }
        case .workflowFinished(_, let outcome):
            ended = Self.phase(outcome.status)
        case .sessionRefused, .workflowRefused:
            // Something is missing and nothing of it ran: there is no run to show.
            break
        }
    }

    /// The state to show, `nil` before the first run. `asking`: a question to the owner is open.
    /// `pause`: why the model computes nothing, if so.
    public func state(asking: Bool, appName: String?, pause: ModelPause? = nil) -> RunActivityState? {
        guard run != nil else { return nil }
        if let ended { return RunActivityState(phase: ended, step: step, maxSteps: maxSteps) }
        // Asked before locked: a question is withdrawn when the phone locks. Locked before the
        // owner's own step: the phone has to be unlocked for that first.
        let phase: RunActivityState.Phase = asking ? .needsOK
            : awaitingUnlock ? .needsUnlock : awaitingOwner ? .needsYou
            : pause == .heat ? .cooling : pause == .processorLimit ? .resting : .working
        return RunActivityState(phase: phase, step: step, maxSteps: maxSteps, appName: appName)
    }

    static func phase(_ status: OutcomeStatus) -> RunActivityState.Phase {
        switch status {
        case .success: .done
        case .cancelled: .stopped
        case .failed, .blocked, .interrupted: .failed
        }
    }

    static func phase(_ status: WorkflowStatus) -> RunActivityState.Phase {
        switch status {
        case .succeeded, .completedWithFailures: .done
        // "Only continue if" did not hold: the workflow ended where the owner wanted it to.
        case .stopped, .cancelled: .stopped
        case .failed, .blocked, .interrupted: .failed
        }
    }
}

/// Live Activities as iOS offers them. The app's adapter is ActivityKit.
public protocol RunActivityPort: Sendable {
    /// Takes every activity of Jarvis's off the phone at once, whoever started it: those of a
    /// Jarvis that was closed, and an ended one that still shows its result.
    func removeAll() async
    /// Starts showing `state` for `run`, which began at `since`. Throws when iOS refuses (off in
    /// Settings; it allows a start only while the app is in front).
    func start(run: String, since: Date, _ state: RunActivityState, staleAfter: Duration) async throws
    /// `staleAfter`: from then on iOS marks what it shows as out of date. iOS may drop an update,
    /// or the end, from the background without an error.
    func update(_ state: RunActivityState, staleAfter: Duration) async
    /// Ends it with `state`, which iOS takes away after `dismissAfter`.
    func end(_ state: RunActivityState, dismissAfter: Duration) async
}

/// Tells iOS what the Live Activity shows: started when a run starts, at most one update a
/// second, ended with the result, which goes away by itself. One activity at a time.
@MainActor
public final class RunActivityController {
    /// Between two updates.
    public static let minGap: Duration = .seconds(1)
    /// How long what the activity shows counts as the present. After that iOS marks it as out of
    /// date, and it says only since when the task runs, which iOS counts by itself. Short,
    /// because iOS is reported to drop everything an app says that runs behind others only by
    /// playing sound: the state in which Jarvis left the front must not stay up as the state of
    /// now, and neither must that of a Jarvis that was suspended or closed. While Jarvis's word
    /// arrives, the same state is told again every `refreshEvery`.
    public static let staleAfter: Duration = .seconds(15)
    static let refreshEvery: Duration = .seconds(5)
    /// How long the result stays on the lock screen: long enough to be seen by an owner who
    /// has put the phone down, gone before the next hour.
    public static let dismissAfter: Duration = .seconds(300)

    private enum Wish: Equatable {
        case nothing
        case shown(run: String, since: Date, RunActivityState)
        case over(run: String, RunActivityState)
    }

    private enum Step {
        case removeAll
        case start(run: String, since: Date, RunActivityState)
        case update(RunActivityState)
        case end(RunActivityState, dismissAfter: Duration)
    }

    private let port: any RunActivityPort
    private let clock: any MonotonicClock
    private var wish = Wish.nothing
    /// The run iOS shows an activity for.
    public private(set) var shownRun: String?
    /// What iOS was last told.
    public private(set) var shown: RunActivityState?
    private var toldAtMs: UInt64 = 0
    /// iOS refused to start one for this run; tried again when Jarvis comes to the front.
    private var refusedRun: String?
    private var clean = false
    /// The same state is told once more.
    private var again = false
    private var working = false
    /// Called whenever iOS was told something new.
    public var onChange: (@MainActor () -> Void)?

    /// The owner's switch. Off takes the activity away at once.
    public var isOn = true {
        didSet {
            refusedRun = nil
            carryOut()
        }
    }

    public init(port: any RunActivityPort, clock: any MonotonicClock = SystemMonotonicClock()) {
        self.port = port
        self.clock = clock
    }

    /// At launch: whatever a closed Jarvis left on the lock screen goes.
    public func start() { carryOut() }

    /// The newest state of `run`, which began at `since`. A final one ends the activity.
    public func show(_ state: RunActivityState, for run: String, since: Date = Date()) {
        wish = state.phase.isOver ? .over(run: run, state) : .shown(run: run, since: since, state)
        carryOut()
    }

    /// Time passed: sends what had to wait, and the same again before iOS calls it out of date.
    public func tick() { carryOut() }

    /// iOS lets an app start an activity only from the front: a run a schedule or a paired
    /// device started gets its activity now. And iOS may have refused what it was told from the
    /// background without a word (developers report it for apps that run there because they
    /// play sound), so it is told once more: the state of the run, or that no run goes on.
    public func cameToFront() {
        refusedRun = nil
        if shown == nil { clean = false } else { again = true }
        carryOut()
    }

    /// Nothing is waiting to be told, but for an update that comes too soon (tests).
    public var isSettled: Bool { !working && next == nil }

    // MARK: - Internals

    private var next: Step? {
        if !clean { return .removeAll }
        let now = clock.nowMs()
        switch isOn ? wish : .nothing {
        case .nothing:
            guard let shown else { return nil }
            return .end(shown, dismissAfter: .zero)
        case .shown(let run, let since, let state):
            guard shownRun == run, let shown else { return refusedRun == run ? nil : .start(run: run, since: since, state) }
            let age = now &- toldAtMs
            guard age >= Self.minGap.wholeMilliseconds else { return nil }
            let isDue = state != shown || again || age >= Self.refreshEvery.wholeMilliseconds
            return isDue ? .update(state) : nil
        case .over(let run, let state):
            // One that was never shown is not started only to say that it is over.
            guard shownRun == run else { return shown.map { .end($0, dismissAfter: .zero) } }
            return .end(state, dismissAfter: Self.dismissAfter)
        }
    }

    private func carryOut() {
        guard !working, next != nil else { return }
        working = true
        Task { @MainActor in
            while let step = next { await perform(step) }
            working = false
        }
    }

    private func perform(_ step: Step) async {
        switch step {
        case .removeAll:
            clean = true
            // Also one that was up: what runs gets its activity again.
            (shownRun, shown) = (nil, nil)
            await port.removeAll()
            onChange?()
        case .start(let run, let since, let state):
            // While iOS is asked nothing is shown for certain. `cameToFront` in between then has
            // everything told from the beginning (`clean`), also what is refused here: it was
            // asked for before Jarvis was in front.
            (shownRun, shown) = (nil, nil)
            // The result of the run before may still be up: only one is ever shown.
            await port.removeAll()
            do {
                try await port.start(run: run, since: since, state, staleAfter: Self.staleAfter)
                (shownRun, shown, toldAtMs, again) = (run, state, clock.nowMs(), false)
            } catch {
                if clean { refusedRun = run }
            }
            onChange?()
        case .update(let state):
            (shown, toldAtMs, again) = (state, clock.nowMs(), false)
            await port.update(state, staleAfter: Self.staleAfter)
            onChange?()
        case .end(let state, let dismissAfter):
            (shownRun, shown) = (nil, nil)
            await port.end(state, dismissAfter: dismissAfter)
            onChange?()
        }
    }
}
