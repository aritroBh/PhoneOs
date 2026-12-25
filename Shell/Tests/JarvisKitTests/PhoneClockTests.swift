import Foundation
import Testing
@testable import JarvisKit

/// A clock that stands still at `local` (`2026-12-24T20:13`) in `zone`.
func clock(_ local: String, _ zone: String = "Europe/Berlin") -> PhoneClock {
    let zone = TimeZone(identifier: zone)!
    let probe = PhoneClock(now: { .distantPast }, timeZone: { zone })
    let now = try! probe.moment(local).date
    return PhoneClock(now: { now }, timeZone: { zone })
}

@Suite("The phone's clock for the native tools", .timeLimit(.minutes(1)))
struct PhoneClockTests {
    private func refusal(_ body: () throws -> Void) -> String {
        do {
            try body()
            return "accepted"
        } catch {
            return "\(error)"
        }
    }

    @Test("every day from 1600 to 2400 has a number, a weekday and one next day")
    func calendar() throws {
        // Foundation's own proleptic Gregorian calendar as the second opinion.
        var foundation = Calendar(identifier: .gregorian)
        foundation.timeZone = TimeZone(secondsFromGMT: 0)!
        let first = try #require(LocalDay(year: 1_600, month: 1, day: 1))
        let last = try #require(LocalDay(year: 2_400, month: 12, day: 31))
        var expected = first
        for number in first.number...last.number {
            let day = LocalDay(number: number)
            #expect(day == expected)
            guard day == expected else { return }
            let parts = foundation.dateComponents([.year, .month, .day, .weekday], from: Date(timeIntervalSince1970: Double(number) * 86_400))
            #expect(parts.year == day.year && parts.month == day.month && parts.day == day.day && parts.weekday == day.weekday + 1)
            expected = LocalDay(year: day.year, month: day.month, day: day.day + 1)
                ?? LocalDay(year: day.year, month: day.month + 1, day: 1)
                ?? LocalDay(year: day.year + 1, month: 1, day: 1)!
        }
        #expect(LocalDay(year: 2_026, month: 2, day: 29) == nil)
        #expect(LocalDay(year: 2_028, month: 2, day: 29) != nil)
        #expect(LocalDay(year: 2_100, month: 2, day: 29) == nil)
        #expect(LocalDay(year: 2_026, month: 13, day: 1) == nil)
        #expect(LocalDay(year: 2_026, month: 4, day: 0) == nil)
    }

    @Test("only the one shape is read, and what does not exist is refused")
    func shapes() throws {
        let clock = clock("2026-12-24T20:13")
        #expect(try clock.day("2026-12-25").named == "Fri 2026-12-25")
        #expect(try clock.stamp(clock.moment("2026-12-25T19:00").date) == "Fri 2026-12-25T19:00")
        #expect(try clock.length("01:30:05") == 5_405)
        for bad in ["", "Friday", "25.12.2026", "2026-12-5", "2026-12-25T19:00", "２０２６-12-25", "-026-12-25", "2026-02-30", "2026-12-25 "] {
            #expect(refusal { _ = try clock.day(bad) }.hasPrefix("invalid arguments"), "\(bad)")
        }
        for bad in ["", "2026-12-25", "2026-12-25 19:00", "2026-12-25T7:00", "2026-12-25T24:00", "2026-12-25T19:60", "2026-12-25T19:00Z", "2026-02-30T19:00",
                    "2026-12-25T19:00:00", "2026-12-25T+1:00"] {
            #expect(refusal { _ = try clock.moment(bad) }.hasPrefix("invalid arguments"), "\(bad)")
        }
        for bad in ["", "10:00", "00:00:00", "24:00:00", "00:60:00", "1:00:00", "00:-1:00", "PT10M"] {
            #expect(refusal { _ = try clock.length(bad) }.hasPrefix("invalid arguments"), "\(bad)")
        }
    }

