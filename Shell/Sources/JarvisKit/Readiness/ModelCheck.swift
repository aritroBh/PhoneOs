import Foundation

/// How the model was found when last asked.
public enum ModelReadiness: Sendable, Equatable {
    // A model file on this phone (`PhoneModels.readiness(for:)`).

    /// Can be used now.
    case ready
    /// None on this phone, and none on its way.
    case none
    /// There is one, and none is chosen.
    case notChosen
    case downloading(progress: Double)
    /// The download goes on by itself once there is Wi-Fi without a limit (the owner did not allow
    /// mobile data, or a hotspot, or to use Low Data Mode's Wi-Fi for it).
    case waitsForWiFi(progress: Double)
    /// The same for any network.
    case waitsForNetwork(progress: Double)
    /// The download stopped before its end and can go on from there.
    case paused(progress: Double)
    /// The finished download is being compared with what it should be.
    case checking
    /// It could not be installed, or its file was not what it should be any more. The model
    /// screen says which.
    case failed
    /// The list of models cannot be read (before the first unlock after a restart).
    case unreadable
    /// This build has no engine that runs a model file.
    case noEngine
    /// It is here, and iOS calls the phone's heat critical.
    case tooHot

    /// Apple's built-in model.
    case apple(AppleModelAvailability)
    /// It is there, and iOS takes no more questions for it from a Jarvis that is not in front.
    case appleRests

    /// The owner connected a model that runs somewhere else (their own computer), and it answers.
    case connectedAnswers
    /// The same, and it does not answer.
    case connectedSilent
    /// The same, and it is on the owner's network, which iOS keeps Jarvis out of.
    case connectedRefused
    /// The same, and Jarvis has not tried to reach it: iOS asks about the local network at the
    /// first try, so that try waits for the owner's tap.
    case connectedNotTried
}

/// The model that reads the screen and chooses the next step.
public struct ModelCheck: ReadinessCheck {
    public let id = ReadinessCheckID.model
    public let title: SetupText = "Model"
    public let noun: SetupText = "a model"
    public let purpose: SetupText = "Reads the screen and chooses the next step."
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
        case .notChosen:
            .needsOwner("There is a model on this iPhone, but none is chosen.", SetupAction("Choose a model", .page(.model)))
        case .downloading(let progress):
            .working("The model is being downloaded, \(percent: progress).", progress: bounded(progress))
        case .waitsForWiFi(let progress):
            .needsOwner("The download of the model waits for Wi-Fi without a limit, at \(percent: progress).", openDownload)
        case .waitsForNetwork(let progress):
            .needsOwner("The download of the model waits for the internet at \(percent: progress).", openDownload)
        case .paused(let progress):
            .needsOwner("The download of the model stopped at \(percent: progress).", SetupAction("Go on with the download", .work))
        case .checking:
            .working("The download is being checked.", progress: nil)
        case .failed:
            .needsOwner("The model could not be installed.", SetupAction("See why", .page(.model)))
        case .unreadable:
            .needsOwner("Jarvis cannot read its models yet.", .lookAgain)
        case .noEngine:
            .needsOwner("This version of Jarvis cannot run a model file on the phone.", chooseAnother)
        case .tooHot:
            .needsOwner("This iPhone is too hot to run a model now.", .lookAgain)
        case .apple(.available):
            .ready("Apple's model is ready.")
        case .appleRests:
            .needsOwner("Apple's model answers again after you have opened Jarvis.", .lookAgain)
        case .apple(.notSupported):
            .needsOwner("This iPhone does not have Apple's model.", chooseAnother)
        case .apple(.switchedOff):
            .needsOwner("Apple Intelligence is switched off, so Apple's model cannot run.", chooseAnother)
        case .apple(.notReady):
            .needsOwner("Apple's model is still being downloaded by iOS.", chooseAnother)
        case .apple(.other):
            .needsOwner("Apple's model is not offered by iOS right now.", chooseAnother)
        case .connectedAnswers:
            .ready("The model you connected answers.")
        case .connectedSilent:
            .needsOwner("The model you connected does not answer.", SetupAction("Check its address", .page(.model)))
        case .connectedRefused:
            .needsOwner("This iPhone does not let Jarvis into your network, where the model you connected is.", .openSettings)
        case .connectedNotTried:
            .needsOwner("Jarvis has not looked for the model you connected yet.", SetupAction("Look for it", .systemQuestion))
        }
    }

    private static let openDownload = SetupAction("Open the download", .page(.model))
    private static let chooseAnother = SetupAction("Choose another model", .page(.model))

    private static func bounded(_ progress: Double) -> Double? {
        progress.isFinite ? min(max(progress, 0), 1) : nil
    }
}

