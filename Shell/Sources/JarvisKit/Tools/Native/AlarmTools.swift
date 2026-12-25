import Foundation

/// An alarm or timer Jarvis set, as it remembers it. iOS keeps when it rings and its id; the
/// title it keeps to itself, so Jarvis has its own list.
struct AlarmRecord: Codable, Sendable, Equatable, Identifiable {
    enum Kind: String, Codable, Sendable { case alarm, timer }

    var id: UUID
    var title: String
    var kind: Kind
    /// When it rings, or first rang.
    var at: Date
    /// Where the phone's clock stands when an alarm rings that was set for a time of day
    /// (`2026-12-25T07:00`): seven is seven also where the phone is by then.
    var local: String?
    /// Time of day and weekdays (0 is Sunday) of a repeating alarm.
    var hour: Int?
    var minute: Int?
    var weekdays: [Int]?
}

/// An alarm or timer Jarvis set, for the owner's own list of them in Connections.
public struct SetAlarm: Sendable, Equatable, Identifiable {
    public var id: UUID
    /// `nil` for one that iOS has and Jarvis's list does not know any more.
    public var title: String?
    public var isTimer: Bool
    /// When it rings next.
    public var next: Date?
    /// "Every day", "Monday to Friday"; `nil` when it rings once.
    public var days: String?
}

/// Jarvis's list of the alarms it set, in one file. An alarm is written here before iOS is
/// told, so there is never one ringing that Jarvis does not know.
public struct AlarmBook: Sendable {
    private let fileURL: URL
    private let files: any FileLayer

    public init(fileURL: URL) {
        self.init(fileURL: fileURL, files: DiskFiles())
    }

    init(fileURL: URL, files: any FileLayer) {
        self.fileURL = fileURL
        self.files = files
    }

    func read() throws -> [AlarmRecord] {
        let read = StoredFile.read(fileURL, files: files) { try JSONDecoder().decode([AlarmRecord].self, from: $0) }
        try StoredFile.requireWritable(read, fileURL)
        return read.value(or: [])
    }

    /// Reads, changes and saves the list in one step.
    func change(_ body: (inout [AlarmRecord]) -> Void) throws {
        try StoredFile.exclusively(fileURL) {
            var records = try read()
            body(&records)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            try StoredFile.write(try encoder.encode(records), to: fileURL, files: files)
        }
    }
}

/// How often an alarm rings, as `alarm_cancel` is told.
enum AlarmDays: String, CaseIterable, Sendable {
    case once, daily, weekdays, weekends, weekly

    init(_ weekdays: [Int]?) {
        self = switch weekdays.map(Set.init) {
        case nil: .once
        case Set(0...6): .daily
        case Set(1...5): .weekdays
        case [0, 6]: .weekends
        default: .weekly
        }
    }
}

/// `alarm_set`, `timer_set`, `alarms_list` and `alarm_cancel` over `AlarmsPort`.
struct AlarmTools {
    let port: any AlarmsPort
    let book: AlarmBook
    let time: PhoneClock

    static let defaultTitle = "Jarvis"

    // MARK: - Set

    func setAlarm(_ arguments: NativeArguments) async throws -> String {
        guard let moment = try arguments.moment("time") else { throw ToolError.invalidArguments("time is missing") }
        let title = try arguments.text("title", max: 60)
        let repeats = try arguments.choice("repeats", AlarmRepeat.self)
        let now = time.now()
        guard moment.date > now else {
            throw ToolError.invalidArguments("\(time.stamp(moment.date)) has passed: it is \(time.stamp(now))")
        }
        var record = AlarmRecord(id: UUID(), title: title ?? "Alarm", kind: .alarm, at: moment.date)
        var remarks = moment.comesTwice ? " " + comesTwice(moment, time) : ""
        let clock = time.clock(moment.date).split(separator: ":").compactMap { Int($0) }
        let when: AlarmWhen
        if let repeats {
            let (first, days) = (time.day(of: moment.date), weekdays(repeats, from: moment.date))
            guard days.contains(first.weekday) else {
                throw ToolError.invalidArguments("\(first.named) is not one of \(self.days(days.sorted())): set that day as an alarm of its own, or give a first day that is")
            }
            (record.hour, record.minute, record.weekdays) = (clock[0], clock[1], days.sorted())
            when = .weekly(hour: clock[0], minute: clock[1], weekdays: days)
            // iOS starts a repeating alarm on its next day, not on a day further ahead.
            if let first = next(record), time.stamp(first) != time.stamp(moment.date) {
                remarks += " It rings from \(time.stamp(first)) on, earlier than the time given: iOS cannot start a repeating alarm later."
            }
        } else if moment.date.timeIntervalSince(now) < 86_400 {
            record.local = "\(time.day(of: moment.date))T\(time.clock(moment.date))"
            when = .next(hour: clock[0], minute: clock[1])
        } else {
            // iOS knows a time of day only for the next day.
            when = .once(moment.date)
            remarks += " It keeps this moment: in another time zone it rings at another time of day."
        }
        try await save(record, when)
        return "Alarm set: \(entry(record)).\(remarks)"
    }

