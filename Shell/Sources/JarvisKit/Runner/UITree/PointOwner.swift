import Foundation
import JarvisCore

/// Whose element lies at a point of the screen, compared with the app the runner takes for the
/// one in front.
///
/// The runner knows that app from its state, and iOS can go on calling an app "foreground" for
/// seconds after the Home Screen is up (docs/research/iphone/what-it-means.md, 1.12). A touch
/// planned on that app would then open whatever icon is there. What lies at the point of the
/// touch is asked directly before the event, and believed over the state.
public enum PointOwner: Sendable, Equatable {
    /// The app that is taken for the one in front.
    case expected
    /// SpringBoard: the Home Screen, an alert, a banner, the status bar, the line at the bottom.
    case springBoard
    /// Another app that iOS counts as active.
    case another
    /// A process that iOS shows inside an app: a keyboard, a web page, a picker.
    case part
    /// iOS did not tell.
    case unknown

    /// `hit`: the process of the element at the point; `app` and `springBoard`: the processes of
    /// those; `active`: of all apps iOS counts as active, asked only when it matters.
    public init(hit: Int32?, app: Int32?, springBoard: Int32?, active: () -> [Int32]) {
        guard let hit, let app else {
            self = .unknown
            return
        }
        if hit == app {
            self = .expected
        } else if hit == springBoard {
            self = .springBoard
        } else {
            self = active().contains(hit) ? .another : .part
        }
    }

    /// The status bar is SpringBoard's over every app, and so is the line at the bottom. Neither
    /// takes a touch away from an app that draws under it.
    static let top = 64.0
    static let bottom = 34.0

    /// The answer to a command whose touch would begin at height `y`, when the element there is
    /// not of `app`, the app it is meant for; `nil` when nothing speaks against it.
    public func refusal(for app: String, y: Double, screen: Size?) -> RunnerResult? {
        let whose: String
        switch self {
        case .expected, .part, .unknown:
            return nil
        case .another:
            whose = "another app is"
        case .springBoard:
            // On the Home Screen, in Spotlight and over an app without a name SpringBoard is
            // what is expected, or at least no surprise.
            let isApp = !TopLayer.isSpringBoard(app) && app != TopLayer.spotlight && !FrontApp.isUnidentified(app)
            guard isApp, y >= Self.top, screen.map({ y <= $0.height - Self.bottom }) ?? true else { return nil }
            whose = "the Home Screen or something else of iOS is"
        }
        return RunnerResult(ok: false, error: "not carried out: \(whose) at this point of the screen, not \(app), which the command was planned on",
                            failure: .stale)
    }

    /// Whether an app is really on the screen, which `ask` tells at up to three points of it.
    /// One element of its own is enough. When there is none, an element of SpringBoard or of
    /// another app says no; without either nobody knows, and the app's state is believed.
    public static func isOnScreen(_ screen: Size, _ ask: (_ x: Double, _ y: Double) -> PointOwner) -> Bool {
        var elsewhere = false
        for part in [0.5, 0.25, 0.75] {
            switch ask(screen.width / 2, screen.height * part) {
            case .expected: return true
            case .springBoard, .another: elsewhere = true
            case .part, .unknown: break
            }
        }
        return !elsewhere
    }
}
