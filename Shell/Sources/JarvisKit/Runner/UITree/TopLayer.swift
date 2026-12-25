import Foundation
import JarvisCore

/// Which process's tree is on top of the screen: the one decision the in-process XCUITest
/// runner (`XCUITestPhoneRunner`, Mac only) uses for its snapshot, for `frontBundleId()` and
/// for the check next to every gesture (docs/ARCHITECTURE.md, *Swift shell*, the top layer).
///
/// What real trees showed (iOS 26.5 simulator, probe runs 134 and 135): a system alert (the
/// notification permission prompt, the web sign-in consent prompt) is in SpringBoard's tree
/// only, while the app below stays in the foreground; Spotlight is its own process
/// (`com.apple.Spotlight`) whose tree holds the field and the results, while SpringBoard's
/// shows only the status bar. Reading "the known app in front, else SpringBoard" missed both.
///
/// The runner gathers the inputs with cheap XCUITest queries on the OS's processes
/// (SpringBoard's alerts, Spotlight's application state) and never reads the front app's
/// tree for it; this type only decides, so the decision is tested on Linux.
public enum TopLayer {
    /// SpringBoard's bundle id.
    public static let springBoard = "com.apple.springboard"
    /// Spotlight's bundle id (its own process on iOS 26).
    public static let spotlight = "com.apple.Spotlight"
    /// The identifier of Spotlight's search field (probe runs 134 and 135).
    public static let spotlightFieldIdentifier = "SpotlightSearchField"

    /// What is on top, and why.
    public struct Decision: Sendable, Equatable {
        /// The bundle id whose tree is read and against which a command's `expect` is checked.
        public var bundleId: String
        /// When the top layer is a SpringBoard alert over an app: that app (the foreground
        /// reading). `nil` otherwise, and for an alert over the Home Screen.
        public var alertOver: String?
        /// Top layer is a SpringBoard alert.
        public var systemAlert: Bool
        /// The system surface on top (`SystemSurface`; the bundle id is then
        /// `FrontApp.unidentified`), `nil` otherwise.
        public var surface: SystemSurface?
        /// When a surface is on top over an app: that app (the foreground reading). `nil`
        /// otherwise, and for a surface over SpringBoard.
        public var surfaceOver: String?
        /// Top layer is a sheet of a system process that only the owner may act on (Face ID, a
        /// purchase): `bundleId` is that process. The runner reports the application node
        /// alone, without a screenshot: nothing on the sheet is read.
        public var ownerSheet: Bool

        public init(bundleId: String, alertOver: String? = nil, systemAlert: Bool = false,
                    surface: SystemSurface? = nil, surfaceOver: String? = nil, ownerSheet: Bool = false) {
            self.bundleId = bundleId
            self.alertOver = alertOver
            self.systemAlert = systemAlert
            self.surface = surface
            self.surfaceOver = surfaceOver
            self.ownerSheet = ownerSheet
        }

        /// The observation note that says what the top layer is when it is not the
        /// foreground reading (`nil` when it is).
        public var note: String? {
            if systemAlert {
                if let over = alertOver {
                    return "a system alert (SpringBoard's) is up over \(over): this observation is SpringBoard's tree, the alert"
                }
                return "a system alert (SpringBoard's) is up: this observation is SpringBoard's tree, the alert"
            }
            if let surface {
                return surface.note(over: surfaceOver)
            }
            if ownerSheet {
                return "a sheet of \(bundleId) is in front: it is the owner's, nothing on it is read"
            }
            if bundleId == TopLayer.spotlight {
                return "Spotlight (\(TopLayer.spotlight)) is in front: this observation is Spotlight's tree"
            }
            if FrontApp.isUnidentified(bundleId) {
                return FrontApp.unidentifiedNote
            }
            return nil
        }
    }

    /// What SpringBoard shows when it is the foreground reading (asked of its tree only then,
    /// and only when no alert and no Spotlight is up: `FrontApp`).
    public enum SpringBoardShows: Sendable, Equatable {
        /// Its Home Screen (`FrontApp.homeScreenShowing`).
        case homeScreen
        /// The phone is locked (the lock verdict, `LockJudge`): the lock screen.
        case lockScreen
        /// Neither: an app the runner cannot identify is in front.
        case other
    }

