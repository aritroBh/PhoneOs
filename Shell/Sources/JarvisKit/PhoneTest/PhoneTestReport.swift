import Foundation

/// The report of a phone test: a text a person can read, and below it the same as one line of
/// JSON per step for the reader in the repository (Shell/scripts/phone-test-report.py). It is made
/// of the record alone, so it can hold nothing a `PhoneTestValue` cannot.
public enum PhoneTestReport {
    /// The line above the part for the reader.
    static let mark = "---- for the builders ----"

    public static func text(_ record: PhoneTestRecord, pulse: PhoneTestBeat?) -> String {
        var lines = ["Jarvis phone test", ""]
        lines.append(heading(record))
        if record.quick { lines.append("This was the short run: its numbers mean nothing.") }
        if record.finishedAt == nil { lines.append("The test is not finished.") }
        lines.append("It holds numbers, times, versions and words of Jarvis's own. Nothing that was on the screen, no names.")
        for (number, step) in record.steps.enumerated() {
            lines.append("")
            lines.append("\(number + 1). \(step.id.title): \(outcome(of: step))")
            for reading in step.readings { lines.append("   " + words(for: reading)) }
        }
        lines.append("")
        lines.append("Over the whole test")
        lines += summary(record, pulse).map { "   " + words(for: $0) }
        lines += ["", mark]
        lines += machineLines(record, pulse)
        return lines.joined(separator: "\n") + "\n"
    }

    // MARK: - For a person

    private static func heading(_ record: PhoneTestRecord) -> String {
        let facts = record[.phone]?.readings ?? []
        func version(_ name: PhoneTestWord) -> String? {
            if case .version(let version)? = facts[name] { return version.text }
            return nil
        }
        var parts: [String] = []
        if let model = version("model") { parts.append(model) }
        if let system = version("ios") { parts.append("iOS \(system)") }
        if let app = version("jarvis") { parts.append("Jarvis \(app)") }
        parts.append(stamp(record.startedAt, " ") + " UTC")
        let end = record.finishedAt ?? record.steps.compactMap(\.startedAt).max() ?? record.startedAt
        parts.append("\(Int((max(0, end.timeIntervalSince(record.startedAt)) / 60).rounded())) minutes")
        return parts.joined(separator: ", ")
    }

    private static func outcome(of step: PhoneTestRecord.Step) -> String {
        let after = step.seconds.map { ", \(plain($0)) s" } ?? ""
        switch step.state {
        case .done: return "measured\(after)"
        case .waiting: return "not reached"
        case .running: return "running"
        case .failed: return "not measured, \(step.problem?.words ?? "it failed")\(after)"
        case .skipped: return "left out, \(step.problem?.words ?? "it was not needed")"
        case .ended:
            guard let ending = step.ending else { return "Jarvis ended during this step" }
            let when = ending.afterSeconds.map { " after \(plain($0)) s" } ?? ""
            let by = ending.bySystem == nil ? " (by Jarvis's own notes; iOS has not said anything yet)" : " (counted by iOS)"
            return "Jarvis ended during this step\(when), \(ending.cause.words)\(by)"
        }
    }

    /// "read: 410, 398 ms" for the reading `read_ms`.
    private static func words(for reading: PhoneTestReading) -> String {
        var name = reading.name.text, unit = ""
        for (ending, sign) in [("_ms", " ms"), ("_mb", " MB"), ("_s", " s"), ("_h", " h")] where name.hasSuffix(ending) {
            name.removeLast(ending.count)
            unit = sign
            break
        }
        name = name.replacingOccurrences(of: "_", with: " ")
        let value = switch reading.value {
        case .number(let number): plain(number) + unit
        case .numbers(let numbers): numbers.isEmpty ? "none" : numbers.map(plain).joined(separator: ", ") + unit
        case .flag(let flag): flag ? "yes" : "no"
        case .word(let word): word.text.replacingOccurrences(of: "_", with: " ")
        case .version(let version): version.text
        }
        return "\(name): \(value)"
    }

    /// Whole from 100 on, else with at most two decimals.
    private static func plain(_ number: Double) -> String {
        let rounded = abs(number) >= 100 ? number.rounded() : (number * 100).rounded() / 100
        if rounded == rounded.rounded(), abs(rounded) < 9e15 { return String(Int64(rounded)) }
        return String(rounded)
    }

    /// In world time: the iPhone's own time zone would say where the owner is.
    private static func stamp(_ date: Date, _ between: String) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? calendar.timeZone
        let c = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        func two(_ n: Int?) -> String { (n ?? 0) < 10 ? "0\(n ?? 0)" : "\(n ?? 0)" }
        return "\(c.year ?? 0)-\(two(c.month))-\(two(c.day))\(between)\(two(c.hour)):\(two(c.minute))"
    }

    /// What is counted over all steps and all starts of Jarvis.
    private static func summary(_ record: PhoneTestRecord, _ pulse: PhoneTestBeat?) -> [PhoneTestReading] {
        var readings = [
            PhoneTestReading("starts_of_jarvis", record.launches),
            PhoneTestReading("runner_minutes", record.runnerMinutes),
            PhoneTestReading("runner_losses", record.runnerLosses),
        ]
        if let pulse {
            readings += [
                PhoneTestReading("behind_s", pulse.behindSeconds),
                PhoneTestReading("gaps", pulse.gaps),
                PhoneTestReading("longest_gap_s", pulse.longestGapSeconds),
                PhoneTestReading("highest_60", pulse.highest60),
            ]
        }
        return readings
    }

    // MARK: - For the reader

    private struct Head: Encodable {
        var jarvis_phone_test = PhoneTestRecord.currentVersion
        var started: String
        var finished: Bool
        var quick: Bool
        var ticked: [String]
        var totals: Values
    }

    private struct Line: Encodable {
        var step: String
        var state: String
        var seconds: Double?
        var problem: String?
        var ending: PhoneTestEnding?
        var values: Values
    }

    private struct End: Encodable {
        /// How many step lines there were: a report that was cut off when it was sent shows.
        var end: Int
    }

    private struct Values: Encodable {
        var readings: [PhoneTestReading]

        private struct Name: CodingKey {
            var stringValue: String
            var intValue: Int? { nil }
            init(stringValue: String) { self.stringValue = stringValue }
            init?(intValue: Int) { nil }
        }

        func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Name.self)
            for reading in readings { try container.encode(reading.value, forKey: Name(stringValue: reading.name.text)) }
        }
    }

    /// No value holds a space or a quotation mark, so the reader can mend what a mail program does
    /// to long lines.
    private static func machineLines(_ record: PhoneTestRecord, _ pulse: PhoneTestBeat?) -> [String] {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        func line(_ value: some Encodable) -> String {
            // Nothing here can fail to encode: numbers are finite (`PhoneTestReading`).
            (try? encoder.encode(value)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        }
        var lines = [line(Head(
            started: stamp(record.startedAt, "T") + "Z", finished: record.finishedAt != nil, quick: record.quick, ticked: record.ticked,
            totals: Values(readings: summary(record, pulse))
        ))]
        for step in record.steps {
            lines.append(line(Line(
                step: step.id.rawValue, state: step.state.rawValue, seconds: step.seconds, problem: step.problem?.rawValue,
                ending: step.ending, values: Values(readings: step.readings)
            )))
        }
        lines.append(line(End(end: record.steps.count)))
        return lines
    }
}
