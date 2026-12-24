import Foundation
import JarvisCore

/// How the sheet asks about a tool: the core's line names the tool as the model calls it
/// (`Run calendar_delete (day: 2026-12-28, title: Dentist)`), the owner reads a question. The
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
        question = tool.question
        group = tool.group.title
    }

    private static let run = "Run "
    private static let shortcut = "the Shortcut \""

    /// The question of a first use, from the core's text: its first sentence, or what it
    /// means for a tool whose name says nothing to the owner.
    static func firstUse(in summary: String) -> String {
        let sentence = summary.firstIndex(of: "?").map { String(summary[...$0]) } ?? summary
        let tool = "Let Jarvis use the tool "
        if sentence.hasPrefix(tool), let known = firstUses[String(sentence.dropFirst(tool.count).dropLast())] { return known }
        return sentence
    }

    /// Tools with no app of their own.
    private static let firstUses = [
        NativeToolSpecs.locationNow.name: "Let Jarvis see where you are?",
    ]

    private static let questions: [String: (group: ConnectionGroup, question: String)] = {
        var all: [String: (group: ConnectionGroup, question: String)] = [:]
        for group in ConnectionGroup.allCases {
            for spec in NativeToolSpecs.specs(of: group) { all[spec.name] = (group, question(spec.name)) }
        }
        return all
    }()

    private static func question(_ tool: String) -> String {
        switch tool {
        case NativeToolSpecs.calendarFind.name: "Look at your calendar?"
        case NativeToolSpecs.calendarAdd.name: "Add this event to your calendar?"
        case NativeToolSpecs.calendarDelete.name: "Delete this event from your calendar?"
        case NativeToolSpecs.remindersFind.name: "Look at your reminders?"
        case NativeToolSpecs.remindersAdd.name: "Add this reminder?"
        case NativeToolSpecs.remindersDone.name: "Mark this reminder as done?"
        case NativeToolSpecs.contactsFind.name: "Look this name up in your contacts?"
        case NativeToolSpecs.alarmSet.name: "Set this alarm?"
        case NativeToolSpecs.timerSet.name: "Start this timer?"
        case NativeToolSpecs.alarmsList.name: "List the alarms Jarvis set?"
        case NativeToolSpecs.alarmCancel.name: "Cancel this alarm?"
        case NativeToolSpecs.musicPlay.name: "Play this in Music?"
        case NativeToolSpecs.musicControl.name: "Control the music?"
        case NativeToolSpecs.locationNow.name: "Look up where you are?"
        case NativeToolSpecs.deviceStatus.name: "Read battery and storage?"
        default: "Use \(tool)?"
        }
    }
}
