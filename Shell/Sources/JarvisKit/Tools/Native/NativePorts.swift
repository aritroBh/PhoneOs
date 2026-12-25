import Foundation

// What the native tools need from the phone, as small protocols: the app implements them over
// Apple's frameworks (Platform/NativeToolAdapters.swift), tests and the demo over memory
// (InMemoryNativePorts). An adapter reads and writes; every decision (which event is meant,
// what is refused, how a result reads) is in the tools, where Linux tests reach it.

/// Whether iOS lets Jarvis use a group, as it is now.
public enum ConnectionPermission: String, Sendable, Equatable, CaseIterable {
    /// iOS has no permission for it (the battery, a link into Shortcuts).
    case notNeeded
    /// iOS has not asked yet.
    case notAsked
    case allowed
    /// Allowed for a part only: chosen contacts.
    case partly
    /// The owner said no, or took it away in Settings.
    case denied
    /// Forbidden by Screen Time or a profile: the owner cannot allow it here.
    case restricted

    /// Whether the tools of the group can work.
    public var allows: Bool {
        switch self {
        case .notNeeded, .allowed, .partly: true
        case .notAsked, .denied, .restricted: false
        }
    }
}

/// iOS's permissions, by group.
public protocol PermissionPort: Sendable {
    /// How it is now. Never asks the owner.
    func state(of group: ConnectionGroup) async -> ConnectionPermission
    /// Lets iOS ask the owner. Called only when the owner turns the group on.
    func request(_ group: ConnectionGroup) async -> ConnectionPermission
}

// MARK: - Calendar

/// One event (one occurrence of a repeating one).
public struct CalendarEvent: Sendable, Equatable, Identifiable {
    /// The adapter's own name for this occurrence.
    public var id: String
    public var title: String
    public var start: Date
    /// The first moment after it.
    public var end: Date
    public var allDay: Bool
    public var place: String?
    public var notes: String?
    /// The calendar it is in.
    public var calendar: String
    public var repeats: Bool
    /// The owner may change that calendar (not a subscribed one, not birthdays).
    public var canChange: Bool
    /// How many other people are invited: they are told when the owner deletes it.
    public var invited: Int
    /// `false` when somebody else invited the owner: they are told that the owner does not come.
    public var isOwners: Bool

    public init(id: String, title: String, start: Date, end: Date, allDay: Bool = false, place: String? = nil, notes: String? = nil,
                calendar: String, repeats: Bool = false, canChange: Bool = true, invited: Int = 0, isOwners: Bool = true) {
        self.id = id
        self.title = title
        self.start = start
        self.end = end
        self.allDay = allDay
        self.place = place
        self.notes = notes
        self.calendar = calendar
        self.repeats = repeats
        self.canChange = canChange
        self.invited = invited
        self.isOwners = isOwners
    }
}

public struct NewCalendarEvent: Sendable, Equatable {
    public var title: String
    public var start: Date
    public var end: Date
    public var allDay: Bool
    public var place: String?
    public var notes: String?
    /// The calendar it goes to, one of `CalendarPort.calendars`; `nil`: the owner's default one.
    public var calendar: String?

    public init(title: String, start: Date, end: Date, allDay: Bool, place: String?, notes: String?, calendar: String? = nil) {
        self.title = title
        self.start = start
        self.end = end
        self.allDay = allDay
        self.place = place
        self.notes = notes
        self.calendar = calendar
    }
}

public protocol CalendarPort: Sendable {
    /// Every event that overlaps `start ..< end`, in any order.
    func events(from start: Date, to end: Date) async throws -> [CalendarEvent]
    /// The names of the calendars an event can be added to; a name twice when two have it.
    func calendars() async throws -> [String]
    /// Saves a new event and returns it as saved.
    func add(_ event: NewCalendarEvent) async throws -> CalendarEvent
    /// Deletes this event; of a repeating one this occurrence only.
    func delete(_ event: CalendarEvent) async throws
}

// MARK: - Reminders

public struct ReminderItem: Sendable, Equatable, Identifiable {
    public enum Due: Sendable, Equatable {
        case day(LocalDay)
        case time(Date)
    }

    public var id: String
    public var title: String
    public var due: Due?
    public var list: String
    public var repeats: Bool

    public init(id: String, title: String, due: Due? = nil, list: String, repeats: Bool = false) {
        self.id = id
        self.title = title
        self.due = due
        self.list = list
        self.repeats = repeats
    }
}

public protocol RemindersPort: Sendable {
    /// Every reminder that is not done.
    func open() async throws -> [ReminderItem]
    /// The names of the lists a reminder can be added to.
    func lists() async throws -> [String]
    /// Saves a new reminder (in the default list when `list` is `nil`); one due at a time
    /// alerts then. Returns it as saved.
    func add(title: String, due: ReminderItem.Due?, list: String?, notes: String?) async throws -> ReminderItem
    func complete(_ reminder: ReminderItem) async throws
}

// MARK: - Contacts

public struct ContactCard: Sendable, Equatable {
    /// A number or an address with what the owner called it ("mobile").
    public struct Way: Sendable, Equatable {
        public var label: String
        public var value: String

        public init(_ label: String, _ value: String) {
            self.label = label
            self.value = value
        }
    }

    public var name: String
    public var organization: String?
    public var phones: [Way]
    public var mails: [Way]

    public init(name: String, organization: String? = nil, phones: [Way] = [], mails: [Way] = []) {
        self.name = name
        self.organization = organization
        self.phones = phones
        self.mails = mails
    }
}

public protocol ContactsPort: Sendable {
    /// The contacts iOS finds for this name.
    func find(name: String) async throws -> [ContactCard]
}

// MARK: - Alarms

