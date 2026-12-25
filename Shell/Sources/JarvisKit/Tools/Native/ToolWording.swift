import Foundation
import JarvisCore

/// How the sheet asks about a tool: the core's line names the tool as the model calls it
/// (`Run calendar_delete (day: "2026-12-28", title: "Dentist")`), the owner reads a question. The
/// core's line stays below it, with every value the call has.
struct ToolWording: Equatable {
    /// "Delete an event from your calendar?"
    var question: String
    /// The group it belongs to ("Calendar").
    var group: String

    /// `nil` for a tool this app does not have.
    init?(_ request: ConfirmRequest) {
        let action = request.rows.first { $0.kind == .action }?.display ?? request.summary
        guard action.hasPrefix(Self.run) else { return nil }
        let rest = action.dropFirst(Self.run.count)
        if rest.hasPrefix(Self.shortcut), let end = rest.dropFirst(Self.shortcut.count).firstIndex(of: "\"") {
            question = "Run the Shortcut “\(rest[rest.index(rest.startIndex, offsetBy: Self.shortcut.count)..<end])”?"
            group = "Shortcut"
            return
        }
        guard let tool = Self.questions[String(rest.prefix { $0 != " " && $0 != "." })] else { return nil }
        question = Self.wider(String(rest)) ?? tool.question
        group = tool.group.title
    }

    /// The question of a call that does more than the tool's own question says: it ends an alarm
    /// for all days, or other people hear of it. The core lists the values of a call by their
    /// names, a text in quotes (with none inside it), and these stand before a title, so nothing
    /// in a title can pose as one of them.
    private static func wider(_ call: String) -> String? {
        let ends = [AlarmDays.daily: "every day", .weekdays: "Monday to Friday", .weekends: "Saturday and Sunday", .weekly: "every week"]
        for (often, words) in ends where call.hasPrefix("\(S.alarmCancel.name) (repeats: \"\(often.rawValue)\"") {
            return "Cancel this alarm for \(words)?"
        }
        // The day is ten characters long: the core has checked it.
        let start = "\(S.calendarDelete.name) (day: \""
        if call.hasPrefix(start), call.dropFirst(start.count + 10).hasPrefix("\", notify: true") {
            return "Delete this event and tell everyone invited?"
        }
        return nil
    }

    private static let run = "Run "
    private static let shortcut = "the Shortcut \""

    /// The question of a first use, from the core's text: its first sentence, or what it
    /// means for a tool whose name says nothing to the owner.
    static func firstUse(in summary: String) -> String {
        // The question mark of the core's sentence: one inside quotes is part of a name.
        var quoted = false
        let end = summary.indices.first { index in
            if summary[index] == "\"" { quoted.toggle() }
            return summary[index] == "?" && !quoted
        }
        let sentence = end.map { String(summary[...$0]) } ?? summary
        let tool = "Let Jarvis use the tool "
        if sentence.hasPrefix(tool), let known = firstUses[String(sentence.dropFirst(tool.count).dropLast())] { return known }
        return sentence
    }

    /// Tools with no app of their own.
    private static let firstUses = [
        NativeToolSpecs.locationNow.name: "Let Jarvis see where you are?",
    ]

    /// The step of a run that called `tool` ("Add to your calendar"), `nil` for a tool that is
    /// not of `Tools/Native`.
    static func step(_ tool: String) -> String? {
        if tool.hasPrefix(shortcutToolPrefix()) { return "Run the Shortcut “\(tool.dropFirst(shortcutToolPrefix().count))”" }
        return words[tool]?.step
    }

    private static let questions: [String: (group: ConnectionGroup, question: String)] = {
        var all: [String: (group: ConnectionGroup, question: String)] = [:]
        for group in ConnectionGroup.allCases {
            for spec in NativeToolSpecs.specs(of: group) {
                all[spec.name] = (group, words[spec.name]?.question ?? "Use \(spec.name)?")
            }
        }
        return all
    }()

    private typealias S = NativeToolSpecs

    private static let words: [String: (step: String, question: String)] = [
        S.calendarFind.name: ("Look at your calendar", "Look at your calendar?"),
        S.calendarAdd.name: ("Add to your calendar", "Add this event to your calendar?"),
        S.calendarDelete.name: ("Delete from your calendar", "Delete this event from your calendar?"),
        S.remindersFind.name: ("Look at your reminders", "Look at your reminders?"),
        S.remindersAdd.name: ("Add a reminder", "Add this reminder?"),
        S.remindersDone.name: ("Mark a reminder as done", "Mark this reminder as done?"),
        S.contactsFind.name: ("Look in your contacts", "Look this name up in your contacts?"),
        S.alarmSet.name: ("Set an alarm", "Set this alarm?"),
        S.timerSet.name: ("Start a timer", "Start this timer?"),
        S.alarmsList.name: ("List the alarms Jarvis set", "List the alarms Jarvis set?"),
        S.alarmCancel.name: ("Cancel an alarm", "Cancel this alarm?"),
        S.musicPlay.name: ("Play music", "Play this in Music?"),
        S.musicControl.name: ("Control the music", "Control the music?"),
        S.locationNow.name: ("Look up where you are", "Look up where you are?"),
        S.deviceStatus.name: ("Read battery and storage", "Read battery and storage?"),
    ]
}
