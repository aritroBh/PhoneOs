import Foundation

/// A day of the Gregorian calendar, whatever calendar the phone shows.
public struct LocalDay: Sendable, Hashable, Comparable, CustomStringConvertible {
    public let year: Int
    public let month: Int
    public let day: Int

    /// `nil` for a day that does not exist (30 February), or outside the years 1 to 9999.
    public init?(year: Int, month: Int, day: Int) {
        guard (1...9_999).contains(year), (1...12).contains(month), day >= 1, day <= Self.days(in: month, of: year) else { return nil }
        self.year = year
        self.month = month
        self.day = day
    }

    /// The day `number` days after 1970-01-01.
    init(number: Int) {
        // Days are counted in eras of 400 years that start on 1 March, so the leap day is the
        // last day of a year and every month has a fixed start.
        let shifted = number + 719_468
        let era = (shifted >= 0 ? shifted : shifted - 146_096) / 146_097
        let dayOfEra = shifted - era * 146_097
        let yearOfEra = (dayOfEra - dayOfEra / 1_460 + dayOfEra / 36_524 - dayOfEra / 146_096) / 365
        let dayOfYear = dayOfEra - (365 * yearOfEra + yearOfEra / 4 - yearOfEra / 100)
        let shiftedMonth = (5 * dayOfYear + 2) / 153
        day = dayOfYear - (153 * shiftedMonth + 2) / 5 + 1
        month = shiftedMonth < 10 ? shiftedMonth + 3 : shiftedMonth - 9
        year = yearOfEra + era * 400 + (month <= 2 ? 1 : 0)
    }

    /// Days since 1970-01-01 (the inverse of `init(number:)`).
    var number: Int {
        let y = month <= 2 ? year - 1 : year
        let era = (y >= 0 ? y : y - 399) / 400
        let yearOfEra = y - era * 400
        let dayOfYear = (153 * (month > 2 ? month - 3 : month + 9) + 2) / 5 + day - 1
        let dayOfEra = yearOfEra * 365 + yearOfEra / 4 - yearOfEra / 100 + dayOfYear
        return era * 146_097 + dayOfEra - 719_468
    }

    /// The day `days` later (earlier when negative).
    public func adding(_ days: Int) -> LocalDay { LocalDay(number: number + days) }

    /// 0 for Sunday to 6 for Saturday.
    public var weekday: Int { ((number + 4) % 7 + 7) % 7 }

    /// `Fri`: always English, the model reads it.
    public var weekdayName: String { Self.weekdayNames[weekday] }

    /// `2026-12-25`
    public var description: String { "\(pad(year, 4))-\(pad(month, 2))-\(pad(day, 2))" }

    /// `Fri 2026-12-25`
    public var named: String { "\(weekdayName) \(self)" }

    public static func < (a: LocalDay, b: LocalDay) -> Bool { (a.year, a.month, a.day) < (b.year, b.month, b.day) }

    static let weekdayNames = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    static let longWeekdayNames = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]

    static func days(in month: Int, of year: Int) -> Int {
        switch month {
        case 2: year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) ? 29 : 28
        case 4, 6, 9, 11: 30
        default: 31
        }
    }
}

private func pad(_ n: Int, _ width: Int) -> String {
    let s = String(n)
    return String(repeating: "0", count: max(0, width - s.count)) + s
}

/// A moment the model named by day and time.
public struct LocalMoment: Sendable, Equatable {
    public var date: Date
    /// The phone's clocks go back that night and this time comes twice; `date` is the first.
    public var comesTwice: Bool
}

/// The phone's wall clock, for the native tools: what a day, a time or a length the model
/// wrote means on this phone, and how a moment is written back to it.
///
/// Every value has one shape, the one the core checks before a call (`ParamKind.date`,
/// `.dateTime`, `.duration`). What only the phone knows is checked here: a time its zone skips
/// (daylight saving) is refused with the reason, and one that comes twice is said to. Nothing
/// is repaired by guessing.
public struct PhoneClock: Sendable {
    public let now: @Sendable () -> Date
    public let timeZone: @Sendable () -> TimeZone

    /// `timeZone` is read on every use: the phone may travel while Jarvis runs.
    public init(now: @escaping @Sendable () -> Date = Date.init, timeZone: @escaping @Sendable () -> TimeZone = { .autoupdatingCurrent }) {
        self.now = now
        self.timeZone = timeZone
    }

    // MARK: - Reading

