import Foundation

// What Jarvis needs before it can work, one check per thing. A check only looks: it never asks
// for a permission, opens nothing and starts nothing. What fixes it is an action the owner
// taps. `ReadinessList` looks at all of them at once; `ReadinessReport` says what a task, the
// voice, a tool or remote control still lacks.
//
// To add a check: a type with `id`, `title`, `noun`, `purpose`, `needs` and `look()`, plus
// `act(_:)` when its action shows iOS's own question or starts work, and one line in
// `AppModel.makeReadinessChecks()` (App/Jarvis/AppModel+Setup.swift).

/// Names a check. A string, so that a feature can add its own.
public struct ReadinessCheckID: RawRepresentable, Hashable, Sendable, ExpressibleByStringLiteral, CustomStringConvertible {
    public let rawValue: String

    public init(rawValue: String) {
        self.rawValue = rawValue
    }

    public init(stringLiteral value: String) {
        rawValue = value
    }

    public var description: String { rawValue }

    public static let runner: Self = "runner"
    public static let room: Self = "room"
    public static let model: Self = "model"
    public static let installation: Self = "installation"
    public static let notifications: Self = "notifications"
    public static let background: Self = "background"
    public static let calls: Self = "calls"
    public static let backup: Self = "backup"
    public static let voice: Self = "voice"
    public static let connections: Self = "connections"
    public static let localNetwork: Self = "localNetwork"
    public static let away: Self = "away"
    /// No check of the list: `BatteryRule` holds a run back with it.
    public static let battery: Self = "battery"
}

/// What the owner may want to do.
public enum ReadinessUse: Hashable, Sendable {
    /// A task on the phone, whoever asked for it (typed, spoken, a Shortcut, a paired device).
    case task
    /// Speaking a task.
    case voice
    /// Native tools inside a task, by the name their check gives them ("connections").
    case tool(String)
    /// Paired devices reaching this phone.
    case remoteControl

    /// The uses whose needs count for this one. A spoken task is a task, so voice needs
    /// everything a task needs. A tool is only called from a task that already runs, and remote
    /// control works before a task is started (a remote start meets the task's needs itself),
    /// so those two need their own checks only.
    var includes: [ReadinessUse] {
        switch self {
        case .voice: [.voice, .task]
        case .task, .tool, .remoteControl: [self]
        }
    }
}

/// What a check matters for.
public struct ReadinessNeeds: Sendable, Equatable {
    /// These do not start while the check is not ready.
    public var required: Set<ReadinessUse>
    /// These start without it, and work worse.
    public var helpful: Set<ReadinessUse>

    public init(required: Set<ReadinessUse> = [], helpful: Set<ReadinessUse> = []) {
        self.required = required
        self.helpful = helpful
    }
}

/// A page of Jarvis that explains or fixes something.
public struct SetupPage: RawRepresentable, Hashable, Sendable, Identifiable, ExpressibleByStringLiteral {
    public let rawValue: String
    public var id: String { rawValue }

    public init(rawValue: String) {
        self.rawValue = rawValue
    }

    public init(stringLiteral value: String) {
        rawValue = value
    }

    /// Every check with its state.
    public static let setup: Self = "setup"
    /// The first run, where it was left.
    public static let firstRun: Self = "firstRun"
    public static let runner: Self = "runner"
    /// For the first start after the installation.
    public static let runnerFirst: Self = "runnerFirst"
    /// For a runner that is open and has to be closed first.
    public static let runnerAgain: Self = "runnerAgain"
    /// For a runner that another app keeps busy.
    public static let runnerBusy: Self = "runnerBusy"
    /// For a runner that has not answered since iOS was updated.
    public static let runnerUpdated: Self = "runnerUpdated"
    public static let model: Self = "model"
    public static let room: Self = "room"
    public static let installation: Self = "installation"
    public static let backup: Self = "backup"
    public static let background: Self = "background"
    public static let calls: Self = "calls"
    public static let away: Self = "away"
    public static let connections: Self = "connections"
    public static let remoteControl: Self = "remoteControl"

    /// The check this page is about (a page about none gives an id without a check).
    public var check: ReadinessCheckID {
        [.runnerFirst, .runnerAgain, .runnerBusy, .runnerUpdated].contains(self) ? .runner : ReadinessCheckID(rawValue: rawValue)
    }
}