    /// The top layer:
    /// 1. a SpringBoard alert is up → SpringBoard (the alert), over `foreground`;
    /// 2. else a system surface is up (Control Centre, Notification Centre, the App Switcher:
    ///    `SystemSurface`) → `FrontApp.unidentified` with the surface named, over
    ///    `foreground`: nothing of it is read, every input on it asks, typing is refused,
    ///    Home dismisses it;
    /// 3. else a system process that only the owner may act on shows its sheet
    ///    (`systemSheet`) → that process, over whatever is below;
    /// 4. else Spotlight is in front → `com.apple.Spotlight`;
    /// 5. else, `foreground` being SpringBoard: SpringBoard while it shows its Home Screen or
    ///    the lock screen, else `FrontApp.unidentified` (an app Jarvis cannot identify is in
    ///    front: fail closed, never "the Home Screen");
    /// 6. else `foreground` (the identified app in front).
    ///
    /// The order is what is drawn above what: an alert's window is above every other
    /// SpringBoard window (an alert over Control Centre is still an alert, and it is what a
    /// touch reaches); the surfaces are SpringBoard's windows over every app, Spotlight's
    /// process included (Control Centre and Notification Centre are pulled down over it);
    /// Spotlight is over the Home Screen and the app it was pulled over.
    ///
    /// - Parameters:
    ///   - systemAlertUp: SpringBoard's tree holds an alert (a query on SpringBoard).
    ///   - systemSurface: the system surface SpringBoard's tree shows, if any
    ///     (`SystemSurface.up`).
    ///   - systemSheet: the system process whose sheet is up, one of the core's list
    ///     (`systemSheetProcesses()`), if any (`ownerSheet(inFront:)`).
    ///   - spotlightInFront: Spotlight runs in the foreground and shows its search field
    ///     (queries on the Spotlight process).
    ///   - foreground: the runner's foreground reading (never empty; SpringBoard when no
    ///     app in front was identified).
    ///   - springBoard: what SpringBoard shows; consulted only in case 5. A runner that did
    ///     not read it passes `.other` (fail closed).
    public static func decide(systemAlertUp: Bool, systemSurface: SystemSurface? = nil, systemSheet: String? = nil,
                              spotlightInFront: Bool, foreground: String, springBoard shows: SpringBoardShows) -> Decision {
        let over = isSpringBoard(foreground) ? nil : foreground
        if systemAlertUp {
            return Decision(bundleId: springBoard, alertOver: over, systemAlert: true)
        }
        if let systemSurface {
            return Decision(bundleId: FrontApp.unidentified, surface: systemSurface, surfaceOver: over)
        }
        if let systemSheet {
            return Decision(bundleId: systemSheet, ownerSheet: true)
        }
        if spotlightInFront {
            return Decision(bundleId: spotlight)
        }
        if isSpringBoard(foreground) {
            switch shows {
            case .homeScreen, .lockScreen: return Decision(bundleId: springBoard)
            case .other: return Decision(bundleId: FrontApp.unidentified)
            }
        }
        return Decision(bundleId: foreground)
    }

    /// The process of the core's list (`systemSheetProcesses()`) among the processes that are in
    /// front now, in the list's own spelling; `nil` when none is.
    public static func ownerSheet(inFront active: [String?]) -> String? {
        let up = Set(active.compactMap { $0?.lowercased() })
        return systemSheetProcesses().first { up.contains($0.lowercased()) }
    }

    /// Whether `bundleId` is SpringBoard (case and surrounding spaces ignored).
    public static func isSpringBoard(_ bundleId: String) -> Bool {
        bundleId.trimmingCharacters(in: .whitespaces).caseInsensitiveCompare(springBoard) == .orderedSame
    }
}

/// A notification banner over an app (iOS 26.5, probe run 134: `banner_springboard.txt`, the
/// banner is `Other(Type83) id=NotificationShortLookView frame {8, 59, 424, 66}` in
/// SpringBoard's tree; `banner_front_settings.txt`, nothing of it in the front app's tree): a
/// tap near the top of the app can land on the banner and open the notifying app.
///
/// The runner adds to the front app's typed tree one synthetic node per banner
/// (`node(frame:)`): the banner's frame in screen points, a control role, no label, value or
/// identifier, disabled, not hittable — the shape of the core's Home Screen stubs — so the
/// core's covered-control rule marks what lies under it "(covered)" and refuses taps there,
/// and nothing of the notification's text reaches the model. At touch time a point inside a
/// banner that the command's look did not hold is refused (`refuses`).
public enum BannerCover {
    /// The OS's identifier of the banner node.
    public static let identifier = "NotificationShortLookView"

