import Foundation
import JarvisCore

/// What the backup screens say. Whatever comes from a file is shown as data between these
/// words, on one line and without hidden characters.
public enum BackupText {
    /// Why a backup is worth making.
    public static let purpose: SetupText =
        "One file with what is yours in Jarvis. Make one now and then, and always before you sign Jarvis with another Apple ID: it then starts empty. From a Jarvis that no longer opens, or a broken phone, nothing can be taken out."

    /// For the installation screen (docs/INSTALL.md says the same).
    public static let beforeNewAccount: SetupText =
        "To iOS a Jarvis signed with another Apple ID is a new app: it starts without your skills, workflows, learned tasks, rules and past tasks. Once this Jarvis no longer opens, nothing can be taken out of it any more."

    /// Above the way to a backup on the first page of the first run.
    public static let usedBefore: SetupText = "You used Jarvis before?"

    /// Something that is never in the file, and why.
    public struct Absent: Sendable, Hashable {
        public let what: SetupText
        public let why: SetupText
    }

    public static let notInFile = [
        Absent(what: "Which apps you allowed",
               why: "Jarvis asks again the first time it acts in an app. Only a touch on the phone it runs on says yes."),
        Absent(what: "Paired devices and keys", why: "The runner and your other devices are connected anew."),
        Absent(what: "Connections to Calendar, Contacts and other apps", why: "iOS asks you for each one when you switch it on."),
        Absent(what: "Remote control", why: "It opens the phone to your network, so you switch it on yourself."),
        Absent(what: "The model, and the addresses of a model or runner on a computer", why: "They belong to this phone and this network."),
        Absent(what: "Passwords, codes and card numbers", why: "A skill, workflow or learned task that seems to hold one is left out."),
        Absent(what: "The steps of past tasks", why: "They name what was on the screen, so they stay on this phone."),
        Absent(what: "Pictures of the screen", why: "Jarvis never stores them."),
    ]

    /// Under the two passphrase fields.
    public static let passphrase: SetupText =
        "Jarvis does not keep the passphrase. Without it nobody can open the file, and you cannot either."

    /// Under the switch for past tasks.
    public static let pastTasks: SetupText =
        "What you asked for and how it ended, as Activity shows it."

    /// Before a file without a passphrase.
    public static let openWarning: SetupText =
        "Anyone who gets this file can read your skills, workflows, learned tasks and rules, and change them before you restore it. If you lose a passphrase, nobody can open the file. Still without one?"

    /// Before a file is opened, and above what it holds.
    public static let fromAnybody: SetupText =
        "Anyone can make a file like this. Go on only if you made it yourself."

    public static let restoreRules: SetupText =
        "Restoring only adds. What is on this phone stays as it is, also when the file has another version of it. New skills and workflows arrive switched off."

    /// Before a skill or workflow of a file is switched on for the first time (`FileWords`).
    public static let becomeYours: SetupText =
        "These words are from a file. Jarvis will treat them as yours."

    public static let loosens: SetupText =
        "With these settings Jarvis asks less or may do more than now. Each one changes only if you switch it on here."

    public static let routines: SetupText =
        "When you ask for a learned task in these words, Jarvis repeats its steps instead of finding its own way. It still asks before every risky step."

    /// After a restore.
    public static let afterwards: SetupText =
        "Jarvis asks again the first time it acts in an app. The model, the runner and paired devices are not in a backup: set them up on this phone."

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
        case .notOwner: OwnerCheck.refusedText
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
        case .routines: "learned tasks"
        case .history: "past tasks"
        }
    }

    // MARK: - Counts

    /// "1 skill", "no learned tasks".
    public static func count(_ count: Int, _ kind: BackupPartKind) -> String {
        "\(count == 0 ? "no" : String(count)) \(count == 1 ? String(name(kind).dropLast()) : name(kind))"
    }

    /// "Your settings, 4 skills, 1 workflow and 7 learned tasks."
    public static func holds(_ contents: BackupContents) -> String {
        "Your settings, \(count(contents.skills, .skills)), \(count(contents.workflows, .workflows)) and \(count(contents.routines, .routines))."
    }

    /// "2 new, 1 already here": what happens to the things of one kind.
    public static func summary(_ fates: [BackupFate]) -> String {
        [(BackupFate.added, "new"), (.here, "already here"), (.phoneKept, "with another version here, which stays"), (.noRoom, "without room here")]
            .compactMap { fate, words in
                let count = fates.filter { $0 == fate }.count
                return count == 0 ? nil : "\(count) \(words)"
            }.joined(separator: ", ")
    }

    /// What happens to one of them.
    public static func words(_ fate: BackupFate) -> String {
        switch fate {
        case .added: "New"
        case .here: "Already here"
        case .phoneKept: "Another version is here. It stays."
        case .noRoom: "No room for it here"
        }
    }

    /// What a restore did, a line each. (New skills and workflows are listed by name.)
    public static func lines(_ result: BackupResult) -> [String] {
        func line(_ count: Int, _ kind: BackupPartKind, _ done: String) -> String? {
            count == 0 ? nil : "\(self.count(count, kind)) \(count == 1 ? "was" : "were") \(done)."
        }
        return [
            line(result.settings, .settings, "changed"),
            line(result.skills.count, .skills, "added, switched off"),
            line(result.workflows.count, .workflows, "added, switched off"),
            line(result.routines, .routines, "added"),
            line(result.pastTasks, .history, "added to Activity"),
        ].compactMap { $0 }
    }

    static func leftOut(_ item: BackupLeftOut) -> String {
        let what = switch item.kind {
        case .skills: "The skill"
        case .workflows: "The workflow"
        case .routines: "The learned task"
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

    /// Skills and workflows of the file that take the place of one this phone cannot read. All
    /// else on the phone stays.
    static func replaced(_ plan: BackupPlan) -> [String] {
        func note(_ names: [String], _ kind: BackupPartKind) -> String? {
            if names.isEmpty { return nil }
            let shown = names.prefix(5).map { "\u{201C}\(oneLine($0, most: 60))\u{201D}" }.joined(separator: ", ")
            let more = names.count > 5 ? " and \(names.count - 5) more" : ""
            let place = names.count == 1 ? "takes its place" : "take their place"
            return "Jarvis cannot read \(count(names.count, kind)) on this phone any more. From the file, \(shown)\(more) \(place)."
        }
        return [
            note(plan.skills.filter(\.replacesUnreadable).map(\.skill.name), .skills),
            note(plan.workflows.filter(\.replacesUnreadable).map(\.workflow.name), .workflows),
        ].compactMap { $0 }
    }

    // MARK: - Text from a file

    /// `text` with its line breaks, each line cleaned as `oneLine` does it.
    static func paragraphs(_ text: String, most: Int) -> String {
        let lines = text.prefix(most + 1).split(whereSeparator: \.isNewline).map { oneLine(String($0), most: most) }.filter { !$0.isEmpty }
        return lines.joined(separator: "\n") + (text.count > most ? "…" : "")
    }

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
