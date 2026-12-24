import Foundation

extension ConnectionPermission {
    /// How iOS stands to a group, for the owner; `ConnectionNotice` adds what helps when the
    /// switch says something else.
    public var words: String {
        switch self {
        case .notNeeded: "iOS needs no permission for this."
        case .notAsked: "iOS asks you when you turn this on."
        case .allowed: "iOS allows this."
        case .partly: "iOS allows a part of this."
        case .denied, .restricted: "iOS does not allow this."
        }
    }
}

/// What the owner should know about a group when it does not do what its switch says. The
/// switch is Jarvis's and the permission is iOS's: either can change without the other.
public struct ConnectionNotice: Sendable, Equatable {
    public enum Help: Sendable, Equatable {
        /// The phone's Settings, where iOS keeps the permission.
        case settings
        /// iOS can be made to ask again.
        case askAgain
    }

    public var words: String
    /// Nothing of the group works like this.
    public var stops: Bool
    /// What the owner can do about it here.
    public var help: Help?

    /// `nil` when there is nothing to say. `permission` is `nil` until it was read;
    /// `wasRefused` says that the owner has just turned the group on and iOS did not allow it.
    public init?(_ group: ConnectionGroup, isOn: Bool, permission: ConnectionPermission?, wasRefused: Bool = false) {
        guard isOn || wasRefused, let permission else { return nil }
        switch permission {
        case .notNeeded, .allowed:
            return nil
        case .partly:
            self.init("iOS shows Jarvis only the contacts you chose for it.", stops: false, help: .settings)
        case .notAsked:
            // After "Allow Once", or when the owner reset the phone's privacy settings.
            self.init("iOS wants to ask you again before Jarvis can use this.", stops: true, help: .askAgain)
        case .denied where isOn:
            self.init("Switched off for Jarvis in Settings. It cannot use this until you allow it there again.", stops: true, help: .settings)
        case .denied:
            self.init("iOS does not let Jarvis use this. Allow it in Settings, then turn it on here.", stops: true, help: .settings)
        case .restricted:
            self.init("Not allowed on this iPhone, by Screen Time or a profile.", stops: true, help: nil)
        }
    }

    private init(_ words: String, stops: Bool, help: Help?) {
        self.words = words
        self.stops = stops
        self.help = help
    }
}

/// How "Run once to test" went, for the owner.
public struct ShortcutTest: Sendable, Equatable {
    public var words: String
    public var worked: Bool

    public init(_ ending: ShortcutRunner.Ending) {
        worked = false
        switch ending {
        case .answered(.ran(let answer)):
            let said = PlainText.line(answer, max: 300)
            words = said.isEmpty ? "It ran and gave no answer." : "It ran. Its answer: \(said)"
            worked = true
        case .answered(.cancelled):
            words = "It was cancelled before it ended."
        case .answered(.failed(let reason)):
            let why = PlainText.line(reason, max: 300)
            words = why.isEmpty ? "It stopped with an error." : "It stopped with an error: \(why)"
        case .notOpened(let reason):
            words = "It did not run: \(PlainText.line(reason, max: 300))."
        case .noAnswer:
            words = "It was started and has not answered. It may be running still."
        }
    }
}
