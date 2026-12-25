import Foundation

/// `reminders_find`, `reminders_add` and `reminders_done` over `RemindersPort`.
struct ReminderTools {
    let port: any RemindersPort
    let time: PhoneClock

    // MARK: - Find

    func find(_ arguments: NativeArguments) async throws -> String {
        let text = try arguments.text("text")
        var list: String?
        if let given = try arguments.text("list") { list = try oneOf(try await port.lists(), called: given, "list") }
        let found = sorted(try await port.open()).filter { reminder in
            (text.map { PlainText.matches($0, [reminder.title]) } ?? true) && (list.map { reminder.list == $0 } ?? true)
        }
        let about = (text.map { " with “\(PlainText.line($0, max: 60))”" } ?? "") + (list.map { " in “\(PlainText.line($0, max: 60))”" } ?? "")
        guard !found.isEmpty else { return "No open reminders\(about)." }
        return ResultList.sentence(found.count, "open reminder", "open reminders", about, entries: found.map { entry($0) })
    }

    // MARK: - Add

    func add(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.required("title")
        let (moment, day) = (try arguments.moment("due"), try arguments.day("day"))
        let notes = try arguments.notes("notes")
        var remarks: [String] = []
        let due: ReminderItem.Due?
        switch (moment, day) {
        case (.some, .some):
            throw ToolError.invalidArguments("give either due or day, not both")
        case (let moment?, nil):
            let now = time.now()
            guard moment.date > now else {
                throw ToolError.invalidArguments("\(time.stamp(moment.date)) has passed: it is \(time.stamp(now))")
            }
            if moment.comesTwice { remarks.append(comesTwice(moment, time)) }
            due = .time(moment.date)
        case (nil, let day?):
            guard day >= time.today else { throw ToolError.invalidArguments("\(day.named) has passed: today is \(time.today.named)") }
            due = .day(day)
        case (nil, nil):
            due = nil
            remarks.append("It has no date, so it will not alert.")
        }
        var list: String?
        if let given = try arguments.text("list") { list = try oneOf(try await port.lists(), called: given, "list") }
        let same = try await port.open().first {
            PlainText.key($0.title) == PlainText.key(title) && $0.due == due && (list == nil || $0.list == list)
        }
        if let same { throw ToolError.failed("Nothing was added: this reminder is there already, \(entry(same)).") }
        try Task.checkCancellation()
        let saved = try await port.add(title: title, due: due, list: list, notes: notes)
        return (["Added: \(entry(saved))."] + remarks).joined(separator: " ")
    }

    // MARK: - Done

    func done(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.required("title")
        var list: String?
        if let given = try arguments.text("list") { list = try oneOf(try await port.lists(), called: given, "list") }
        let day = try arguments.day("day")
        let open = sorted(try await port.open())
        let there = open.filter { reminder in (list == nil || reminder.list == list) && (day == nil || reminder.due.map(self.day) == day) }
        // One that is called exactly so is meant, before those that only begin like it.
        let exact = there.filter { PlainText.key($0.title) == PlainText.key(title) }
        let named = exact.isEmpty ? there.filter { PlainText.names(title, $0.title) } : exact
        guard let reminder = named.first else {
            let start = "Nothing was changed: no open reminder\(day.map { " due on \($0.named)" } ?? "") is called “\(PlainText.line(title, max: 60))”\(list.map { " in “\(PlainText.line($0, max: 60))”" } ?? "")."
            guard !open.isEmpty else { return try failed("\(start) There are no open reminders.") }
            let entries = ResultList.fitting(open.map { entry($0) })
            let cut = entries.count < open.count ? " (the first \(entries.count) of \(open.count))" : ""
            return try failed("\(start) Open are\(cut): \(entries.text).")
        }
        // Long titles that begin alike look the same in a list that cuts them.
        guard Set(named.map { PlainText.key($0.title) }).count == 1 else {
            let entries = ResultList.fitting(named.map { entry($0, titleUpTo: 160) }).text
            return try failed("Nothing was changed: \(named.count) open reminders begin like this: \(entries). Say which with day, or with the whole title.")
        }
        let lists = Set(named.map(\.list))
        guard lists.count == 1 else {
            return try failed("Nothing was changed: \(named.count) open reminders have this title: \(ResultList.fitting(named.map { entry($0) }).text). Say which with list.")
        }
        // Reminders sets the next one as soon as one is done: a second call would mark tomorrow's.
        if reminder.repeats, day == nil, let due = reminder.due.map(self.day), due > time.today {
            return try failed("Nothing was changed: “\(PlainText.line(reminder.title, max: 60))” repeats and is next due on \(due.named). To mark that one as done already, call again with day=\(due).")
        }
        try Task.checkCancellation()
        try await port.complete(reminder)
        // Two of the same title in the same list: the one due first, and the result says so.
        let more = named.count > 1 ? " \(named.count - 1) more of this title stay open; this was the one due first." : ""
        let next = reminder.repeats ? " It repeats, so Reminders sets the next one." : ""
        return "Marked as done: \(entry(reminder)).\(more)\(next)"
    }

    private func failed(_ why: String) throws(ToolError) -> String { throw .failed(why) }

    // MARK: - Writing

    /// Due first, soonest first; then those without a date by title.
    private func sorted(_ reminders: [ReminderItem]) -> [ReminderItem] {
        reminders.sorted { a, b in
            let (x, y) = (moment(a.due) ?? .distantFuture, moment(b.due) ?? .distantFuture)
            return x == y ? (a.title, a.id) < (b.title, b.id) : x < y
        }
    }

    private func day(_ due: ReminderItem.Due) -> LocalDay {
        switch due {
        case .day(let day): day
        case .time(let date): time.day(of: date)
        }
    }

    private func moment(_ due: ReminderItem.Due?) -> Date? {
        switch due {
        case nil: nil
        case .day(let day): time.start(of: day)
        case .time(let date): date
        }
    }

    /// `“Buy milk”, due Fri 2026-12-25T09:00, list Groceries`
    private func entry(_ reminder: ReminderItem, titleUpTo length: Int = 60) -> String {
        let due = switch reminder.due {
        case nil: ""
        case .day(let day): ", due \(day.named)"
        case .time(let date): ", due \(time.stamp(date))"
        }
        return "“\(PlainText.line(reminder.title, max: length))”\(due), list \(PlainText.line(reminder.list, max: 40))"
    }
}
