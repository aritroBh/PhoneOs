import Foundation

/// The notifications Jarvis posts about a run by itself. The words are fixed: a notification
/// is read by whoever looks at the locked phone, so it names no task, no app and no question.
/// (An unlock has its own, `OwnerAttention`; a workflow's Notify step shows the owner's text.)
public enum OwnerNotice: String, Sendable, CaseIterable {
    /// A question is open and Jarvis is not in front. For an approval and for an answer alike:
    /// which of the two it is would already say something about the task.
    case needsYourOK = "jarvis.needs-your-ok"
    /// iOS suspended Jarvis in the middle of a run (which then goes on when Jarvis is opened), or
    /// ended it (which does not): the words are true for both.
    case interrupted = "jarvis.interrupted"
    /// A run that nobody touched the phone for takes it in ten seconds (`BeforeRun`): a schedule,
    /// an automation or a paired device began it, or it waited for the end of the one before it.
    case startsSoon = "jarvis.starts-soon"
    /// The same for a run that goes on after the owner had the phone: after an unlock, a
    /// suspension or a long wait.
    case goesOnSoon = "jarvis.goes-on-soon"
    /// A notification of another app lies over the app Jarvis works in and does not go away by
    /// itself: Jarvis touches nothing under it, and only the owner can swipe it away.
    case inTheWay = "jarvis.in-the-way"
    /// A schedule or an automation did not begin, because the battery is nearly empty and there is
    /// no charger. Which one it was stands in Activity.
    case lowBattery = "jarvis.low-battery"
    /// How a run ended while another app was in front or the phone was locked: iOS may drop what
    /// the Live Activity is told from there, its end included.
    case done = "jarvis.done"
    case stopped = "jarvis.stopped"
    case failed = "jarvis.failed"
    /// The owner lets Jarvis listen while other apps are used, and it does not any more: something
    /// took the microphone (a call, another app), and iOS opens it again in front only. Not after a
    /// lock, which always ends it (`ListeningNotice`).
    case notListening = "jarvis.not-listening"
    /// A device was let in, or may do more: the owner hears of it, whoever held the phone then
    /// (`RemoteControlService`).
    case devicePaired = "jarvis.device-paired"
    case deviceMayMore = "jarvis.device-may-more"

    /// The ones that tell of an end.
    static let ends: [OwnerNotice] = [.done, .stopped, .failed]
    /// The ones that tell of a run itself. Only the newest of them is true.
    static let ofARun: [OwnerNotice] = [.startsSoon, .goesOnSoon, .inTheWay] + ends

    /// `nil` for a run that goes on.
    static func end(_ phase: RunActivityState.Phase) -> OwnerNotice? {
        switch phase {
        case .working, .resting, .cooling, .needsOK, .needsUnlock, .needsYou: nil
        case .done: .done
        case .stopped: .stopped
        case .failed: .failed
        }
    }

    /// What the notification's identifier begins with.
    public var identifier: String { rawValue }

    public var text: String {
        switch self {
        case .needsYourOK: "Jarvis needs your OK."
        case .interrupted: "Jarvis was interrupted. Open it to see how far it got."
        case .startsSoon: "Jarvis starts a task in 10 seconds. Open it to stop it."
        case .goesOnSoon: "Jarvis goes on with its task in 10 seconds. Open it to stop it."
        case .inTheWay: "A notification is in the way. Swipe it away, then Jarvis goes on."
        case .lowBattery: "Jarvis did not start a workflow: the battery is low. You can start it by hand."
        case .done: "Jarvis is done."
        case .stopped: "Jarvis stopped."
        case .failed: "Jarvis could not finish."
        case .notListening: "Jarvis does not hear you now. It listens again when you open it."
        case .devicePaired: "A device was paired with Jarvis. Look at Remote control."
        case .deviceMayMore: "A paired device may do more now. Look at Remote control."
        }
    }

    /// Whether the notification behind `identifier` shows while Jarvis is in front too. What the
    /// others say is on Jarvis's own screen then.
    public static func showsInFront(_ identifier: String) -> Bool {
        [devicePaired, deviceMayMore].contains { identifier.hasPrefix($0.identifier) }
    }

    /// The owner stops a run themselves: they need to see that it worked, not to be called. That
    /// Jarvis does not listen is told during their call, perhaps.
    public var makesSound: Bool { self != .stopped && self != .notListening }
}

/// The system's notifications. The app's adapter is `UNUserNotificationCenter`; it posts
/// nothing without the owner's permission and never asks for it.
public protocol NoticePort: Sendable {
    /// Shows `notice` after `delay` (at once for zero). It replaces one of the same kind that this
    /// Jarvis posted, shown or still waiting. One that a Jarvis before it left (iOS had ended it)
    /// stays beside it. `stops`: it has a button Stop, which stops that run and nothing else.
    func post(_ notice: OwnerNotice, after delay: Duration, stops run: String?) async
    /// Takes `notice` back, shown or still waiting, when this Jarvis posted it.
    func takeBack(_ notice: OwnerNotice) async
    /// Takes `notice` back, shown or still waiting, whoever posted it.
    func remove(_ notice: OwnerNotice) async
    /// Whether an owner who uses another app sees what is posted: Jarvis may post, and iOS shows it
    /// as a banner. (iOS does not say when a Focus holds it back.)
    func showsBanners() async -> Bool
}

/// Posts and removes `OwnerNotice`s in the order they were asked for. The system's calls take
/// a moment; sent side by side, a removal could overtake the post it was meant for and leave
/// "Jarvis needs your OK." on the lock screen after the question was answered. For each notice
/// only the newest wish counts.
@MainActor
public final class OwnerNotices {
    private enum Wish: Equatable {
        case gone
        case takenBack
        /// `number` tells two posts apart: a new question alerts again.
        case shown(number: Int, after: Duration, stops: String?)
    }

    private let port: any NoticePort
    private var wishes: [OwnerNotice: Wish] = [:]
    private var carriedOut: [OwnerNotice: Wish] = [:]
    private var posts = 0
    private var working = false

    public init(port: any NoticePort) {
        self.port = port
    }

    public func post(_ notice: OwnerNotice, after delay: Duration = .zero, stops run: String? = nil) {
        posts += 1
        wishes[notice] = .shown(number: posts, after: delay, stops: run)
        carryOut()
    }

    /// Free when it is gone already; the first call after launch always reaches the system,
    /// which may still show one from a Jarvis that was closed.
    public func remove(_ notice: OwnerNotice) {
        wishes[notice] = .gone
        carryOut()
    }

    /// Only what this Jarvis posted: what one before it had to say stays. Free when there is
    /// nothing.
    public func takeBack(_ notice: OwnerNotice) {
        guard case .shown = wishes[notice] else { return }
        wishes[notice] = .takenBack
        carryOut()
    }

    /// Whether everything asked for has reached the system.
    public var isSettled: Bool { !working && next == nil }

    /// Whether an owner who uses another app sees what is posted.
    public func areSeen() async -> Bool { await port.showsBanners() }

    private var next: (OwnerNotice, Wish)? {
        for notice in OwnerNotice.allCases {
            if let wish = wishes[notice], wish != carriedOut[notice] { return (notice, wish) }
        }
        return nil
    }

    private func carryOut() {
        guard !working, next != nil else { return }
        working = true
        Task { @MainActor in
            while let (notice, wish) = next {
                carriedOut[notice] = wish
                switch wish {
                case .gone: await port.remove(notice)
                case .takenBack: await port.takeBack(notice)
                case .shown(_, let delay, let run): await port.post(notice, after: delay, stops: run)
                }
            }
            working = false
        }
    }
}