    /// The frames of every banner in SpringBoard's raw tree, in screen points. Some
    /// SpringBoard windows report their frames in pixels (`{1320, 2868}` on a 440 × 956 pt
    /// screen, the same capture): each banner's frame is converted by the window that holds
    /// it (`points(_:window:screen:)`), with SpringBoard's application frame as the screen.
    public static func frames(inSpringBoard raw: RawElement) -> [Rect] {
        let screen = raw.frame
        var out: [Rect] = []
        var stack: [(RawElement, Rect)] = [(raw, screen)]
        while let (e, window) = stack.popLast() {
            let here = e.elementType == XCUIElementTypeCode.window ? e.frame : window
            if e.identifier == identifier {
                out.append(points(e.frame, window: here, screen: screen))
                continue
            }
            for c in e.children.reversed() { stack.append((c, here)) }
        }
        return out
    }

    /// `frame` in screen points, given the frame of the window that holds it and the
    /// screen's frame in points (SpringBoard's application element). A window whose size is
    /// the screen's times one factor greater than 1 (both sides, within 1 %) reports pixels:
    /// the frame is divided by that factor. Otherwise it is returned as it is (a frame is
    /// never scaled by a constant).
    public static func points(_ frame: Rect, window: Rect, screen: Rect) -> Rect {
        guard screen.width > 0, screen.height > 0, window.width > 0, window.height > 0 else { return frame }
        let sx = window.width / screen.width
        let sy = window.height / screen.height
        guard sx > 1.01, abs(sx - sy) <= 0.01 * sx else { return frame }
        return Rect(x: frame.x / sx, y: frame.y / sx, width: frame.width / sx, height: frame.height / sx)
    }

    /// The synthetic node that stands for a banner in the front app's tree.
    public static func node(frame: Rect) -> UiNode {
        UiNode(
            role: .button, label: nil, value: nil, identifier: nil, placeholder: nil,
            frame: frame, enabled: false, visible: true, hittable: false,
            focused: false, selected: false, secure: false, children: []
        )
    }

    /// `root` with one `node(frame:)` per banner appended as its last children (drawn over
    /// everything else in the app's tree).
    public static func covering(_ root: UiNode, banners: [Rect]) -> UiNode {
        guard !banners.isEmpty else { return root }
        var out = root
        out.children += banners.map { node(frame: $0) }
        return out
    }

    /// The point a command touches first, if it touches the screen: a tap's or long press's
    /// point, a swipe's start, a key's place on the keyboard. Typing touches nothing.
    public static func touchPoint(_ command: RunnerCommand) -> (x: Double, y: Double)? {
        switch command {
        case .tap(let x, let y): return (x, y)
        case .longPress(let x, let y, _): return (x, y)
        case .swipe(let from, _, _): return (from.x, from.y)
        case .touchKey(_, let x, let y): return (x, y)
        default: return nil
        }
    }

    /// Whether a touch at (`x`, `y`) is refused: a banner up now (`banners`, points) holds
    /// the point, and the look the command was planned on held no banner at about that frame
    /// (`planned`, the synthetic nodes the runner reported; 4 pt per edge tolerance, a
    /// banner settles as it slides in).
    public static func refuses(x: Double, y: Double, banners: [Rect], planned: [Rect]) -> Bool {
        banners.contains { b in
            contains(b, x, y) && !planned.contains { near($0, b) }
        }
    }

    static func contains(_ r: Rect, _ x: Double, _ y: Double) -> Bool {
        x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
    }

    static func near(_ a: Rect, _ b: Rect) -> Bool {
        let tolerance = 4.0
        return abs(a.x - b.x) <= tolerance && abs(a.y - b.y) <= tolerance
            && abs(a.width - b.width) <= tolerance && abs(a.height - b.height) <= tolerance
    }
}

/// How long the runner waits for a banner that is up. One that has outlived a whole wait is not
/// waited for again at the next touch: it stays until the owner swipes it away.
public struct BannerPatience: Sendable, Equatable {
    private var outlived = false

    public init() {}

    /// The wait for the banner that is up now.
    public func wait(_ most: Duration) -> Duration { outlived ? .zero : most }

    /// `left`: whether the banner went during the wait.
    public mutating func waited(left: Bool) { outlived = !left }

    /// No banner is up: the next one is a new one.
    public mutating func noBanner() { outlived = false }
}

