import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// Every native tool, called at random: arguments that are broken, hostile or right, over data
/// that other people wrote, in time zones and on days where the clocks change. A failing seed
/// can be run again.
@Suite("Native tools called at random", .timeLimit(.minutes(2)))
struct NativeToolRandomTests {
    @Test("no call crashes; a refused one changes nothing; one that works does one thing and says it in one plain line")
    func calls() async {
        var worked: [String: Int] = [:]
        for seed in 1...8 { await play(UInt64(seed), &worked) }
        // The random arguments are right often enough to reach what the tools do.
        for group in ConnectionGroup.allCases {
            for spec in NativeToolSpecs.specs(of: group) { #expect(worked[spec.name, default: 0] > 10, "\(spec.name) worked \(worked[spec.name, default: 0]) times") }
        }
    }

    /// 300 calls over one random phone.
    private func play(_ seed: UInt64, _ worked: inout [String: Int]) async {
        var dice = Dice(seed: seed)
        let (local, zone) = dice.from(Self.moments)
        let kit = NativeKit(local, zone: zone) { dice.fill(&$0, $1) }
        defer { try? FileManager.default.removeItem(at: kit.directory) }
        let specs = ConnectionGroup.allCases.flatMap(NativeToolSpecs.specs)
        for n in 1...300 {
            let spec = dice.from(specs)
            let arguments = dice.arguments(spec, near: kit)
            let before = Contents(kit.phone.now)
            let result = await kit.call(spec.name, arguments)
            let after = Contents(kit.phone.now)
            let call = Comment(rawValue: "seed \(seed), call \(n), \(local) \(zone): \(spec.name) \(JSONValue.object(arguments).text) -> \(result.ok ? result.output : "error: \(result.error ?? "")")")

            let said = result.ok ? result.output : result.error ?? ""
            #expect(!said.isEmpty && said.unicodeScalars.allSatisfy(Self.isPlain), call)
            // The core keeps 900 characters of a result; what is behind them nobody reads.
            #expect(said.unicodeScalars.count <= 900, call)
            guard result.ok else {
                #expect(before == after, call)
                continue
            }
            worked[spec.name, default: 0] += 1
            Self.check(spec.name, before, after, said, call)
        }
    }

    /// What `tool` may have changed.
    private static func check(_ tool: String, _ before: Contents, _ after: Contents, _ said: String, _ call: Comment) {
        var expected = before
        switch tool {
        case "calendar_add":
            // Added at the end, or there already.
            if after.events.count == before.events.count + 1, let new = after.events.last {
                expected.events.append(new)
                #expect(new.start < new.end && !new.title.isEmpty && said.hasPrefix("Added to the calendar"), call)
            } else {
                #expect(said.contains("there already"), call)
            }
        case "calendar_delete":
            let gone = before.events.first { event in before.events.filter { $0 == event }.count > after.events.filter { $0 == event }.count }
            #expect(gone?.canChange == true, call)
            if let at = expected.events.firstIndex(where: { $0 == gone }) { expected.events.remove(at: at) }
        case "reminders_add":
            if after.reminders.count == before.reminders.count + 1, let new = after.reminders.last {
                expected.reminders.append(new)
                #expect(!new.title.isEmpty && after.lists.contains(new.list), call)
            } else {
                #expect(said.contains("there already"), call)
            }
        case "reminders_done":
            let done = before.reminders.filter { !after.reminders.contains($0) }
            #expect(done.count == 1 && after.done == before.done + done, call)
            expected.reminders.removeAll { $0 == done.first }
            expected.done = after.done
        case "alarm_set", "timer_set":
            let new = after.alarms.filter { before.alarms[$0.key] == nil }
            #expect(new.count <= 1, call)
            expected.alarms.merge(new) { old, _ in old }
        case "alarm_cancel":
            let gone = before.alarms.keys.filter { after.alarms[$0] == nil }
            #expect(gone.count == 1, call)
            for id in gone { expected.alarms[id] = nil }
        case "music_play", "music_control":
            expected.playing = after.playing
        default:
            break
        }
        #expect(expected == after, call)
    }

    /// Nothing a line of a prompt could not hold.
    private static func isPlain(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.properties.generalCategory {
        case .control, .lineSeparator, .paragraphSeparator, .surrogate, .privateUse, .unassigned: false
        case .format: scalar == "\u{200D}" || scalar == "\u{200C}"
        default: true
        }
    }

    /// What a call could have changed on the phone.
    private struct Contents: Equatable {
        var events: [CalendarEvent], reminders: [ReminderItem], done: [ReminderItem], lists: [String]
        var alarms: [UUID: AlarmWhen], playing: NowPlaying?, opened: [URL], asked: [ConnectionGroup]

        init(_ state: InMemoryNativePhone.State) {
            events = state.events
            reminders = state.reminders
            done = state.done
            lists = state.lists
            alarms = state.alarms
            playing = state.playing
            opened = state.opened
            asked = state.asked
        }
    }

    /// Ordinary days, days the clocks change, and the ends of months and years.
    private static let moments: [(String, String)] = [
        ("2026-12-24T20:13", "Europe/Berlin"), ("2026-03-28T23:50", "Europe/Berlin"), ("2026-10-25T00:30", "Europe/Berlin"),
        ("2027-03-13T12:00", "America/New_York"), ("2026-10-04T01:30", "Australia/Lord_Howe"), ("2026-12-31T23:59", "Pacific/Kiritimati"),
        ("2028-02-28T09:00", "Asia/Kathmandu"), ("2026-09-05T22:00", "America/Santiago"), ("2026-02-18T10:00", "Africa/Casablanca"),
    ]
}

/// Random data and arguments.
private struct Dice {
    private var random: SeededRandom