    /// Spring: the clocks jump, and an hour of the wall clock is missing. Zones that jump by
    /// half an hour, at midnight, or over a whole day are the ones that break shortcuts.
    @Test("a time the phone's zone skips is refused with the reason", arguments: [
        ("Europe/Berlin", "2026-03-29T02:30", "2026-03-29T01:59", "2026-03-29T03:00"),
        ("America/New_York", "2026-03-08T02:00", "2026-03-08T01:59", "2026-03-08T03:00"),
        ("Australia/Lord_Howe", "2026-10-04T02:15", "2026-10-04T01:59", "2026-10-04T02:30"),
        ("America/Havana", "2026-03-08T00:30", "2026-03-07T23:59", "2026-03-08T01:00"),
        ("Pacific/Apia", "2011-12-30T12:00", "2011-12-29T23:59", "2011-12-31T00:00"),
    ])
    func gaps(_ zone: String, _ missing: String, _ before: String, _ after: String) throws {
        let clock = clock("2026-12-24T20:13", zone)
        let why = refusal { _ = try clock.moment(missing) }
        #expect(why.contains("does not exist on") && why.contains(zone), "\(why)")
        // The minute before and the first one after are one minute apart.
        let (last, first) = (try clock.moment(before).date, try clock.moment(after).date)
        #expect(first.timeIntervalSince(last) == 60)
        #expect(clock.stamp(last).hasSuffix(before) && clock.stamp(first).hasSuffix(after))
    }

    @Test("a time that comes twice is the first one, and said to be", arguments: [
        ("Europe/Berlin", "2026-10-25T02:30", 3_600.0),
        ("America/New_York", "2026-11-01T01:30", 3_600.0),
        ("Australia/Lord_Howe", "2026-04-05T01:45", 1_800.0),
    ])
    func twice(_ zone: String, _ local: String, _ apart: Double) throws {
        let clock = clock("2026-12-24T20:13", zone)
        let moment = try clock.moment(local)
        #expect(moment.comesTwice)
        #expect(clock.stamp(moment.date) == clock.stamp(moment.date.addingTimeInterval(apart)))
        #expect(clock.stamp(moment.date) != clock.stamp(moment.date.addingTimeInterval(-apart)))
        #expect(try !clock.moment("2026-07-01T12:00").comesTwice)
    }

    @Test("a day starts at its first moment, also where midnight is skipped")
    func days() throws {
        let berlin = clock("2026-12-24T20:13")
        for (day, hours) in [("2026-03-29", 23.0), ("2026-10-25", 25.0), ("2026-12-25", 24.0)] {
            let day = try berlin.day(day)
            #expect(berlin.end(of: day).timeIntervalSince(berlin.start(of: day)) == hours * 3_600)
        }
        let havana = clock("2026-12-24T20:13", "America/Havana")
        let day = try havana.day("2026-03-08")
        #expect(havana.stamp(havana.start(of: day)) == "Sun 2026-03-08T01:00")
        #expect(havana.day(of: havana.start(of: day).addingTimeInterval(-1)).named == "Sat 2026-03-07")
    }

    @Test("the same moment reads as the phone's zone shows it")
    func zones() throws {
        let moment = Date(timeIntervalSince1970: 1_798_225_200) // 2026-12-25T19:00Z
        for (zone, stamp, iso) in [
            ("GMT", "Fri 2026-12-25T19:00", "2026-12-25T19:00:00+00:00"),
            ("Asia/Kathmandu", "Sat 2026-12-26T00:45", "2026-12-26T00:45:00+05:45"),
            ("Pacific/Kiritimati", "Sat 2026-12-26T09:00", "2026-12-26T09:00:00+14:00"),
            ("America/St_Johns", "Fri 2026-12-25T15:30", "2026-12-25T15:30:00-03:30"),
            ("Pacific/Marquesas", "Fri 2026-12-25T09:30", "2026-12-25T09:30:00-09:30"),
        ] {
            let zone = TimeZone(identifier: zone)!
            let clock = PhoneClock(now: { moment }, timeZone: { zone })
            #expect(clock.stamp(moment) == stamp)
            #expect(clock.iso(moment) == iso)
            #expect(try clock.moment(String(stamp.dropFirst(4))).date == moment)
        }
    }

    @Test("spans say the second day only when there is one")
    func spans() throws {
        let clock = clock("2026-12-24T20:13")
        func span(_ a: String, _ b: String) throws -> String { try clock.span(clock.moment(a).date, clock.moment(b).date, allDay: false) }
        #expect(try span("2026-12-25T19:00", "2026-12-25T20:00") == "Fri 2026-12-25T19:00 to 20:00")
        #expect(try span("2026-12-25T23:00", "2026-12-26T01:00") == "Fri 2026-12-25T23:00 to Sat 2026-12-26T01:00")
        #expect(try span("2026-12-25T19:00", "2026-12-25T19:00") == "Fri 2026-12-25T19:00")
        let friday = try clock.day("2026-12-25")
        #expect(clock.span(clock.start(of: friday), clock.end(of: friday), allDay: true) == "Fri 2026-12-25, all day")
        #expect(clock.span(clock.start(of: friday), clock.end(of: friday.adding(2)), allDay: true) == "Fri 2026-12-25 to Sun 2026-12-27, all day")
    }

