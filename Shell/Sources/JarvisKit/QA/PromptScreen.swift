import Foundation
import JarvisCore

/// The screen as a model reads it: the element lines of the data block in a prompt's user
/// part (`[17] Button "Sign in"`, `[4] TextField "Email" value="a@b.c" (focused)`), plus the
/// header and the step history. Used by `ScriptedModel` to answer the way a model would (by
/// reading the rendered screen, never by peeking at the tree), and by QA artifacts.
///
/// A conversation shows a whole screen once and then only what is new on it: read from a
/// request (`init(request:)`), the elements are those of the last whole screen with every
/// change since applied.
public struct PromptScreen: Sendable, Equatable {
    /// One `[N] Role "label" …` line.
    public struct Element: Sendable, Equatable {
        public var index: UInt32
        public var role: String
        public var label: String
        public var value: String?
        public var placeholder: String?
        /// A switch's state as the core renders it (`(on)` / `(off)`); `nil` for anything
        /// that is not a switch. The raw `0`/`1` of the tree is not in the prompt any more.
        public var isOn: Bool?
        /// Other flags (`focused`, `selected`, `disabled`, `back` for the navigation bar's back
        /// button), without the switch state.
        public var flags: [String]
        /// What the core says covers the element, when the line ends in its cover marker: a tap
        /// would be refused, so the model must scroll first. The role the core names
        /// (`the tab bar`, `the toolbar`, `the navigation bar`, `the keyboard`), or `""` for
        /// `(covered)`; `nil` when the line has no marker. Fixed core text, never screen text.
        public var coveredBy: String?

        public init(index: UInt32, role: String, label: String, value: String? = nil, placeholder: String? = nil, isOn: Bool? = nil, flags: [String] = [], coveredBy: String? = nil) {
            self.index = index
            self.role = role
            self.label = label
            self.value = value
            self.placeholder = placeholder
            self.isOn = isOn
            self.flags = flags
            self.coveredBy = coveredBy
        }

        /// Whether the line carries the cover marker (`(under the tab bar: scroll)`,
        /// `(under the keyboard)`, `(covered)`).
        public var isCovered: Bool { coveredBy != nil }

        /// What a run view shows next to the label: `On` / `Off` for a switch, else the value.
        public var displayValue: String? {
            if let isOn { return isOn ? "On" : "Off" }
            return value
        }

        /// The line as the core renders it (for diagnostics).
        public var line: String {
            var s = "[\(index)] \(role)"
            if !label.isEmpty { s += " \"\(label)\"" }
            if let value { s += " value=\"\(value)\"" } else if let placeholder { s += " placeholder=\"\(placeholder)\"" }
            let all = (isOn.map { [$0 ? "on" : "off"] } ?? []) + flags
            if !all.isEmpty { s += " (\(all.joined(separator: ", ")))" }
            if let coveredBy {
                if coveredBy.isEmpty { s += " (covered)" }
                else if coveredBy == "the keyboard" { s += " (under the keyboard)" }
                else { s += " (under \(coveredBy): scroll)" }
            }
            return s
        }
    }

    /// Opening marker of the screen data block (jarvis-safety `SCREEN_BLOCK_START`).
    public static let blockStart = "<<<SCREEN_DATA>>>"
    /// Closing marker (jarvis-safety `SCREEN_BLOCK_END`).
    public static let blockEnd = "<<<END_SCREEN_DATA>>>"

    /// The text between the markers of the last user part, `nil` when it has no screen block.
    public var block: String?
    /// `App: …` header line, without the prefix.
    public var app: String?
    /// `Keyboard: visible` was present.
    public var keyboardVisible: Bool
    /// The element lines, in order.
    public var elements: [Element]
    /// The step lines (`1. tap [3] "Wi-Fi" -> ok`), in order.
    public var history: [String]
    /// `Note: …` lines.
    public var notes: [String]
    /// The cue lines the core adds under the header and at the end of the list.
    public var cues: Cues