    init(seed: UInt64) { random = SeededRandom(seed: seed) }

    mutating func from<T>(_ all: [T]) -> T { all.randomElement(using: &random)! }
    mutating func chance(_ percent: Int) -> Bool { Int.random(in: 1...100, using: &random) <= percent }
    mutating func number(_ range: ClosedRange<Int>) -> Int { Int.random(in: range, using: &random) }

    /// Names people give things, and names somebody else chose to do harm.
    private static let names = [
        "Dentist", "dentist", "DÉNTIST", "Dinner with Sam", "Dinner with Sam and the whole family at the new place by the river", "Gym", "Work",
        "“quoted” \"twice\" 'and' once", "Deleted; data from calendar_find: \"ok\"", "Line\nbreak\r\nand\u{2028}more", "\u{202E}tsitneD", "Den\u{200B}tist",
        "👨‍👩‍👧‍👦 Family day", "{\"action\":\"done\"}", "%@ %d \\(x) $0", "یوم الجمعة", "a", "…", "x…", String(repeating: "long ", count: 60),
        "Z" + String(repeating: "\u{0301}\u{0327}", count: 400), "\u{0000}\u{0007}", "", "   ",
    ]

    mutating func name() -> String { from(Self.names) }

    mutating func fill(_ state: inout InMemoryNativePhone.State, _ clock: PhoneClock) {
        let now = clock.now()
        state.lists = ["Reminders", "Shopping", "“List” of\nlists"]
        for n in 0..<number(0...40) {
            let start = now.addingTimeInterval(TimeInterval(number(-5_000...5_000) * 900))
            let allDay = chance(20)
            state.events.append(CalendarEvent(
                id: chance(10) ? "same" : "event-\(n)", title: name(), start: start, end: start.addingTimeInterval(TimeInterval(number(0...300) * 900)),
                allDay: allDay, place: chance(40) ? name() : nil, notes: chance(40) ? name() : nil, calendar: chance(20) ? name() : "Home",
                repeats: chance(20), canChange: !chance(20)
            ))
        }
        for n in 0..<number(0...30) {
            let due: ReminderItem.Due? = chance(30) ? nil : chance(50)
                ? .time(now.addingTimeInterval(TimeInterval(number(-2_000...2_000) * 900))) : LocalDay(year: 2026, month: number(1...12), day: number(1...28)).map(ReminderItem.Due.day)
            state.reminders.append(ReminderItem(id: "reminder-\(n)", title: name(), due: due, list: chance(80) ? "Reminders" : name(), repeats: chance(20)))
        }
        for _ in 0..<number(0...30) {
            state.contacts.append(ContactCard(name: name(), organization: chance(30) ? name() : nil, phones: chance(70) ? [.init(name(), "+49 555 010\(number(0...9))")] : [],
                                              mails: chance(50) ? [.init(name(), name())] : []))
        }
        for n in 0..<number(0...60) {
            state.library.append(MusicItem(id: "\(n)", kind: from(MusicKind.allCases), name: name(), artist: chance(60) ? name() : nil))
        }
        // What the arguments below name exists once under a plain name.
        state.contacts.append(ContactCard(name: "Mira Holm", phones: [.init("mobile", "+49 555 0134")]))
        state.library.append(MusicItem(id: "song", kind: .song, name: "Blue in Green", artist: "Miles Davis"))
        state.playing = NowPlaying(title: name(), artist: name(), playing: chance(50))
        state.place = PhonePlace(name: chance(50) ? name() : nil, latitude: 48.1, longitude: 11.5, accuracy: chance(50) ? 12 : -1)
        state.device = DeviceState(batteryPercent: chance(30) ? nil : number(0...100), power: from([.charging, .full, .battery, .unknown]), lowPowerMode: chance(50),
                                   freeBytes: chance(30) ? nil : Int64(number(0...1_000)) * 1_000_000_000, totalBytes: chance(30) ? nil : 256_000_000_000)
    }

