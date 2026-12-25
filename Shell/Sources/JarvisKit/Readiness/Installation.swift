import Foundation

/// How long this installation still runs. An app signed with a free Apple ID runs for seven
/// days; then iOS no longer opens it until it is installed again. The end stands in the
/// profile that lies inside the app.
public enum Installation {
    /// From this many days before the end (counted in calendar days) the owner is told: of the
    /// seven days of a free Apple ID that is the fourth.
    public static let warningDays = 3

    /// The end of the installation of the running app (`ProvisioningProfile.end`). `nil` when it
    /// carries no profile: the simulator, the App Store.
    public static func end(of app: Bundle = .main) -> Date? {
        app.url(forResource: ProvisioningProfile.name, withExtension: ProvisioningProfile.type)
            .flatMap { try? Data(contentsOf: $0) }
            .flatMap(ProvisioningProfile.end(in:))
    }

    /// Whole calendar days from today to the day it ends: 0 today, 1 tomorrow, negative after.
    static func daysLeft(until end: Date, now: Date, calendar: Calendar) -> Int {
        calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: end)).day ?? 0
    }

    private static let weekdays: [SetupText] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]

    /// "today at 18:40", "tomorrow at 9:05", "on Thursday at 18:40".
    static func when(_ end: Date, now: Date, calendar: Calendar) -> SetupText {
        let time = calendar.dateComponents([.hour, .minute, .weekday], from: end)
        let clock: SetupText = "\(hour: time.hour ?? 0, minute: time.minute ?? 0)"
        switch daysLeft(until: end, now: now, calendar: calendar) {
        case 0: return "today at \(clock)"
        case 1: return "tomorrow at \(clock)"
        default: return "on \(weekdays[((time.weekday ?? 1) - 1) % weekdays.count]) at \(clock)"
        }
    }

    public static func state(end: Date?, now: Date, calendar: Calendar) -> ReadinessState {
        guard let end else { return .ready("This installation has no end date.") }
        let renew = SetupAction("How to renew it", .page(.installation))
        guard end > now else {
            return .needsOwner("The installation has run out, so iOS will not open Jarvis again once it is closed.", renew)
        }
        let days = daysLeft(until: end, now: now, calendar: calendar)
        let when = when(end, now: now, calendar: calendar)
        guard days > warningDays else { return .needsOwner("Jarvis stops \(when) unless you renew it.", renew) }
        // A weekday names one day only within a week.
        return .ready(days < 7 ? "Jarvis runs for \(days) more days, until it ends \(when)." : "Jarvis runs for \(days) more days.")
    }

    // MARK: - Reminders

    /// A notification that says when Jarvis stops.
    public struct Reminder: Sendable, Equatable {
        public var id: String
        public var date: Date
        public var title: SetupText
        public var body: SetupText
    }

    /// The identifiers of all reminders ever planned: the app removes these before it plans anew.
    public static let reminderIDs = ["jarvis.installation.first", "jarvis.installation.second"]

    /// Ten in the morning: awake, with the day still ahead to sit down at the computer.
    private static let morning = 10

    /// What to say and when: three and two days before the end, of seven the fourth and the fifth
    /// day. Not on the last one: Apple's sign-in, which a renewal needs, was out of order for days
    /// at a time (docs/research/iphone/live-activity-free.md). They do not know whether the owner
    /// has renewed since: iOS shows them without opening Jarvis. So they say it, and Jarvis plans
    /// them anew every time it is opened.
    public static func reminders(end: Date?, now: Date, calendar: Calendar) -> [Reminder] {
        guard let end, end > now else { return [] }
        return zip(reminderIDs, [warningDays, warningDays - 1]).compactMap { id, days in
            guard let day = calendar.date(byAdding: .day, value: -days, to: end),
                  let date = calendar.date(bySettingHour: morning, minute: 0, second: 0, of: day), date > now else { return nil }
            return Reminder(id: id, date: date, title: "Jarvis stops \(when(end, now: date, calendar: calendar))",
                            body: "Unless you have renewed it since. Make a backup before: once Jarvis no longer opens it is too late for one. Control, Setup shows both.")
        }
    }
}

public struct InstallationCheck: ReadinessCheck {
    public let id = ReadinessCheckID.installation
    public let title: SetupText = "Installation"
    public let noun: SetupText = "a fresh installation"
    public let purpose: SetupText = "With a free Apple ID an installation runs for seven days, and then it has to be renewed."
    public let needs = ReadinessNeeds(helpful: [.task])

    private let end: @Sendable () async -> Date?
    private let now: @Sendable () -> Date

    public init(end: @escaping @Sendable () async -> Date?,
                now: @escaping @Sendable () -> Date = { Date() }) {
        self.end = end
        self.now = now
    }

    public func look() async -> ReadinessState {
        Installation.state(end: await end(), now: now(), calendar: .current)
    }
}
