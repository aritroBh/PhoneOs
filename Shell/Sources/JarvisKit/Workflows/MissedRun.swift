import Foundation
import JarvisCore

/// The scheduled times of a workflow that passed without a run, in a row.
public struct MissedRun: Codable, Sendable, Equatable {
    /// Why the last of them did not run.
    public enum Reason: String, Codable, Sendable {
        /// No check found it due: Jarvis was closed, or iOS had suspended it.
        case notOpen
        /// Something else ran for as long as the time could be caught up.
        case busy
        case noModel
        /// Something else was missing: the runner, the owner's rules, room for the record.
        case notReady
        /// The battery was nearly empty (`BatteryRule`).
        case lowBattery
    }

    /// The local slots (`LocalTime.localMinute`) of the first and of the last.
    public var first: Int64
    public var last: Int64
    /// How many, both included.
    public var count: Int
    public var reason: Reason

    /// "Jarvis was not open at 7:30 AM. It also missed the 13 times before."
    ///
    /// `today` (a local slot of today) adds the day when it was another one ("yesterday at
    /// 7:30 AM"). Activity needs none: its line stands under the day.
    public func sentence(today: Int64? = nil, locale: Locale = .current) -> String {
        let when = Self.when(last, today: today, locale: locale)
        let why = switch reason {
        case .notOpen: "Jarvis was not open"
        case .busy: "Something else was running"
        case .noModel: "No language model was ready"
        case .notReady: "Something Jarvis needs was missing"
        case .lowBattery: "The battery was below \(BatteryRule.low) percent"
        }
        let before = switch count {
        case ...1: ""
        case 2: " It also missed the time before."
        default: " It also missed the \(count - 1) times before."
        }
        return "\(why) \(when).\(before)"
    }

    /// "at 7:30 AM", "yesterday at 7:30 AM", "on Friday at 7:30 AM", "on December 3 at 7:30 AM".
    private static func when(_ slot: Int64, today: Int64?, locale: Locale) -> String {
        // A slot is wall time: read and written in one zone it stays what the clock showed.
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        let date = Date(timeIntervalSince1970: Double(slot) * 60)
        func text(_ style: Date.FormatStyle) -> String {
            var style = style
            style.timeZone = .gmt
            return date.formatted(style)
        }
        let time = text(Date.FormatStyle(date: .omitted, time: .shortened, locale: locale, calendar: calendar))
        let days = today.map { LocalTime.floorDiv($0, 1_440) - LocalTime.floorDiv(slot, 1_440) } ?? 0
        let day = Date.FormatStyle(locale: locale, calendar: calendar)
        return switch days {
        case ...0: "at \(time)"
        case 1: "yesterday at \(time)"
        case 2...6: "on \(text(day.weekday(.wide))) at \(time)"
        default: "on \(text(day.month(.wide).day())) at \(time)"
        }
    }
}

/// What became of the scheduled times that are over: they ran, or the owner is told that they
/// did not. It counts in local slots, never in UTC minutes: across a night in which the clocks
/// change, the UTC minute of a time before it cannot be told from the time that has passed, and
/// one that ran would read as missed.
struct PassedTimes: Codable, Equatable, Sendable {
    struct Held: Codable, Equatable, Sendable {
        var slot: Int64
        var reason: MissedRun.Reason
    }

    /// Workflow id → its last scheduled time whose fate is known.
    var settled: [String: Int64] = [:]
    /// Workflow id → the times that passed without a run since it last started.
    var missed: [String: MissedRun] = [:]
    /// Of those, what Activity does not say yet.
    var untold: [String: MissedRun] = [:]
    /// Workflow id → a time that is due and does not start, and why.
    var held: [String: Held] = [:]
    /// The UTC minute of the first look. Nothing is said of times before it: what ran then is not
    /// known here.
    var from: Int64?

    /// More times in a row are not counted. Each is a question to the core.
    private static let mostCounted = 100
    /// Lines that one look adds to Activity, which keeps 200: after two weeks without Jarvis they
    /// must not push out what it did. The cards say the rest.
    private static let mostLines = 20

    /// A run began for `slot`.
    mutating func ran(_ id: String, slot: Int64?) {
        if let slot { settled[id] = slot }
        held[id] = nil
    }

