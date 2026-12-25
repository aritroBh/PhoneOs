import Foundation

/// Why Jarvis is about to take the phone although nobody has just touched it for that.
///
/// It says nothing about whose words a run has (`TaskOrigin`): a schedule runs the owner's own
/// words, and nobody touched the phone for it. So it opens no gate; it only decides whether the
/// owner is told first and where the run begins (`Entrance`).
public enum UnaskedRun: Sendable, Equatable, CaseIterable {
    /// A schedule came due.
    case schedule
    /// "Run Jarvis workflow": a Shortcuts automation, a shortcut or Siri. iOS does not say which.
    case shortcut
    /// "Ask Jarvis" (Siri, the Action button, a shortcut): iOS has opened Jarvis for it.
    case siri
    /// A paired device.
    case device
    /// The microphone heard it.
    case voice
    /// A run goes on after the owner had the phone for a while: after an unlock, a suspension or
    /// a Wait step.
    case goingOn
    /// The owner typed it while another task ran, and that one has ended (`WaitingRequests`). With
    /// Jarvis in front nothing has to be said.
    case next
}

extension TaskOrigin {
    /// What began a run with this origin, as far as the origin says it. The owner's words may
    /// come from a touch, a schedule or Siri: whoever starts such a run says which.
    public var unasked: UnaskedRun? {
        switch self {
        case .owner, .workflow: nil
        case .remote: .device
        case .voice: .voice
        }
    }
}

/// What came of telling the owner that Jarvis is about to take the phone (`Entrance.tellFirst`).
public enum Told: Sendable, Equatable {
    /// They knew and had the time to stop it.
    case told
    /// Nobody can be told now: the phone is locked, or Jarvis was suspended meanwhile. The run
    /// does nothing yet and asks again.
    case notNow
    /// No notification can be shown, only Jarvis's own page can tell: it comes to the front, and
    /// the question is asked once more.
    case needsOwnPage
}

/// How a run takes the phone: what `SessionDriver` does before a look that begins the run, or
/// goes on with it after the owner had the phone.
public struct Entrance: Sendable {
    /// Why nobody touched the phone for this run just now; `nil`: somebody did, and is not told.
    public var unasked: UnaskedRun?
    /// The run does not mean the app in front: Jarvis comes to the front first. Its own page is
    /// neither read nor shown to the model, so nothing of that app gets into the task, leaving it
    /// asks no question, and an app the owner keeps from Jarvis does not end the run.
    public var startsOnOwnPage: Bool
    /// The run means the app in front as it is (a workflow step that says so), whatever that is.
    /// Every other run can meet an app it does not mean, a spoken one behind whatever is open: the
    /// core then goes by its words (`SessionConfig.frontAppByChance`).
    public var meansFrontApp: Bool
    /// Jarvis's own bundle id; `nil` while it is not known, or when opening an app that runs
    /// could restart it (`PhoneRunner.opensAppsAsTheyAre`): then the run begins with the app in
    /// front.
    public var ownBundleId: String?
    /// Tells the owner and returns when they had the time to stop the run. Stop cancels the task
    /// that waits for it. `nil`: nobody is told, and nothing waits.
    public var tellFirst: (@Sendable (UnaskedRun) async -> Told)?
    /// Called right before the run opens Jarvis's own app: who comes to the front next is not
    /// the owner.
    public var opensItself: (@Sendable () async -> Void)?

    public init(unasked: UnaskedRun? = nil, startsOnOwnPage: Bool = false, meansFrontApp: Bool = false, ownBundleId: String? = nil,
                tellFirst: (@Sendable (UnaskedRun) async -> Told)? = nil, opensItself: (@Sendable () async -> Void)? = nil) {
        self.unasked = unasked
        self.startsOnOwnPage = startsOnOwnPage
        self.meansFrontApp = meansFrontApp
        self.ownBundleId = ownBundleId
        self.tellFirst = tellFirst
        self.opensItself = opensItself
    }
}
