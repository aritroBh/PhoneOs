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

    /// The native tools over `phone`, for the app's demo mode; Shortcuts answers every run with
    /// "250 ml". `used`: as `connections` finds it, some weeks later. `openLink` gets the link
    /// Shortcuts answers with: the app has iOS open it, so that the way back is the real one;
    /// without it the link is taken in at once.
    /// `device`: its battery, when it is another one than the demo phone's.
    public static func toolkit(alarms: URL, used: Bool = false, device: DeviceState? = nil, openLink: (@Sendable (URL) -> Void)? = nil) -> NativeToolkit {
        let returns = ShortcutReturns()
        let open = openLink ?? { returns.receive($0) }
        var state = phone().now
        if let device { state.device = device }
        if used {
            state.permissions = [.calendar: .allowed, .reminders: .denied, .contacts: .partly, .alarms: .allowed, .location: .notAsked,
                                 .device: .notNeeded, .shortcuts: .notNeeded]
            let weekdays = [1, 2, 3, 4, 5]
            let gym = AlarmRecord(id: UUID(), title: "Gym", kind: .alarm, at: Date(), hour: 6, minute: 30, weekdays: weekdays)
            state.alarms[gym.id] = .weekly(hour: 6, minute: 30, weekdays: Set(weekdays))
            try? AlarmBook(fileURL: alarms).change { $0 = [gym] }
        }
        let phone = InMemoryNativePhone(state, onOpen: { if let link = answer(to: $0, "250 ml") { open(link) } })
        return NativeToolkit(ports: phone.ports, alarms: alarms, returns: returns)
    }

    /// Settings of an owner who uses the tools: one permission was taken away in Settings since,
    /// one was given for a while only.
    public static let connections = ConnectionSettings(
        on: [.calendar, .reminders, .contacts, .alarms, .location, .shortcuts],
        shortcuts: [listed, ListedShortcut(name: "Note", purpose: "Adds a line to my notes.", takesText: true, asksEveryTime: false)]
    )

    /// The Shortcut the demo's list holds.
    public static let listed = ListedShortcut(name: "Log water", purpose: "Adds a glass of water to the health log.")

    /// The link with which the Shortcuts app answers the run that `link` started: the run's own
    /// return link, with what the Shortcut gave.
    static func answer(to link: URL, _ text: String) -> URL? {
        let query = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems ?? []
        guard let success = query.first(where: { $0.name == "x-success" })?.value, var back = URLComponents(string: success) else { return nil }
        back.queryItems = [URLQueryItem(name: "result", value: text)]
        return back.url
    }

    /// The scripted model's steps for a task about the tools, `nil` for any other task:
    /// "… dinner …" makes a calendar entry on the next Friday at 7, "Run my … shortcut" runs the
    /// Shortcut of that name, and "Call contacts_find: name=Kate Bell" any tool with any arguments
    /// (`; ` between two), for the UI tests that run the real ones.
    static func script(for task: String, time: PhoneClock = PhoneClock()) -> [ScriptStep]? {
        let words = task.lowercased()
        if words.hasPrefix("call ") { return call(task.dropFirst("call ".count)) }
        if words.contains("dinner") {
            let friday = (1...7).lazy.map { time.today.adding($0) }.first { $0.weekday == 5 } ?? time.today
            return [
                .callTool("clock_now", arguments: [:]),
                .callTool("calendar_add", arguments: ["title": "Dinner with Sam", "start": .string("\(friday)T19:00")]),
                .reportToolResult,
            ]
        }
        if words.hasPrefix("run my "), words.hasSuffix(" shortcut") {
            // The name as the owner would write it: "Log water", "New Shortcut".
            let name = task.dropFirst("run my ".count).dropLast(" shortcut".count)
            return [.callTool("shortcut_run:" + name.prefix(1).uppercased() + name.dropFirst(), arguments: [:]), .reportToolResult]
        }
        return nil
    }

    private static func call(_ text: Substring) -> [ScriptStep] {
        // Only the first colon ends the name: times have some of their own.
        let parts = text.split(separator: ":", maxSplits: 1)
        var arguments: [String: JSONValue] = [:]
        for pair in (parts.count > 1 ? parts[1] : "").split(separator: ";") {
            let sides = pair.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
            guard sides.count == 2 else { continue }
            arguments[sides[0]] = switch sides[1] {
            case "true": true
            case "false": false
            default: .string(sides[1])
            }
        }
        return [.callTool(parts.first?.trimmingCharacters(in: .whitespaces) ?? "", arguments: arguments), .reportToolResult]
    }
}
