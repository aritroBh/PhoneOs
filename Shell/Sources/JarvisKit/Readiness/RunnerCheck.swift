import Foundation
import JarvisCore

/// How the runner was found when last asked.
public enum RunnerReadiness: Sendable, Equatable, CaseIterable {
    /// It proved that it is Jarvis's runner and answered.
    case answering
    /// This phone holds no key of a runner: none has been started here yet.
    case neverStarted
    /// Nothing answers.
    case notRunning
    /// Something answers in its place and cannot prove that it is the runner.
    case stranger
    /// It is the runner, from a build that does not fit this one.
    case otherVersion
    /// It is there and gives no answer.
    case notAnswering

    /// What a failed request says about the runner. The error's own text is never used: parts of
    /// it come from the other side of the connection.
    public init(_ error: any Error) {
        switch error as? JarvisRunnerError {
        case .notProvisioned: self = .neverStarted
        case .unauthenticated: self = .stranger
        // It proved the key and then spoke another language: the version is the first thing the
        // two exchange.
        case .protocolError: self = .otherVersion
        case .timedOut, .runnerFailed: self = .notAnswering
        case .unreachable, nil: self = .notRunning
        }
    }

    /// Asks the runner with `probe`, one small request.
    public static func asking(_ probe: @Sendable () async throws -> Void) async -> RunnerReadiness {
        do {
            try await probe()
            return .answering
        } catch {
            return RunnerReadiness(error)
        }
    }
}

/// The runner, the second app that does the tapping: started, answering, and of the same build.
public struct RunnerCheck: ReadinessCheck {
    public let id = ReadinessCheckID.runner
    public let title: SetupText = "Runner"
    public let noun: SetupText = "the runner"
    public let purpose: SetupText = "A small second app that does the tapping and typing, because iOS lets no app do that in other apps."
    public let needs = ReadinessNeeds(required: [.task])

    private let read: @Sendable () async -> RunnerReadiness

    public init(read: @escaping @Sendable () async -> RunnerReadiness) {
        self.read = read
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    public static func state(_ runner: RunnerReadiness) -> ReadinessState {
        switch runner {
        case .answering:
            .ready("The runner is running.")
        case .neverStarted:
            .needsOwner("The runner has not been started on this iPhone yet.", SetupAction("Start the runner", .page(.runner)))
        case .notRunning:
            .needsOwner("The runner is not running.", SetupAction("Start the runner", .page(.runner)))
        case .stranger:
            .needsOwner("Something else answers in the runner's place, so Jarvis does not use it.",
                        SetupAction("Start the runner again", .page(.runner)))
        case .otherVersion:
            .needsOwner("The runner and Jarvis are from different versions.", SetupAction("Install both again", .page(.installation)))
        case .notAnswering:
            .needsOwner("The runner is there but does not answer.", SetupAction("Start the runner again", .page(.runner)))
        }
    }
}
