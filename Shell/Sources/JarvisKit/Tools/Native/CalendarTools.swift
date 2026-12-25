import Foundation

/// `calendar_find`, `calendar_add` and `calendar_delete` over `CalendarPort`.
struct CalendarTools {
    let port: any CalendarPort
    let time: PhoneClock

    /// EventKit looks at no more than four years at once; a year is more than a list can show.
    static let maxDays = 366
    static let noTitle = "(no title)"

    // MARK: - Find

    func find(_ arguments: NativeArguments) async throws -> String {
        guard let from = try arguments.day("from") else { throw ToolError.invalidArguments("from is missing") }
        let to = try arguments.day("to") ?? from
        guard to >= from else { throw ToolError.invalidArguments("to (\(to)) is before from (\(from))") }
        guard to.number - from.number < Self.maxDays else {
            throw ToolError.invalidArguments("that is more than a year: ask for fewer days")
        }
        let text = try arguments.text("text")
        var events = try await port.events(from: time.start(of: from), to: time.end(of: to))
        if let text { events = events.filter { PlainText.matches(text, [$0.title, $0.place]) } }
        let about = (text.map { " with “\(PlainText.line($0, max: 60))”" } ?? "")
            + (from == to ? " on \(from.named)" : " from \(from.named) to \(to.named)")
        guard !events.isEmpty else { return "No events\(about)." }
        let entries = sorted(events).map { entry($0, notes: events.count == 1) }
        return ResultList.sentence(events.count, "event", "events", about, entries: entries)
    }

    // MARK: - Add

    func add(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.required("title")
        let (start, day, end) = (try arguments.moment("start"), try arguments.day("day"), try arguments.moment("end"))
        let place = try arguments.text("place")
        let notes = try arguments.notes("notes")
        var calendar: String?
        if let given = try arguments.text("calendar") { calendar = try oneOf(try await port.calendars(), called: given, "calendar") }
        var remarks: [String] = []
        var new: NewCalendarEvent
        switch (start, day) {
        case (nil, nil):
            throw ToolError.invalidArguments("give start, or day for an all-day event")
        case (.some, .some):
            throw ToolError.invalidArguments("give either start or day, not both")
        case (nil, let day?):
            guard end == nil else { throw ToolError.invalidArguments("an all-day event has no end: give start and end, or only day") }
            new = NewCalendarEvent(title: title, start: time.start(of: day), end: time.end(of: day), allDay: true, place: place, notes: notes)
        case (let start?, nil):
            let until = end?.date ?? start.date.addingTimeInterval(3_600)
            guard until > start.date else {
                throw ToolError.invalidArguments("end (\(time.stamp(until))) is not after start (\(time.stamp(start.date)))")
            }
            if end == nil { remarks.append("It ends an hour after it starts, because no end was given.") }
            for moment in [start, end].compactMap(\.self) where moment.comesTwice {
                remarks.append(comesTwice(moment, time))
            }
            new = NewCalendarEvent(title: title, start: start.date, end: until, allDay: false, place: place, notes: notes)
        }
        new.calendar = calendar
        // A second call for the same event (its first answer was lost, say) adds nothing.
        let same = try await port.events(from: new.start, to: new.end).first {
            $0.start == new.start && $0.allDay == new.allDay && PlainText.key($0.title) == PlainText.key(new.title)
                && (calendar == nil || $0.calendar == calendar)
        }
        if let same { throw ToolError.failed("Nothing was added: this event is there already, \(entry(same, notes: false)).") }
        try Task.checkCancellation()
        let saved = try await port.add(new)
        if saved.end <= time.now() { remarks.append("This is in the past.") }
        return (["Added to the calendar “\(PlainText.line(saved.calendar, max: 60))”: \(entry(saved, notes: false))."] + remarks)
            .joined(separator: " ")
    }

    // MARK: - Delete

