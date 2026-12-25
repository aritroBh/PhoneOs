import Foundation

/// The runner, the second app that does the tapping: started, answering, and of the same build
/// (`RunnerReadiness`, one authenticated request to it).
public struct RunnerCheck: ReadinessCheck {
    public let id = ReadinessCheckID.runner
    public let title: SetupText = "Runner"
    public let noun: SetupText = "the runner"
    public let purpose: SetupText = "A small second app that does the tapping and typing, because iOS lets no app do that in other apps."
    public let needs = ReadinessNeeds(required: [.task])
    /// Longer than the client takes to give up a connection, so its own answer (a runner that
    /// sleeps) comes first, and time for a runner to get back from what the task before left it
    /// with: a start right after Stop met one that was only busy.
    public let timeLimit = JarvisRunnerClient.Configuration().connectTimeout + .seconds(3)
    public let unanswered = RunnerCheck.state(.silent)

    private let read: @Sendable () async -> RunnerReadiness
    private let start: @MainActor @Sendable () async -> Void

    /// `read` gives `.unknown` for a runner that is not on this phone and was never looked for:
    /// iOS asks about the local network at the first look, so that look (`start`) waits for the
    /// owner's tap.
    public init(read: @escaping @Sendable () async -> RunnerReadiness, start: @escaping @MainActor @Sendable () async -> Void) {
        self.read = read
        self.start = start
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    @MainActor public func act(_ action: SetupAction) async { await start() }

    /// In the setup's own words. What a failing runner says about itself is not repeated: it can
    /// hold text from the screen.
    public static func state(_ runner: RunnerReadiness) -> ReadinessState {
        switch runner {
        case .unknown:
            .needsOwner("Jarvis has not looked for the runner yet.", SetupAction("Look for it", .systemQuestion))
        case .ready:
            .ready("The runner is running.")
        case .neverStarted:
            .needsOwner("The runner has not been started on this iPhone yet.", SetupAction("Start the runner", .page(.runnerFirst)))
        case .notRunning:
            .needsOwner("The runner is not running.", SetupAction("Start the runner", .page(.runner)))
        case .silent:
            .needsOwner("The runner does not answer.", again)
        case .stuck:
            .needsOwner("The runner is waiting for an app that does not answer.", again)
        case .busy:
            .needsOwner("Another app on this iPhone keeps the runner busy.", SetupAction("Free the runner", .page(.runnerBusy)))
        case .wrongKey:
            .needsOwner("Jarvis does not recognise the runner that answers, so it does not use it.", again)
        case .otherBuild:
            .needsOwner("The runner and Jarvis are from different versions.", SetupAction("Install both again", .page(.installation)))
        case .notAllowed:
            .needsOwner("The iPhone has stopped the runner.", again)
        case .iOSUpdated:
            .needsOwner("Since the update of iOS the runner does not answer, so it may have to be installed again.",
                        SetupAction("Get the runner back", .page(.runnerUpdated)))
        case .failing:
            .needsOwner("The runner is there, but something is wrong with it.", again)
        }
    }

    /// Whether the runner is there and may answer in a moment, without the owner.
    static func mayPass(_ state: ReadinessState) -> Bool {
        [RunnerReadiness.silent, .stuck, .busy].contains { Self.state($0) == state }
    }

    /// Where the runner's process is there and cannot be used.
    private static let again = SetupAction("Start the runner again", .page(.runnerAgain))
}
