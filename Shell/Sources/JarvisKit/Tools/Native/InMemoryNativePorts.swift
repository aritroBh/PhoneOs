import Foundation
import Synchronization

/// The phone's calendar, contacts and the rest in memory: the tests, the demo mode and the
/// app's own UI tests run the native tools against it. Nothing here reaches the phone.
public final class InMemoryNativePhone: PermissionPort, CalendarPort, RemindersPort, ContactsPort, AlarmsPort, MusicPort, LocationPort, DevicePort, LinkOpener {
    public struct State: Sendable {
        /// iOS's permissions; a group that is missing has not been asked for.
        public var permissions: [ConnectionGroup: ConnectionPermission] = [.device: .notNeeded, .shortcuts: .notNeeded]
        /// What the owner answers when iOS asks.
        public var answers: [ConnectionGroup: ConnectionPermission] = [:]
        /// Every time iOS asked.
        public var asked: [ConnectionGroup] = []
        public var events: [CalendarEvent] = []
        public var defaultCalendar = "Home"
        public var calendars = ["Home"]
        public var reminders: [ReminderItem] = []
        public var lists = ["Reminders"]
        /// Where a reminder goes when no list is named; `nil`: to the first one.
        public var defaultList: String?
        public var done: [ReminderItem] = []
        public var notes: [String: String] = [:]
        public var contacts: [ContactCard] = []
        public var alarms: [UUID: AlarmWhen] = [:]
        public var alarmTitles: [UUID: String] = [:]
        public var library: [MusicItem] = []
        public var playing: NowPlaying?
        public var shuffled = false
        public var place = PhonePlace(name: "1 Infinite Loop, Cupertino, United States", latitude: 37.33182, longitude: -122.03118, accuracy: 12)
        public var device = DeviceState(batteryPercent: 64, power: .battery, lowPowerMode: false, freeBytes: 41_200_000_000, totalBytes: 256_000_000_000)
        /// Links that were opened, and what opening one does.
        public var opened: [URL] = []
        public var opening = LinkOpening.opened
        /// Thrown by every read and write of a group's data, when set.
        public var failure: String?
        var made = 0

        public init() {}
    }

    private let state: Mutex<State>
    /// Called with every link that was opened (a test answers as Shortcuts would).
    private let onOpen: @Sendable (URL) -> Void

    public init(_ state: State = State(), onOpen: @escaping @Sendable (URL) -> Void = { _ in }) {
        self.state = Mutex(state)
        self.onOpen = onOpen
    }

    public var now: State { state.withLock { $0 } }

    public func change(_ body: (inout State) -> Void) { state.withLock { body(&$0) } }

    /// All ports of the native tools, over this phone.
    public var ports: NativePorts {
        NativePorts(permissions: self, calendar: self, reminders: self, contacts: self, alarms: self, music: self, location: self, device: self, links: self)
    }

    struct Failure: Error, CustomStringConvertible {
        let description: String
    }

    private func with<T: Sendable>(_ body: (inout State) throws -> T) throws -> T {
        try state.withLock { s in
            if let failure = s.failure { throw Failure(description: failure) }
            return try body(&s)
        }
    }

    // MARK: Permissions

    public func state(of group: ConnectionGroup) async -> ConnectionPermission {
        state.withLock { $0.permissions[group] ?? .notAsked }
    }

    public func request(_ group: ConnectionGroup) async -> ConnectionPermission {
        state.withLock { s in
            s.asked.append(group)
            let answer = s.answers[group] ?? .allowed
            s.permissions[group] = answer
            return answer
        }
    }

    // MARK: Calendar

    public func events(from start: Date, to end: Date) async throws -> [CalendarEvent] {
        try with { s in s.events.filter { $0.start < end && $0.end > start } }
    }

    public func calendars() async throws -> [String] { try with { $0.calendars } }

    public func add(_ event: NewCalendarEvent) async throws -> CalendarEvent {
        try with { s in
            s.made += 1
            let saved = CalendarEvent(id: "new-\(s.made)", title: event.title, start: event.start, end: event.end, allDay: event.allDay,
                                      place: event.place, notes: event.notes, calendar: event.calendar ?? s.defaultCalendar)
            s.events.append(saved)
            return saved
        }
    }

    public func delete(_ event: CalendarEvent) async throws {
        // One event: every occurrence of a series has the same id.
        try with { s in
            guard let at = s.events.firstIndex(of: event) else { throw Failure(description: "the event is not in the calendar any more") }
            s.events.remove(at: at)
        }
    }

    // MARK: Reminders

    public func open() async throws -> [ReminderItem] { try with { $0.reminders } }

    public func lists() async throws -> [String] { try with { $0.lists } }

    public func add(title: String, due: ReminderItem.Due?, list: String?, notes: String?) async throws -> ReminderItem {
        try with { s in
            s.made += 1
            let saved = ReminderItem(id: "new-\(s.made)", title: title, due: due, list: list ?? s.defaultList ?? s.lists.first ?? "Reminders")
            s.reminders.append(saved)
            s.notes[saved.id] = notes
            return saved
        }
    }

    public func complete(_ reminder: ReminderItem) async throws {
        try with { s in
            s.reminders.removeAll { $0.id == reminder.id }
            s.done.append(reminder)
        }
    }

    // MARK: Contacts

    public func find(name: String) async throws -> [ContactCard] {
        try with { s in s.contacts.filter { PlainText.matches(name, [$0.name, $0.organization]) } }
    }

    // MARK: Alarms

    public func schedule(id: UUID, title: String, when: AlarmWhen) async throws {
        try with { s in
            s.alarms[id] = when
            s.alarmTitles[id] = title
        }
    }

    public func cancel(id: UUID) async throws {
        try with { s in
            s.alarms[id] = nil
            s.alarmTitles[id] = nil
        }
    }

    public func scheduled() async throws -> Set<UUID> { try with { Set($0.alarms.keys) } }

    // MARK: Music

    /// As strict as a library can be: case and accents matter.
    public func items(_ kind: MusicKind, containing word: String?) async throws -> [MusicItem] {
        try with { s in
            s.library.filter { item in
                item.kind == kind && (word.map { item.name.contains($0) || item.artist?.contains($0) == true } ?? true)
            }
        }
    }

    public func play(_ item: MusicItem, shuffled: Bool) async throws {
        try with { s in
            s.playing = NowPlaying(title: item.name, artist: item.artist, playing: true)
            s.shuffled = shuffled
        }
    }

    public func control(_ action: MusicAction) async throws {
        try with { s in s.playing?.playing = action != .pause }
    }

    public func nowPlaying() async throws -> NowPlaying? { try with { $0.playing } }

    // MARK: Location, device, links

    public func current() async throws -> PhonePlace { try with { $0.place } }

    public func state() async -> DeviceState { state.withLock { $0.device } }

    public func open(_ url: URL) async -> LinkOpening {
        let result = state.withLock { s in
            if s.opening == .opened { s.opened.append(url) }
            return s.opening
        }
        if result == .opened { onOpen(url) }
        return result
    }
}
