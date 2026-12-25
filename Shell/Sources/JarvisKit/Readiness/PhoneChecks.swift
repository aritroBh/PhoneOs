import Foundation

// The checks about the phone itself. Each takes what the app read (an enum or two numbers)
// and says it in words, so every state is tested without a phone.

// MARK: - Room

/// What the phone has left, in bytes; `nil` when it could not be read.
public struct PhoneRoom: Sendable, Equatable {
    public var freeStorage: Int64?
    /// The most memory iOS lets Jarvis have (`ModelMemoryReading.limitBytes`). It is a limit per
    /// app, well below what the phone has built in.
    public var memoryLimit: Int64?

    public init(freeStorage: Int64?, memoryLimit: Int64?) {
        self.freeStorage = freeStorage
        self.memoryLimit = memoryLimit
    }
}

/// What the chosen model takes of this phone (`PhoneModels.needs(for:)`).
public enum ModelNeeds: Sendable, Equatable {
    /// It runs somewhere else (the owner connected one).
    case elsewhere
    /// Apple's model.
    case partOfIOS
    /// A model file, in bytes. `storage`: what has to be free to get it, 0 when it is on the
    /// phone. `memory`: what it takes while it runs.
    case file(storage: Int64, memory: Int64)
}

/// Storage and memory for the model, said before the download and before the start of a task
/// instead of found out by a crash. The rule is the library's: it refuses the same downloads,
/// and `PhoneModels.refusal` the same models.
public struct RoomCheck: ReadinessCheck {
    public let id = ReadinessCheckID.room
    public let title: SetupText = "Room for the model"
    public let noun: SetupText = "room for the model"
    public let purpose: SetupText = "A model file lies on this iPhone and is held in its memory while Jarvis works."
    public let needs = ReadinessNeeds(required: [.task])

    private let model: @Sendable () async -> ModelNeeds
    private let room: @Sendable () async -> PhoneRoom

    public init(model: @escaping @Sendable () async -> ModelNeeds, room: @escaping @Sendable () async -> PhoneRoom) {
        self.model = model
        self.room = room
    }

    public func look() async -> ReadinessState { Self.state(model: await model(), room: await room()) }

