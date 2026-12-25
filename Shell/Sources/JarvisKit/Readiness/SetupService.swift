import Foundation
import JarvisCore
import Observation

/// The card on Ask: what stands in the way, or what is coming, and the button for it.
public struct SetupNotice: Sendable, Equatable {
    public enum Kind: Sendable, Equatable {
        /// A task does not start now.
        case missing
        /// The installation ends within two days.
        case ending
        /// The owner refused notifications: a question behind another app goes unseen.
        case quiet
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
    /// The button that puts the notice away for good, for one that may stay as it is.
    public var putAway: SetupText?
}

/// What the setup screens stand on: the checks, how far the first run is, the notice on Ask,
/// and how the first task went. The app shows it and carries out what is tapped. A view is drawn
/// again when something it read here changed.
@MainActor
@Observable
public final class SetupService {
    public let list: ReadinessList
    public private(set) var progress: SetupProgress
    /// Starts that did not happen because something was missing. It only counts up: the app
    /// brings the notice into view at each new one.
    public private(set) var refusedStarts = 0
    /// What the last of them was for: the notice says that it did not start and names what *it*
    /// lacks (a spoken task needs the microphone too), until a task starts or nothing it needs
    /// is missing any more.
    private var refusedUse: ReadinessUse?
    /// How the first task went, once it has been tried since Jarvis was opened.
    public private(set) var tryIt: TryIt.Result?
    /// Called after every change of anything above, `list.report` included.
    @ObservationIgnored public var onChange: (@MainActor () -> Void)?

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
        if let block = report.knownBlock(for: refusedUse ?? .task) {
            var progress: Double?
            if block.missing.count == 1, case .working(_, let share) = block.missing[0].state { progress = share }
            // With several things missing the first run leads through them, if it is still open.
            let resume = report.missing(for: .task).count > 1 && self.progress.phase == .left
            return SetupNotice(kind: .missing, title: refusedUse != nil ? "Your task did not start" : "Jarvis is not ready yet",
                               sentence: block.sentence, action: resume ? Self.goOn : block.action, check: block.actionOwner,
                               progress: progress)
        }
        if let installation = report[.installation], installation.looked, let action = installation.state.action {
            return SetupNotice(kind: .ending, title: "Renew Jarvis soon", sentence: installation.state.sentence, action: action,
                               check: .installation)
        }
        if !self.progress.leavesNotificationsOff, report[.notifications]?.state == NotificationsCheck.state(.denied) {
            return SetupNotice(kind: .quiet, title: "Jarvis cannot call you", sentence: NotificationsCheck.whatRefusingMeans,
                               action: .openSettings, check: .notifications, putAway: "Leave them off")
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

    /// "Leave them off" on the card about notifications. Allowing them later and taking them away
    /// again brings the card back.
    public func leaveNotificationsOff() {
        change { $0.leavesNotificationsOff = true }
    }

    /// The button under the page about incoming calls.
    public func callsAreBanners() async {
        change { $0.callsAreBanners = true }
        await list.look(at: [.calls])
    }

    /// The owner made a backup.
    public func backupMade(at date: Date = Date()) async {
        change { $0.lastBackup = Int64(date.timeIntervalSince1970) }
        await list.look(at: [.backup])
    }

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
            try? await Task.sleep(for: report.missing(for: refusedUse ?? .task).isEmpty ? Self.whileReady : Self.whileMissing)
        }
    }

    /// Jarvis is in front again: the owner may have changed something in Settings.
    public func becameActive() async {
        if !isBusy() { await list.look() }
    }

    private func reportChanged() {
        if let use = refusedUse, report.missing(for: use).isEmpty { refusedUse = nil }
        if progress.leavesNotificationsOff, report[.notifications]?.state.isReady == true {
            return change { $0.leavesNotificationsOff = false }
        }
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

    /// Closed before its end: it stays where it is. Only what is open can be left: that its cover
    /// is gone is also reported after "Start using Jarvis" took it away.
    public func leave() {
        guard isFirstRunOpen else { return }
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
        change {
            $0.phase = phase
            $0.step = step
        }
    }

    private func change(_ edit: (inout SetupProgress) -> Void) {
        var changed = progress
        edit(&changed)
        guard changed != progress else { return }
        progress = changed
        save(changed)
        onChange?()
    }

    // MARK: - Tasks

    /// What happened to a task (`TaskCenter.observe`).
    public func taskEvent(_ event: TaskCenter.Event) {
        switch event {
        case .sessionRefused(let session, _):
            // A paired device hears of it on its own screen; the owner did not ask for that task.
            if !session.origin.isRemote { startWasBlocked(for: .task) }
        case .workflowRefused(let slot, let block):
            // Of the battery the owner is told in another way (`BatteryRule`): nothing has to be set up.
            if !slot.origin.isRemote, !slot.isTriedAgain(after: block), !block.isLowBattery { startWasBlocked(for: .task) }
        case .sessionStarted(let session):
            refusedUse = nil
            if session.isTryIt { tryIt = nil }
            onChange?()
        case .sessionFinished(let session, let outcome):
            if session.isTryIt { tryIt = TryIt.judge(outcome.outcome, on: phone) }
            onChange?()
        case .workflowStarted:
            refusedUse = nil
            onChange?()
        case .session, .workflowFinished:
            break
        }
    }

    /// Something `use` needs is missing, so it did not start: a task that was asked for, or a
    /// request that was not even listened to because the microphone is known to be off.
    public func startWasBlocked(for use: ReadinessUse) {
        refusedUse = use
        refusedStarts += 1
        onChange?()
    }
}

private extension TaskCenter.Session {
    var isTryIt: Bool { text == TryIt.task && origin == .owner }
}