    @Test("text from the phone's data becomes one plain line")
    func plainText() {
        #expect(PlainText.line("  Dinner\n\twith “Sam”  \u{202E}now ", max: 60) == "Dinner with 'Sam' now")
        #expect(PlainText.line("abcdefgh", max: 5) == "abcd…")
        #expect(PlainText.line("👩‍👩‍👧 party", max: 60) == "👩‍👩‍👧 party")
        #expect(PlainText.names("café ABC", "Cafe abc"))
        #expect(!PlainText.names("Dinner", "Dinner with Sam"))
        #expect(PlainText.names("Dinner with…", "Dinner with Sam"))
        #expect(!PlainText.names("…", "Dinner with Sam") && !PlainText.names("", ""))
        #expect(PlainText.matches("sam dinner", ["Dinner with", "Sam"]))
        #expect(!PlainText.matches("", ["Dinner"]))
    }

    /// As the core changes them before a model reads a result, or as a model writes them.
    @Test("a title is found by its text without brackets, arrows, quotes and signs nobody sees")
    func shownNames() {
        for (title, given) in [("[Work] Standup", "(Work) Standup"), ("Sam <> Anna", "Sam ‹› Anna"), ("Berlin -> Rome", "Berlin -› Rome"), ("Review `api`", "Review 'api'"),
                               ("Focus --- on", "Focus -- on"), ("❤️ Anniversary", "❤ Anniversary"), ("Luigi’s", "Luigi's"), ("Berlin – Rome", "Berlin - Rome"),
                               ("【Team】 lunch", "(Team) lunch")] {
            #expect(PlainText.names(given, title), "\(given) for \(title)")
            #expect(PlainText.matches(given, [title]), "\(given) for \(title)")
        }
        // Signs that make another name of it stay.
        for (title, given) in [("C++", "C"), ("Help!", "Help"), ("1+1", "11"), ("Room 1.2", "Room 12"), ("A-Team", "A Team")] {
            #expect(!PlainText.names(given, title), "\(given) for \(title)")
        }
        // Nothing but such signs: as it is.
        #expect(PlainText.names("[]", "[]") && !PlainText.names("[]", "()"))
    }

    /// The core counts scalars. A title from somebody else's invitation could carry hundreds of
    /// marks on one letter, and what stood behind it in a list was cut off unseen.
    @Test("a letter with hundreds of marks is as long as it is written")
    func marks() {
        let marked = "Z" + String(repeating: "\u{0301}", count: 400)
        #expect(PlainText.line(marked + " party", max: 60).unicodeScalars.count == 60)
        #expect(PlainText.line("Party " + marked, max: 60) == "Party…")
        // Several pictures joined into one: cut before it, not within it.
        #expect(PlainText.line("At 👩‍👩‍👧‍👦", max: 9) == "At…")
        // What was cut in a list still names the title.
        for title in [marked + " party", "Party " + marked, "At " + String(repeating: "👩‍👩‍👧‍👦", count: 20)] {
            #expect(PlainText.names(PlainText.line(title, max: 60), title), "\(title)")
        }
        #expect(ResultList.fitting(Array(repeating: PlainText.line(marked, max: 300), count: 5)).count == 2)
    }

    @Test("clock_now gives the weekday and the next seven days")
    func clockNow() async {
        let registry = ToolRegistry()
        SampleTools.registerClockNow(in: registry, now: { Date(timeIntervalSince1970: 1_798_225_200) }, timeZone: TimeZone(identifier: "Europe/Berlin"))
        let said = await registry.execute(.init(name: "clock_now", argsJson: "{}")).output
        #expect(said == "2026-12-25T20:00:00+01:00 (Europe/Berlin), Friday. Next days: Sat 2026-12-26, Sun 2026-12-27, Mon 2026-12-28, Tue 2026-12-29, Wed 2026-12-30, Thu 2026-12-31, Fri 2027-01-01.")
    }
}
