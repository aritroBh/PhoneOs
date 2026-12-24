import Foundation
import JarvisCore

/// The card on Ask: what stands in the way, or what is coming, and the button for it.
public struct SetupNotice: Sendable, Equatable {
    public enum Kind: Sendable, Equatable {
        /// A task does not start now.
        case missing
        /// The installation ends within two days.
        case ending
        /// Everything is there; the first run was left before its end.
        case unfinished
    }

    public var kind: Kind
    public var title: SetupText
    public var sentence: SetupText
    public var action: SetupAction
    /// The check the action belongs to (`nil`: it only opens a page).
    public var check: ReadinessCheckID?
    /// How far a download is, when that is what a task waits for.
    public var progress: Double?
}

/// What the setup screens stand on: the checks, how far the first run is, the notice on Ask,
/// and how the first task went. The app shows it and carries out what is tapped.
@MainActor
public final class SetupService {
    public let list: ReadinessList
    public private(set) var progress: SetupProgress
    /// Starts that did not happen because something was missing. It only counts up: the app
    /// brings the notice into view at each new one.
    public private(set) var refusedStarts = 0
    /// The last one's notice says so, until a task starts or nothing is missing any more.
    public private(set) var lastStartRefused = false
    /// How the first task went, once it has been tried since Jarvis was opened.
    public private(set) var tryIt: TryIt.Result?
    /// Called after every change of anything above, `list.report` included.
    public var onChange: (@MainActor () -> Void)?

    private let save: @MainActor (SetupProgress) -> Void
    private let isBusy: @MainActor () -> Bool
    private let watchedElsewhere: @MainActor () -> Set<ReadinessCheckID>
    private let phone: PhoneVersion

    /// `save` keeps the progress (it is called on every change of it). `isBusy`: a task runs,
    /// so the runner is not asked how it is (it answers one request at a time, and the task's
    /// come first). `watchedElsewhere`: checks whose state somebody else keeps fresh
    /// (`ReadinessList.note`), so `watch` leaves them out. `phone`: the version the first task
    /// should find.
    public init(checks: [any ReadinessCheck], progress: SetupProgress, phone: PhoneVersion,
                isBusy: @escaping @MainActor () -> Bool = { false },
                watchedElsewhere: @escaping @MainActor () -> Set<ReadinessCheckID> = { [] },
                save: @escaping @MainActor (SetupProgress) -> Void = { _ in }) {
        list = ReadinessList(checks: checks)
        self.progress = progress
        self.phone = phone
        self.isBusy = isBusy
        self.watchedElsewhere = watchedElsewhere
        self.save = save
        list.onChange = { [weak self] in self?.reportChanged() }
    }

    public var report: ReadinessReport { list.report }

    // MARK: - The notice on Ask

    public var notice: SetupNotice? {
        if let block = report.knownBlock(for: .task) {
            var progress: Double?
            if block.missing.count == 1, case .working(_, let share) = block.missing[0].state { progress = share }
            // With several things missing the first run leads through them, if it is still open.
            let resume = block.missing.count > 1 && self.progress.phase == .left
            return SetupNotice(kind: .missing, title: lastStartRefused ? "Your task did not start" : "Jarvis is not ready yet",
                               sentence: block.sentence, action: resume ? Self.goOn : block.action, check: block.actionOwner,
                               progress: progress)
        }
        if let installation = report[.installation], installation.looked, let action = installation.state.action {
            return SetupNotice(kind: .ending, title: "Renew Jarvis soon", sentence: installation.state.sentence, action: action,
                               check: .installation)
        }
        if self.progress.phase == .left, report.required(for: .task).allSatisfy(\.looked) {
            return SetupNotice(kind: .unfinished, title: "One step is left", sentence: "Everything is there for a first task.",
                               action: Self.goOn)
        }
        return nil
    }

    /// The head of the Setup page, in one sentence.
    public var summary: SetupText {
        guard report.required(for: .task).allSatisfy(\.looked) else { return "Jarvis is looking." }
        return report.block(for: .task)?.sentence ?? "Everything a task needs is there."
    }

