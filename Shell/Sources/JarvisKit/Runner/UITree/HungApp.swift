import Foundation

/// What the runner does when the app in front gives no tree.
///
/// An app can hang for minutes. The request for its tree ends by itself (`BoundedReader`), so the
/// runner is free, but Jarvis sees nothing. The app gets some time first, because most come back.
/// Then the runner leaves it for the Home Screen, which can be read while the app hangs. When
/// that brings nothing either, Settings is opened past XCTest. After that only the owner can
/// help, and Jarvis hears why.
public struct HungApp: Sendable, Equatable {
    public enum Step: Sendable, Equatable {
        /// The app is starting: look again after `pause`.
        case lookAgain
        /// Tell Jarvis. It looks again itself, and gives up after a few looks in a row.
        case report
        case goHome
        case openSettings
    }

    /// So long an app may hang before the runner leaves it, counted from the beginning of the
    /// first look. Not longer than four looks take: then the core ends the task
    /// (`Policy::max_consecutive_failures`).
    public static let patience: Duration = .seconds(20)
    /// So long one look waits for an app that is starting.
    public static let start: Duration = .seconds(5)
    /// Between two tries at an app that is starting.
    public static let pause: Duration = .milliseconds(250)

    /// Goes to Jarvis in place of a screen.
    public struct Report: Error, Equatable, Sendable, CustomStringConvertible {
        public let description: String
    }

    private var app: String?
    private var sinceMs: UInt64 = 0
    private var wentHome = false
    private var openedSettings = false

    public init() {}

    /// A look that began at `lookBeganMs` got no tree from `app`.
    public mutating func gaveNoTree(_ app: String, _ why: TreeRequestFailure, lookBeganMs: UInt64, nowMs: UInt64) -> Step {
        if app != self.app {
            self = HungApp()
            self.app = app
            sinceMs = lookBeganMs
        }
        switch why {
        case .notThere:
            return nowMs &- lookBeganMs < Self.start.wholeMilliseconds ? .lookAgain : .report
        case .noAnswer:
            guard nowMs &- sinceMs >= Self.patience.wholeMilliseconds else { return .report }
            if !wentHome, app != TopLayer.springBoard {
                wentHome = true
                return .goHome
            }
            if !openedSettings {
                openedSettings = true
                return .openSettings
            }
            return .report
        case .tooDeep, .empty, .other:
            return .report
        }
    }

    /// A look got a tree, of whatever app.
    public mutating func gaveTree() {
        self = HungApp()
    }

    public func report(_ why: TreeRequestFailure, nowMs: UInt64) -> Report {
        let seconds = (nowMs &- min(nowMs, sinceMs)) / 1_000
        return Report(description: "\(app ?? "the app in front"): \(why)" + (why == .noAnswer ? " (\(seconds) s now)" : ""))
    }
}