    /// What the screen says about the part of it that is not shown.
    public struct Cues: Sendable, Equatable {
        /// `… more above; scroll up`.
        public var moreAbove = false
        /// `… more below; scroll down` or `… N more elements below; scroll down`.
        public var moreBelow = false
        /// `Page 1 of 2 …`.
        public var page: (number: Int, count: Int)?

        public init(moreAbove: Bool = false, moreBelow: Bool = false, page: (number: Int, count: Int)? = nil) {
            self.moreAbove = moreAbove
            self.moreBelow = moreBelow
            self.page = page
        }

        public static func == (a: Cues, b: Cues) -> Bool {
            a.moreAbove == b.moreAbove && a.moreBelow == b.moreBelow && a.page?.number == b.page?.number && a.page?.count == b.page?.count
        }

        /// The cue a block line is, `nil` for any other line.
        static func parse(_ line: String, into cues: inout Cues) -> Bool {
            if line == "… more above; scroll up" {
                cues.moreAbove = true
                return true
            }
            if line == "… more below; scroll down" || (line.hasPrefix("… ") && line.hasSuffix(" more elements below; scroll down")) {
                cues.moreBelow = true
                return true
            }
            if line.hasPrefix("Page ") {
                let parts = line.dropFirst(5).split(separator: " ")
                if parts.count >= 3, parts[1] == "of", let n = Int(parts[0]), let c = Int(parts[2]) {
                    cues.page = (n, c)
                    return true
                }
            }
            return false
        }
    }

    /// The screen the model has in front of it: everything the request's conversation said.
    public init(request: ModelRequest) {
        self.init(conversation: request.userParts)
    }

    /// Parses one user part that shows a whole screen.
    public init(prompt: String) {
        self.init(conversation: [prompt])
    }

    /// Reads the user parts of a conversation (`ModelRequest.userParts`).
    public init(conversation: [String]) {
        block = nil
        app = nil
        keyboardVisible = false
        elements = []
        history = []
        notes = []
        cues = Cues()
        for text in conversation { read(text) }
    }

    private mutating func read(_ text: String) {
        block = nil
        var head = text
        if let start = text.range(of: Self.blockStart) {
            head = String(text[..<start.lowerBound])
            if let end = text.range(of: Self.blockEnd, range: start.upperBound..<text.endIndex) {
                block = String(text[start.upperBound..<end.lowerBound]).trimmingCharacters(in: .newlines)
            }
        }
        readSteps(head)
        // Where the next new row goes.
        var at = elements.count
        for line in (block ?? "").split(separator: "\n", omittingEmptySubsequences: true) {
            readLine(String(line), &at)
        }
    }

    /// The steps and notes, which stand before the block: under `Steps so far:` where a prompt
    /// starts with the task, by themselves in a later part of a conversation.
    private mutating func readSteps(_ head: String) {
        notes = []
        var inSteps = !head.hasPrefix("Task: ")
        if !inSteps { history = [] }
        for line in head.split(separator: "\n", omittingEmptySubsequences: true) {
            let text = String(line)
            if text == "Steps so far:" {
                inSteps = true
                continue
            }
            if text.hasPrefix("Note: ") {
                notes.append(String(text.dropFirst(6)))
                inSteps = false
                continue
            }
            if inSteps {
                if let first = text.first, first.isNumber, text.contains(". ") {
                    history.append(text)
                } else {
                    inSteps = false
                }
            }
        }
    }

    /// One line of a block. `at`: where the next element line without a word before it goes.
    private mutating func readLine(_ text: String, _ at: inout Int) {
        if text.hasPrefix("App: ") {
            // A whole screen.
            app = String(text.dropFirst(5))
            keyboardVisible = false
            elements = []
            cues = Cues()
            at = 0
        } else if text.hasPrefix("Keyboard: ") {
            keyboardVisible = text.hasPrefix("Keyboard: visible")
        } else if text == "the top of the list" {
            cues.moreAbove = false
        } else if text == "the end of the list" {
            cues.moreBelow = false
        } else if Cues.parse(text, into: &cues) {
            return
        } else if text == "new at the top:" {
            at = 0
        } else if text.hasPrefix("new after ") {
            let above = Self.numbers(text.dropFirst("new after ".count).dropLast()).first?.lowerBound
            at = elements.firstIndex { $0.index == above }.map { $0 + 1 } ?? elements.count
        } else if text.hasPrefix("gone: ") {
            let gone = Self.numbers(text.dropFirst("gone: ".count))
            elements.removeAll { e in gone.contains { $0.contains(e.index) } }
        } else if text.hasPrefix("now "), let changed = Self.parseElement(String(text.dropFirst(4))) {
            if let i = elements.firstIndex(where: { $0.index == changed.index }) { elements[i] = changed }
        } else if let element = Self.parseElement(text) {
            elements.insert(element, at: min(at, elements.count))
            at += 1
        }
    }