    /// The same in a word or two, for its row in Control.
    public var shortSummary: SetupText {
        guard report.required(for: .task).allSatisfy(\.looked) else { return "" }
        let missing = report.missing(for: .task).count
        return missing == 0 ? "Ready" : "\(missing) missing"
    }

    private static let goOn = SetupAction("Go on with the setup", .page(.firstRun))

    // MARK: - Looking

    /// How often states are read while a screen shows them: soon after the owner has started the
    /// runner they see it, and one small request to it every two seconds costs nothing to speak of.
    static let whileMissing: Duration = .seconds(2)
    /// With nothing missing: only to notice that the runner has stopped.
    static let whileReady: Duration = .seconds(15)

    /// Keeps the states fresh until the calling task is cancelled (the screen went away).
    public func watch() async {
        while !Task.isCancelled {
            if !isBusy() { await list.look(at: Set(report.rows.map(\.id)).subtracting(watchedElsewhere())) }
            try? await Task.sleep(for: report.missing(for: .task).isEmpty ? Self.whileReady : Self.whileMissing)
        }
    }

    /// Jarvis is in front again: the owner may have changed something in Settings.
    public func becameActive() async {
        if !isBusy() { await list.look() }
    }

    private func reportChanged() {
        if report.missing(for: .task).isEmpty { lastStartRefused = false }
        onChange?()
    }

    // MARK: - The first run

    public var isFirstRunOpen: Bool { progress.phase == .open }

    /// Whether a page of the first run has nothing left to do.
    public func isDone(_ step: SetupProgress.Step) -> Bool { SetupProgress.isDone(step, report) }

    /// Jarvis has started: the first run comes up the first time, and again where it was when
    /// Jarvis was closed in the middle of it (starting the runner does that).
    public func openAtLaunch() {
        guard progress.opensAtLaunch else { return }
        move(.open, progress.step)
    }

    /// "Go on" on Ask or in Setup.
    public func resume() {
        move(.open, progress.resumed(report))
    }

    /// From its first page, whatever was done.
    public func startOver() {
        move(.open, .welcome)
    }

    public func next() {
        guard let next = progress.step.next else { return finish() }
        move(.open, next)
    }

    public func back() {
        if let previous = progress.step.previous { move(.open, previous) }
    }

    /// Closed before its end: it stays where it is.
    public func leave() {
        move(.left, progress.step)
    }

    public func finish() {
        move(.finished, progress.step)
    }

    /// The saved progress became readable (the first unlock after a restart).
    public func restore(_ saved: SetupProgress) {
        guard saved != progress else { return }
        progress = saved
        onChange?()
    }

    private func move(_ phase: SetupProgress.Phase, _ step: SetupProgress.Step) {
        let moved = SetupProgress(phase: phase, step: step)
        guard moved != progress else { return }
        progress = moved
        save(moved)
        onChange?()
    }

    // MARK: - Tasks

    /// What happened to a task (`TaskCenter.observe`).
    public func taskEvent(_ event: TaskCenter.Event) {
        switch event {
        case .sessionRefused(let session, _):
            // A paired device hears of it on its own screen; the owner did not ask for that task.
            if !session.origin.isRemote { startRefused() }
        case .workflowRefused(let slot, _):
            if !slot.origin.isRemote { startRefused() }
        case .sessionStarted(let session):
            lastStartRefused = false
            if session.isTryIt { tryIt = nil }
            onChange?()
        case .sessionFinished(let session, let outcome):
            if session.isTryIt { tryIt = TryIt.judge(outcome.outcome, on: phone) }
            onChange?()
        case .workflowStarted:
            lastStartRefused = false
            onChange?()
        case .session, .workflowFinished:
            break
        }
    }

    /// A start that was not even tried, because something is known to be missing (the
    /// microphone was tapped).
    public func startWasBlocked() {
        startRefused()
    }

    private func startRefused() {
        lastStartRefused = true
        refusedStarts += 1
        onChange?()
    }
}

private extension TaskCenter.Session {
    var isTryIt: Bool { text == TryIt.task && origin == .owner }
}