    /// A day written `YYYY-MM-DD`.
    public func day(_ text: String) throws(ToolError) -> LocalDay {
        let parts = text.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0].count == 4, parts[1].count == 2, parts[2].count == 2,
              let y = Self.digits(parts[0]), let m = Self.digits(parts[1]), let d = Self.digits(parts[2]) else {
            throw .invalidArguments("“\(PlainText.line(text, max: 40))” is no day: write YYYY-MM-DD")
        }
        guard let day = LocalDay(year: y, month: m, day: d) else {
            throw .invalidArguments("there is no \(text)")
        }
        return day
    }

    /// A time written `YYYY-MM-DDTHH:MM`, on this phone's clock.
    public func moment(_ text: String) throws(ToolError) -> LocalMoment {
        let halves = text.split(separator: "T", omittingEmptySubsequences: false)
        let clock = halves.count == 2 ? halves[1].split(separator: ":", omittingEmptySubsequences: false) : []
        guard clock.count == 2, clock[0].count == 2, clock[1].count == 2,
              let hour = Self.digits(clock[0]), let minute = Self.digits(clock[1]) else {
            throw .invalidArguments("“\(PlainText.line(text, max: 40))” is no time: write YYYY-MM-DDTHH:MM")
        }
        guard hour < 24, minute < 60 else { throw .invalidArguments("there is no time \(clock[0]):\(clock[1])") }
        let day = try day(String(halves[0]))
        let dates = dates(of: day, seconds: hour * 3_600 + minute * 60)
        guard let first = dates.first else {
            throw .invalidArguments(
                "\(clock[0]):\(clock[1]) does not exist on \(day.named): the phone's clocks (\(timeZone().identifier)) skip it that night. Give a time before or after"
            )
        }
        return LocalMoment(date: first, comesTwice: dates.count > 1)
    }

    /// A length written `HH:MM:SS`, in seconds: one second to under a day.
    public func length(_ text: String) throws(ToolError) -> Int {
        let parts = text.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 3, parts.allSatisfy({ $0.count == 2 }),
              let h = Self.digits(parts[0]), let m = Self.digits(parts[1]), let s = Self.digits(parts[2]),
              h < 24, m < 60, s < 60 else {
            throw .invalidArguments("“\(PlainText.line(text, max: 40))” is no length: write HH:MM:SS, at most 23:59:59")
        }
        let seconds = h * 3_600 + m * 60 + s
        guard seconds > 0 else { throw .invalidArguments("the length is zero") }
        return seconds
    }

    // MARK: - Days and moments

    public var today: LocalDay { day(of: now()) }

    /// The day `date` falls on here.
    public func day(of date: Date) -> LocalDay {
        LocalDay(number: Int((localSeconds(date) / 86_400).rounded(.down)))
    }

    /// The first moment of `day` (not always midnight: some zones change their clocks then).
    public func start(of day: LocalDay) -> Date {
        if let first = dates(of: day, seconds: 0).first { return first }
        // Midnight is skipped: the day starts when the clocks jump, which is where the old
        // offset puts midnight.
        let local = Double(day.number) * 86_400
        return Date(timeIntervalSince1970: local - offset(nearLocal: local - 86_400))
    }

    /// The first moment after `day`.
    public func end(of day: LocalDay) -> Date { start(of: day.adding(1)) }

    /// Every moment at which this phone's clocks show `seconds` after midnight on `day`:
    /// none when daylight saving skips it, two when it comes twice (earliest first).
    func dates(of day: LocalDay, seconds: Int) -> [Date] {
        let local = Double(day.number) * 86_400 + Double(seconds)
        // An offset is at most 14 hours, so a day to either side is before and after any
        // change of the clocks around this time.
        var offsets: [Double] = []
        for probe in [local - 86_400, local + 86_400] {
            let offset = offset(nearLocal: probe)
            if !offsets.contains(offset) { offsets.append(offset) }
        }
        return offsets
            .map { Date(timeIntervalSince1970: local - $0) }
            .filter { localSeconds($0) == local }
            .sorted()
    }

    private func offset(nearLocal local: Double) -> Double {
        Double(timeZone().secondsFromGMT(for: Date(timeIntervalSince1970: local)))
    }

    /// Seconds since 1970-01-01 00:00 on this phone's clocks.
    private func localSeconds(_ date: Date) -> Double {
        date.timeIntervalSince1970 + Double(timeZone().secondsFromGMT(for: date))
    }

    // MARK: - Writing

    /// `Fri 2026-12-25T19:00`: with the weekday, and in the shape a tool takes back.
    public func stamp(_ date: Date) -> String { "\(day(of: date).named)T\(clock(date))" }

    /// `19:00`
    public func clock(_ date: Date) -> String {
        let seconds = localSeconds(date)
        let inDay = Int(seconds - (seconds / 86_400).rounded(.down) * 86_400)
        return "\(pad(inDay / 3_600, 2)):\(pad(inDay / 60 % 60, 2))"
    }

    /// `Fri 2026-12-25T19:00 to 20:00`; with the second day when it ends on another one; an
    /// all-day event without times (`end` is the first moment after it, as in a calendar).
    public func span(_ start: Date, _ end: Date, allDay: Bool) -> String {
        let first = day(of: start)
        if allDay {
            // One second back: an all-day event ends when the next day starts.
            let last = max(first, day(of: end.addingTimeInterval(-1)))
            return first == last ? "\(first.named), all day" : "\(first.named) to \(last.named), all day"
        }
        if end <= start { return stamp(start) }
        return day(of: end) == first ? "\(stamp(start)) to \(clock(end))" : "\(stamp(start)) to \(stamp(end))"
    }

    /// `2026-12-25T19:00:00+01:00`
    func iso(_ date: Date) -> String {
        let zone = timeZone().secondsFromGMT(for: date)
        let seconds = Int((localSeconds(date) - (localSeconds(date) / 60).rounded(.down) * 60).rounded(.down))
        let sign = zone < 0 ? "-" : "+"
        return "\(day(of: date))T\(clock(date)):\(pad(seconds, 2))\(sign)\(pad(abs(zone) / 3_600, 2)):\(pad(abs(zone) / 60 % 60, 2))"
    }

    private static func digits(_ text: Substring) -> Int? {
        text.utf8.allSatisfy { (48...57).contains($0) } ? Int(text) : nil
    }
}