    /// Finds the times up to `time` that are over and did not start. `window`: for how many
    /// minutes on the wall clock a time can still start. `firedSlot`, `firedThrough`: what the
    /// record knew before it kept `settled`, and up to when it knows nothing.
    mutating func look(at time: LocalTime, window: Int64, workflows: [Workflow], firedSlot: [String: Int64], firedThrough: Int64?) {
        if from.map({ $0 > time.epochMinute }) ?? true { from = time.epochMinute }
        let ids = Set(workflows.map(\.id))
        settled = settled.filter { ids.contains($0.key) }
        missed = missed.filter { ids.contains($0.key) }
        untold = untold.filter { ids.contains($0.key) }
        held = held.filter { ids.contains($0.key) }

        let floor = [from, firedThrough].compactMap(\.self).map(time.slot(ofMinute:)).max() ?? time.localMinute
        var found: [(id: String, last: Int64)] = []
        for workflow in workflows where workflow.enabled {
            guard case .schedule(let schedule) = workflow.trigger else { continue }
            func newest(upTo slot: Int64) -> Int64? { LocalTime.lastSlot(of: schedule, upTo: slot) }
            guard var last = newest(upTo: time.localMinute) else { continue }
            if time.localMinute - last < window {
                guard let before = newest(upTo: last - 1) else { continue }
                last = before
            }
            // Known a day ahead is a flight west. More is a clock that was wrong when it was noted.
            if let known = settled[workflow.id], known > time.localMinute + 1_440 { settled[workflow.id] = time.localMinute }
            let known = max(floor, settled[workflow.id] ?? firedSlot[workflow.id] ?? floor)
            let saved = time.slot(savedMs: workflow.updatedMs)
            guard last > known, last >= saved else { continue }
            var run = MissedRun(first: last, last: last, count: 1, reason: .notOpen)
            if let held = held[workflow.id], held.slot == last { run.reason = held.reason }
            while run.count < Self.mostCounted, let before = newest(upTo: run.first - 1), before > known, before >= saved {
                run.first = before
                run.count += 1
            }
            miss(workflow.id, run, saved: saved)
            found.append((workflow.id, last))
        }
        for (id, _) in found.sorted(by: { ($0.last, $1.id) > ($1.last, $0.id) }).dropFirst(Self.mostLines) { untold[id] = nil }
    }

    /// The times of `run` passed without a run. `saved`: the slot in which the workflow was saved
    /// last; times before that belong to what it was then.
    mutating func miss(_ id: String, _ run: MissedRun, saved: Int64) {
        var run = run
        if let before = missed[id], before.last < run.first, before.last >= saved {
            run.first = before.first
            run.count = min(Self.mostCounted, run.count + before.count)
        }
        missed[id] = run
        untold[id] = run
        settled[id] = run.last
        held[id] = nil
    }
}

extension LocalTime {
    /// In the order of the days since 1970-01-01, a Thursday: day 4 was a Monday.
    private static let weekdays: [Weekday] = [.thu, .fri, .sat, .sun, .mon, .tue, .wed]

    /// The newest scheduled time of `schedule` at or before the local slot `slot`.
    static func lastSlot(of schedule: Schedule, upTo slot: Int64) -> Int64? {
        let day = floorDiv(slot, 1_440)
        let weekday = weekdays[Int(day - floorDiv(day, 7) * 7)]
        guard let since = try? scheduleMinutesSinceLast(schedule: schedule, weekday: weekday, minuteOfDay: UInt32(slot - day * 1_440)) else {
            return nil
        }
        return slot - Int64(since)
    }

    /// The local slot of a UTC minute, in the time zone of this time.
    func slot(ofMinute minute: Int64) -> Int64 {
        guard let timeZone else { return minute + localMinute - epochMinute }
        return minute + Int64(timeZone.secondsFromGMT(for: Date(timeIntervalSince1970: Double(minute) * 60)) / 60)
    }

    /// The local slot in which something was saved.
    func slot(savedMs: UInt64) -> Int64 { slot(ofMinute: Int64(savedMs / 60_000)) }

    /// The moment of a local slot. One that a night skipped is the moment after the gap, one that
    /// came twice the first of the two.
    func date(ofSlot slot: Int64) -> Date {
        let wall = Date(timeIntervalSince1970: Double(slot) * 60)
        guard let timeZone else { return wall.addingTimeInterval(Double(epochMinute - localMinute) * 60) }
        // The offset a day before is the one before any change of that night.
        let guess = wall.addingTimeInterval(-Double(timeZone.secondsFromGMT(for: wall.addingTimeInterval(-86_400))))
        let after = wall.addingTimeInterval(-Double(timeZone.secondsFromGMT(for: guess)))
        return self.slot(ofMinute: Int64((after.timeIntervalSince1970 / 60).rounded(.down))) == slot ? after : guess
    }
}
