import Foundation

// The checks about the phone itself. Each takes what the app read (an enum or two numbers)
// and says it in words, so every state is tested without a phone.

// MARK: - Room

/// What the phone has left, in bytes; `nil` when it could not be read.
public struct PhoneRoom: Sendable, Equatable {
    public var freeStorage: Int64?
    /// Memory that iOS still lets Jarvis take. It is a limit per app, well below what the
    /// phone has built in.
    public var freeMemory: Int64?

    public init(freeStorage: Int64?, freeMemory: Int64?) {
        self.freeStorage = freeStorage
        self.freeMemory = freeMemory
    }
}

/// What the chosen model still takes, in bytes.
public struct ModelNeeds: Sendable, Equatable {
    /// Storage still to be filled: the whole download, its rest, or 0 when it is on the phone.
    public var storage: Int64
    /// Memory it takes when it is loaded; `nil` when it is loaded already.
    public var memory: Int64?

    public init(storage: Int64, memory: Int64?) {
        self.storage = storage
        self.memory = memory
    }
}

/// Storage and memory for the model, said before the download and before the start of a task
/// instead of found out by a crash.
public struct RoomCheck: ReadinessCheck {
    public let id = ReadinessCheckID.room
    public let title: SetupText = "Room for the model"
    public let noun: SetupText = "room for the model"
    public let purpose: SetupText = "The model lies on this iPhone and is held in its memory while Jarvis works."
    public let needs = ReadinessNeeds(required: [.task])

    /// Storage that stays free besides the model: with a full disk iOS deletes what apps keep
    /// and apps can no longer save.
    static let reserve: Int64 = 1_000_000_000

    private let model: @Sendable () async -> ModelNeeds?
    private let room: @Sendable () async -> PhoneRoom

    /// `model` gives `nil` when the model runs somewhere else (the owner connected one).
    public init(model: @escaping @Sendable () async -> ModelNeeds?, room: @escaping @Sendable () async -> PhoneRoom) {
        self.model = model
        self.room = room
    }

    public func look() async -> ReadinessState { Self.state(model: await model(), room: await room()) }

    public static func state(model: ModelNeeds?, room: PhoneRoom) -> ReadinessState {
        guard let model else { return .ready("The model you connected takes no room on this iPhone.") }
        if let needed = model.memory, let free = room.freeMemory, free < needed {
            return .unavailable("The model needs \(gigabytes: needed) of memory, and iOS gives Jarvis only \(gigabytes: free).")
        }
        guard model.storage > 0 else { return .ready("The model has its room.") }
        guard let free = room.freeStorage else {
            return .needsOwner("Jarvis could not read how much storage is free.", .lookAgain)
        }
        guard free - model.storage >= reserve else {
            return .needsOwner("The model needs \(gigabytes: model.storage) of storage, and \(gigabytes: free) are free.",
                               SetupAction("Make room", .page(.room)))
        }
        return .ready("There is room: \(gigabytes: free) are free and the model needs \(gigabytes: model.storage).")
    }
}

// MARK: - Notifications

public struct NotificationsCheck: ReadinessCheck {
    public let id = ReadinessCheckID.notifications
    public let title: SetupText = "Notifications"
    public let noun: SetupText = "notifications"
    public let purpose: SetupText = "Tell you when Jarvis has a question or needs an unlock while another app is in front."
    public let needs = ReadinessNeeds(helpful: [.task])

    private let read: @Sendable () async -> NotificationAccess
    private let ask: @MainActor @Sendable () async -> Void

    public init(read: @escaping @Sendable () async -> NotificationAccess, ask: @escaping @MainActor @Sendable () async -> Void) {
        self.read = read
        self.ask = ask
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    @MainActor public func act(_ action: SetupAction) async { await ask() }

    public static func state(_ access: NotificationAccess) -> ReadinessState {
        switch access {
        case .allowed: .ready("Jarvis may send you notifications.")
        case .notDetermined: .needsOwner("You have not allowed notifications yet.", SetupAction("Allow notifications", .systemQuestion))
        case .denied: .needsOwner("Notifications are switched off for Jarvis.", .openSettings)
        case .unknown: .needsOwner("Jarvis could not read whether it may send notifications.", .lookAgain)
        }
    }
}

// MARK: - Voice

/// Whether Jarvis can hear a task, read without asking.
public enum VoiceReadiness: Sendable, Equatable, CaseIterable {
    case ready
    /// iOS has not asked the owner yet.
    case notAsked
    case microphoneOff
    case speechOff
    /// Not the owner's choice to make here (Screen Time, a managed phone).
    case blocked
    /// No recognition on the phone itself for this language or device.
    case notOnThisPhone
}

public struct VoiceCheck: ReadinessCheck {
    public let id = ReadinessCheckID.voice
    public let title: SetupText = "Microphone and speech"
    public let noun: SetupText = "the microphone"
    public let purpose: SetupText = "Lets you speak a task instead of typing it; your voice never leaves this iPhone."
    public let needs = ReadinessNeeds(required: [.voice])

