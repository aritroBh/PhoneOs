import Foundation
import JarvisCore

/// What stays of a run besides its answer: what Jarvis did, step by step, what it asked and what the
/// owner said. In plain words, for the page of a past task.
///
/// What Jarvis typed and what the owner answered in words are there as a length only: either can be
/// a message, an address or a code. Controls are there by name ("Tap “Wi-Fi”"), so these lines say
/// something of what was on the screen. They stay on the phone, for the last runs only
/// (`RunLogStore`), and no picture is kept. Beside a step stands what the replies took that led to
/// it, in numbers, when the model on this phone gave them.
public struct RunLog: Sendable, Equatable {
    public struct Line: Codable, Sendable, Equatable {
        public enum Kind: String, Codable, Sendable { case step, question }

        public var kind: Kind
        public var text: String
        /// How it went when there is more to say than "done": "Did not work", "Approved by you".
        public var note: String?
        /// It did not work.
        public var failed: Bool
        /// What the model's replies took that led to it.
        public var cost: ModelCost?

        public init(kind: Kind, text: String, note: String? = nil, failed: Bool = false, cost: ModelCost? = nil) {
            self.kind = kind
            self.text = text
            self.note = note
            self.failed = failed
            self.cost = cost
        }
    }

    private enum Entry: Sendable, Equatable {
        /// By its place in `LiveRun.steps`, which has its words.
        case step(Int)
        /// Worded at the end, when the apps' names are asked for.
        case approval(ConfirmRequest, answer: String?)
        case question(String, answer: String?)
        /// A reply came, and took this. It belongs to what follows.
        case cost(ModelCost)
    }

    private var entries: [Entry] = []
    private var steps = 0
    /// The wait for an answer failed. The driver goes on as after a No; nobody said it.
    private var hasNoAnswer = false

    public init() {}

    /// Takes in one event. `steps`: how many the run view lists after it (`LiveRun.steps`).
    public mutating func apply(_ event: RunEvent, steps listed: Int) {
        if case .cost(let cost) = event { entries.append(.cost(cost)) }
        guard case .update(let update) = event else { return }
        switch update {
        case .confirmationPending(let request):
            // Asked again after the phone was locked: one question.
            if case .approval(request, answer: nil)? = entries.last { break }
            entries.append(.approval(request, answer: nil))
        case .questionPending(let text):
            if case .question(text, answer: nil)? = entries.last { break }
            entries.append(.question(text, answer: nil))
        case .ioFailed(.confirm, _, _), .ioFailed(.answer, _, _):
            hasNoAnswer = true
        case .effectCompleted(.confirm, event: .userDecision(let approved, let byPhone)):
            answered((approved ? "Approved" : "Declined") + (byPhone ? " by you" : " on a paired device"))
        case .effectCompleted(.askUser, event: .userAnswer(let text)):
            answered("You answered, \(Self.length(of: text))")
        default:
            break
        }
        while steps < listed {
            entries.append(.step(steps))
            steps += 1
        }
    }

    private mutating func answered(_ words: String) {
        defer { hasNoAnswer = false }
        guard !hasNoAnswer else { return }
        switch entries.last {
        case .approval(let request, _)?: entries[entries.count - 1] = .approval(request, answer: words)
        case .question(let text, _)?: entries[entries.count - 1] = .question(text, answer: words)
        case .step?, .cost?, nil: break
        }
    }

    /// The lines, first to last. `steps`: the run's own, as its view shows them
    /// (`LiveRun.shownSteps`).
    public func lines(steps: [LiveRun.Step], appName: (String) -> String = { $0 }) -> [Line] {
        var lines: [Line] = []
        // Of the replies since the last line.
        var cost: ModelCost?
        func add(_ line: Line) {
            var line = line
            (line.cost, cost) = (cost, nil)
            lines.append(line)
        }
        for entry in entries {
            switch entry {
            case .cost(let more):
                cost = cost.map { $0 + more } ?? more
            case .step(let index):
                guard steps.indices.contains(index) else { continue }
                let step = steps[index]
                // Why it did not work is the core's sentence, and can quote the screen.
                if case .failed = step.state {
                    add(Line(kind: .step, text: step.label, note: "Did not work", failed: true))
                } else {
                    add(Line(kind: .step, text: step.label))
                }
            case .approval(let request, let answer):
                let wording = ConfirmationWording(request, appName: appName(request.app))
                add(Line(kind: .question, text: wording.inOneLine, note: answer ?? Self.noAnswer))
            case .question(let text, let answer):
                add(Line(kind: .question, text: text, note: answer ?? Self.noAnswer))
            }
        }
        // The last reply ends the task: no step follows it, and it took its time like any other.
        if cost != nil { add(Line(kind: .step, text: Self.last)) }
        return lines
    }

