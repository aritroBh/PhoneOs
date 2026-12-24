import Foundation

/// `reminders_find`, `reminders_add` and `reminders_done` over `RemindersPort`.
struct ReminderTools {
    let port: any RemindersPort
    let time: PhoneClock

    // MARK: - Find

    func find(_ arguments: NativeArguments) async throws -> String {
        let text = try arguments.text("text")
        var list: String?
        if let given = try arguments.text("list") { list = try await existingList(given) }
        let found = sorted(try await port.open()).filter { reminder in
            (text.map { PlainText.matches($0, [reminder.title]) } ?? true) && (list.map { reminder.list == $0 } ?? true)
        }
        let about = (text.map { " with “\(PlainText.line($0, max: 60))”" } ?? "") + (list.map { " in “\(PlainText.line($0, max: 60))”" } ?? "")
        guard !found.isEmpty else { return "No open reminders\(about)." }
        return ResultList.sentence(found.count, "open reminder", "open reminders", about, entries: found.map(entry))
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
        if let given = try arguments.text("list") { list = try await existingList(given) }
        let same = try await port.open().first {
            PlainText.key($0.title) == PlainText.key(title) && $0.due == due && (list == nil || $0.list == list)
        }
        if let same { throw ToolError.failed("Nothing was added: this reminder is there already, \(entry(same)).") }
        let saved = try await port.add(title: title, due: due, list: list, notes: notes)
        return (["Added: \(entry(saved))."] + remarks).joined(separator: " ")
    }

    // MARK: - Done

    func done(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.required("title")
        var list: String?
        if let given = try arguments.text("list") { list = try await existingList(given) }
        let open = sorted(try await port.open())
        let named = open.filter { PlainText.names(title, $0.title) && (list == nil || $0.list == list) }
        guard let reminder = named.first else {
            let start = "Nothing was changed: no open reminder is called “\(PlainText.line(title, max: 60))”\(list.map { " in “\(PlainText.line($0, max: 60))”" } ?? "")."
            guard !open.isEmpty else { return try failed("\(start) There are no open reminders.") }
            let entries = ResultList.fitting(open.map(entry))
            let cut = entries.count < open.count ? " (the first \(entries.count) of \(open.count))" : ""
            return try failed("\(start) Open are\(cut): \(entries.text).")
        }
        let lists = Set(named.map(\.list))
        guard lists.count == 1 else {
            return try failed("Nothing was changed: \(named.count) open reminders have this title: \(ResultList.fitting(named.map(entry)).text). Say which with list.")
        }
        try await port.complete(reminder)
        // Two of the same title in the same list: the one due first, and the result says so.
        let more = named.count > 1 ? " \(named.count - 1) more of this title stay open; this was the one due first." : ""
        let next = reminder.repeats ? " It repeats, so Reminders sets the next one." : ""
        return "Marked as done: \(entry(reminder)).\(more)\(next)"
    }

    private func failed(_ why: String) throws(ToolError) -> String { throw .failed(why) }

    // MARK: - Lists

    /// The owner's name of a list, or a refusal that says which there are.
    private func existingList(_ given: String) async throws -> String {
        let lists = try await port.lists()
        if let list = lists.first(where: { $0 == given }) ?? lists.first(where: { PlainText.key($0) == PlainText.key(given) }) { return list }
        let names = lists.isEmpty ? "none" : ResultList.fitting(lists.map { "“\(PlainText.line($0, max: 60))”" }).text
        throw ToolError.invalidArguments("there is no list “\(PlainText.line(given, max: 60))”; the lists are \(names)")
    }

    // MARK: - Writing

    /// Due first, soonest first; then those without a date by title.
    private func sorted(_ reminders: [ReminderItem]) -> [ReminderItem] {
        reminders.sorted { a, b in
            let (x, y) = (moment(a.due) ?? .distantFuture, moment(b.due) ?? .distantFuture)
            return x == y ? (a.title, a.id) < (b.title, b.id) : x < y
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
    private func entry(_ reminder: ReminderItem) -> String {
        let due = switch reminder.due {
        case nil: ""
        case .day(let day): ", due \(day.named)"
        case .time(let date): ", due \(time.stamp(date))"
        }
        return "“\(PlainText.line(reminder.title, max: 60))”\(due), list \(PlainText.line(reminder.list, max: 40))"
    }
}
