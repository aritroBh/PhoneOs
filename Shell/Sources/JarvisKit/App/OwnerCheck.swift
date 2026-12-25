import Foundation

/// iOS's own check of who holds the phone: Face ID, Touch ID or the passcode. iOS draws the page
/// and reads the code; Jarvis hears yes or no.
@MainActor
public protocol OwnerCheckPort: Sendable {
    /// Without a passcode iOS has nothing to check.
    var hasPasscode: Bool { get }
    /// Whether it is the owner. `reason` stands on iOS's page.
    func isOwner(_ reason: String) async -> Bool
}

/// A phone without a passcode, and the playground.
public struct PhoneWithoutPasscode: OwnerCheckPort {
    public init() {}
    public var hasPasscode: Bool { false }
    public func isOwner(_ reason: String) async -> Bool { true }
}

/// Makes sure that it is the owner who lets something happen that goes on when the phone is out
/// of the hand again: a looser setting (`SettingsChanges`), a paired device and what it may do
/// (`RemoteControlService`), a backup (`BackupService`). Whoever holds the unlocked phone for a
/// minute could otherwise leave it open for good. The owner can have it for their yes to a
/// payment as well (`CheckedYes`). What makes Jarvis more careful, removes a device or stops a
/// task never comes here.
///
/// On a phone without a passcode nobody is asked: whoever picks it up is in.
@MainActor
public final class OwnerCheck {
    public enum Reason: Sendable, CaseIterable {
        case settings, device, backup, restore, approval

        /// What iOS's page says, so that an owner who is handed the phone knows what for.
        var text: String {
            switch self {
            case .settings: "With this change Jarvis may do more, or asks you less."
            case .device: "Another device gets to use Jarvis on this iPhone."
            case .backup: "The backup file holds your rules, skills and workflows."
            case .restore: "The settings you take from the file let Jarvis do more."
            case .approval: "You approve what may be a payment, a purchase or an account change."
            }
        }
    }

    /// What a screen says when it was not the owner, or they cancelled.
    public nonisolated static let refusedText = "Not done: iOS did not confirm that it is you."
    /// So long a yes counts for the very same thing: "+" touched five times asks once.
    static let holds = Duration.seconds(60)

    private let port: any OwnerCheckPort
    private let now: @MainActor () -> ContinuousClock.Instant
    private var passed: (about: Set<String>, until: ContinuousClock.Instant)?
    private var isAsking = false

    public convenience init(port: any OwnerCheckPort) {
        self.init(port: port, now: { .now })
    }

    init(port: any OwnerCheckPort, now: @escaping @MainActor () -> ContinuousClock.Instant) {
        self.port = port
        self.now = now
    }

    /// Whether iOS can check anything: the phone has a passcode.
    public var canAsk: Bool { port.hasPasscode }

    /// Whether `about` (the names of the settings, a device's id; none is nothing to ask for) may
    /// change now without a question.
    public func isFree(_ about: Set<String>) -> Bool {
        if about.isEmpty { return true }
        if let passed, now() < passed.until, about.isSubset(of: passed.about) { return true }
        return !port.hasPasscode
    }

    /// Whether `about` may change; iOS asks unless it `isFree`. A second touch while iOS's page
    /// comes up gets a no: it is one question at a time.
    public func passes(_ reason: Reason, about: Set<String>) async -> Bool {
        if isFree(about) { return true }
        guard !isAsking else { return false }
        isAsking = true
        defer { isAsking = false }
        guard await port.isOwner(reason.text) else { return false }
        passed = (about, now() + Self.holds)
        return true
    }
}
