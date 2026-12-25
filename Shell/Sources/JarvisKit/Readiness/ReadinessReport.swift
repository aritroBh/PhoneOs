import Foundation

/// One check with what it found last.
public struct ReadinessRow: Sendable, Equatable, Identifiable {
    public let id: ReadinessCheckID
    public let title: SetupText
    public let noun: SetupText
    public let purpose: SetupText
    public let needs: ReadinessNeeds
    public var state: ReadinessState
    /// The check has been looked at (before that nothing is said to be missing).
    public var looked: Bool

    public init(id: ReadinessCheckID, title: SetupText, noun: SetupText, purpose: SetupText, needs: ReadinessNeeds,
                state: ReadinessState, looked: Bool = true) {
        self.id = id
        self.title = title
        self.noun = noun
        self.purpose = purpose
        self.needs = needs
        self.state = state
        self.looked = looked
    }

    init(_ check: any ReadinessCheck) {
        self.init(id: check.id, title: check.title, noun: check.noun, purpose: check.purpose, needs: check.needs,
                  state: .notLookedYet, looked: false)
    }

    /// Whether `use` does not start while this is not ready.
    public func isRequired(for use: ReadinessUse) -> Bool {
        !needs.required.isDisjoint(with: use.includes)
    }

    /// Whether `use` works worse while this is not ready.
    public func isHelpful(for use: ReadinessUse) -> Bool {
        !needs.helpful.isDisjoint(with: use.includes)
    }

    /// What VoiceOver reads for the line.
    public var spoken: SetupText { "\(title). \(state.word). \(state.sentence) \(purpose)" }
}

/// Where a line stands on the Setup page.
public enum ReadinessGroup: Int, Sendable, CaseIterable, Identifiable {
    /// No task starts without these.
    case task
    /// Tasks run without these, and run better with them.
    case better
    /// Only for something the owner may switch on.
    case onlyWhenUsed

    public var id: Int { rawValue }

    public var title: SetupText {
        switch self {
        case .task: "Needed for every task"
        case .better: "Makes tasks better"
        case .onlyWhenUsed: "Only when you use it"
        }
    }
}

/// Why something does not start: what is missing in one sentence, and the button that fixes it.
public struct ReadinessBlock: Error, Sendable, Equatable {
    public let use: ReadinessUse
    /// What is missing, in the order it is fixed; never empty.
    public let missing: [ReadinessRow]

    init?(use: ReadinessUse, missing: [ReadinessRow]) {
        guard !missing.isEmpty else { return nil }
        self.use = use
        self.missing = missing
    }

    /// It may be gone in a minute without anybody doing something: the runner is there and did
    /// not answer in time, because it still works on a command that was given up.
    public var mayPass: Bool {
        missing.allSatisfy { $0.id == .runner && [RunnerCheck.state(.silent), RunnerCheck.state(.stuck)].contains($0.state) }
    }

    /// One sentence. With one thing missing it is that check's own; with more it names them.
    public var sentence: SetupText {
        if missing.count == 1 { return missing[0].state.sentence }
        let count: SetupText = switch missing.count {
        case 2: "Two"
        case 3: "Three"
        default: "\(missing.count)"
        }
        return "\(count) things are missing: \(SetupText.list(missing.map(\.noun)))."
    }

    /// The button. With one thing missing that has an action it is that action; otherwise the
    /// Setup page, where every line has its own.
    public var action: SetupAction {
        if missing.count == 1, let action = missing[0].state.action { return action }
        return SetupAction("Open Setup", .page(.setup))
    }

    /// The check `action` belongs to; `nil` when it only opens the Setup page.
    public var actionOwner: ReadinessCheckID? {
        missing.count == 1 && missing[0].state.action != nil ? missing[0].id : nil
    }
}

/// What every check found last, and what follows from it.
public struct ReadinessReport: Sendable, Equatable {
    /// In the order they are fixed and shown.
    public var rows: [ReadinessRow]

    public init(rows: [ReadinessRow]) {
        self.rows = rows
    }

    public subscript(id: ReadinessCheckID) -> ReadinessRow? {
        rows.first { $0.id == id }
    }

    /// The checks `use` does not start without.
    public func required(for use: ReadinessUse) -> [ReadinessRow] {
        rows.filter { $0.isRequired(for: use) }
    }

    /// Those of them that are not ready. What is under way, cannot be used or gave no answer is
    /// not ready either.
    public func missing(for use: ReadinessUse) -> [ReadinessRow] {
        required(for: use).filter { !$0.state.isReady }
    }

    /// Why `use` does not start now; `nil` when nothing is missing.
    public func block(for use: ReadinessUse) -> ReadinessBlock? {
        ReadinessBlock(use: use, missing: missing(for: use))
    }

    /// The same for a notice that stands on a screen by itself: nothing is said to be missing
    /// before every check it names was looked at once.
    public func knownBlock(for use: ReadinessUse) -> ReadinessBlock? {
        required(for: use).allSatisfy(\.looked) ? block(for: use) : nil
    }

    public func group(of row: ReadinessRow) -> ReadinessGroup {
        if row.isRequired(for: .task) { return .task }
        return row.isHelpful(for: .task) ? .better : .onlyWhenUsed
    }

    public func rows(in group: ReadinessGroup) -> [ReadinessRow] {
        rows.filter { self.group(of: $0) == group }
    }
}
