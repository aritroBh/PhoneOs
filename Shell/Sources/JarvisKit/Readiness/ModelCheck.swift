import Foundation

/// How the model was found when last asked.
public enum ModelReadiness: Sendable, Equatable {
    /// Can be used now.
    case ready
    /// None on this phone.
    case none
    case downloading(progress: Double?)
    /// The download stopped before its end and can go on from there.
    case paused(progress: Double?)
    /// The finished download is being compared with what it should be.
    case verifying(progress: Double?)
    /// The file is not what it should be; it is never used.
    case damaged
    /// On the phone, being read into memory.
    case loading
    /// This build has no engine that runs a model on the phone.
    case noEngine
    /// The owner connected a model that runs somewhere else (their own computer), and it answers.
    case connectedAnswers
    /// The same, and it does not answer.
    case connectedSilent
    /// The same, and Jarvis has not tried to reach it: iOS asks about the local network at the
    /// first try, so that try waits for the owner's tap.
    case connectedNotTried
}

/// The model that reads the screen and chooses the next step.
public struct ModelCheck: ReadinessCheck {
    public let id = ReadinessCheckID.model
    public let title: SetupText = "Model"
    public let noun: SetupText = "a model"
    public let purpose: SetupText = "Reads the screen and chooses the next step, on this iPhone, so what is on your screen stays with you."
    public let needs = ReadinessNeeds(required: [.task])

    private let read: @Sendable () async -> ModelReadiness
    private let start: @MainActor @Sendable () async -> Void

    /// `start`: what the state's action does when Jarvis can do it itself (go on with the
    /// download, look for a connected model for the first time).
    public init(read: @escaping @Sendable () async -> ModelReadiness, start: @escaping @MainActor @Sendable () async -> Void) {
        self.read = read
        self.start = start
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    @MainActor public func act(_ action: SetupAction) async { await start() }

    public static func state(_ model: ModelReadiness) -> ReadinessState {
        switch model {
        case .ready:
            .ready("The model is ready.")
        case .none:
            .needsOwner("There is no model on this iPhone yet.", SetupAction("Get a model", .page(.model)))
        case .downloading(let progress):
            .working(progress.map { "The model is being downloaded, \(percent: $0)." } ?? "The model is being downloaded.",
                     progress: Self.bounded(progress))
        case .paused(let progress):
            .needsOwner(progress.map { "The download of the model stopped at \(percent: $0)." } ?? "The download of the model stopped.",
                        SetupAction("Go on with the download", .work))
        case .verifying(let progress):
            .working("The download is being checked.", progress: Self.bounded(progress))
        case .damaged:
            .needsOwner("The model's file is damaged, so Jarvis does not use it.", SetupAction("Download it again", .page(.model)))
        case .loading:
            .working("The model is getting ready.", progress: nil)
        case .noEngine:
            .unavailable("This version of Jarvis cannot run a model on the phone yet.")
        case .connectedAnswers:
            .ready("The model you connected answers.")
        case .connectedSilent:
            .needsOwner("The model you connected does not answer.", SetupAction("Check its address", .page(.model)))
        case .connectedNotTried:
            .needsOwner("Jarvis has not looked for the model you connected yet.", SetupAction("Look for it", .systemQuestion))
        }
    }

    private static func bounded(_ progress: Double?) -> Double? {
        progress.flatMap { $0.isFinite ? min(max($0, 0), 1) : nil }
    }
}
