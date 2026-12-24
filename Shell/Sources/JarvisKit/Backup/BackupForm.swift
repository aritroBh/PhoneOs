import Foundation
import JarvisCore

/// The form for a new backup. It gives a protection only when the passphrase is good and was
/// typed twice, or when the owner read what a file without one means and agreed.
public struct BackupForm: Sendable, Equatable {
    /// Past tasks go into the file too.
    public var pastTasks = false
    public var passphrase = ""
    public var again = ""
    /// The owner agreed to `BackupText.openWarning`.
    public private(set) var isOpen = false

    public init() {}

    /// The owner read the warning and wants a file without a passphrase.
    public mutating func acceptOpenFile() {
        isOpen = true
        forgetPassphrase()
    }

    /// Back to a passphrase.
    public mutating func usePassphrase() { isOpen = false }

    /// The passphrase was used, or the form goes.
    public mutating func forgetPassphrase() {
        passphrase = ""
        again = ""
    }

    /// What stops the file from being made, in the owner's words; `nil` when it can be made.
    public var problem: String? {
        if isOpen { return nil }
        let normal = Self.normalized(passphrase)
        if normal.isEmpty { return "Choose a passphrase." }
        switch backupPassphraseProblem(passphrase: normal) {
        case .tooShort: return "At least \(backupMinPassphraseChars()) characters. A few words are easy to remember."
        case .onlyDigits: return "Not only digits: a code is guessed quickly."
        case .repetitive: return "Use more than a few different characters."
        case nil: break
        }
        if again.isEmpty { return "Type it once more, so a typing mistake cannot lock you out." }
        return Self.normalized(again) == normal ? nil : "The two are not the same."
    }

    /// How the file is protected; `nil` while something is missing.
    public var protection: BackupProtection? {
        if isOpen { return BackupProtection.none }
        return problem == nil ? .passphrase(passphrase) : nil
    }

    /// The passphrase as it is used: without blanks around it (a pasted line end), and with
    /// letters like "é" always written the same way, whichever keyboard typed them.
    static func normalized(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines).precomposedStringWithCanonicalMapping
    }
}