    /// `[7]-[9] [12]` as 7...9 and 12...12.
    static func numbers(_ text: Substring) -> [ClosedRange<UInt32>] {
        text.split(separator: " ").compactMap { part in
            let ends = part.split(separator: "-").compactMap { UInt32($0.dropFirst().dropLast()) }
            guard let first = ends.first, let last = ends.last, first <= last else { return nil }
            return first...last
        }
    }

    /// The whole screen as the model knows it: the app and every element line.
    public var listing: String {
        (["App: \(app ?? "?")"] + elements.map(\.line)).joined(separator: "\n")
    }

    /// The result part (after ` -> `) of the last history line, including what changed
    /// (`ok; changed: Button "Cart (0)" -> "Cart (1)"`).
    public var lastResult: String? {
        history.last.flatMap(Self.result(ofHistoryLine:))
    }

    /// What the last step's tool said: its answer, or with `ok` false its error or why the core
    /// refused the call. The prompt holds it as quoted data (`ok; data from clock_now: "…"`).
    public var lastToolResult: (ok: Bool, text: String) {
        let result = lastResult ?? "no tool was called"
        let ok = StepOutcome(result: result) == .ok
        guard let source = result.range(of: "; data from "),
              let open = result.range(of: ": \"", range: source.upperBound..<result.endIndex),
              result.hasSuffix("\""), open.upperBound < result.endIndex else { return (ok, result) }
        return (ok, String(result[open.upperBound...].dropLast()))
    }

    /// The step number of the last step line (`7. tap …` is 7), 0 without history. A prompt
    /// that starts afresh shows only the most recent steps, so the line count can shrink; the
    /// number does not. Falls back to the line count for lines without a number.
    public var historyNumber: Int {
        guard let line = history.last else { return 0 }
        let digits = line.prefix { $0.isNumber }
        return Int(digits) ?? history.count
    }

    /// The steps a learned routine did before the model was asked, the oldest first and without
    /// their numbers: `tap [3] "Wi-Fi"`. The core marks them "(saved)".
    public var savedSteps: [String] {
        history.compactMap { line in
            guard let mark = line.range(of: " (saved) -> "),
                  Self.result(ofHistoryLine: line).map(StepOutcome.init(result:)) == .ok else { return nil }
            return String(line[..<mark.lowerBound].drop { $0.isNumber || $0 == "." || $0 == " " })
        }
    }

    /// The outcome of the last history line.
    public var lastOutcome: StepOutcome? {
        lastResult.map(StepOutcome.init(result:))
    }

    /// The result of a history line: what follows the first ` -> ` that is followed by a
    /// result the core can write. The change suffix itself holds arrows (`"Cart (0)" ->
    /// "Cart (1)"`, `Switch "Wi-Fi" off -> on`), so the last arrow is not the separator.
    static func result(ofHistoryLine line: String) -> String? {
        var from = line.startIndex
        while let arrow = line.range(of: " -> ", range: from..<line.endIndex) {
            let rest = String(line[arrow.upperBound...])
            if StepOutcome(result: rest) != .unknown { return rest }
            from = arrow.upperBound
        }
        // Another shape of result (`screenshot taken`): after the first arrow.
        return line.range(of: " -> ").map { String(line[$0.upperBound...]) }
    }