    func delete(_ arguments: NativeArguments) async throws -> String {
        let title = try arguments.required("title")
        guard let day = try arguments.day("day") else { throw ToolError.invalidArguments("day is missing") }
        let start = try arguments.moment("start")
        let mayTell = try arguments.flag("notify")
        let events = sorted(try await port.events(from: time.start(of: day), to: time.end(of: day)))
            .filter { time.day(of: $0.start) == day }
        let named = events.filter { PlainText.names(title, self.title(of: $0)) }
        let meant = named.filter { event in start.map { $0.date == event.start } ?? true }
        guard let event = meant.first else {
            throw ToolError.failed(notFound(title, day, among: named.isEmpty ? events : named))
        }
        guard meant.count == 1 else {
            let list = ResultList.fitting(meant.map { entry($0, notes: false) }).text
            throw ToolError.failed(start == nil
                ? "Nothing was deleted: \(meant.count) events of this title are on \(day.named): \(list). Say which with start."
                : "Nothing was deleted: \(meant.count) events of this title start at that time: \(list). Jarvis cannot tell them apart.")
        }
        guard event.canChange else {
            throw ToolError.failed("Nothing was deleted: the calendar “\(PlainText.line(event.calendar, max: 60))” cannot be changed on this phone.")
        }
        // Other people hear of it, and that cannot be taken back: it has to be in the call, and
        // with it in the owner's question.
        let told = event.isOwners
            ? "\(event.invited == 1 ? "1 other person is" : "\(event.invited) other people are") invited and will be told that it is cancelled"
            : "somebody else invited the owner and will be told that the owner does not come"
        let concernsOthers = event.invited > 0 || !event.isOwners
        guard !concernsOthers || mayTell else {
            throw ToolError.failed("Nothing was deleted: \(told). Ask the owner whether to do that; if so, call again with notify=true.")
        }
        try Task.checkCancellation()
        try await port.delete(event)
        let one = event.repeats ? " Only this one was deleted; the others of the series stay." : ""
        let others = concernsOthers ? " \(told.prefix(1).uppercased())\(told.dropFirst())." : ""
        return "Deleted from the calendar “\(PlainText.line(event.calendar, max: 60))”: \(entry(event, notes: false)).\(one)\(others)"
    }

    private func notFound(_ title: String, _ day: LocalDay, among events: [CalendarEvent]) -> String {
        let start = "Nothing was deleted: no event “\(PlainText.line(title, max: 60))” starts "
        guard !events.isEmpty else { return start + "on \(day.named), and there is no other that day." }
        let list = ResultList.fitting(events.map { entry($0, notes: false) })
        let cut = list.count < events.count ? " (the first \(list.count) of \(events.count))" : ""
        return start + "then. On \(day.named) there is\(cut): \(list.text)."
    }

    // MARK: - Writing

    private func sorted(_ events: [CalendarEvent]) -> [CalendarEvent] {
        events.sorted { ($0.start, $0.end, $0.title, $0.id) < ($1.start, $1.end, $1.title, $1.id) }
    }

    private func title(of event: CalendarEvent) -> String {
        let title = PlainText.line(event.title, max: 1_000)
        return title.isEmpty ? Self.noTitle : title
    }

    /// `Fri 2026-12-25T19:00 to 20:00 “Dinner with Sam”, at Luigi's`
    private func entry(_ event: CalendarEvent, notes: Bool) -> String {
        var text = "\(time.span(event.start, event.end, allDay: event.allDay)) “\(PlainText.line(title(of: event), max: 60))”"
        if let place = event.place.map({ PlainText.line($0, max: 60) }), !place.isEmpty { text += ", at \(place)" }
        if event.repeats { text += ", repeats" }
        // Notes are long and often written by whoever sent the invitation: only for one event.
        if notes, let more = event.notes.map({ PlainText.line($0, max: 300) }), !more.isEmpty { text += ", notes: \(more)" }
        return text
    }
}

/// What a result says about a time that the clocks show twice.
func comesTwice(_ moment: LocalMoment, _ time: PhoneClock) -> String {
    "The clocks go back that night and \(time.clock(moment.date)) comes twice; this is the first."
}
