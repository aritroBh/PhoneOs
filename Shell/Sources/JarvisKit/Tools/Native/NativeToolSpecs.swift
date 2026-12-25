import Foundation
import JarvisCore

/// What the core is told about every native tool.
///
/// Each declares the app whose data it reaches, so the owner's level for that app, the
/// first-use question and the flow rule treat the tool like the app's own screen, and says
/// that it reaches nothing else (`selfContained`). `core/jarvis-sim/tools/native.json` holds
/// the same list for the simulator's scripted tasks; a test compares the two.
///
/// The descriptions are read by the model and must stay one short line; parameters are named
/// so that a call reads like the request.
enum NativeToolSpecs {
    static let calendarApp = "com.apple.mobilecal"
    static let remindersApp = "com.apple.reminders"
    static let contactsApp = "com.apple.MobileAddressBook"
    static let clockApp = "com.apple.mobiletimer"
    static let musicApp = "com.apple.Music"
    static let shortcutsApp = "com.apple.shortcuts"

    /// The tools of `group`; none for Shortcuts, whose tools are the owner's list
    /// (`ShortcutTools.spec`).
    static func specs(of group: ConnectionGroup) -> [ToolSpec] {
        switch group {
        case .calendar: [calendarFind, calendarAdd, calendarDelete]
        case .reminders: [remindersFind, remindersAdd, remindersDone]
        case .contacts: [contactsFind]
        case .alarms: [alarmSet, timerSet, alarmsList, alarmCancel]
        case .music: [musicPlay, musicControl]
        case .location: [locationNow]
        case .device: [deviceStatus]
        case .shortcuts: []
        }
    }