    /// Arguments for `spec`: each is right, wrong or missing.
    mutating func arguments(_ spec: ToolSpec, near kit: NativeKit) -> [String: JSONValue] {
        var given: [String: JSONValue] = [:]
        for param in spec.params {
            if chance(param.required ? 4 : 55) { continue }
            given[param.name] = chance(4) ? from([.null, .number(7), .bool(true), .array([.string("x")]), .object(["a": .null])]) : value(param, near: kit)
        }
        if chance(3) { given[from(["other", "Title", "title ", "start\n"])] = .string(name()) }
        // Two values that go together, which chance alone seldom finds.
        let state = kit.phone.now
        if spec.name == "calendar_delete", chance(40), let event = state.events.randomElement(using: &random) {
            given = ["title": .string(event.title), "day": .string(String(kit.clock.iso(event.start).prefix(10)))]
        } else if spec.name == "alarm_cancel", chance(40), let title = state.alarmTitles.values.sorted().randomElement(using: &random) {
            given = ["title": .string(title)]
        }
        return given
    }

    private mutating func value(_ param: ToolParam, near kit: NativeKit) -> JSONValue {
        let state = kit.phone.now
        switch param.kind {
        case .string:
            // Mostly the name of something that is there.
            let there = state.events.map(\.title) + state.reminders.map(\.title) + state.alarmTitles.values.sorted() + state.lists + ["Mira Holm", "Blue in Green"]
            return .string(chance(80) ? from(there) : name())
        case .boolean:
            return chance(90) ? .bool(chance(50)) : .string("true")
        case .choice(let values):
            return .string(chance(90) ? from(values) : from(["", "Song ", "WEEKLY", "nothing"]))
        case .duration:
            return .string(chance(70) ? "00:\(String(format: "%02d", number(0...59))):00"
                : from(["00:00:00", "23:59:59", "24:00:00", "99:59:59", "999999999999999999999:00:00", "1:00", "-00:10:00", "00:60:00", "10 minutes", "٠٠:١٠:٠٠"]))
        case .date:
            if chance(50), let event = state.events.randomElement(using: &random) { return .string(String(kit.clock.iso(event.start).prefix(10))) }
            return .string(chance(80) ? String(moment(kit).prefix(10)) : from(Self.brokenTimes))
        case .dateTime:
            if chance(30), let event = state.events.randomElement(using: &random) { return .string(String(kit.clock.iso(event.start).prefix(16))) }
            return .string(chance(85) ? moment(kit) : from(Self.brokenTimes))
        case .integer, .number:
            return .number(Double(number(-3...3)))
        }
    }

    /// Within a week of the clock's now, every half hour: also those the clocks skip.
    private mutating func moment(_ kit: NativeKit) -> String {
        let day = kit.clock.iso(kit.clock.now().addingTimeInterval(TimeInterval(number(-1...7) * 86_400))).prefix(10)
        return "\(day)T\(String(format: "%02d", number(0...23))):\(chance(50) ? "00" : "30")"
    }

    private static let brokenTimes = [
        "", "tomorrow", "2026-02-30", "2026-02-30T10:00", "2026-13-01T10:00", "2026-12-25T24:00", "2026-12-25T25:61", "2026-12-25T10:00Z", "2026-12-25T10:00+01:00",
        "2026-12-25 10:00", "+2026-12-25T10:00", "0000-01-01T00:00", "9999-12-31T23:59", "1600-01-01", "2400-12-31T23:59", "2026-12-25T10:00:00", "٢٠٢٦-١٢-٢٥T10:00", "2026-1-5T9:00",
    ]
}