    func setTimer(_ arguments: NativeArguments) async throws -> String {
        guard let text = try arguments.text("length") else { throw ToolError.invalidArguments("length is missing") }
        let seconds = try time.length(text)
        let title = try arguments.text("title", max: 60)
        let end = time.now().addingTimeInterval(Double(seconds))
        let record = AlarmRecord(id: UUID(), title: title ?? "Timer", kind: .timer, at: end)
        try await save(record, .after(seconds: seconds))
        return "Timer started: \(words(seconds)), it rings at \(time.stamp(end)) “\(PlainText.line(record.title, max: 60))”."
    }

    private func save(_ record: AlarmRecord, _ when: AlarmWhen) async throws {
        // A second call for the same one (its first answer was lost, say) adds nothing: two that
        // ring together are never meant.
        if let same = try await current().known.first(where: { isSame($0, record) }) {
            throw ToolError.failed("Nothing was set: it is there already, \(entry(same)).")
        }
        // Not between the two steps: the list would hold an alarm that iOS does not have.
        try Task.checkCancellation()
        try book.change { $0.append(record) }
        do {
            try await port.schedule(id: record.id, title: record.title, when: when)
        } catch {
            // iOS may have taken it before the error: then it rings, and Jarvis has to know it.
            // Where iOS does not say, the entry stays, and the next look at the list settles it.
            guard let there = try? await port.scheduled() else { throw error }
            if there.contains(record.id) { return }
            try? book.change { records in records.removeAll { $0.id == record.id } }
            throw error
        }
    }

    /// Nobody could tell the two apart: what they are for, when they ring next, and how often.
    private func isSame(_ a: AlarmRecord, _ b: AlarmRecord) -> Bool {
        a.kind == b.kind && a.weekdays == b.weekdays && PlainText.key(a.title) == PlainText.key(b.title)
            && time.stamp(next(a) ?? a.at) == time.stamp(next(b) ?? b.at)
    }

    // MARK: - List and cancel

    func list(_: NativeArguments) async throws -> String {
        let (records, unknown) = try await current()
        guard !records.isEmpty else {
            return unknown.isEmpty ? "Jarvis has set no alarms or timers." : "Jarvis has no alarm or timer in its list.\(lost(unknown))"
        }
        return ResultList.sentence(records.count, "alarm or timer", "alarms and timers", " set by Jarvis", entries: records.map(entry)) + lost(unknown)
    }

    func cancel(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.text("title")
        let moment = try arguments.moment("time")
        let often = try arguments.choice("repeats", AlarmDays.self)
        guard title != nil || moment != nil else { throw ToolError.invalidArguments("give its title or its time") }
        let (records, unknown) = try await current()
        let meant = records.filter { record in
            (title.map { PlainText.names($0, record.title) } ?? true)
                && (moment.map { time.stamp($0.date) == time.stamp(next(record) ?? record.at) } ?? true)
                && (often.map { $0 == AlarmDays(record.weekdays) } ?? true)
        }
        guard let record = meant.first else {
            guard !records.isEmpty else {
                throw ToolError.failed(unknown.isEmpty
                    ? "Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see."
                    : "Nothing was cancelled: Jarvis has no alarm or timer in its list.\(lost(unknown))")
            }
            throw ToolError.failed("Nothing was cancelled: no such alarm or timer. Jarvis has set: \(ResultList.fitting(records.map(entry)).text).\(lost(unknown))")
        }
        guard meant.allSatisfy({ isSame($0, record) }) else {
            throw ToolError.failed("Nothing was cancelled: \(meant.count) match: \(ResultList.fitting(meant.map(entry)).text). Say which with title, time and repeats (\(AlarmDays.once.rawValue), or how often it rings).")
        }
        // iOS cannot leave out one ring. Who says "tomorrow's alarm" may mean only that one, so
        // that all of them end has to be in the call, and with it in the owner's question.
        if let weekdays = record.weekdays, often == nil {
            throw ToolError.failed("Nothing was cancelled: “\(PlainText.line(record.title, max: 60))” rings \(days(weekdays)) at \(time.clock(next(record) ?? record.at)), and one ring cannot be left out. Ask the owner whether to end all of them; if so, call again with repeats=\(AlarmDays(weekdays).rawValue).")
        }
        // Several that nobody can tell apart ring together: they go together.
        for one in meant {
            try Task.checkCancellation()
            try await cancel(id: one.id)
        }
        return "Cancelled: \(entry(record)).\(record.weekdays == nil ? "" : " It rings on no day any more.")\(meant.count > 1 ? " It was set \(meant.count) times; all are gone." : "")"
    }