    private let read: @Sendable () async -> VoiceReadiness
    private let ask: @MainActor @Sendable () async -> Void

    public init(read: @escaping @Sendable () async -> VoiceReadiness, ask: @escaping @MainActor @Sendable () async -> Void) {
        self.read = read
        self.ask = ask
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    @MainActor public func act(_ action: SetupAction) async { await ask() }

    public static func state(_ voice: VoiceReadiness) -> ReadinessState {
        switch voice {
        case .ready: .ready("You can speak a task.")
        case .notAsked: .needsOwner("You have not allowed the microphone yet.", SetupAction("Allow the microphone", .systemQuestion))
        case .microphoneOff: .needsOwner("The microphone is switched off for Jarvis.", .openSettings)
        case .speechOff: .needsOwner("Speech recognition is switched off for Jarvis.", .openSettings)
        case .blocked: .unavailable("Speech recognition is blocked on this iPhone, for example by Screen Time.")
        case .notOnThisPhone: .unavailable("This iPhone cannot recognise speech by itself, and Jarvis does not send it anywhere.")
        }
    }
}

// MARK: - Local network

/// Addresses an app can reach without iOS asking about the local network: those of this phone.
public enum ThisPhone {
    /// Whether `address` (a URL) names this phone itself. Anything else, a name that cannot be
    /// told included, counts as elsewhere: then Jarvis does not connect by itself.
    public static func has(_ address: String) -> Bool {
        let host = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines))?.host?.lowercased() ?? ""
        return ["127.0.0.1", "localhost", "::1", "[::1]"].contains(host)
    }
}

/// iOS does not tell an app whether it may use the local network; what Remote control meets
/// when it listens is all there is to know.
public enum LocalNetworkReadiness: Sendable, Equatable, CaseIterable {
    case notUsed
    case starting
    case working
    /// iOS refused it: the owner said no, or switched it off.
    case refused
    case failing
}

public struct LocalNetworkCheck: ReadinessCheck {
    public let id = ReadinessCheckID.localNetwork
    public let title: SetupText = "Local network"
    public let noun: SetupText = "the local network"
    public let purpose: SetupText = "Lets the devices you paired reach this iPhone over your Wi-Fi."
    public let needs = ReadinessNeeds(required: [.remoteControl])

    private let read: @Sendable () async -> LocalNetworkReadiness

    public init(read: @escaping @Sendable () async -> LocalNetworkReadiness) {
        self.read = read
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    public static func state(_ network: LocalNetworkReadiness) -> ReadinessState {
        switch network {
        case .notUsed: .ready("Not needed while Remote control is off.")
        case .starting: .working("Remote control is starting.", progress: nil)
        case .working: .ready("Your paired devices can reach this iPhone.")
        case .refused: .needsOwner("The local network is switched off for Jarvis.", .openSettings)
        case .failing: .needsOwner("Your paired devices cannot reach this iPhone now.", SetupAction("Open Remote control", .page(.remoteControl)))
        }
    }
}

// MARK: - Background

/// Whether Jarvis goes on while the app it works in is in front.
public enum BackgroundReadiness: Sendable, Equatable, CaseIterable {
    case possible
    /// This build does not ask iOS for it.
    case notBuiltIn
}

public struct BackgroundCheck: ReadinessCheck {
    public let id = ReadinessCheckID.background
    public let title: SetupText = "Working in the background"
    public let noun: SetupText = "working in the background"
    public let purpose: SetupText = "Keeps Jarvis going while the app it works in is in front."
    public let needs = ReadinessNeeds(helpful: [.task])

    private let read: @Sendable () async -> BackgroundReadiness

    public init(read: @escaping @Sendable () async -> BackgroundReadiness) {
        self.read = read
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    public static func state(_ background: BackgroundReadiness) -> ReadinessState {
        switch background {
        case .possible: .ready("Jarvis goes on while another app is in front.")
        case .notBuiltIn: .unavailable("In this version iOS may stop Jarvis in the middle of a task when another app is in front.")
        }
    }
}

// MARK: - Away mode

public struct AwayCheck: ReadinessCheck {
    public let id = ReadinessCheckID.away
    public let title: SetupText = "Away mode"
    public let noun: SetupText = "Away mode"
    public let purpose: SetupText = "Lets Jarvis work with a dark screen while the phone lies on your desk, unlocked."
    public let needs = ReadinessNeeds()

    private let explained: @Sendable () async -> Bool

    public init(explained: @escaping @Sendable () async -> Bool) {
        self.explained = explained
    }

    public func look() async -> ReadinessState { Self.state(explained: await explained()) }

    public static func state(explained: Bool) -> ReadinessState {
        explained
            ? .ready("You have read what Away mode means for your phone.")
            : .needsOwner("Read what Away mode means for your phone before you use it.", SetupAction("Read it", .page(.away)))
    }
}