extension PhoneModels {
    /// The state of the model `settings` choose; `nil` for a server, which has to be asked over
    /// the network. "Ready" exactly when `refusal(for:)` has nothing against the model, except
    /// that iOS does not give Jarvis the memory for it: that is `RoomCheck`'s to say.
    public func readiness(for settings: JarvisSettings) -> ModelReadiness? {
        switch settings.modelBackend {
        case .openAICompatible:
            return nil
        case .apple:
            let availability = appleAvailability
            guard availability == .available else { return .apple(availability) }
            return runtime.isTooHot ? .tooHot : isAppleResting ? .appleRests : .apple(.available)
        case .onDevice:
            if engineProblem != nil { return .noEngine }
            if library.problem != nil { return .unreadable }
            guard let item = item(for: settings) else { return ModelReadiness.none }
            switch item.state {
            case .installed where item.id != settings.onDeviceModel: return .notChosen
            case .installed: return runtime.isTooHot ? .tooHot : .ready
            case .checking: return .checking
            case .paused(let bytes, let total): return .paused(progress: Self.share(bytes, of: total))
            case .downloading(let bytes, let total):
                let progress = Self.share(bytes, of: total)
                switch item.waitsFor {
                case nil: return .downloading(progress: progress)
                case .wifi: return .waitsForWiFi(progress: progress)
                case .network: return .waitsForNetwork(progress: progress)
                }
            case .failed: return .failed
            case .notInstalled: return ModelReadiness.none
            }
        }
    }

    /// What the model `settings` choose takes of this phone.
    public func needs(for settings: JarvisSettings) -> ModelNeeds {
        switch settings.modelBackend {
        case .openAICompatible: return .elsewhere
        case .apple: return .partOfIOS
        case .onDevice:
            // Before one is chosen: the first that can run here, which is the one to get. When
            // none can, the one that needs the least memory shows by how much.
            let offered = library.items.filter { $0.entry.url != nil }
            guard let item = item(for: settings) ?? offered.first(where: { $0.id == library.recommended })
                ?? offered.min(by: { $0.entry.memoryBytes < $1.entry.memoryBytes }) else { return .partOfIOS }
            // (While the list cannot be read nobody knows what is here; `ModelCheck` says that.)
            return .file(storage: library.problem == nil ? library.storageNeeded(item.id) : 0, memory: item.entry.memoryBytes)
        }
    }

    /// The download that "Go on with the download" is about.
    public func pausedDownload(for settings: JarvisSettings) -> String? {
        guard settings.modelBackend == .onDevice, let item = item(for: settings), case .paused = item.state else { return nil }
        return item.id
    }

    /// The model file that says how things stand: the chosen one, else one that is installed,
    /// else one that is on its way or was. `nil`: there is nothing yet.
    private func item(for settings: JarvisSettings) -> ModelItem? {
        let items = library.items
        if let chosen = items.first(where: { $0.id == settings.onDeviceModel }), chosen.state != .notInstalled { return chosen }
        func first(_ fits: (ModelState) -> Bool) -> ModelItem? { items.first { fits($0.state) } }
        return first { $0 == .installed }
            ?? first { if case .downloading = $0 { true } else { $0 == .checking } }
            ?? first { if case .paused = $0 { true } else { false } }
            ?? first { if case .failed = $0 { true } else { false } }
    }

    private static func share(_ bytes: Int64, of total: Int64) -> Double { Double(bytes) / Double(max(total, 1)) }
}
