import Foundation
import Synchronization

/// Where Jarvis's own runner stands, seen from the app: what the Apps screen shows, and what a
/// setup screen needs to know. One case per thing the owner would do differently.
public enum RunnerReadiness: Sendable, Equatable {
    /// Not looked yet.
    case unknown
    /// It answered and proved the key: Jarvis can read the screen and tap.
    case ready
    /// This phone has no key: the runner has not been started since Jarvis was installed.
    case neverStarted
    /// There is a key, but nothing listens: the runner is not running.
    case notRunning
    /// Something accepts the connection and then says nothing: the runner's process is there
    /// but asleep, or busy for longer than Jarvis waits.
    case silent
    /// It proved the key and waits for an app that does not answer (`RunnerCalls`).
    case stuck
    /// Something accepts every connection and closes it at once: another app keeps the runner
    /// busy, or holds its port.
    case busy
    /// Something answers and cannot prove the key: the runner was started again and Jarvis did
    /// not get its new key, or another app holds the port. Nothing it says is used.
    case wrongKey
    /// It proved the key and then the protocol broke: the two apps are from different builds.
    case otherBuild
    /// The runner is there, but iOS no longer lets it see the screen and tap
    /// (`AutomationPermission`): the owner held both volume buttons, for example.
    case notAllowed
    /// It does not answer, and has not since iOS was updated (`JarvisSettings.know`): the update
    /// can have taken away what it needs to start.
    case iOSUpdated
    /// The runner is there and proved the key, but could not do what it was asked.
    case failing(String)

    public var isReady: Bool { self == .ready }

    /// Two or three words, for a status line.
    public var title: String {
        switch self {
        case .unknown: "Not checked"
        case .ready: "Connected"
        case .neverStarted: "Not started yet"
        case .notRunning: "Not running"
        case .silent: "Not answering"
        case .stuck: "Stuck"
        case .busy: "Kept busy"
        case .wrongKey: "Not recognised"
        case .otherBuild: "Another version"
        case .notAllowed: "Stopped by iOS"
        case .iOSUpdated: "iOS was updated"
        case .failing: "Has a problem"
        }
    }

    /// What it means and what to do about it, in one sentence for both ways of installing (from
    /// a Mac, or as `.ipa` files).
    public var explanation: String {
        switch self {
        case .unknown:
            "Jarvis has not looked for its runner yet."
        case .ready:
            "The runner answered and proved its key."
        case .neverStarted, .notRunning:
            "\(Self.open) on your Home Screen, and enter your passcode there if the iPhone asks for it; if it closes again, Control > Setup > Start the runner has the steps, for a Mac and for any other computer."
        case .silent:
            "\(Self.open) on your Home Screen once to wake it, then come back to Jarvis."
        case .stuck:
            "The runner is waiting for an app that does not answer: go to the Home Screen and come back; if that does not help, \(Self.restart), and if that does not help either, restart the iPhone."
        case .busy:
            "Another app on this iPhone keeps the runner busy: close apps you do not know in the app switcher; Jarvis goes on trying by itself."
        case .wrongKey:
            "\(Self.open) on your Home Screen and tap Open Jarvis there, so that Jarvis gets its new key; if this comes back, install both apps again from the same build."
        case .otherBuild:
            "The runner is from another version of Jarvis: install both apps again from the same build."
        case .notAllowed:
            "iOS has ended the runner's automation, as it does when you hold both volume buttons: \(Self.restart); if this comes back at once, switch on Enable UI Automation in Settings > Developer."
        case .iOSUpdated:
            "\(Self.open) on your Home Screen, because iOS was updated and the runner has not answered since; if it closes again, it may have to be installed again, and Control > Setup > Get the runner back has the steps, for a Mac and for any other computer."
        case .failing(let why):
            "Something is wrong with the runner (\(why)): \(Self.restart)."
        }
    }

    /// The runner's app as the owner sees it on the Home Screen.
    public static let appName = "JarvisRunner-Runner"
    private static let open = "Open the app \(appName)"
    /// Opening the icon of an app that still runs only shows it.
    private static let restart = "close \(appName) in the app switcher, then open it again"

