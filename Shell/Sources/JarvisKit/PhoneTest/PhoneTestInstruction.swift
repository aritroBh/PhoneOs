import Foundation

/// What only the owner can do. A test that goes well has the first two, and the report at the
/// end; the others come when something did not.
public enum PhoneTestInstruction: Sendable, Equatable {
    /// `isRunning`: a runner answers already, so it has to be closed first.
    case startRunner(isRunning: Bool)
    case lock
    /// There is no runner to open another app.
    case goHome
    /// Jarvis has to be in front, and there is no runner to bring it there.
    case openJarvis

    public var title: String {
        switch self {
        case .startRunner: "Start the runner"
        case .lock: "Lock and unlock"
        case .goHome: "Go to the Home Screen"
        case .openJarvis: "Stay in Jarvis"
        }
    }

    public var text: String {
        switch self {
        case .startRunner(isRunning: true):
            "Open the app switcher and push \(RunnerReadiness.appName) away. Then tap its icon on the Home Screen. If the iPhone asks for your passcode, enter it. Jarvis comes back by itself; if it does not within a minute, open it."
        case .startRunner(isRunning: false):
            "Go to the Home Screen and tap \(RunnerReadiness.appName). If the iPhone asks for your passcode, enter it. Jarvis comes back by itself; if it does not within a minute, open it."
        case .lock:
            "Press the side button. Count to twenty. Unlock the iPhone."
        case .goHome:
            "Go to the Home Screen now and leave the iPhone alone. A notification tells you when the test is done."
        case .openJarvis:
            "The next step needs Jarvis in front."
        }
    }

    /// The button for going on without it; `nil` when the step waits for nothing else.
    public var leaveOut: String? {
        switch self {
        case .startRunner: "Go on without the runner"
        case .lock, .goHome: "Leave this out"
        case .openJarvis: nil
        }
    }
}