/// The one thing that fixes a check. It happens when the owner taps it, never by itself.
public struct SetupAction: Sendable, Hashable {
    public enum Kind: Sendable, Hashable {
        /// A page of Jarvis opens.
        case page(SetupPage)
        /// iOS asks its own question (a permission): `ReadinessCheck.act` brings it up.
        case systemQuestion
        /// Jarvis's page in iOS's Settings opens: iOS never asks a second time after a "no".
        case systemSettings
        /// The check is looked at again.
        case lookAgain
        /// Jarvis does it itself (goes on with a download): `ReadinessCheck.act`.
        case work
    }

    /// The button ("Start the runner").
    public var label: SetupText
    public var kind: Kind

    public init(_ label: SetupText, _ kind: Kind) {
        self.label = label
        self.kind = kind
    }

    /// What VoiceOver says after the label.
    public var hint: SetupText {
        switch kind {
        case .page: "Opens a page in Jarvis."
        case .systemQuestion: "iOS asks you next."
        case .systemSettings: "Opens Jarvis in the Settings app."
        case .lookAgain: "Looks again."
        case .work: "Starts at once."
        }
    }

    public static let lookAgain = SetupAction("Look again", .lookAgain)
    public static let openSettings = SetupAction("Open Settings", .systemSettings)
}

/// What a check found. Every text is one full sentence: the same words stand on the Setup page
/// and explain why a task did not start.
public enum ReadinessState: Sendable, Equatable {
    /// Nothing to do.
    case ready(SetupText)
    /// Something only the owner can do, and the action that does it.
    case needsOwner(SetupText, SetupAction)
    /// Under way; `progress` from 0 to 1 when it is known.
    case working(SetupText, progress: Double?)
    /// Cannot be used on this phone or in this version, and why.
    case unavailable(SetupText)

    public var isReady: Bool {
        if case .ready = self { return true }
        return false
    }

    public var sentence: SetupText {
        switch self {
        case .ready(let text), .needsOwner(let text, _), .working(let text, _), .unavailable(let text): text
        }
    }

    public var action: SetupAction? {
        if case .needsOwner(_, let action) = self { return action }
        return nil
    }

    /// The state in a word, next to its icon (never a colour alone).
    public var word: SetupText {
        switch self {
        case .ready: "Ready"
        case .needsOwner: "Needs you"
        case .working: "Working"
        case .unavailable: "Not possible"
        }
    }

    /// Before a check was looked at for the first time.
    static let notLookedYet = ReadinessState.working("Jarvis is looking.", progress: nil)
    static let noAnswer = ReadinessState.needsOwner("Jarvis could not find out in time.", .lookAgain)
}

/// One thing Jarvis needs.
public protocol ReadinessCheck: Sendable {
    var id: ReadinessCheckID { get }
    /// The name of its line ("Runner").
    var title: SetupText { get }
    /// The same inside a sentence ("the runner").
    var noun: SetupText { get }
    /// What it is for, in one sentence.
    var purpose: SetupText { get }
    var needs: ReadinessNeeds { get }
    /// How long one look may take.
    var timeLimit: Duration { get }
    /// What the line says when a look takes longer. Never "ready": what cannot be read is not
    /// guessed.
    var unanswered: ReadinessState { get }
    /// Reads the state. It must not ask for a permission, show anything, start anything or do
    /// what makes iOS ask (a connection to the local network does). It may be called at any
    /// time and as often as the page is open.
    func look() async -> ReadinessState
    /// The owner tapped the action of the state: brings up iOS's question or starts the work,
    /// and returns when it is answered or under way. Called for `.systemQuestion` and `.work`
    /// only, and only from a touch.
    @MainActor func act(_ action: SetupAction) async
}

extension ReadinessCheck {
    /// Four seconds: a look is a local read or one small request, and that request gives up by
    /// itself after three (`ConnectionProbe`). The owner waits this long at the start of a task
    /// at most.
    public var timeLimit: Duration { .seconds(4) }

    public var unanswered: ReadinessState { .noAnswer }

    @MainActor public func act(_ action: SetupAction) async {}
}
