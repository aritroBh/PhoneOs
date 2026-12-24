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

/// What the runner says about its own start, handed to Jarvis beside the key when it opens it
/// (`RunnerHost`): three times on the clock both processes read. Only numbers.
public struct RunnerStart: Sendable, Equatable {
    /// The variable in the launch environment.
    public static let environmentVariable = "JARVIS_RUNNER_START"

    /// When its process started; 0 when it could not find out.
    public var processMs: UInt64
    /// When its test began. The test framework lets a test begin only once the runner's app is in
    /// the back.
    public var readyMs: UInt64
    /// When it opened Jarvis.
    public var openedMs: UInt64

    public init(processMs: UInt64, readyMs: UInt64, openedMs: UInt64) {
        self.processMs = processMs
        self.readyMs = readyMs
        self.openedMs = openedMs
    }

    /// Reads the variable; `nil` when it is not there or not three numbers in their order.
    public init?(environment: [String: String]) {
        guard let text = environment[Self.environmentVariable], text.utf8.count <= 64 else { return nil }
        let parts = text.split(separator: " ", omittingEmptySubsequences: false)
        let numbers = parts.compactMap { UInt64($0) }
        guard parts.count == 3, numbers.count == 3, numbers[0] <= numbers[1], numbers[1] <= numbers[2] else { return nil }
        self.init(processMs: numbers[0], readyMs: numbers[1], openedMs: numbers[2])
    }

    public var environment: [String: String] {
        [Self.environmentVariable: "\(processMs) \(readyMs) \(openedMs)"]
    }
}
