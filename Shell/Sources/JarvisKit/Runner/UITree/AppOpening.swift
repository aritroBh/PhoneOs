import Foundation

/// What the runner does while an app that it opened is not in front yet.
///
/// XCTest waits for nothing but the app itself, up to a minute. Two things come in between
/// (docs/research/iphone/xcuitest-speed.md): Apple's apps show a page about privacy at their
/// first start, from a process of its own, and the app stays behind it; and one other project
/// saw XCTest's way of opening an app fail at once on iOS 27.
public struct AppOpening: Sendable, Equatable {
    public enum Step: Sendable, Equatable {
        /// Ready for a look: the app is in front, or what iOS has put before it.
        case isThere
        case wait
        /// Open it once more, past XCTest.
        case otherWay
        case giveUp
    }

    /// The process of Apple's page about privacy.
    public static let privacyPage = "com.apple.PDUIApp"
    /// So long XCTest's way gets alone. An app that starts slowly is not hurt by the other one.
    public static let patience: Duration = .seconds(5)

    private let limit: Duration
    private var triedOtherWay = false

    /// `limit`: from the beginning of the command.
    public init(limit: Duration) {
        self.limit = limit
    }

    /// `front`: the app iOS calls active, if it says. `alert`: a question of iOS is up. `waited`:
    /// since the command began.
    public mutating func next(isInFront: Bool, front: String?, alert: Bool, waited: Duration) -> Step {
        if isInFront || alert || front == Self.privacyPage { return .isThere }
        if waited >= limit { return .giveUp }
        guard waited >= Self.patience, !triedOtherWay else { return .wait }
        triedOtherWay = true
        return .otherWay
    }
}