    private static let weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]

    private static func optional(_ name: String, _ kind: ParamKind, _ description: String) -> ToolParam {
        ToolSpecs.param(name, kind, required: false, description)
    }

    // MARK: - Calendar

    static let calendarFind = ToolSpecs.spec(
        name: "calendar_find",
        description: "The owner's calendar events from one day to another, both included; without to, on that one day.",
        params: [
            ToolSpecs.param("from", .date, "First day."),
            optional("to", .date, "Last day; left out: only the first."),
            optional("text", .string, "Only events with this in the title or place."),
        ],
        app: calendarApp,
        selfContained: true,
        keywords: ["event", "appointment", "meeting", "schedule", "agenda", "plan", "busy", "free", "when", "today", "tomorrow", "week", "weekend"]
            + weekdays + ["birthday", "dentist", "doctor", "lunch", "dinner", "next"]
    )

    static let calendarAdd = ToolSpecs.spec(
        name: "calendar_add",
        description: "Adds one event. Give start (it ends an hour later without end), or day for a whole day.",
        params: [
            ToolSpecs.param("title", .string, "The event's title."),
            optional("start", .dateTime, "When it starts."),
            optional("end", .dateTime, "When it ends; left out: an hour after start."),
            optional("day", .date, "The day of an all-day event, instead of start."),
            optional("place", .string, "Where it is."),
            optional("notes", .string, "Notes."),
            optional("calendar", .string, "The calendar it goes to, if one is named; left out: the usual one."),
        ],
        app: calendarApp,
        selfContained: true,
        keywords: ["event", "appointment", "meeting", "schedule", "book", "put", "create", "new", "plan", "tomorrow", "tonight", "weekend"]
            + weekdays + ["birthday", "dentist", "doctor", "lunch", "dinner"]
    )

    static let calendarDelete = ToolSpecs.spec(
        name: "calendar_delete",
        description: "Deletes one event: its title and day as calendar_find shows them, start only if two have that title.",
        params: [
            ToolSpecs.param("title", .string, "The event's title."),
            ToolSpecs.param("day", .date, "The day it starts."),
            optional("start", .dateTime, "When it starts, if two events that day have this title."),
            optional("notify", .boolean, "true when the owner wants the other people who are invited to be told."),
        ],
        risk: .delete,
        app: calendarApp,
        selfContained: true,
        keywords: ["event", "appointment", "meeting", "cancel", "remove", "drop"]
    )

    // MARK: - Reminders

    static let remindersFind = ToolSpecs.spec(
        name: "reminders_find",
        description: "Reminders that are not done, with their list and when they are due.",
        params: [
            optional("text", .string, "Only reminders with this in the title."),
            optional("list", .string, "Only this list."),
        ],
        app: remindersApp,
        selfContained: true,
        keywords: ["reminder", "remind", "todo", "task", "list", "open", "due", "forget", "have", "today"]
    )

    static let remindersAdd = ToolSpecs.spec(
        name: "reminders_add",
        description: "Adds a reminder: due at a time, or on a day, or without either.",
        params: [
            ToolSpecs.param("title", .string, "What to be reminded of."),
            optional("due", .dateTime, "When it is due; it alerts then."),
            optional("day", .date, "The day it is due, instead of due."),
            optional("list", .string, "The list it goes to; left out: the usual one."),
            optional("notes", .string, "Notes."),
        ],
        app: remindersApp,
        selfContained: true,
        keywords: ["remind", "reminder", "remember", "todo", "task", "forget", "buy", "later", "tomorrow", "tonight", "list", "shopping", "groceries",
                   "put", "add", "write", "note"] + weekdays
    )

    static let remindersDone = ToolSpecs.spec(
        name: "reminders_done",
        description: "Marks one reminder as done: its title as reminders_find shows it, list or day only if two have that title.",
        params: [
            ToolSpecs.param("title", .string, "The reminder's title."),
            optional("list", .string, "Its list, if two have this title."),
            optional("day", .date, "The day it is due, if two have this title or it repeats."),
        ],
        app: remindersApp,
        selfContained: true,
        keywords: ["done", "finish", "complete", "tick", "check", "off", "reminder", "task"]
    )

    // MARK: - Contacts

    static let contactsFind = ToolSpecs.spec(
        name: "contacts_find",
        description: "Phone numbers and mail addresses of a person in the owner's contacts, by name.",
        params: [ToolSpecs.param("name", .string, "The person's name or a part of it.")],
        app: contactsApp,
        selfContained: true,
        keywords: ["contact", "phone", "number", "mail", "email", "address", "call", "text", "message", "write", "send", "tell"]
    )

    // MARK: - Alarms

    static let alarmSet = ToolSpecs.spec(
        name: "alarm_set",
        description: "Sets an alarm that rings at a time, once or repeating.",
        params: [
            ToolSpecs.param("time", .dateTime, "When it rings (first)."),
            optional("title", .string, "What it is for."),
            optional("repeats", .choice(values: AlarmRepeat.allCases.map(\.rawValue)), "Left out: only once."),
        ],
        app: clockApp,
        selfContained: true,
        keywords: ["alarm", "wake", "ring", "tomorrow", "morning"] + weekdays
    )

    static let timerSet = ToolSpecs.spec(
        name: "timer_set",
        description: "Starts a timer that rings after a length of time.",
        params: [
            ToolSpecs.param("length", .duration, "How long it runs."),
            optional("title", .string, "What it is for."),
        ],
        app: clockApp,
        selfContained: true,
        keywords: ["timer", "minute", "hour", "second", "countdown", "ring"]
    )

    static let alarmsList = ToolSpecs.spec(
        name: "alarms_list",
        description: "The alarms and timers Jarvis set. Those made in the Clock app cannot be seen.",
        app: clockApp,
        selfContained: true,
        keywords: ["alarm", "timer", "ring", "wake"]
    )

    static let alarmCancel = ToolSpecs.spec(
        name: "alarm_cancel",
        description: "Cancels one alarm or timer Jarvis set, by its title or time as alarms_list shows them. A repeating one ends for all days.",
        params: [
            optional("title", .string, "Its title."),
            optional("time", .dateTime, "When it rings."),
            optional("repeats", .choice(values: AlarmDays.allCases.map(\.rawValue)), "How often it rings; needed to end one that repeats."),
        ],
        risk: .delete,
        app: clockApp,
        selfContained: true,
        keywords: ["alarm", "timer", "cancel", "remove", "stop", "off"]
    )

    // MARK: - Music

    static let musicPlay = ToolSpecs.spec(
        name: "music_play",
        description: "Plays a song, album, artist or playlist from the owner's music library, by name.",
        params: [
            ToolSpecs.param("name", .string, "Its name."),
            optional("kind", .choice(values: MusicKind.allCases.map(\.rawValue)), "What it is, if the name alone could mean two things."),
            optional("shuffle", .boolean, "In random order."),
        ],
        app: musicApp,
        selfContained: true,
        keywords: ["play", "music", "song", "album", "artist", "playlist", "listen", "put", "shuffle"]
    )

    static let musicControl = ToolSpecs.spec(
        name: "music_control",
        description: "Plays, pauses or skips the music that is playing.",
        params: [ToolSpecs.param("action", .choice(values: MusicAction.allCases.map(\.rawValue)), "What to do.")],
        app: musicApp,
        selfContained: true,
        keywords: ["pause", "stop", "resume", "continue", "skip", "next", "previous", "back", "music", "song"]
    )

    // MARK: - Location and device

    /// Where the owner is belongs to no app and is no one's to read unasked: not
    /// self-contained, so the owner is asked the first time.
    static let locationNow = ToolSpecs.spec(
        name: "location_now",
        description: "Where the phone is now: the name of the place, and its coordinates if asked for.",
        params: [optional("coordinates", .boolean, "Also give latitude and longitude.")],
        keywords: ["where", "location", "place", "here", "address", "near", "city", "street"]
    )

    /// Reaches nothing, but what it says is the owner's: a source for the flow rule, not a
    /// public fact.
    static let deviceStatus = ToolSpecs.spec(
        name: "device_status",
        description: "The phone's battery level, whether it charges, its free storage and Low Power Mode.",
        selfContained: true,
        keywords: ["battery", "charge", "charging", "power", "storage", "space", "full", "phone"]
    )
}