    public static func state(model: ModelNeeds, room: PhoneRoom) -> ReadinessState {
        switch model {
        case .elsewhere:
            return .ready("The model you connected takes no room on this iPhone.")
        case .partOfIOS:
            return .ready("Apple's model is part of iOS and takes no extra room.")
        case .file(let storage, let memory):
            // (The library's rule: some of the limit is kept free, and Jarvis needs some itself.)
            if let limit = room.memoryLimit.map(ModelMemory.room(under:)), limit < memory {
                return .needsOwner("The model needs \(gigabytes: memory, up: true) of memory, and iOS leaves Jarvis only \(gigabytes: limit) for one.",
                                   SetupAction("Choose another model", .page(.model)))
            }
            // The measured limit stands there also when it is enough: a signing tool may drop the
            // entitlement for more at any renewal (docs/research/iphone/memory.md).
            guard storage > 0 else {
                guard let limit = room.memoryLimit else { return .ready("The model has its room.") }
                return .ready("The model has its room, and iOS lets Jarvis use \(gigabytes: limit) of memory.")
            }
            guard let free = room.freeStorage else {
                return .needsOwner("Jarvis could not read how much storage is free.", .lookAgain)
            }
            guard free >= storage else {
                return .needsOwner("The model needs \(gigabytes: storage, up: true) of free storage, and this iPhone has \(gigabytes: free).",
                                   SetupAction("Make room", .page(.room)))
            }
            guard let limit = room.memoryLimit else {
                return .ready("There is room: the model needs \(gigabytes: storage, up: true) of free storage, and this iPhone has \(gigabytes: free).")
            }
            return .ready("There is room: the model needs \(gigabytes: storage, up: true) of free storage, this iPhone has \(gigabytes: free), and iOS lets Jarvis use \(gigabytes: limit) of memory.")
        }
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

    /// What a no means for a task, for the card on Ask.
    static let whatRefusingMeans: SetupText =
        "Notifications are switched off, so nothing tells you when Jarvis has a question or needs an unlock behind another app."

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

// MARK: - Connections

/// What the owner switched on under Connections, against what iOS allows: either can change
/// without the other. One line for all of them; the page behind it has each with its own switch,
/// and a tool that is called says itself what it lacks (`NativeToolkit`).
public struct ConnectionsCheck: ReadinessCheck {
    public let id = ReadinessCheckID.connections
    public let title: SetupText = "Connections"
    public let noun: SetupText = "a connection"
    public let purpose: SetupText = "Let a task use your calendar, reminders and contacts directly instead of tapping through their apps."
    public let needs = ReadinessNeeds(required: [.tool("connections")])

    private let read: @Sendable () async -> [ConnectionGroup: ConnectionPermission]

    /// `read`: iOS's permission for every group that is switched on (`PermissionPort.state`,
    /// which never asks).
    public init(read: @escaping @Sendable () async -> [ConnectionGroup: ConnectionPermission]) {
        self.read = read
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    public static func state(_ on: [ConnectionGroup: ConnectionPermission]) -> ReadinessState {
        guard !on.isEmpty else { return .ready("Not needed while all of them are off.") }
        let missing = ConnectionGroup.allCases.filter { on[$0]?.allows == false }
        guard !missing.isEmpty else { return .ready("Jarvis may use everything you switched on.") }
        let names = SetupText.list(missing.map(\.inASentence))
        let why = Set(missing.compactMap { on[$0] })
        // The switches are where iOS can be made to ask again.
        let open = SetupAction("Open Connections", .page(.connections))
        if why == [.restricted] { return .unavailable("Screen Time or a profile does not let Jarvis use \(names).") }
        if why == [.notAsked] { return .needsOwner("This iPhone has to ask you again before Jarvis can use \(names).", open) }
        return .needsOwner("This iPhone does not let Jarvis use \(names).", why.contains(.notAsked) ? open : .openSettings)
    }
}

private extension ConnectionGroup {
    /// "This iPhone does not let Jarvis use …"
    var inASentence: SetupText {
        switch self {
        case .calendar: "your calendar"
        case .reminders: "your reminders"
        case .contacts: "your contacts"
        case .alarms: "alarms"
        case .music: "your music"
        case .location: "your location"
        case .device: "the battery level"
        case .shortcuts: "your Shortcuts"
        }
    }
}

// MARK: - Local network

/// iOS does not tell an app whether it may use the local network. What Remote control meets when
/// it listens, and what a model on the owner's network answers, is all there is to know.
public enum LocalNetworkReadiness: Sendable, Equatable, CaseIterable {
    case notUsed
    /// The owner connected a model there, and Jarvis has not looked for it: iOS asks at the
    /// first try.
    case modelNotTried
    case modelAnswers
    /// The model does not answer, and iOS says nothing about the network either.
    case modelSilent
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
    public let purpose: SetupText = "Lets Jarvis reach a model on your own network, and the devices you paired reach this iPhone."
    public let needs = ReadinessNeeds(required: [.remoteControl])

    private let read: @Sendable () async -> LocalNetworkReadiness

    public init(read: @escaping @Sendable () async -> LocalNetworkReadiness) {
        self.read = read
    }

    public func look() async -> ReadinessState { Self.state(await read()) }

    public static func state(_ network: LocalNetworkReadiness) -> ReadinessState {
        switch network {
        case .notUsed: .ready("Not needed: Remote control is off, and you connected no model on your network.")
        case .modelNotTried: .ready("Not used yet: this iPhone asks you the first time.")
        case .modelAnswers: .ready("Jarvis reaches the model on your network.")
        case .modelSilent:
            .needsOwner("The model on your network does not answer, so Jarvis cannot tell whether it may use the network.",
                        SetupAction("Check its address", .page(.model)))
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

// MARK: - Incoming calls

/// How iOS shows a call that comes in. A call that fills the screen takes it from a task, and
/// stops the sound that keeps Jarvis awake behind other apps (docs/research/iphone/speech.md). No
/// app can read or change it, so the line goes by what the owner says.
public struct CallsCheck: ReadinessCheck {
    public let id = ReadinessCheckID.calls
    public let title: SetupText = "Incoming calls"
    public let noun: SetupText = "calls as a banner"
    public let purpose: SetupText = "A call that fills the screen interrupts a task, and a banner does not until you answer it."
    public let needs = ReadinessNeeds(helpful: [.task, .voice])

    private let areBanners: @Sendable () async -> Bool

    public init(areBanners: @escaping @Sendable () async -> Bool) {
        self.areBanners = areBanners
    }

    public func look() async -> ReadinessState { Self.state(areBanners: await areBanners()) }

    public static func state(areBanners: Bool) -> ReadinessState {
        areBanners
            ? .ready("You have set incoming calls to Banner.")
            : .needsOwner("Calls should show as a banner, and Jarvis cannot see whether they do.", SetupAction("Set calls to Banner", .page(.calls)))
    }
}

// MARK: - Backup

public struct BackupCheck: ReadinessCheck {
    public let id = ReadinessCheckID.backup
    public let title: SetupText = "Backup"
    public let noun: SetupText = "a backup"
    public let purpose: SetupText = "One file with your skills, workflows and rules, for the day this Jarvis no longer opens."
    public let needs = ReadinessNeeds(helpful: [.task])

    private let last: @Sendable () async -> Date?
    private let now: @Sendable () -> Date

    /// `last`: when the owner made one last.
    public init(
        last: @escaping @Sendable () async -> Date?,
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.last = last
        self.now = now
    }

    public func look() async -> ReadinessState { Self.state(last: await last(), now: now(), calendar: .current) }

    /// Two renewals: what came since is worth a minute.
    private static let isOldAfterDays = 14

    public static func state(last: Date?, now: Date, calendar: Calendar) -> ReadinessState {
        guard let last else {
            return .needsOwner("You have not made a backup yet.", SetupAction("Make a backup", .page(.backup)))
        }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: last), to: calendar.startOfDay(for: now)).day ?? 0
        guard days <= isOldAfterDays else {
            return .needsOwner("Your last backup is \(days) days old.", SetupAction("Make a new backup", .page(.backup)))
        }
        return .ready(days < 1 ? "You made a backup today." : days == 1 ? "You made a backup yesterday." : "Your last backup is \(days) days old.")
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