    /// The status for the outcome of one cheap authenticated request (`nil`: it was answered).
    public init(_ error: (any Error)?) {
        guard let error else {
            self = .ready
            return
        }
        switch JarvisRunnerClient.mapped(error, authenticated: true) {
        case .notProvisioned: self = .neverStarted
        case .unreachable: self = .notRunning
        case .timedOut: self = .silent
        case .busy: self = .stuck
        case .turnedAway: self = .busy
        case .unauthenticated: self = .wrongKey
        case .protocolError: self = .otherBuild
        case .runnerFailed(let why): self = why == AutomationPermission.Missing().description ? .notAllowed : .failing(why)
        }
    }
}

extension JarvisSettings {
    /// What a look at Jarvis's own runner `found`, as the owner is told it on a phone with this
    /// iOS. The iOS under a runner that answers is remembered; one that is gone since an update
    /// needs other steps than one that was only closed.
    public mutating func know(_ found: RunnerReadiness, on phone: PhoneVersion) -> RunnerReadiness {
        switch found {
        case .ready:
            runnerAnsweredOn = phone
        case .notRunning, .silent:
            if let last = runnerAnsweredOn, last != phone { return .iOSUpdated }
        case .unknown, .neverStarted, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .iOSUpdated, .failing:
            break
        }
        return found
    }
}

/// Looks for Jarvis's own runner for as long as it runs, so that Jarvis finds it by itself when
/// it comes up and notices when it goes. The app runs it while it is in front.
public struct RunnerWatch: Sendable {
    /// Between two looks while the runner is missing: the owner is waiting for it. A look at a
    /// port nobody listens on is refused at once and costs next to nothing.
    public static let whileMissing: Duration = .seconds(3)
    /// Between two looks while it is there. Shorter than the idle time after which the runner
    /// closes a connection (`JarvisRunnerTiming`), so the look goes over the open one.
    public static let whileReady: Duration = .seconds(15)

    private let probe: @Sendable () async throws -> Void
    private let sleep: @Sendable (Duration) async -> Void

    /// `probe`: one cheap authenticated request to the runner (it throws when that failed).
    public init(probe: @escaping @Sendable () async throws -> Void, sleep: (@Sendable (Duration) async -> Void)? = nil) {
        self.probe = probe
        self.sleep = sleep ?? { try? await Task.sleep(for: $0) }
    }

    /// One look.
    public func look() async -> RunnerReadiness {
        do {
            try await probe()
            return .ready
        } catch {
            return RunnerReadiness(error)
        }
    }

    /// For a Jarvis whose tasks use the other runner: nothing to report, but its own runner may
    /// have brought it to the front and starts it again when it does not show that it has the key
    /// (`RunnerHost`). So it looks until it has found the runner, for as long as that waits.
    public func showItself() async {
        var waited = Duration.zero
        while !Task.isCancelled, await !look().isReady, waited < RunnerHost.answerWait {
            await sleep(Self.whileMissing)
            waited += Self.whileMissing
        }
    }

    /// Looks, reports and waits, until the task is cancelled. `skip` is asked before a look that
    /// follows one that found the runner: while a task runs it uses the runner itself, and more
    /// looks would only get in its way. Without such a look nothing is skipped. A runner that
    /// brought Jarvis to the front takes a look as the sign that Jarvis has its key; a Jarvis
    /// that stays silent is started again (`RunnerHost`), and the task with it.
    public func run(
        skip: (@Sendable () async -> Bool)? = nil,
        report: @escaping @Sendable (RunnerReadiness) async -> Void
    ) async {
        var last = RunnerReadiness.unknown
        while !Task.isCancelled {
            var skipped = false
            if last.isReady, let skip { skipped = await skip() }
            if !skipped {
                let now = await look()
                // A look that was cut short because the app left the front says nothing.
                if Task.isCancelled { return }
                last = now
                await report(now)
            }
            await sleep(last.isReady ? Self.whileReady : Self.whileMissing)
        }
    }
}