/// Text from the phone's data (a title, a name, a Shortcut's answer) as one line of a result.
/// Lengths are counted in scalars, as the core counts them: one letter can carry hundreds of
/// marks, and somebody else may have written the title.
enum PlainText {
    /// Without line breaks and control or invisible formatting characters, runs of spaces
    /// made one, the quotation marks that frame names in a result made plain, and at most
    /// `max` characters, a cut shown as `…`.
    static func line(_ text: String, max: Int) -> String {
        var out = ""
        var space = false
        for scalar in text.unicodeScalars {
            switch scalar.properties.generalCategory {
            case .control, .lineSeparator, .paragraphSeparator, .spaceSeparator:
                space = !out.isEmpty
                continue
            // Joiners that emoji and several scripts need stay; the rest is invisible.
            case .format where scalar != "\u{200D}" && scalar != "\u{200C}":
                continue
            case .surrogate, .privateUse, .unassigned:
                continue
            default:
                break
            }
            if space {
                out.append(" ")
                space = false
            }
            switch scalar {
            case "\"", "“", "”", "„", "‟": out.append("'")
            default: out.unicodeScalars.append(scalar)
            }
        }
        guard out.unicodeScalars.count > max else { return out }
        return start(of: out, scalars: Swift.max(0, max - 1)).trimmingCharacters(in: .whitespaces) + "…"
    }

    /// The start of `text` with at most `count` scalars, cut between two characters; only a
    /// first character that is longer than that is cut itself.
    private static func start(of text: String, scalars count: Int) -> Substring {
        let end = text.unicodeScalars.index(text.startIndex, offsetBy: count)
        var cut = end
        while cut > text.startIndex, cut.samePosition(in: text) == nil { cut = text.unicodeScalars.index(before: cut) }
        return text[..<(cut > text.startIndex ? cut : end)]
    }

    /// `text` as names are compared: without case, accents and width, spaces made one, and
    /// without the brackets, arrows, quotes, runs of signs and characters nobody sees that the
    /// core changes before a model reads a result (`sanitize_screen_text`): a title has to be
    /// found by the text the model was shown. (`ToolWordingTests` sends titles through both.)
    static func key(_ text: String) -> String {
        let folded = line(text, max: 1_000).folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
        var out = String.UnicodeScalarView()
        for scalar in folded.unicodeScalars {
            var scalar = scalar
            switch scalar.properties.generalCategory {
            case .openPunctuation, .closePunctuation, .initialPunctuation, .finalPunctuation, .format: continue
            case .dashPunctuation: scalar = "-"
            default: break
            }
            if "<>`'\"\u{2C2}\u{2C3}".unicodeScalars.contains(scalar) || isFiller(scalar) { continue }
            // Of several signs or spaces in a row one counts.
            if " ~#=*_-".unicodeScalars.contains(scalar), out.last == scalar || (scalar == " " && out.isEmpty) { continue }
            out.append(scalar)
        }
        let key = String(out).trimmingCharacters(in: .whitespaces)
        return key.isEmpty ? folded : key
    }

    /// Characters that are no format characters by their class and still draw nothing.
    private static func isFiller(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.value {
        case 0x034F, 0x115F, 0x1160, 0x17B4, 0x17B5, 0x180B...0x180F, 0x2800, 0x3164, 0xFE00...0xFE0F, 0xFFA0, 0xE0100...0xE01EF: true
        default: false
        }
    }

    /// Whether `given` names `title`: the same, or a start of it cut with `…` (as a list shows
    /// a long title).
    static func names(_ given: String, _ title: String) -> Bool {
        let (given, title) = (key(given), key(title))
        if given.hasSuffix("…"), given.count > 1 { return title.unicodeScalars.starts(with: given.unicodeScalars.dropLast()) }
        return !given.isEmpty && given == title
    }

    /// Whether every word of `given` is in one of `texts` (a search).
    static func matches(_ given: String, _ texts: [String?]) -> Bool {
        let hay = key(texts.compactMap(\.self).joined(separator: " "))
        let words = key(given).split(separator: " ")
        return !words.isEmpty && words.allSatisfy { hay.contains($0) }
    }
}
