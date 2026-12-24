import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("What the core is told about the native tools", .timeLimit(.minutes(1)))
struct NativeToolSpecTests {
    /// One entry of the simulator's list, as the core's serde writes a `ToolSpec`.
    private struct Entry: Decodable {
        struct Spec: Decodable, Equatable {
            struct Param: Decodable, Equatable {
                var name: String
                var description: String
                var kind: JSONValue
                var required: Bool?
            }

            var name: String
            var description: String
            var params: [Param]?
            var tier: String
            var risk: String?
            var app: String?
            var self_contained: Bool?
            var public_fact: Bool?
            var always_ask: Bool?
            var keywords: [String]
        }

        var group: String
        var spec: Spec
    }

    /// The simulator's scripted tasks and its questions stand for the phone's only while both
    /// declare the same tools.
    @Test("the simulator's tools are the phone's, word for word")
    func sameAsTheSimulator() async throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../core/jarvis-sim/tools/native.json").standardized
        let entries = try JSONDecoder().decode([Entry].self, from: try Data(contentsOf: file))
        let clock = ToolRegistry()
        SampleTools.registerClockNow(in: clock)
        let listed = ListedShortcut(name: "Log water", purpose: "Adds a glass of water to the health log.")
        let ours = [("clock", clock.specs)]
            + ConnectionGroup.allCases.map { ($0.rawValue, $0 == .shortcuts ? [ShortcutTools.spec(listed)] : NativeToolSpecs.specs(of: $0)) }
        for (group, specs) in ours {
            let theirs = entries.filter { $0.group == group }.map(\.spec)
            #expect(theirs.map(\.name) == specs.map(\.name), "\(group)")
            for (their, spec) in zip(theirs, specs) {
                #expect(their.description == spec.description, "\(spec.name)")
                #expect((their.params ?? []).map(\.name) == spec.params.map(\.name), "\(spec.name)")
                for (a, b) in zip(their.params ?? [], spec.params) {
                    #expect(a.description == b.description && a.required ?? false == b.required, "\(spec.name).\(b.name)")
                    #expect(a.kind == kind(b.kind), "\(spec.name).\(b.name)")
                }
                #expect(their.tier == (spec.tier == .shortcut ? "shortcut" : "native"), "\(spec.name)")
                #expect(their.risk ?? "none" == (spec.risk == .delete ? "delete" : "none"), "\(spec.name)")
                #expect(spec.risk == .delete || spec.risk == RiskCategory.none, "\(spec.name)")
                #expect(their.app == spec.app, "\(spec.name)")
                #expect(their.self_contained ?? false == spec.selfContained, "\(spec.name)")
                #expect(their.public_fact ?? false == spec.publicFact, "\(spec.name)")
                #expect(their.always_ask ?? false == spec.alwaysAsk, "\(spec.name)")
                #expect(their.keywords == spec.keywords, "\(spec.name)")
            }
        }
        let count = ours.flatMap(\.1).count
        #expect(entries.count == count)
    }

    private func kind(_ kind: ParamKind) -> JSONValue {
        switch kind {
        case .string: "string"
        case .integer: "integer"
        case .number: "number"
        case .boolean: "boolean"
        case .date: "date"
        case .dateTime: "date_time"
        case .duration: "duration"
        case .choice(let values): .object(["choice": .array(values.map(JSONValue.string))])
        }
    }

    @Test("every declared tool answers, and every tool that answers is declared")
    func handlers() async {
        var kit = NativeKit(shortcutLimit: .milliseconds(20))
        try? kit.settings.save(ListedShortcut(name: "Log water"))
        let specs = await kit.host().toolSpecs()
        let declared = ConnectionGroup.allCases.flatMap(NativeToolSpecs.specs)
        #expect(specs.map(\.name) == declared.map(\.name) + ["shortcut_run:Log water"])
        for spec in specs {
            // Without arguments a tool works or says what is missing; it is never unknown.
            let result = await kit.call(spec.name)
            #expect(!(result.error ?? "").contains("unknown tool"), "\(spec.name)")
        }
        #expect(await kit.refused("calendar_move").contains("unknown tool 'calendar_move'"))
    }
}

