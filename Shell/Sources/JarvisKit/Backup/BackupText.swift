import Foundation
import JarvisCore

/// What the backup screens say. Whatever comes from a file is shown as data between these
/// words, on one line and without hidden characters.
public enum BackupText {
    /// Why a backup is worth making.
    public static let purpose: SetupText =
        "One file with what is yours in Jarvis. Make one before you sign Jarvis with another Apple ID: iOS then starts it empty. It also helps when the phone breaks."

    /// For the installation screen (docs/INSTALL.md says the same).
    public static let beforeNewAccount: SetupText =
        "Before you sign Jarvis with another Apple ID, make a backup. To iOS it is a new app then, and it starts without your skills, workflows, learned routines, rules and past tasks."

    /// What is never in the file, and why.
    public static let notInFile: [(what: SetupText, why: SetupText)] = [
        ("Which apps you allowed", "Jarvis asks again the first time it acts in an app. Only a touch on the phone it runs on says yes."),
        ("Paired devices and keys", "The runner and your other devices are connected anew."),
        ("Remote control", "It opens the phone to your network, so you switch it on yourself."),
        ("The model, and the addresses of a model or runner on a computer", "They belong to this phone and this network."),
        ("Passwords, codes and card numbers", "A skill, workflow or routine that seems to hold one is left out."),
        ("Pictures of the screen", "Jarvis never stores them."),
    ]

    /// Before a file without a passphrase.
    public static let openWarning: SetupText =
        "Anyone who gets this file can read your skills, workflows, routines and rules, and change them before you restore it. If you lose a passphrase, nobody can open the file. Still without one?"

    /// Before a file is opened, and above what it holds.
    public static let fromAnybody: SetupText =
        "Anyone can make a file like this. Go on only if you made it yourself."

    public static let restoreRules: SetupText =
        "Restoring only adds. What is on this phone stays as it is, also when the file has another version of it. New skills and workflows arrive switched off."

    public static let loosens: SetupText =
        "With these settings Jarvis asks less or may do more than now. Each one changes only if you switch it on here."

    public static let routines: SetupText =
        "A learned routine runs without the model when you ask for a task in these words. Jarvis still asks before every risky step."

    /// While a restore that counts is not in place (`FileSwap`).
    static let unfinished =
        "The restored backup is not completely in place. Close Jarvis in the app switcher and open it again: it then finishes by itself."

    static let unreadable = "Jarvis cannot read its own files yet. Unlock the phone and try again."

    // MARK: - Problems

    static func message(_ problem: BackupProblem) -> String {
        switch problem {
        case .busy: "A task is running. Wait until it has ended, then try again."
        case .storage(let why): "\(why) Nothing was changed."
        case .outdated: "Something on this phone changed in the meantime. Look at the list again; nothing was changed yet."
        case .unfinished: unfinished
        case .file(let error):
            switch error {
            case .NotABackup: "This is not a Jarvis backup."
            case .TooLarge: "This file is larger than any Jarvis backup, so Jarvis did not open it."
            case .CutShort: "This file is not complete. Copy or download it again."
            case .Damaged: "This file is damaged. Use another copy of it."
            case .Newer: "This backup was made by a newer version of Jarvis. Update Jarvis on this phone first."
            case .PassphraseNeeded: "This backup needs its passphrase."
            case .WrongPassphrase: "This passphrase does not open the backup."
            case .Malformed: "Jarvis did not make this file, so it does not open it."
            case .WeakPassphrase: "Choose a stronger passphrase."
            case .PartTooLarge(let kind): "There is too much for one backup: \(name(kind))."
            case .Entropy: "iOS gave no usable random numbers. Try again."
            case .Phone(let kind): "Jarvis cannot read this on the phone: \(name(kind)). Nothing was changed."
            case .Internal: "Something went wrong inside Jarvis. Nothing was changed."
            }
        }
    }

    static func name(_ kind: BackupPartKind) -> String {
        switch kind {
        case .settings: "settings"
        case .skills: "skills"
        case .workflows: "workflows"
        case .routines: "learned routines"
        case .history: "past tasks"
        }
    }

    static func leftOut(_ item: BackupLeftOut) -> String {
        let what = switch item.kind {
        case .skills: "The skill"
        case .workflows: "The workflow"
        case .routines: "The learned routine"
        case .settings, .history: "An entry"
        }
        let name = item.name.isEmpty ? "without a readable name" : "\u{201C}\(oneLine(item.name, most: 60))\u{201D}"
        return "\(what) \(name): " + (item.holdsSecret ? "it holds what looks like a password, a code or a card number." : "Jarvis cannot read it.")
    }

    /// What of an opened file is not used.
    static func notes(_ backup: OpenedBackup) -> [String] {
        var notes: [String] = []
        for kind in backup.info.newer { notes.append("The \(name(kind)) were saved by a newer version of Jarvis and are left out.") }
        if backup.info.unknownParts > 0 { notes.append("The file also holds something this version of Jarvis does not know. It is left out.") }
        if backup.info.settingsJson != nil, backup.settings == nil { notes.append("The settings hold a value this version of Jarvis does not know, so none of them is used.") }
        if backup.info.historyJson != nil, backup.history == nil { notes.append("The past tasks cannot be read and are left out.") }
        var refused = backup.info.refused.map { ($0.kind, Int($0.count)) }
        if let count = backup.history?.refused, count > 0 { refused.append((.history, count)) }
        for (kind, count) in refused { notes.append("Not valid, and left out: \(count) of the \(name(kind)).") }
        return notes
    }

    // MARK: - Text from a file

    /// `text` as one line of at most `most` characters, without control characters and those
    /// that show nothing or turn text around.
    static func oneLine(_ text: String, most: Int) -> String {
        var line = ""
        for scalar in text.unicodeScalars {
            switch scalar.properties.generalCategory {
            case .control, .lineSeparator, .paragraphSeparator, .spaceSeparator:
                if !line.isEmpty, line.last != " " { line.append(" ") }
            case .format, .surrogate, .privateUse, .unassigned: continue
            default: line.unicodeScalars.append(scalar)
            }
            if line.count > most { break }
        }
        while line.last == " " { line.removeLast() }
        return line.count > most ? line.prefix(most - 1) + "…" : line
    }

    /// A date a file names; `nil` for one no backup can have (before 2020, or centuries away).
    static func date(milliseconds: UInt64) -> Date? {
        let seconds = Double(milliseconds) / 1_000
        return (1_577_836_800...4_102_444_800).contains(seconds) ? Date(timeIntervalSince1970: seconds) : nil
    }
}