    private static let last = "Last look at the screen"

    private static let noAnswer = "Not answered"

    /// `lines` of a run of `task` (the words as the owner said them) as they may stand in a file:
    /// a question or a control's name can have a code in it, or say again what is private in the
    /// words (`keptTask`).
    static func safeToKeep(_ lines: [Line], of task: String) -> [Line] {
        guard let texts = try? keptTask(words: task, answers: lines.map(\.text)).answers, texts.count == lines.count else { return [] }
        return zip(lines, texts).map { line, text in
            var line = line
            line.text = text == OwnerText.hiddenText ? "A step with something private in it" : OwnerText.masked(text)
            return line
        }
    }

    /// "12 characters": all that is said of a text.
    static func length(of text: String) -> String { text.count == 1 ? "1 character" : "\(text.count) characters" }
}

/// What Jarvis did in the last runs, newest first, in one protected file. Follows the store rules
/// (`StoredFileRead`).
///
/// An entry goes with the task it belongs to: whoever deletes a past task calls `remove`, and one
/// whose task has left the history by itself goes with the next `save`.
public struct RunLogStore: Sendable {
    /// Runs kept: some weeks of ordinary use. Most have fewer than ten lines, so the file is small.
    public static let capacity = 50
    /// Lines kept of one run, the last ones. A task may take 500 steps; nobody reads them all, and
    /// the end is what the owner looks for.
    public static let maxLines = 200

    private struct Entry: Codable {
        var id: String
        var lines: [RunLog.Line]
    }

    private let fileURL: URL
    private let files: any FileLayer

    public init(paths: JarvisPaths) { self.init(paths: paths, files: DiskFiles()) }

    init(paths: JarvisPaths, files: any FileLayer) {
        fileURL = paths.runLog
        self.files = files
    }

    private func read() -> StoredFileRead<[Entry]> {
        StoredFile.read(fileURL, files: files) { try JSONDecoder().decode([Entry].self, from: $0) }
    }

    /// The lines of the task with this id (`TaskRecord.id`); `nil` when they are not kept (any more).
    public func lines(for id: String) -> [RunLog.Line]? {
        read().value(or: []).first { $0.id == id }?.lines
    }

    /// Keeps the lines of a run that ended. Of a run without any there is nothing to keep.
    /// `history`: the ids of all past tasks.
    public func save(_ lines: [RunLog.Line], for id: String, history: Set<String>) throws {
        try change { entries in
            let before = entries.count
            entries.removeAll { $0.id == id || !history.contains($0.id) }
            guard !lines.isEmpty else { return entries.count != before }
            entries.insert(Entry(id: id, lines: Array(lines.suffix(Self.maxLines))), at: 0)
            entries = Array(entries.prefix(Self.capacity))
            return true
        }
    }

    /// The past tasks with these ids were deleted.
    public func remove(_ ids: Set<String>) throws {
        try change { entries in
            let before = entries.count
            entries.removeAll { ids.contains($0.id) }
            return entries.count != before
        }
    }

    /// All past tasks were deleted.
    public func removeAll() throws { try StoredFile.removeWithCopies(fileURL, files: files) }

    /// Reads, changes and writes as one. `body` returns whether there is something to write.
    private func change(_ body: (inout [Entry]) -> Bool) throws {
        try StoredFile.exclusively(fileURL) {
            let current = read()
            try StoredFile.requireWritable(current, fileURL)
            var entries = current.value(or: [])
            guard body(&entries) else { return }
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            try StoredFile.write(try encoder.encode(entries), to: fileURL, files: files)
        }
    }
}