/// No event while a notification banner is up (Mac run 138, banner test C): XCUITest holds
/// every event it synthesizes while a banner is up — its interruption handling finds the
/// banner (`NotificationShortLookView`, "BannerNotification"), waits up to 15 s for it to go
/// ("Waiting 15.0s for … BannerNotification to not exist"), then synthesizes the event on
/// whatever is on the screen by then (a tap sent at 47.32 s was synthesized at 52.96 s). The
/// runner's check next to the touch would then be seconds older than the touch. So a command
/// that synthesizes an event is never sent while a banner is up: the runner waits for the
/// banner to go (at most `maxWait`, inside the server's command deadline) and answers that
/// nothing was done (`refusal`): stale when it went, so the caller looks again, and that the
/// notification stays when it did not (an app can have its banners stay until they are swiped
/// away; `BannerPatience`). What cannot be closed from XCUITest: a
/// banner (or an alert) that comes up between the runner's last check and XCUITest's own
/// event; a call that took longer than a held event explains (`heldNote`) is reported in the
/// next observation's notes.
public enum BannerGate {
    /// Longest wait for a banner to go before the stale answer: with the rest of a command's
    /// work (the keyboard wait, the queries) inside `JarvisRunnerTiming.serverCommand` (16 s).
    public static let maxWait: Duration = .seconds(10)
    /// How often the runner checks whether the banner has gone.
    public static let pollInterval: Duration = .milliseconds(300)

    /// Whether `command` makes XCUITest synthesize an event on an element (tap, long press,
    /// swipe, typing, a key typed into the app). Home is a device button
    /// (`XCUIDevice.press(.home)`), launching is `activate()`, a URL is opened by the system,
    /// a wait sends nothing: none of these is an element event.
    public static func synthesizesEvent(_ command: RunnerCommand) -> Bool {
        switch command {
        case .tap, .longPress, .swipe, .typeText, .touchKey:
            return true
        case .pressKey(let key):
            if case .home = key { return false }
            return true
        case .launchApp, .openUrl, .wait:
            return false
        }
    }

    /// Whether `command` may be sent now: never while a banner is up (`bannersUp`), whatever
    /// the point; else yes. (The point-under-a-banner refusal, `BannerCover.refuses`, is the
    /// special case kept for its message.)
    public static func mayProceed(_ command: RunnerCommand, bannersUp: Bool) -> Bool {
        !(bannersUp && synthesizesEvent(command))
    }

    /// The answer when a banner was up: nothing carried out. `bannerLeft`: it went during the
    /// wait, and only the screen has to be read again.
    public static func refusal(waited: Duration, bannerLeft: Bool) -> RunnerResult {
        RunnerResult(
            ok: false,
            error: "not carried out: a notification banner was up; the gesture was not carried out (waited "
                + "\(LockVerdict.seconds(waited)) for it to go, \(bannerLeft ? "it went" : "it was still up"))",
            failure: bannerLeft ? .stale : .bannerStays
        )
    }

    /// Fixed allowance (4 s) for one synthesized event: XCUITest's wait for the app to idle,
    /// the event and the return (a tap took well under 1 s in run 138's log when nothing
    /// interrupted it; the held one 5.6 s, and XCUITest waits up to 15 s for a banner, whose
    /// own life is about 5 s).
    public static let eventAllowance: Duration = .seconds(4)

    /// How long `command` takes by itself beyond `eventAllowance`: a long press its
    /// duration; a swipe its 0.05 s press plus 1 s for XCTest's drag; typing 0.2 s per
    /// character.
    public static func ownDuration(_ command: RunnerCommand) -> Duration {
        switch command {
        case .longPress(_, _, let ms):
            return .milliseconds(Int(min(ms, 60_000)))
        case .swipe:
            return .milliseconds(1_050)
        case .typeText(let text):
            return .milliseconds(200 * min(text.count, 10_000))
        default:
            return .zero
        }
    }

    /// The note for a synthesizing call that took `elapsed`, when that is longer than a held
    /// event explains and a normal one does not (`eventAllowance` + `ownDuration`); `nil`
    /// otherwise, and for commands that synthesize no event.
    public static func heldNote(_ command: RunnerCommand, elapsed: Duration) -> String? {
        guard synthesizesEvent(command) else { return nil }
        let limit = eventAllowance + ownDuration(command)
        guard elapsed > limit else { return nil }
        return "the gesture was held \(LockVerdict.seconds(elapsed)) by the system (more than the \(LockVerdict.seconds(limit)) it takes); the screen may have changed before it landed"
    }
}

extension RunnerResult {
    /// The command was refused because a notification banner now covers the point it
    /// touches and the look it was planned on did not show that banner (`BannerCover`);
    /// nothing was carried out.
    public static func staleBanner(expected: String) -> RunnerResult {
        RunnerResult(
            ok: false,
            error: "not carried out: a notification banner now covers the point, and the command was planned on \(expected) without it",
            failure: .stale
        )
    }
}