    /// What a result says about alarms whose entry in the list is gone (its file was damaged).
    private func lost(_ unknown: Set<UUID>) -> String {
        unknown.isEmpty ? "" : " iOS has \(unknown.count) more of Jarvis whose title and time are lost; the owner can cancel \(unknown.count == 1 ? "it" : "them") in Jarvis's Connections."
    }

    /// Everything of Jarvis's that iOS still has, for the owner.
    func set() async throws -> [SetAlarm] {
        let (records, unknown) = try await current()
        return records.map { record in
            SetAlarm(id: record.id, title: record.title, isTimer: record.kind == .timer, next: next(record), days: record.weekdays.map(days))
        } + unknown.sorted { $0.uuidString < $1.uuidString }.map { SetAlarm(id: $0, title: nil, isTimer: false, next: nil, days: nil) }
    }

    /// The owner cancels one in Connections.
    func cancel(id: UUID) async throws {
        try await port.cancel(id: id)
        try book.change { all in all.removeAll { $0.id == id } }
    }

    /// What iOS still has, soonest first: an alarm that rang is gone there, and then here. And
    /// those iOS has that the list does not know.
    private func current() async throws -> (known: [AlarmRecord], unknown: Set<UUID>) {
        let there = try await port.scheduled()
        let records = try book.read()
        let known = records.filter { there.contains($0.id) }
        if known.count < records.count {
            try book.change { all in all.removeAll { !there.contains($0.id) } }
        }
        let sorted = known.sorted { a, b in
            let (x, y) = (next(a) ?? a.at, next(b) ?? b.at)
            return x == y ? a.title < b.title : x < y
        }
        return (sorted, there.subtracting(known.map(\.id)))
    }

    // MARK: - When

    private func weekdays(_ repeats: AlarmRepeat, from date: Date) -> Set<Int> {
        switch repeats {
        case .daily: Set(0...6)
        case .weekdays: Set(1...5)
        case .weekends: [0, 6]
        case .weekly: [time.day(of: date).weekday]
        }
    }

    /// When it rings next.
    private func next(_ record: AlarmRecord) -> Date? {
        guard let hour = record.hour, let minute = record.minute, let weekdays = record.weekdays else {
            return record.local.flatMap { try? time.moment($0).date } ?? record.at
        }
        let now = time.now()
        return (0...7).lazy
            .map { time.today.adding($0) }
            .filter { weekdays.contains($0.weekday) }
            .compactMap { time.dates(of: $0, seconds: hour * 3_600 + minute * 60).first { $0 > now } }
            .first
    }

    // MARK: - Writing

    /// `Fri 2026-12-25T07:00 “Gym”`; a repeating one with its days.
    private func entry(_ record: AlarmRecord) -> String {
        let title = "“\(PlainText.line(record.title, max: 60))”"
        let kind = record.kind == .timer ? "timer " : ""
        guard let weekdays = record.weekdays, let next = next(record) else { return "\(kind)\(time.stamp(next(record) ?? record.at)) \(title)" }
        return "\(time.stamp(next)) \(title), \(days(weekdays)) at \(time.clock(next))"
    }

    private func days(_ weekdays: [Int]) -> String {
        switch Set(weekdays) {
        case Set(0...6): "every day"
        case Set(1...5): "Monday to Friday"
        case [0, 6]: "Saturday and Sunday"
        default: "every " + weekdays.map { LocalDay.longWeekdayNames[$0] }.joined(separator: ", ")
        }
    }

    /// `1 hour 30 minutes`
    private func words(_ seconds: Int) -> String {
        [(seconds / 3_600, "hour"), (seconds / 60 % 60, "minute"), (seconds % 60, "second")]
            .filter { $0.0 > 0 }
            .map { "\($0.0) \($0.1)\($0.0 == 1 ? "" : "s")" }
            .joined(separator: " ")
    }
}