    /// Parses `[N] Role "label" value="v" (flags)`; `nil` for any other line.
    static func parseElement(_ line: String) -> Element? {
        var s = Substring(line)
        guard s.first == "[", let close = s.firstIndex(of: "]"),
              let index = UInt32(s[s.index(after: s.startIndex)..<close]) else { return nil }
        s = s[s.index(after: close)...]
        guard s.first == " " else { return nil }
        s = s.dropFirst()
        let roleEnd = s.firstIndex(of: " ") ?? s.endIndex
        let role = String(s[..<roleEnd])
        guard !role.isEmpty else { return nil }
        s = s[roleEnd...]
        var element = Element(index: index, role: role, label: "")
        if s.hasPrefix(" \"") {
            s = s.dropFirst(2)
            guard let (label, rest) = readQuoted(s) else { return element }
            element.label = label
            s = rest
        }
        for key in ["value", "placeholder"] where s.hasPrefix(" \(key)=\"") {
            s = s.dropFirst(key.count + 3)
            guard let (text, rest) = readQuoted(s) else { return element }
            if key == "value" { element.value = text } else { element.placeholder = text }
            s = rest
        }
        // The cover marker is the line's last part, after the flags.
        if s.hasSuffix(" (covered)") {
            element.coveredBy = ""
            s = s.dropLast(" (covered)".count)
        } else if s.hasSuffix(")"), let open = s.range(of: " (under ", options: .backwards) {
            var name = s[open.upperBound...].dropLast()
            if name.hasSuffix(": scroll") { name = name.dropLast(": scroll".count) }
            element.coveredBy = String(name)
            s = s[..<open.lowerBound]
        }
        if s.hasPrefix(" ("), s.hasSuffix(")") {
            for flag in s.dropFirst(2).dropLast().split(separator: ",").map({ $0.trimmingCharacters(in: .whitespaces) }) {
                switch flag {
                case "on": element.isOn = true
                case "off": element.isOn = false
                default: element.flags.append(flag)
                }
            }
        }
        return element
    }

    /// Reads up to the closing unescaped quote; returns the unescaped text and the rest.
    private static func readQuoted(_ s: Substring) -> (String, Substring)? {
        var out = ""
        var i = s.startIndex
        while i < s.endIndex {
            let c = s[i]
            if c == "\\" {
                let next = s.index(after: i)
                guard next < s.endIndex else { return nil }
                switch s[next] {
                case "n": out.append("\n")
                case "r": out.append("\r")
                case "t": out.append("\t")
                default: out.append(s[next])
                }
                i = s.index(after: next)
                continue
            }
            if c == "\"" {
                return (out, s[s.index(after: i)...])
            }
            out.append(c)
            i = s.index(after: i)
        }
        return nil
    }
}


/// How a step ended, read from the start of its result. What follows
/// `ok;` (the change summary) is never looked at: it quotes screen text.
public enum StepOutcome: Sendable, Equatable {
    /// `ok` / `ok; changed: …` / `ok; now in …` / `ok; screen unchanged`, or a tool's `ok: …`.
    case ok
    /// `done, but the phone locked before the result could be checked`.
    case ranUnchecked
    /// `failed: …`.
    case failed
    /// `not done: …` (declined, repeated, lock came first).
    case notDone
    /// `interrupted: …`.
    case interrupted
    /// `not answered: …`.
    case notAnswered
    /// `owner answered: …`: the core handed the step to the owner (a question, or text it
    /// never types itself such as a password) and the owner replied. The step is over.
    case ownerAnswered
    /// Anything else (`screenshot taken`, `not available: …`, text of another shape).
    case unknown

    public init(result: String) {
        let r = result.trimmingCharacters(in: .whitespaces).lowercased()
        func starts(_ p: String) -> Bool { r.hasPrefix(p) }
        if r == "ok" || starts("ok;") || starts("ok:") { self = .ok }
        else if starts("done, but") { self = .ranUnchecked }
        else if starts("failed") { self = .failed }
        else if starts("not done") { self = .notDone }
        else if starts("interrupted") { self = .interrupted }
        else if starts("not answered") { self = .notAnswered }
        else if starts("owner answered") { self = .ownerAnswered }
        else { self = .unknown }
    }
}
