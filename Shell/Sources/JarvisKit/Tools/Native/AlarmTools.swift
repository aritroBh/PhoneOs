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
        var when = AlarmWhen.once(moment.date)
        if let repeats {
            let clock = time.clock(moment.date).split(separator: ":").compactMap { Int($0) }
            let days = weekdays(repeats, from: moment.date)
            (record.hour, record.minute, record.weekdays) = (clock[0], clock[1], days.sorted())
            when = .weekly(hour: clock[0], minute: clock[1], weekdays: days)
        }
        try await save(record, when)
        var remarks = moment.comesTwice ? " " + comesTwice(moment, time) : ""
        // iOS starts a repeating alarm on its next day, not on a day further ahead.
        if repeats != nil, let first = next(record), time.stamp(first) != time.stamp(moment.date) {
            remarks += " It rings from \(time.stamp(first)) on, earlier than the time given: iOS cannot start a repeating alarm later."
        }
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
        try book.change { $0.append(record) }
        do {
            try await port.schedule(id: record.id, title: record.title, when: when)
        } catch {
            try? book.change { records in records.removeAll { $0.id == record.id } }
            throw error
        }
    }

    // MARK: - List and cancel

    func list(_: NativeArguments) async throws -> String {
        let (records, unknown) = try await current()
        let lost = unknown.isEmpty ? "" : " iOS has \(unknown.count) more of Jarvis whose title and time are lost."
        guard !records.isEmpty else { return "Jarvis has set no alarms or timers.\(lost)" }
        return ResultList.sentence(records.count, "alarm or timer", "alarms and timers", " set by Jarvis", entries: records.map(entry)) + lost
    }

    func cancel(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.text("title")
        let moment = try arguments.moment("time")
        guard title != nil || moment != nil else { throw ToolError.invalidArguments("give its title or its time") }
        let records = try await current().known
        let meant = records.filter { record in
            (title.map { PlainText.names($0, record.title) } ?? true)
                && (moment.map { time.stamp($0.date) == time.stamp(next(record) ?? record.at) } ?? true)
        }
        guard let record = meant.first else {
            guard !records.isEmpty else { throw ToolError.failed("Nothing was cancelled: Jarvis has set no alarms or timers. Those of the Clock app it cannot see.") }
            throw ToolError.failed("Nothing was cancelled: no such alarm or timer. Jarvis has set: \(ResultList.fitting(records.map(entry)).text).")
        }
        guard meant.count == 1 else {
            throw ToolError.failed("Nothing was cancelled: \(meant.count) match: \(ResultList.fitting(meant.map(entry)).text). Give both title and time.")
        }
        try await port.cancel(id: record.id)
        try book.change { all in all.removeAll { $0.id == record.id } }
        return "Cancelled: \(entry(record))."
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
        guard let hour = record.hour, let minute = record.minute, let weekdays = record.weekdays else { return record.at }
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
        guard let weekdays = record.weekdays, let next = next(record) else { return "\(kind)\(time.stamp(record.at)) \(title)" }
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
