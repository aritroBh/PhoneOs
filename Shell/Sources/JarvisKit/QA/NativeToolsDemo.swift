import Foundation

/// The native tools without the phone's own data: an in-memory phone and scripted tasks that
/// use it, for the demo mode, the app's UI tests (`-jarvis-fake-connections`) and the Linux
/// tests.
public enum NativeToolsDemo {
    /// A phone with a little of everything, on the days around `time`'s today. iOS says yes to
    /// every permission it is asked for, except Contacts: that one the owner refuses.
    public static func phone(time: PhoneClock = PhoneClock()) -> InMemoryNativePhone {
        var state = InMemoryNativePhone.State()
        state.answers = [.contacts: .denied]
        let tomorrow = time.start(of: time.today.adding(1))
        state.events = [
            CalendarEvent(id: "dentist", title: "Dentist", start: tomorrow.addingTimeInterval(10.5 * 3_600), end: tomorrow.addingTimeInterval(11 * 3_600),
                          place: "Dr. Weber", calendar: "Home"),
        ]
        state.reminders = [ReminderItem(id: "plants", title: "Water the plants", due: .day(time.today.adding(1)), list: "Reminders")]
        state.contacts = [ContactCard(name: "Alex Rivera", phones: [.init("mobile", "+1 555 0142")], mails: [.init("home", "alex@example.com")])]
        state.library = [MusicItem(id: "blue", kind: .album, name: "Kind of Blue", artist: "Miles Davis")]
        return InMemoryNativePhone(state)
    }

    /// The Shortcut the demo's list holds.
    public static let listed = ListedShortcut(name: "Log water", purpose: "Adds a glass of water to the health log.")

    /// Answers a run of `phone`'s Shortcuts the way the Shortcuts app does: it opens the
    /// return link of the run it was given.
    public static func answer(_ link: URL, as text: String, to returns: ShortcutReturns) {
        let query = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems ?? []
        guard let success = query.first(where: { $0.name == "x-success" })?.value, var back = URLComponents(string: success) else { return }
        back.queryItems = [URLQueryItem(name: "result", value: text)]
        if let url = back.url { returns.receive(url) }
    }

    /// The scripted model's steps for a task about the tools, `nil` for any other task
    /// (`words` in small letters): "… dinner …" makes a calendar entry on the next Friday at 7,
    /// "run my … shortcut" runs the Shortcut of that name.
    static func script(for words: String, time: PhoneClock = PhoneClock()) -> [ScriptStep]? {
        if words.contains("dinner") {
            let friday = (1...7).lazy.map { time.today.adding($0) }.first { $0.weekday == 5 } ?? time.today
            return [
                .callTool("clock_now", arguments: [:]),
                .callTool("calendar_add", arguments: ["title": "Dinner with Sam", "start": .string("\(friday)T19:00")]),
                .reportToolResult,
            ]
        }
        if words.hasPrefix("run my "), words.hasSuffix(" shortcut") {
            // The name as the owner would write it: "Log water", "Movie night".
            let name = words.dropFirst("run my ".count).dropLast(" shortcut".count)
            return [.callTool("shortcut_run:" + name.prefix(1).uppercased() + name.dropFirst(), arguments: [:]), .reportToolResult]
        }
        return nil
    }
}
