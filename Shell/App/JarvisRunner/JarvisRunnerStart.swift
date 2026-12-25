import UIKit
import JarvisKit

/// The first code of the runner. XCTest makes one object of a test bundle's principal class
/// (NSPrincipalClass in its Info.plist) as soon as it has loaded the bundle: before it asks for
/// the passcode, before it waits for the app to leave the front, and before any test. What has
/// to happen in that time is here.
@objc(JarvisRunnerStart)
final class JarvisRunnerStart: NSObject {
    /// On an iPhone the runner serves whenever it is started. In the simulator it serves only
    /// when `JARVIS_RUNNER_SERVE=1` is in its environment (the JarvisRunner scheme sets it).
    static var serves: Bool {
        #if targetEnvironment(simulator)
        ProcessInfo.processInfo.environment["JARVIS_RUNNER_SERVE"] == "1"
        #else
        true
        #endif
    }

    /// The runner's screen, there from the first moment: the owner reads why the iPhone asks for
    /// the passcode while it asks.
    @MainActor static let screen = RunnerScreen()
    /// Whether iOS still lets the runner see the screen and tap.
    static let permission = AutomationPermission()

    @MainActor private static var begun = false
    @MainActor private static var leaving: Task<Void, Never>?
    @MainActor private static var extraTime = UIBackgroundTaskIdentifier.invalid

    override init() {
        super.init()
        RunnerLog.say("its first code runs\(Self.serves ? "" : ", and it does not serve")")
        guard Self.serves else { return }
        Self.keepNoPictures()
        Task { @MainActor in Self.leaveTheFront() }
    }

    /// XCTest films a UI test and keeps pictures of its steps by default. This one runs for days,
    /// and what is on the screen must not be stored anywhere. XCTest reads these three from the
    /// runner app's own defaults (undocumented; other long-running runners set the same names).
    /// They stay set for the next start.
    static func keepNoPictures() {
        for name in ["DisableScreenshots", "DisableDiagnosticScreenshots", "DisableDiagnosticScreenRecordings"] {
            UserDefaults.standard.set(true, forKey: name)
        }
    }

    /// The test runs: XCTest is through with its start. From here on the app stays where the
    /// owner puts it.
    @MainActor
    static func testHasBegun() {
        begun = true
        leaving?.cancel()
        leaving = nil
        endExtraTime()
    }

    // MARK: - Out of the front

    @MainActor
    private static func leaveTheFront() {
        guard !begun, leaving == nil else { return }
        _ = screen
        leaving = Task { await RunnerBackgrounding().run(place: { place() }, leave: { leave() }) }
    }

    @MainActor
    private static func place() -> AppPlace {
        guard let app = UIApplication.ifThere else { return .covered }
        switch app.applicationState {
        case .background: return .background
        // A scene that is in front and inactive has the question for the passcode over it.
        case .active: return app.connectedScenes.contains { $0.activationState == .foregroundInactive } ? .covered : .front
        default: return .covered
        }
    }

    /// The Home Screen comes to the front, as if the owner had swiped up. No public call does
    /// this; like everything private in the runner it is looked up by name, and left out when it
    /// is not there.
    @MainActor
    private static func leave() {
        let suspend = NSSelectorFromString("suspend")
        guard let app = UIApplication.ifThere, app.responds(to: suspend) else { return }
        RunnerLog.say("leaving the front, so that XCTest can start")
        // iOS stops an app a few seconds after it left the front. XCTest keeps its runner awake
        // in a way of its own, but may not have got there yet.
        if extraTime == .invalid {
            extraTime = app.beginBackgroundTask(withName: "runner start") {
                MainActor.assumeIsolated { endExtraTime() }
            }
        }
        app.perform(suspend)
    }

    @MainActor
    private static func endExtraTime() {
        guard extraTime != .invalid else { return }
        UIApplication.ifThere?.endBackgroundTask(extraTime)
        extraTime = .invalid
    }
}