@Suite("Calendar tools", .timeLimit(.minutes(1)))
struct CalendarToolTests {
    private func kit() -> NativeKit {
        NativeKit { state, clock in
            func event(_ title: String, _ start: String, _ end: String, place: String? = nil, notes: String? = nil, calendar: String = "Home",
                       repeats: Bool = false, canChange: Bool = true) -> CalendarEvent {
                NativeKit.event(clock, title, start, end, place: place, notes: notes, calendar: calendar, repeats: repeats, canChange: canChange)
            }
            state.events = [
                event("Standup", "2026-12-28T17:00", "2026-12-28T17:15", calendar: "Work"),
                event("Dentist", "2026-12-28T10:30", "2026-12-28T11:00", place: "Dr. Weber\nMain St. 5", notes: "Bring the “card”"),
                event("Standup", "2026-12-28T09:00", "2026-12-28T09:15", calendar: "Work", repeats: true),
                event("Night train", "2026-12-27T23:00", "2026-12-28T06:00"),
                event("Public holiday", "2026-12-25T00:00", "2026-12-26T00:00", calendar: "Holidays", canChange: false),
            ]
            state.events[4].allDay = true
        }
    }

    @Test("adding says exactly what was added, and what was assumed")
    func add() async throws {
        let kit = kit()
        #expect(await kit.said("calendar_add", ["title": "Dinner with Sam", "start": "2026-12-25T19:00"])
            == "Added to the calendar “Home”: Fri 2026-12-25T19:00 to 20:00 “Dinner with Sam”. It ends an hour after it starts, because no end was given.")
        let saved = try #require(kit.phone.now.events.last)
        #expect(saved.start == kit.date("2026-12-25T19:00") && saved.end == kit.date("2026-12-25T20:00") && !saved.allDay)
        #expect(await kit.said("calendar_add", ["title": "Party", "start": "2026-12-31T20:00", "end": "2027-01-01T02:00", "place": "Luigi's", "notes": "Bring\nwine"])
            == "Added to the calendar “Home”: Thu 2026-12-31T20:00 to Fri 2027-01-01T02:00 “Party”, at Luigi's.")
        #expect(kit.phone.now.events.last?.notes == "Bring\nwine")
        #expect(await kit.said("calendar_add", ["title": "Holiday", "day": "2026-12-30"]) == "Added to the calendar “Home”: Wed 2026-12-30, all day “Holiday”.")
        #expect(kit.phone.now.events.last?.allDay == true)
        #expect(await kit.said("calendar_add", ["title": "Lunch", "start": "2026-12-23T12:00", "end": "2026-12-23T13:00"]).hasSuffix("This is in the past."))
    }

    @Test("a second call for the same event adds nothing")
    func addTwice() async {
        let kit = kit()
        _ = await kit.said("calendar_add", ["title": "Dinner with Sam", "start": "2026-12-25T19:00"])
        let before = kit.phone.now.events.count
        #expect(await kit.refused("calendar_add", ["title": "dinner with sam", "start": "2026-12-25T19:00", "end": "2026-12-25T22:00"])
            == "Nothing was added: this event is there already, Fri 2026-12-25T19:00 to 20:00 “Dinner with Sam”.")
        #expect(kit.phone.now.events.count == before)
        // Another time, or an all-day event of the same name, is another event.
        #expect(await kit.call("calendar_add", ["title": "Dinner with Sam", "start": "2026-12-25T20:00"]).ok)
        #expect(await kit.call("calendar_add", ["title": "Dinner with Sam", "day": "2026-12-25"]).ok)
    }

    @Test("a missing, impossible or contradictory time is refused and nothing is added", arguments: [
        (["title": "X"], "give start, or day for an all-day event"),
        (["title": "X", "start": "2026-12-25T19:00", "day": "2026-12-25"], "give either start or day, not both"),
        (["title": "X", "day": "2026-12-25", "end": "2026-12-25T19:00"], "an all-day event has no end"),
        (["title": "X", "start": "2026-12-25T19:00", "end": "2026-12-25T19:00"], "is not after start"),
        (["title": "X", "start": "2026-12-25T19:00", "end": "2026-12-24T19:00"], "end (Thu 2026-12-24T19:00) is not after start (Fri 2026-12-25T19:00)"),
        (["title": "X", "start": "2027-03-28T02:30"], "does not exist on Sun 2027-03-28"),
        (["title": "X", "start": "tomorrow at 7"], "is no time"),
        (["title": "X", "start": "2026-02-30T19:00"], "there is no 2026-02-30"),
        (["title": "  ", "start": "2026-12-25T19:00"], "title is empty"),
        (["start": "2026-12-25T19:00"], "missing required parameter(s): title"),
        (["title": "X", "start": "2026-12-25T19:00", "remind": "10"], "the tool has no parameter 'remind'"),
        (["title": .string(String(repeating: "x", count: 201)), "day": "2026-12-25"], "title is longer than 200 characters"),
        (["title": 5, "day": "2026-12-25"], "title must be text"),
    ] as [([String: JSONValue], String)])
    func refusals(_ arguments: [String: JSONValue], _ why: String) async {
        let kit = kit()
        let before = kit.phone.now.events
        let error = await kit.refused("calendar_add", arguments)
        #expect(error.contains(why), "\(error)")
        #expect(kit.phone.now.events == before)
    }

    @Test("the night the clocks go back is said")
    func comesTwice() async {
        let kit = NativeKit("2026-10-20T10:00")
        #expect(await kit.said("calendar_add", ["title": "Watch", "start": "2026-10-25T02:30", "end": "2026-10-25T05:00"])
            .hasSuffix("The clocks go back that night and 02:30 comes twice; this is the first."))
        // An hour later on that night is an hour later on the clock too, not two.
        #expect(await kit.said("calendar_add", ["title": "Late", "start": "2026-10-25T01:30"]).contains("2026-10-25T01:30 to 02:30 “Late”"))
    }

    @Test("the event is where the phone's zone puts it")
    func zones() async {
        for (zone, utc) in [("America/Los_Angeles", 1_798_254_000.0), ("Asia/Tokyo", 1_798_192_800.0), ("Asia/Kathmandu", 1_798_204_500.0)] {
            let kit = NativeKit("2026-12-24T20:13", zone: zone)
            #expect(await kit.said("calendar_add", ["title": "Dinner", "start": "2026-12-25T19:00"]).contains("Fri 2026-12-25T19:00 to 20:00"))
            #expect(kit.phone.now.events.last?.start.timeIntervalSince1970 == utc, "\(zone)")
        }
    }

    @Test("finding lists the days asked for, in order, both included")
    func find() async {
        let kit = kit()
        #expect(await kit.said("calendar_find", ["from": "2026-12-28"]) == """
        4 events on Mon 2026-12-28: Sun 2026-12-27T23:00 to Mon 2026-12-28T06:00 “Night train”; \
        Mon 2026-12-28T09:00 to 09:15 “Standup”, repeats; \
        Mon 2026-12-28T10:30 to 11:00 “Dentist”, at Dr. Weber Main St. 5; \
        Mon 2026-12-28T17:00 to 17:15 “Standup”.
        """)
        #expect(await kit.said("calendar_find", ["from": "2026-12-25", "to": "2026-12-27"]).hasPrefix(
            "2 events from Fri 2026-12-25 to Sun 2026-12-27: Fri 2026-12-25, all day “Public holiday”; Sun 2026-12-27T23:00"))
        #expect(await kit.said("calendar_find", ["from": "2026-12-26"]) == "No events on Sat 2026-12-26.")
        // One event: with its notes, as one line and without the marks a result uses.
        #expect(await kit.said("calendar_find", ["from": "2026-12-01", "to": "2027-01-31", "text": "weber"])
            == "1 event with “weber” from Tue 2026-12-01 to Sun 2027-01-31: Mon 2026-12-28T10:30 to 11:00 “Dentist”, at Dr. Weber Main St. 5, notes: Bring the 'card'.")
        #expect(await kit.refused("calendar_find", ["from": "2026-12-28", "to": "2026-12-27"]).contains("is before from"))
        #expect(await kit.refused("calendar_find", ["from": "2026-01-01", "to": "2027-01-02"]).contains("more than a year"))
        #expect(await kit.refused("calendar_find").contains("missing required parameter(s): from"))
    }

    @Test("a long list says how many there are and how many it lists")
    func capped() async {
        for (count, length) in [(12, 5), (40, 90)] {
            let kit = NativeKit { state, clock in
                state.events = (0..<count).map { n in
                    let start = clock.start(of: clock.today).addingTimeInterval(Double(n) * 600)
                    return CalendarEvent(id: "\(n)", title: "Call \(n) " + String(repeating: "x", count: length), start: start, end: start.addingTimeInterval(300),
                                         place: String(repeating: "y", count: length), calendar: "Home")
                }
            }
            let said = await kit.said("calendar_find", ["from": "2026-12-24"])
            let listed = said.components(separatedBy: "; ").count
            #expect(said.hasPrefix("\(count) events on Thu 2026-12-24, the first \(listed): "), "\(said)")
            #expect(listed <= ResultList.maxEntries && listed >= 1)
            // The core keeps 900 characters of a result.
            #expect(said.count <= 900, "\(said.count)")
        }
    }

    @Test("deleting takes the one event that was named")
    func delete() async {
        let kit = kit()
        #expect(await kit.said("calendar_delete", ["title": "dentist", "day": "2026-12-28"])
            == "Deleted from the calendar “Home”: Mon 2026-12-28T10:30 to 11:00 “Dentist”, at Dr. Weber Main St. 5.")
        #expect(!kit.phone.now.events.contains { $0.title == "Dentist" })
        // Two of that name: neither goes until it is clear which.
        let ambiguous = await kit.refused("calendar_delete", ["title": "Standup", "day": "2026-12-28"])
        #expect(ambiguous.contains("2 events of this title are on Mon 2026-12-28") && ambiguous.hasSuffix("Say which with start."), "\(ambiguous)")
        #expect(kit.phone.now.events.count == 4)
        #expect(await kit.said("calendar_delete", ["title": "Standup", "day": "2026-12-28", "start": "2026-12-28T09:00"])
            == "Deleted from the calendar “Work”: Mon 2026-12-28T09:00 to 09:15 “Standup”, repeats. Only this one was deleted; the others of the series stay.")
        #expect(kit.phone.now.events.count == 3)
    }

    @Test("deleting something that is not there, or not the owner's, says so")
    func deleteNothing() async {
        let kit = kit()
        let before = kit.phone.now.events
        #expect(await kit.refused("calendar_delete", ["title": "Lunch", "day": "2026-12-28"]).contains("no event “Lunch” starts then. On Mon 2026-12-28 there is: "))
        #expect(await kit.refused("calendar_delete", ["title": "Lunch", "day": "2026-12-24"]).hasSuffix("and there is no other that day."))
        // It is on that day but starts the day before.
        #expect(await kit.refused("calendar_delete", ["title": "Night train", "day": "2026-12-28"]).contains("no event “Night train” starts"))
        #expect(await kit.refused("calendar_delete", ["title": "Dentist", "day": "2026-12-28", "start": "2026-12-28T11:30"]).contains("Mon 2026-12-28T10:30"))
        #expect(await kit.refused("calendar_delete", ["title": "Public holiday", "day": "2026-12-25"])
            == "Nothing was deleted: the calendar “Holidays” cannot be changed on this phone.")
        #expect(await kit.refused("calendar_delete", ["title": "Dentist"]).contains("missing required parameter(s): day"))
        #expect(kit.phone.now.events == before)
    }

    @Test("a title that was cut in the list can be used as it was shown")
    func cutTitle() async throws {
        let long = "Quarterly planning with the whole team and every guest from the other office"
        let kit = NativeKit { state, clock in state.events = [NativeKit.event(clock, long, "2026-12-28T09:00", "2026-12-28T10:00")] }
        let said = await kit.said("calendar_find", ["from": "2026-12-28"])
        let shown = try #require(said.split(separator: "“").last?.split(separator: "”").first)
        #expect(shown.hasSuffix("…") && shown.count == 60)
        #expect(await kit.call("calendar_delete", ["title": .string(String(shown)), "day": "2026-12-28"]).ok)
        #expect(kit.phone.now.events.isEmpty)
    }

    @Test("what the calendar throws is the tool's error")
    func failure() async {
        let kit = NativeKit { state, _ in state.failure = "the calendar store is not available" }
        for (name, arguments) in [("calendar_find", ["from": "2026-12-28"]), ("calendar_add", ["title": "X", "day": "2026-12-28"]),
                                  ("calendar_delete", ["title": "X", "day": "2026-12-28"])] as [(String, [String: JSONValue])] {
            #expect(await kit.refused(name, arguments) == "the calendar store is not available")
        }
    }
}

@Suite("Reminder tools", .timeLimit(.minutes(1)))
struct ReminderToolTests {
    private func kit() -> NativeKit {
        NativeKit { state, clock in
            state.lists = ["Home", "Groceries"]
            state.reminders = [
                ReminderItem(id: "1", title: "Pay rent", due: .time(try! clock.moment("2026-12-31T09:00").date), list: "Home", repeats: true),
                ReminderItem(id: "2", title: "Milk", list: "Groceries"),
                ReminderItem(id: "3", title: "Call mom", due: .day(clock.today), list: "Home"),
                ReminderItem(id: "4", title: "Bread", due: .day(clock.today.adding(2)), list: "Groceries"),
                ReminderItem(id: "5", title: "Bread", due: .day(clock.today.adding(1)), list: "Groceries"),
                ReminderItem(id: "6", title: "Bread", list: "Home"),
            ]
        }
    }

    @Test("adding: at a time, on a day, or without a date")
    func add() async {
        let kit = kit()
        #expect(await kit.said("reminders_add", ["title": "Call the bank", "due": "2026-12-28T09:00"]) == "Added: “Call the bank”, due Mon 2026-12-28T09:00, list Home.")
        #expect(kit.phone.now.reminders.last?.due == .time(kit.date("2026-12-28T09:00")))
        #expect(await kit.said("reminders_add", ["title": "Eggs", "day": "2026-12-24", "list": "groceries", "notes": "Ten"])
            == "Added: “Eggs”, due Thu 2026-12-24, list Groceries.")
        #expect(kit.phone.now.notes[kit.phone.now.reminders.last?.id ?? ""] == "Ten")
        #expect(await kit.said("reminders_add", ["title": "Think"]) == "Added: “Think”, list Home. It has no date, so it will not alert.")
    }

    @Test("what cannot be meant is refused and nothing is added", arguments: [
        (["title": "X", "due": "2026-12-24T20:13"], "has passed: it is Thu 2026-12-24T20:13"),
        (["title": "X", "day": "2026-12-23"], "has passed: today is Thu 2026-12-24"),
        (["title": "X", "due": "2026-12-28T09:00", "day": "2026-12-28"], "give either due or day, not both"),
        (["title": "X", "list": "Office"], "there is no list “Office”; the lists are “Home”; “Groceries”"),
        (["title": "milk", "list": "Groceries"], "Nothing was added: this reminder is there already, “Milk”, list Groceries."),
        (["due": "2026-12-28T09:00"], "missing required parameter(s): title"),
    ] as [([String: JSONValue], String)])
    func refusals(_ arguments: [String: JSONValue], _ why: String) async {
        let kit = kit()
        let before = kit.phone.now.reminders
        let error = await kit.refused("reminders_add", arguments)
        #expect(error.contains(why), "\(error)")
        #expect(kit.phone.now.reminders == before)
    }

    @Test("finding lists what is open, due first")
    func find() async {
        let kit = kit()
        #expect(await kit.said("reminders_find") == """
        6 open reminders: “Call mom”, due Thu 2026-12-24, list Home; “Bread”, due Fri 2026-12-25, list Groceries; \
        “Bread”, due Sat 2026-12-26, list Groceries; “Pay rent”, due Thu 2026-12-31T09:00, list Home; \
        “Bread”, list Home; “Milk”, list Groceries.
        """)
        #expect(await kit.said("reminders_find", ["list": "groceries", "text": "bread"]).hasPrefix("2 open reminders with “bread” in “Groceries”: "))
        #expect(await kit.said("reminders_find", ["text": "car"]) == "No open reminders with “car”.")
        #expect(await kit.refused("reminders_find", ["list": "Office"]).contains("the lists are"))
    }

    @Test("done marks one, and says which")
    func done() async {
        let kit = kit()
        #expect(await kit.said("reminders_done", ["title": "pay rent"]) == "Marked as done: “Pay rent”, due Thu 2026-12-31T09:00, list Home. It repeats, so Reminders sets the next one.")
        #expect(kit.phone.now.done.map(\.id) == ["1"])
        let ambiguous = await kit.refused("reminders_done", ["title": "Bread"])
        #expect(ambiguous.contains("3 open reminders have this title") && ambiguous.hasSuffix("Say which with list."), "\(ambiguous)")
        #expect(kit.phone.now.done.count == 1)
        #expect(await kit.said("reminders_done", ["title": "Bread", "list": "Groceries"])
            == "Marked as done: “Bread”, due Fri 2026-12-25, list Groceries. 1 more of this title stay open; this was the one due first.")
        #expect(kit.phone.now.done.last?.id == "5")
        #expect(await kit.refused("reminders_done", ["title": "Butter"]).contains("no open reminder is called “Butter”. Open are: “Call mom”"))
        #expect(kit.phone.now.done.count == 2)
        // A shared list has the name somebody else gave it.
        kit.phone.change { $0.lists.append("Trip\n“done”") }
        #expect(await kit.refused("reminders_done", ["title": "Butter", "list": "trip “done”"]).contains("no open reminder is called “Butter” in “Trip 'done'”. "))
    }
}

@Suite("Contact, music, location and battery tools", .timeLimit(.minutes(1)))
struct LookupToolTests {
    @Test("a person's numbers and addresses, the whole name first")
    func contacts() async {
        let kit = NativeKit { state, _ in
            state.contacts = [
                ContactCard(name: "Samantha Lee", phones: [.init("home", "030 1234")]),
                ContactCard(name: "Sam Lee", organization: "Acme", phones: [.init("mobile", "+1 555 0177"), .init("", "+1 555 0178")], mails: [.init("work", "sam@example.com")]),
                ContactCard(name: "Alex Rivera"),
                ContactCard(name: "", organization: "City Hospital", phones: (1...6).map { .init("line \($0)", "555 000\($0)") }),
            ]
        }
        #expect(await kit.said("contacts_find", ["name": "sam"])
            == "2 people: Sam Lee (Acme): mobile +1 555 0177, phone +1 555 0178, mail sam@example.com; Samantha Lee: home 030 1234.")
        #expect(await kit.said("contacts_find", ["name": "Sam Lee"]).hasPrefix("Sam Lee (Acme): mobile"))
        #expect(await kit.said("contacts_find", ["name": "Alex"]) == "Alex Rivera: no number and no mail address.")
        #expect(await kit.said("contacts_find", ["name": "hospital"]).hasSuffix("line 4 555 0004, 2 more not listed."))
        #expect(await kit.refused("contacts_find", ["name": "Zoe"]) == "Nobody in the contacts is called “Zoe”.")
        kit.phone.change { $0.permissions[.contacts] = .partly }
        #expect(await kit.refused("contacts_find", ["name": "Zoe"]).hasSuffix("Jarvis sees only the contacts chosen for it in iOS."))
        kit.phone.change { $0.contacts = (1...8).map { ContactCard(name: "Kim \($0)", phones: [.init("mobile", "\($0)")]) } }
        #expect(await kit.said("contacts_find", ["name": "kim"]).hasPrefix("8 people, the first 5: Kim 1: mobile 1; "))
    }

    private var library: [MusicItem] {
        [
            MusicItem(id: "1", kind: .album, name: "Kind of Blue", artist: "Miles Davis"),
            MusicItem(id: "2", kind: .song, name: "So What", artist: "Miles Davis"),
            MusicItem(id: "3", kind: .song, name: "So What", artist: "Miles Davis"),
            MusicItem(id: "4", kind: .song, name: "So What", artist: "P!nk"),
            MusicItem(id: "5", kind: .artist, name: "Miles Davis"),
            MusicItem(id: "6", kind: .album, name: "Miles Davis", artist: "Miles Davis"),
            MusicItem(id: "7", kind: .playlist, name: "Focus"),
            MusicItem(id: "8", kind: .song, name: "Focus on me", artist: "Ariana"),
        ]
    }

    @Test("what is called exactly so is played; two of a name are not guessed between")
    func play() async {
        let library = library
        let kit = NativeKit { state, _ in state.library = library }
        #expect(await kit.said("music_play", ["name": "kind of blue"]) == "Playing in Music: the album “Kind of Blue” by Miles Davis.")
        #expect(kit.phone.now.playing?.title == "Kind of Blue" && !kit.phone.now.shuffled)
        #expect(await kit.said("music_play", ["name": "Focus", "shuffle": true]) == "Playing in Music: the playlist “Focus”, shuffled.")
        #expect(kit.phone.now.shuffled)
        #expect(await kit.said("music_play", ["name": "So What by Miles Davis"]) == "Playing in Music: the song “So What” by Miles Davis.")
        #expect(await kit.said("music_play", ["name": "Miles Davis", "kind": "artist"]) == "Playing in Music: the artist “Miles Davis”.")
        // Words in any order, and a name with "by" in it.
        #expect(await kit.said("music_play", ["name": "blue kind"]).contains("“Kind of Blue”"))
        kit.phone.change { $0.library.append(MusicItem(id: "9", kind: .song, name: "Stand by Me", artist: "Ben E. King")) }
        #expect(await kit.said("music_play", ["name": "Stand by Me"]) == "Playing in Music: the song “Stand by Me” by Ben E. King.")
        let before = kit.phone.now.playing
        let songs = await kit.refused("music_play", ["name": "So What"])
        #expect(songs.contains("2 match “So What”: the song “So What” by Miles Davis; the song “So What” by P!nk."), "\(songs)")
        #expect(await kit.refused("music_play", ["name": "Miles Davis"]).contains("the album “Miles Davis” by Miles Davis; the artist “Miles Davis”."))
        #expect(await kit.refused("music_play", ["name": "Hello"]).contains("Nothing in the music library is called “Hello”."))
        #expect(await kit.refused("music_play", ["name": "Focus", "kind": "radio"]).contains("kind must be one of: song, album, artist, playlist"))
        #expect(await kit.refused("music_play", ["name": "Focus", "shuffle": "yes"]).contains("shuffle must be true or false"))
        #expect(kit.phone.now.playing == before)
    }

    @Test("play, pause and skip say what they did")
    func control() async {
        let kit = NativeKit { state, _ in state.playing = NowPlaying(title: "So What", artist: "Miles Davis", playing: true) }
        #expect(await kit.said("music_control", ["action": "pause"]) == "Paused: “So What” by Miles Davis.")
        #expect(kit.phone.now.playing?.playing == false)
        #expect(await kit.said("music_control", ["action": "play"]) == "Playing: “So What” by Miles Davis.")
        #expect(await kit.said("music_control", ["action": "next"]) == "Skipped to the next one: “So What” by Miles Davis.")
        #expect(await kit.refused("music_control", ["action": "louder"]).contains("action must be one of: play, pause, next, previous"))
        kit.phone.change { $0.playing = nil }
        #expect(await kit.refused("music_control", ["action": "play"]).hasPrefix("Nothing is queued in the Music app."))
    }

    @Test("the place by name; coordinates only when asked for")
    func location() async {
        let kit = NativeKit()
        #expect(await kit.said("location_now") == "1 Infinite Loop, Cupertino, United States (within 12 m).")
        #expect(await kit.said("location_now", ["coordinates": false]) == "1 Infinite Loop, Cupertino, United States (within 12 m).")
        #expect(await kit.said("location_now", ["coordinates": true]) == "1 Infinite Loop, Cupertino, United States; 37.33182, -122.03118 (within 12 m).")
        kit.phone.change { $0.place.name = nil }
        let unnamed = await kit.said("location_now")
        #expect(unnamed == "Apple's map service gave no name for this place (within 12 m); its coordinates are known.")
        #expect(await kit.said("location_now", ["coordinates": true]) == "Apple's map service gave no name for this place (within 12 m); it is at 37.33182, -122.03118.")
        kit.phone.change { $0.failure = "Jarvis can read the location only while it is in front." }
        #expect(await kit.refused("location_now") == "Jarvis can read the location only while it is in front.")
    }

    @Test("battery, storage and Low Power Mode")
    func device() async {
        let kit = NativeKit()
        #expect(await kit.said("device_status") == "Battery 64 %, not charging; Low Power Mode off; 41 GB of 256 GB free.")
        kit.phone.change { $0.device = DeviceState(batteryPercent: nil, power: .unknown, lowPowerMode: true, freeBytes: 1_940_000_000, totalBytes: nil) }
        #expect(await kit.said("device_status") == "Battery level not known; Low Power Mode on; 1.9 GB free.")
        kit.phone.change { $0.device = DeviceState(batteryPercent: 100, power: .full, lowPowerMode: false, freeBytes: nil, totalBytes: nil) }
        #expect(await kit.said("device_status") == "Battery 100 %, full, on power; Low Power Mode off; free storage not known.")
    }
}

@Suite("Alarm tools", .timeLimit(.minutes(1)))
struct AlarmToolTests {
    @Test("an alarm at a time, once")
    func once() async throws {
        let kit = NativeKit()
        #expect(await kit.said("alarm_set", ["time": "2026-12-25T07:00", "title": "Gym"]) == "Alarm set: Fri 2026-12-25T07:00 “Gym”.")
        #expect(kit.phone.now.alarms.values.map { $0 } == [.once(kit.date("2026-12-25T07:00"))])
        #expect(kit.phone.now.alarmTitles.values.map { $0 } == ["Gym"])
        #expect(await kit.refused("alarm_set", ["time": "2026-12-24T20:13"]).contains("has passed"))
        #expect(await kit.refused("alarm_set", ["time": "2027-03-28T02:30"]).contains("does not exist"))
        #expect(await kit.refused("alarm_set", ["title": "Gym"]).contains("missing required parameter(s): time"))
        #expect(kit.phone.now.alarms.count == 1)
    }

    @Test("a repeating alarm says its days and when it rings first")
    func repeating() async {
        let kit = NativeKit() // a Thursday evening
        #expect(await kit.said("alarm_set", ["time": "2026-12-25T07:00", "repeats": "weekdays"]) == "Alarm set: Fri 2026-12-25T07:00 “Alarm”, Monday to Friday at 07:00.")
        #expect(kit.phone.now.alarms.values.contains(.weekly(hour: 7, minute: 0, weekdays: [1, 2, 3, 4, 5])))
        #expect(await kit.said("alarm_set", ["time": "2026-12-27T10:00", "title": "Long run", "repeats": "weekly"])
            == "Alarm set: Sun 2026-12-27T10:00 “Long run”, every Sunday at 10:00.")
        // iOS cannot start one later: the result must not repeat the day that was asked for.
        #expect(await kit.said("alarm_set", ["time": "2026-12-28T06:30", "title": "Work", "repeats": "daily"])
            == "Alarm set: Fri 2026-12-25T06:30 “Work”, every day at 06:30. It rings from Fri 2026-12-25T06:30 on, earlier than the time given: iOS cannot start a repeating alarm later.")
    }

    @Test("a timer is an alarm at the moment it ends")
    func timer() async {
        let kit = NativeKit()
        #expect(await kit.said("timer_set", ["length": "00:10:00", "title": "Pasta"]) == "Timer started: 10 minutes, it rings at Thu 2026-12-24T20:23 “Pasta”.")
        #expect(kit.phone.now.alarms.values.contains(.after(seconds: 600)))
        #expect(await kit.said("timer_set", ["length": "01:00:01"]) == "Timer started: 1 hour 1 second, it rings at Thu 2026-12-24T21:13 “Timer”.")
        #expect(await kit.refused("timer_set", ["length": "10:00"]).contains("is no length"))
    }

    @Test("listing and cancelling go by what iOS still has")
    func listAndCancel() async throws {
        let kit = NativeKit()
        #expect(await kit.said("alarms_list") == "Jarvis has set no alarms or timers.")
        for (time, title) in [("2026-12-26T09:00", "Gym"), ("2026-12-25T07:00", "Gym"), ("2026-12-25T06:00", "Train")] {
            _ = await kit.said("alarm_set", ["time": .string(time), "title": .string(title)])
        }
        #expect(await kit.said("alarms_list")
            == "3 alarms and timers set by Jarvis: Fri 2026-12-25T06:00 “Train”; Fri 2026-12-25T07:00 “Gym”; Sat 2026-12-26T09:00 “Gym”.")
        #expect(await kit.refused("alarm_cancel", ["title": "Gym"]).contains("2 match: Fri 2026-12-25T07:00 “Gym”; Sat 2026-12-26T09:00 “Gym”. Give both title and time."))
        #expect(await kit.said("alarm_cancel", ["title": "gym", "time": "2026-12-26T09:00"]) == "Cancelled: Sat 2026-12-26T09:00 “Gym”.")
        #expect(await kit.said("alarm_cancel", ["time": "2026-12-25T07:00"]) == "Cancelled: Fri 2026-12-25T07:00 “Gym”.")
        #expect(await kit.refused("alarm_cancel").contains("give its title or its time"))
        #expect(await kit.refused("alarm_cancel", ["title": "Gym"]).hasSuffix("Jarvis has set: Fri 2026-12-25T06:00 “Train”."))
        // It rang: iOS has dropped it, and so does the list.
        kit.phone.change { $0.alarms = [:] }
        #expect(await kit.refused("alarm_cancel", ["title": "Train"]).contains("Jarvis has set no alarms or timers"))
        #expect(try AlarmBook(fileURL: kit.directory.appendingPathComponent("alarms.json")).read().isEmpty)
        // One that iOS has and the list does not know is not kept quiet.
        kit.phone.change { $0.alarms = [UUID(): .once(.distantFuture)] }
        #expect(await kit.said("alarms_list") == "Jarvis has set no alarms or timers. iOS has 1 more of Jarvis whose title and time are lost.")
    }

    @Test("an alarm iOS refused is not in the list; a list that cannot be read stops the tool")
    func failures() async throws {
        let kit = NativeKit()
        kit.phone.change { $0.failure = "AlarmKit has no room for more" }
        #expect(await kit.refused("alarm_set", ["time": "2026-12-25T07:00"]) == "AlarmKit has no room for more")
        kit.phone.change { $0.failure = nil }
        #expect(await kit.said("alarms_list") == "Jarvis has set no alarms or timers.")
        // A folder where the file should be cannot be read, and is not written over.
        let file = kit.directory.appendingPathComponent("alarms.json")
        try? FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: true)
        #expect(await kit.refused("alarm_set", ["time": "2026-12-25T07:00"]).contains("alarms.json could not be read"))
        #expect(kit.phone.now.alarms.isEmpty)
    }
}