public enum AlarmRepeat: String, Sendable, Codable, CaseIterable {
    case daily, weekdays, weekends, weekly
}

/// When an alarm rings, as iOS is told.
public enum AlarmWhen: Sendable, Equatable {
    /// At this moment, whatever time of day it is then where the phone is.
    case once(Date)
    /// The next time the phone's clock shows this time of day, in whatever time zone it is.
    case next(hour: Int, minute: Int)
    /// A timer: this many seconds from now, counted down on the lock screen where iOS can show it.
    case after(seconds: Int)
    /// At this time of day on these weekdays (0 is Sunday), every week.
    case weekly(hour: Int, minute: Int, weekdays: Set<Int>)
}

public protocol AlarmsPort: Sendable {
    /// Schedules an alarm or timer of Jarvis's own that rings through silence and Focus.
    func schedule(id: UUID, title: String, when: AlarmWhen) async throws
    func cancel(id: UUID) async throws
    /// The alarms of this app that iOS still has.
    func scheduled() async throws -> Set<UUID>
}

// MARK: - Music

public enum MusicKind: String, Sendable, CaseIterable {
    case song, album, artist, playlist
}

public enum MusicAction: String, Sendable, CaseIterable {
    case play, pause, next, previous
}

public struct MusicItem: Sendable, Equatable, Identifiable {
    /// The adapter's own name for it.
    public var id: String
    public var kind: MusicKind
    public var name: String
    /// Of a song or an album.
    public var artist: String?

    public init(id: String, kind: MusicKind, name: String, artist: String? = nil) {
        self.id = id
        self.kind = kind
        self.name = name
        self.artist = artist
    }
}

public struct NowPlaying: Sendable, Equatable {
    public var title: String?
    public var artist: String?
    public var playing: Bool

    public init(title: String?, artist: String?, playing: Bool) {
        self.title = title
        self.artist = artist
        self.playing = playing
    }
}

public protocol MusicPort: Sendable {
    /// What the owner's library has of `kind`: everything, or what has `word` in its name or its
    /// artist's (whether case and accents matter is the library's affair).
    func items(_ kind: MusicKind, containing word: String?) async throws -> [MusicItem]
    /// Plays it in the Music app.
    func play(_ item: MusicItem, shuffled: Bool) async throws
    func control(_ action: MusicAction) async throws
    /// What the Music app has in front of it, `nil` when nothing is queued.
    func nowPlaying() async throws -> NowPlaying?
}

// MARK: - Location and device

public struct PhonePlace: Sendable, Equatable {
    /// "Old town 12, Freiburg, Germany"; `nil` when no name could be had.
    public var name: String?
    public var latitude: Double
    public var longitude: Double
    /// Radius in metres the phone is within.
    public var accuracy: Double

    public init(name: String?, latitude: Double, longitude: Double, accuracy: Double) {
        self.name = name
        self.latitude = latitude
        self.longitude = longitude
        self.accuracy = accuracy
    }
}

public protocol LocationPort: Sendable {
    /// Where the phone is now, read once.
    func current() async throws -> PhonePlace
}

public struct DeviceState: Sendable, Equatable {
    public enum Power: Sendable, Equatable {
        case charging, full, battery, unknown
    }

    /// 0 to 100; `nil` when iOS does not say.
    public var batteryPercent: Int?
    public var power: Power
    public var lowPowerMode: Bool
    public var freeBytes: Int64?
    public var totalBytes: Int64?

    public init(batteryPercent: Int?, power: Power, lowPowerMode: Bool, freeBytes: Int64?, totalBytes: Int64?) {
        self.batteryPercent = batteryPercent
        self.power = power
        self.lowPowerMode = lowPowerMode
        self.freeBytes = freeBytes
        self.totalBytes = totalBytes
    }
}

public protocol DevicePort: Sendable {
    func state() async -> DeviceState
    /// The same without the storage, which iOS adds up for longer: for whoever looks often.
    func battery() async -> DeviceState
}

extension DevicePort {
    public func battery() async -> DeviceState {
        var state = await state()
        (state.freeBytes, state.totalBytes) = (nil, nil)
        return state
    }
}

// MARK: - Links out

/// What came of opening a link.
public enum LinkOpening: Sendable, Equatable {
    case opened
    /// Nothing was opened, and why.
    case refused(String)
    /// Nobody can say whether it was opened, and why: no answer came, or the phone locked
    /// meanwhile.
    case unclear(String)
}

/// Something that can open a link on this phone. iOS lets an app do it only while it is in
/// front; behind other apps the runner does.
public protocol LinkOpener: Sendable {
    func open(_ url: URL) async -> LinkOpening
}

/// Everything the native tools reach, together.
///
/// A call that is under way cannot be taken back, and reading can take iOS a while. So a tool
/// looks right before each call that changes something whether its task was stopped meanwhile
/// (Stop, the lock, the time limit: `Task.checkCancellation`).
public struct NativePorts: Sendable {
    public var permissions: any PermissionPort
    public var calendar: any CalendarPort
    public var reminders: any RemindersPort
    public var contacts: any ContactsPort
    public var alarms: any AlarmsPort
    public var music: any MusicPort
    public var location: any LocationPort
    public var device: any DevicePort
    public var links: any LinkOpener

    public init(permissions: any PermissionPort, calendar: any CalendarPort, reminders: any RemindersPort, contacts: any ContactsPort,
                alarms: any AlarmsPort, music: any MusicPort, location: any LocationPort, device: any DevicePort, links: any LinkOpener) {
        self.permissions = permissions
        self.calendar = calendar
        self.reminders = reminders
        self.contacts = contacts
        self.alarms = alarms
        self.music = music
        self.location = location
        self.device = device
        self.links = links
    }
}
