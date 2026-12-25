import Foundation
import JarvisCore

/// The arguments of a native tool's call, read strictly: what is there must be what the tool
/// takes, and a value that is not is refused with the reason, never replaced by a default.
struct NativeArguments {
    private let given: ToolArguments
    private let time: PhoneClock

    init(_ given: ToolArguments, time: PhoneClock) {
        self.given = given
        self.time = time
    }

    /// Longest title, name or place; a calendar shows no more either.
    static let maxText = 200
    static let maxNotes = 2_000

    /// The argument as one line of text without spaces around it; `nil` when it is left out
    /// or empty.
    func text(_ name: String, max: Int = maxText) throws(ToolError) -> String? {
        guard let text = try string(name) else { return nil }
        let line = text.split(whereSeparator: \.isNewline).joined(separator: " ").trimmingCharacters(in: .whitespaces)
        guard line.unicodeScalars.count <= max else { throw .invalidArguments("\(name) is longer than \(max) characters") }
        return line.isEmpty ? nil : line
    }

    /// `text`, or a refusal when there is none.
    func required(_ name: String) throws(ToolError) -> String {
        guard let text = try text(name) else { throw .invalidArguments("\(name) is empty") }
        return text
    }

    /// Text that keeps its line breaks.
    func notes(_ name: String) throws(ToolError) -> String? {
        guard let text = try string(name)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
        guard text.unicodeScalars.count <= Self.maxNotes else { throw .invalidArguments("\(name) is longer than \(Self.maxNotes) characters") }
        return text
    }

    func day(_ name: String) throws(ToolError) -> LocalDay? {
        guard let text = try text(name) else { return nil }
        return try time.day(text)
    }

    func moment(_ name: String) throws(ToolError) -> LocalMoment? {
        guard let text = try text(name) else { return nil }
        return try time.moment(text)
    }

    /// Off when left out.
    func flag(_ name: String) throws(ToolError) -> Bool {
        switch given[name] {
        case nil, .null: return false
        case .bool(let on): return on
        default: throw .invalidArguments("\(name) must be true or false")
        }
    }

    func choice<Value: RawRepresentable & CaseIterable>(_ name: String, _: Value.Type) throws(ToolError) -> Value? where Value.RawValue == String {
        guard let text = try text(name) else { return nil }
        guard let value = Value(rawValue: text.lowercased()) else {
            throw .invalidArguments("\(name) must be one of: \(Value.allCases.map(\.rawValue).joined(separator: ", "))")
        }
        return value
    }

    private func string(_ name: String) throws(ToolError) -> String? {
        switch given[name] {
        case nil, .null: return nil
        case .string(let text): return text
        default: throw .invalidArguments("\(name) must be text")
        }
    }
}

/// The one of the owner's lists or calendars that is called `given`, or a refusal that says
/// which there are.
func oneOf(_ names: [String], called given: String, _ what: String) throws(ToolError) -> String {
    let exact = names.filter { $0 == given }
    let meant = exact.isEmpty ? names.filter { PlainText.key($0) == PlainText.key(given) } : exact
    guard let name = meant.first else {
        let all = names.isEmpty ? "none" : ResultList.fitting(names.map { "“\(PlainText.line($0, max: 60))”" }).text
        throw .invalidArguments("there is no \(what) “\(PlainText.line(given, max: 60))”; the \(what)s are \(all)")
    }
    // In different accounts, say: whoever takes one of them guesses.
    guard meant.count == 1 else {
        throw .invalidArguments("\(meant.count) \(what)s are called “\(PlainText.line(name, max: 60))”, and Jarvis cannot tell them apart")
    }
    return name
}

/// Entries of a result, as many as fit: a result says how many there are and how many it
/// lists, so a list that was cut never reads as the whole.
enum ResultList {
    static let maxEntries = 10
    /// The core keeps 900 characters of a result; the heading and a closing remark need the
    /// rest.
    static let maxCharacters = 700

    /// The first entries that fit, joined with `; ` (at least one).
    static func fitting(_ entries: [String]) -> (text: String, count: Int) {
        var kept: [String] = []
        var length = 0
        for entry in entries.prefix(maxEntries) {
            length += entry.unicodeScalars.count + 2
            if !kept.isEmpty, length > maxCharacters { break }
            kept.append(entry)
        }
        return (kept.joined(separator: "; "), kept.count)
    }

    /// `3 events on Fri 2026-12-25: …`; with `, the first 7` when not all are listed.
    static func sentence(_ count: Int, _ one: String, _ many: String, _ about: String, entries: [String]) -> String {
        let (text, listed) = fitting(entries)
        let what = count == 1 ? "1 \(one)" : "\(count) \(many)"
        let cut = listed < count ? ", the first \(listed)" : ""
        return "\(what)\(about)\(cut): \(text)."
    }
}
