import Foundation
import JarvisCore
import Synchronization

/// Why a `WorkflowLibrary` call failed.
public enum WorkflowLibraryError: Error, Equatable, Sendable, CustomStringConvertible {
    /// The core refused the workflow or the lookup (`JarvisError.InvalidWorkflow`); the
    /// message is the core's, verbatim. Show it next to `field`.
    case invalidWorkflow(String)
    /// Another core error, verbatim.
    case core(String)
    /// Reading or writing the file failed, or writing is blocked because an unreadable file
    /// could not be set aside.
    case io(String)
    /// It came from a backup file, and the owner has not looked at its words yet (`adopt`).
    case notLookedAt

    public init(core error: any Error) {
        let message = CoreErrorMessage(error)
        self = message.isInvalidWorkflow ? .invalidWorkflow(message.message) : .core(message.message)
    }

    public var description: String {
        switch self {
        case .invalidWorkflow(let m), .core(let m): m
        case .io(let m): "workflows file: \(m)"
        case .notLookedAt: "its words are from a file and were not looked at"
        }
    }

    public var field: WorkflowField {
        guard case .invalidWorkflow(let message) = self else { return .general }
        return WorkflowField(coreMessage: message)
    }
}

/// What Ask does with a request, decided by the core's `resolveUtterance` (one rule for
/// workflow phrases and skill triggers).
public enum AskRoute: Sendable, Equatable {
    /// Nothing matched: run the words as a plain task.
    case plain
    /// A workflow's phrase matched exactly and nothing competes: run it.
    case runWorkflow(Workflow)
    /// One exact, unambiguous skill match with everything filled.
    case runSkill(SkillCandidate, SkillContext)
    /// One exact skill match that lacks required values: ask for them, then run.
    case askArguments(SkillCandidate)
    /// The core wants the owner to choose: offer these plus "just do what I said".
    case choose(workflows: [Workflow], skills: [SkillCandidate])
}

/// The owner's workflows in one JSON file, backed by the core's `JarvisWorkflows`. Same
/// rules as `SkillLibrary`: atomic writes with file protection, damaged entries kept and
/// written back, a file refused as a whole set aside (never deleted) or, if that fails,
/// saving blocked. Skill checks (warnings, runs, Ask) use the live `JarvisSkills` of
/// `skills`. Lock order: this library's lock, then the skill library's.
public final class WorkflowLibrary: Sendable {
    public let fileURL: URL
    public let skills: SkillLibrary
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    private struct State {
        var store: JarvisWorkflows
        /// What loading reported (see `SkillLibrary`).
        var issues: [String]
        var writeBlocked: String?
        /// The store's list, once asked for (see `SkillLibrary`).
        var list: [Workflow]?
    }

    private let state: Mutex<State>

    /// Loads `fileURL` (missing means empty). Never throws: problems become `loadIssues`.
    public convenience init(fileURL: URL, skills: SkillLibrary, now: @escaping @Sendable () -> Date = Date.init) {
        self.init(fileURL: fileURL, skills: skills, files: DiskFiles(), now: now)
    }

    init(fileURL: URL, skills: SkillLibrary, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        self.fileURL = fileURL
        self.skills = skills
        self.files = files
        self.now = now
        self.state = Mutex(Self.load(fileURL: fileURL, files: files, now: now))
    }

    private static func load(fileURL: URL, files: any FileLayer, now: () -> Date) -> State {
        struct NotText: Error, CustomStringConvertible { var description: String }
        let empty = { () -> JarvisWorkflows in
            // The core accepts the empty snapshot by contract ("empty for a new store").
            // swiftlint:disable:next force_try
            try! JarvisWorkflows(json: "")
        }
        // The core's own words for a file it refuses.
        var refusal = ""
        let read = StoredFile.read(fileURL, files: files, now: now) { data -> JarvisWorkflows in
            do {
                guard let text = String(data: data, encoding: .utf8) else { throw NotText(description: "it is not UTF-8 text") }
                // Empty text means "a new store" to the core; a file is never saved empty.
                if text.allSatisfy(\.isWhitespace) { throw NotText(description: "it is empty") }
                return try JarvisWorkflows(json: text)
            } catch {
                refusal = CoreErrorMessage(error).message
                throw error
            }
        }
        switch read {
        case .loaded(let store):
            return State(store: store, issues: (try? store.loadIssues()) ?? [], writeBlocked: nil)
        case .missing:
            return State(store: empty(), issues: [], writeBlocked: nil)
        case .unreadable(let reason):
            let why = "cannot read \(fileURL.lastPathComponent): \(reason)"
            return State(store: empty(), issues: ["The workflows file could not be read (\(why)). Saving is off so it is not overwritten."],
                         writeBlocked: why)
        case .damaged(_, let setAside?):
            return State(store: empty(), issues: [
                "The workflows file could not be loaded (\(refusal)). It was kept as \(setAside.lastPathComponent); nothing was deleted.",
            ], writeBlocked: nil)
        case .damaged(_, nil):
            return State(store: empty(), issues: [
                "The workflows file could not be loaded (\(refusal)) and could not be set aside. Saving is off so it is not overwritten.",
            ], writeBlocked: "the unreadable workflows file could not be set aside")
        }
    }

    /// Reads the file again when saving is blocked because it could not be read at launch
    /// (before the first unlock after a restart, an I/O error) or could not be set aside.
    /// The owner's workflows then appear and saving works, without a relaunch. A library whose
    /// file was loaded is not re-read (nothing in memory is lost); while blocked, nothing
    /// could change in memory. Returns whether the workflows were re-read and saving now works.
    @discardableResult
    public func reloadIfBlocked() -> Bool {
        state.withLock { s in
            guard s.writeBlocked != nil else { return false }
            let fresh = Self.load(fileURL: fileURL, files: files, now: now)
            s = fresh
            return fresh.writeBlocked == nil
        }
    }

    /// Whether saving is blocked (the file could not be read or set aside).
    public var isWriteBlocked: Bool { state.withLock { $0.writeBlocked != nil } }

    // MARK: - Reading

    /// All (valid) workflows, ordered by id.
    public var workflows: [Workflow] {
        state.withLock { s in
            if let list = s.list { return list }
            guard let list = try? s.store.list() else { return [] }
            s.list = list
            return list
        }
    }

    public func workflow(id: String) -> Workflow? {
        state.withLock { (try? $0.store.get(id: id)) ?? nil }
    }

    /// What loading reported, one line each (a file set aside, unknown fields, entries the
    /// core could not load and keeps unchanged).
    public var loadIssues: [String] {
        state.withLock { $0.issues }
    }

    public var hasLoadIssues: Bool { !loadIssues.isEmpty }

    /// Problems that will fail a step when `workflow` runs (missing or disabled skills,
    /// undeclared or missing values), checked against the skills as they are now, and another
    /// workflow that Shortcuts takes for this one.
    public func warnings(for workflow: Workflow) -> [String] { warnings(for: workflow, id: workflow.id) }

    /// `id`: under which `workflow` is saved, `nil` when it is not yet.
    private func warnings(for workflow: Workflow, id: String?) -> [String] {
        let skills = self.skills
        let steps = state.withLock { s in
            (try? skills.withStore { try s.store.warnings(workflow: workflow, skills: $0) }) ?? []
        }
        return steps + [sameWord(as: workflow, id: id)].compactMap { $0 }
    }

    /// Says that another workflow has the word that starts `workflow` from Shortcuts: `find`
    /// takes one of them, always the same. The word is the key, or the name.
    private func sameWord(as workflow: Workflow, id: String?) -> String? {
        guard workflow.enabled, workflow.trigger.startsByItself else { return nil }
        if case .external(let key) = workflow.trigger, let other = forExternal(key: key).first(where: { $0.id != id }) {
            return "\u{201C}\(other.name)\u{201D} uses the word \u{201C}\(key)\u{201D} too, and only one of them starts."
        }
        let name = workflow.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if let other = forExternal(key: name).first(where: { $0.id != id }) {
            return "\u{201C}\(name)\u{201D} is the word of \u{201C}\(other.name)\u{201D} for Shortcuts. "
                + "An automation with this name starts that one."
        }
        guard workflows.contains(where: { $0.id != id && $0.enabled && $0.trigger.startsByItself && $0.isCalled(name) }) else { return nil }
        return "Another workflow is called \u{201C}\(name)\u{201D} too. An automation with this name starts only one of them."
    }

    /// Warnings for a form that is not saved yet, for the workflow that saving it would make.
    public func warnings(for draft: WorkflowDraft) -> [String] {
        let draft = draft.withKnownValues(of: skills.skills)
        return warnings(for: Workflow(id: draft.id ?? "draft", name: draft.name, enabled: draft.enabled, trigger: draft.trigger.core,
                                      steps: draft.coreSteps, onFailure: draft.onFailure, createdMs: 0, updatedMs: 0,
                                      runs: 0, lastRunMs: nil, lastOutcome: nil), id: draft.id)
    }

    /// Enabled workflows whose external trigger has `key`.
    public func forExternal(key: String) -> [Workflow] {
        state.withLock { (try? $0.store.forExternal(key: key)) ?? [] }
    }

    /// Enabled scheduled workflows that fired within the last `windowMinutes` at `time`.
    public func due(at time: LocalTime, windowMinutes: UInt32) -> [Workflow] {
        state.withLock { (try? $0.store.due(weekday: time.weekday, minuteOfDay: time.minuteOfDay, windowMinutes: windowMinutes)) ?? [] }
    }

    /// Minutes from `time` until `workflow` next runs on its schedule (`nil` when it is not
    /// scheduled or is off).
    public static func minutesUntilNextRun(of workflow: Workflow, at time: LocalTime) -> UInt32? {
        guard workflow.enabled, case .schedule(let schedule) = workflow.trigger else { return nil }
        return try? scheduleMinutesUntilNext(schedule: schedule, weekday: time.weekday, minuteOfDay: time.minuteOfDay)
    }

    /// Enabled workflows, for remote control's catalog.
    public var catalog: [CatalogEntry] {
        workflows.filter(\.enabled).map { w in
            CatalogEntry(id: w.id, name: w.name, summary: "\(w.steps.count) \(w.steps.count == 1 ? "step" : "steps")")
        }
    }

    /// What "Run Jarvis workflow" finds for the word that an automation gives it, or that
    /// somebody says to Siri.
    public enum ExternalMatch: Sendable, Equatable {
        case starts(Workflow)
        /// There is a workflow of that name, and it does not start from there: by hand or with its
        /// phrase, as its form says.
        case startsOtherwise(Workflow)
        case unknown
    }

    /// The workflow a Shortcuts automation names: its external key first, then its name
    /// (ignoring case), then its id (no screen shows ids, and one keeps a name its workflow no
    /// longer has). One that is off counts as not there: it must not hide another that is on.
    ///
    /// By name or id only one that is there to start by itself: on a schedule (the app tells the
    /// owner to make an automation for it) or from Shortcuts. A name can be said to Siri by
    /// anybody in the room, at the locked phone too, and any shortcut can hold one, so a workflow
    /// that the owner starts by hand or with a phrase is not started by it.
    public func find(_ key: String) -> ExternalMatch {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .unknown }
        if let byKey = forExternal(key: trimmed).first { return .starts(byKey) }
        let on = workflows.filter(\.enabled)
        let named = on.filter { $0.isCalled(trimmed) }
        let meant = named.isEmpty ? on.filter { $0.id == trimmed } : named
        if let one = meant.first(where: \.trigger.startsByItself) { return .starts(one) }
        return meant.first.map(ExternalMatch.startsOtherwise) ?? .unknown
    }

    public static let unreadableAnswer = "Jarvis cannot read its workflows until the phone has been unlocked once."

    /// Why a Shortcuts automation (or Siri) cannot run a workflow now, before looking it up:
    /// the owner's rules cannot be used (`settingsRefusal`, the gate's words), or the
    /// workflows file could not be read (`workflowsBlocked`, typically before the first unlock
    /// after a restart; "there is no workflow" would be wrong then). `nil` when it may run.
    public static func externalUnavailable(settingsRefusal: String?, workflowsBlocked: Bool) -> String? {
        if let settingsRefusal { return settingsRefusal }
        return workflowsBlocked ? unreadableAnswer : nil
    }

    // MARK: - Ask

    /// What to do with the owner's words: `resolveUtterance` decides between a workflow, a
    /// skill, the owner's choice and a plain task; this maps its answer to the next screen.
    public func resolve(_ text: String) throws -> AskRoute {
        let skills = self.skills
        return try state.withLock { s in
            do {
                return try skills.withStore { store -> AskRoute in
                    let match = try resolveUtterance(skills: store, workflows: s.store, text: text)
                    let candidates = try match.skills.compactMap { m in
                        try store.get(id: m.skillId).map { SkillCandidate(match: m, skill: $0) }
                    }
                    switch match.resolution {
                    case .noMatch:
                        return .plain
                    case .runWorkflow(let id):
                        guard let workflow = try s.store.get(id: id) else { return .plain }
                        return .runWorkflow(workflow)
                    case .runSkill(let m):
                        guard let skill = try store.get(id: m.skillId) else { return .plain }
                        let candidate = SkillCandidate(match: m, skill: skill)
                        if !candidate.missingParams.isEmpty { return .askArguments(candidate) }
                        return .runSkill(candidate, try store.contextForMatch(m: m))
                    case .ownerChoice:
                        let workflows = try match.workflows.compactMap { try s.store.get(id: $0) }
                        if workflows.isEmpty && candidates.isEmpty { return .plain }
                        return .choose(workflows: workflows, skills: candidates)
                    }
                }
            } catch let error as WorkflowLibraryError {
                throw error
            } catch {
                throw WorkflowLibraryError(core: error)
            }
        }
    }

    // MARK: - Changing

    /// Creates (draft without id: an id from the name) or updates a workflow and saves the
    /// file. Invalid drafts throw `.invalidWorkflow` with the core's reason; nothing is
    /// saved then. As with a skill, what the owner saves from the form is theirs.
    @discardableResult
    public func save(_ draft: WorkflowDraft) throws -> Workflow {
        let nowMs = self.nowMs
        let draft = draft.withKnownValues(of: skills.skills)
        return try mutate { store in
            let id: String
            if let given = draft.id {
                id = given
            } else {
                let taken = Set(try store.list().map(\.id) + (try store.damagedIds().compactMap { $0 }))
                id = SkillLibrary.makeID(from: draft.name, taken: taken, fallback: "workflow")
            }
            let workflow = Workflow(id: id, name: draft.name, enabled: draft.enabled, trigger: draft.trigger.core,
                                    steps: draft.coreSteps, onFailure: draft.onFailure, createdMs: nowMs, updatedMs: nowMs,
                                    runs: 0, lastRunMs: nil, lastOutcome: nil)
            _ = try store.upsert(workflow: workflow, nowMs: nowMs)
            return try store.get(id: id) ?? workflow
        }
    }

    /// Turns a workflow on or off; one from a file as `SkillLibrary.setEnabled`.
    public func setEnabled(_ enabled: Bool, id: String) throws {
        let nowMs = self.nowMs
        try mutate { store in
            if enabled, try store.get(id: id)?.fromFile == true { throw WorkflowLibraryError.notLookedAt }
            try store.setEnabled(id: id, enabled: enabled, nowMs: nowMs)
        }
    }

    /// As `SkillLibrary.adopt`: the owner has looked at the steps.
    public func adopt(id: String) throws {
        let nowMs = self.nowMs
        try mutate { store in
            guard var workflow = try store.get(id: id) else {
                throw WorkflowLibraryError.invalidWorkflow("no workflow with id \"\(id)\"")
            }
            workflow.fromFile = false
            workflow.enabled = true
            _ = try store.upsert(workflow: workflow, nowMs: nowMs)
        }
    }

    /// Removes a workflow (or a damaged entry kept with that id). False when there was neither.
    @discardableResult
    public func remove(id: String) throws -> Bool {
        try mutate { store in try store.remove(id: id) }
    }

    /// Records a finished run.
    public func recordRun(id: String, outcome: WorkflowOutcome) throws {
        let nowMs = self.nowMs
        try mutate { store in try store.recordRun(id: id, nowMs: nowMs, outcome: outcome) }
    }

    // MARK: - Runs

    /// A run of `id` as stored now (refused by the core at `start` when disabled).
    func makeRun(id: String, limits: RunLimits) throws -> JarvisWorkflowRun {
        let workflow: Workflow = try state.withLock { s in
            do {
                guard let w = try s.store.get(id: id) else {
                    throw WorkflowLibraryError.invalidWorkflow("no workflow with id \"\(id)\"")
                }
                return w
            } catch let error as WorkflowLibraryError {
                throw error
            } catch {
                throw WorkflowLibraryError(core: error)
            }
        }
        do {
            return try JarvisWorkflowRun(workflow: workflow, limits: limits)
        } catch {
            throw WorkflowLibraryError(core: error)
        }
    }

    // MARK: - Internals

    /// The snapshot as it would be saved.
    func snapshotJSON() throws -> String {
        try state.withLock { s in
            do { return try s.store.toJson() } catch { throw WorkflowLibraryError(core: error) }
        }
    }

    /// As `SkillLibrary.whileReplaced`. `body` may take the skill library's lock (lock order).
    func whileReplaced<T: Sendable>(_ body: (_ snapshot: String) throws -> T) throws -> T {
        try state.withLock { s in
            if let blocked = s.writeBlocked { throw WorkflowLibraryError.io(blocked) }
            let snapshot = try s.store.toJson()
            defer { s = Self.load(fileURL: fileURL, files: files, now: now) }
            return try body(snapshot)
        }
    }

    private var nowMs: UInt64 {
        UInt64(max(0, (now().timeIntervalSince1970 * 1_000).rounded()))
    }

    /// As `SkillLibrary`'s: a change that could not be saved is undone.
    private func mutate<T: Sendable>(_ change: (JarvisWorkflows) throws -> T) throws -> T {
        try state.withLock { s in
            if let blocked = s.writeBlocked { throw WorkflowLibraryError.io(blocked) }
            defer { s.list = nil }
            let value: T
            let json: String
            let before: String
            do {
                before = try s.store.toJson()
                value = try change(s.store)
                json = try s.store.toJson()
            } catch let error as WorkflowLibraryError {
                throw error
            } catch {
                throw WorkflowLibraryError(core: error)
            }
            do {
                try StoredFile.write(Data(json.utf8), to: fileURL, files: files)
            } catch {
                if let undone = try? JarvisWorkflows(json: before) { s.store = undone }
                throw WorkflowLibraryError.io("cannot write \(fileURL.lastPathComponent): \(StoredFile.describe(error))")
            }
            return value
        }
    }

}

private extension Workflow {
    /// Whether it has this name, in capital letters or small ones.
    func isCalled(_ name: String) -> Bool { self.name.compare(name, options: [.caseInsensitive]) == .orderedSame }
}

extension Trigger {
    /// Whether the workflow is meant to start without the owner's touch or words: at a time, or
    /// from Shortcuts. The others start by hand (Run now, a paired device) or with their phrase.
    var startsByItself: Bool {
        switch self {
        case .schedule, .external: true
        case .manual, .phrase: false
        }
    }
}

/// Local wall time as the core's schedules want it.
public struct LocalTime: Sendable, Equatable {
    public var weekday: Weekday
    /// 0 to 1439.
    public var minuteOfDay: UInt32
    /// Whole minutes since 1970 (UTC), to tell scheduled minutes apart.
    public var epochMinute: Int64
    /// The local date as a day number (days since 1970-01-01 in the local calendar), so a
    /// local slot (date and minute) can be told apart from the UTC minute: the same local
    /// 01:30 happens twice on the night the clocks go back, and again after flying west.
    public var localDay: Int64
    /// The time zone the wall time was read in (`nil`: not known, no daylight-saving
    /// adjustment). The scheduler uses it to widen its catch-up window over a skipped hour.
    public var timeZone: TimeZone?

    /// `localDay` defaults to the day of `epochMinute - minuteOfDay` (UTC arithmetic).
    public init(weekday: Weekday, minuteOfDay: UInt32, epochMinute: Int64, localDay: Int64? = nil, timeZone: TimeZone? = nil) {
        self.weekday = weekday
        self.minuteOfDay = minuteOfDay
        self.epochMinute = epochMinute
        self.localDay = localDay ?? Self.floorDiv(epochMinute - Int64(minuteOfDay), 1_440)
        self.timeZone = timeZone
    }

    /// `date` in `calendar`'s time zone. The date is read in the Gregorian calendar whatever the
    /// phone is set to: `localDay` counts by its rules, and the years of another calendar (2571
    /// for 2028) have their leap days elsewhere, so two days would share a number.
    public init(date: Date, calendar: Calendar = .current) {
        var gregorian = Calendar(identifier: .gregorian)
        gregorian.timeZone = calendar.timeZone
        let parts = gregorian.dateComponents([.year, .month, .day, .weekday, .hour, .minute], from: date)
        // Calendar: 1 = Sunday … 7 = Saturday; the core: 0 = Monday.
        let index = UInt32(((parts.weekday ?? 2) + 5) % 7)
        self.weekday = (try? weekdayFromIndex(index: index)) ?? .mon
        self.minuteOfDay = UInt32(max(0, min(1_439, (parts.hour ?? 0) * 60 + (parts.minute ?? 0))))
        self.epochMinute = Int64((date.timeIntervalSince1970 / 60).rounded(.down))
        if let y = parts.year, let m = parts.month, let d = parts.day {
            self.localDay = Self.daysFromCivil(year: Int64(y), month: Int64(m), day: Int64(d))
        } else {
            self.localDay = Self.floorDiv(epochMinute - Int64(minuteOfDay), 1_440)
        }
        self.timeZone = calendar.timeZone
    }

    /// The local slot of this time: local day × 1440 + minute of day.
    public var localMinute: Int64 { localDay * 1_440 + Int64(minuteOfDay) }

    static func floorDiv(_ a: Int64, _ b: Int64) -> Int64 {
        let q = a / b
        return (a % b != 0 && (a < 0) != (b < 0)) ? q - 1 : q
    }

    /// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's algorithm).
    static func daysFromCivil(year: Int64, month: Int64, day: Int64) -> Int64 {
        let y = month <= 2 ? year - 1 : year
        let era = floorDiv(y, 400)
        let yoe = y - era * 400
        let mp = (month + 9) % 12
        let doy = (153 * mp + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146_097 + doe - 719_468
    }
}

/// Workflows for the simulator tests (launch arguments save them through the library, so
/// the core writes the file).
public enum WorkflowSeeds {
    /// Every day at 05:30, one notify step: the list shows "Next run".
    public static let scheduled = WorkflowDraft(
        name: "Morning note",
        trigger: TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: 5, minute: 30),
        steps: [StepDraft(kind: .notify, text: "Good morning")]
    )
    /// Starts when its phrase is said on Ask.
    public static let spoken = WorkflowDraft(
        name: "Lights out",
        trigger: TriggerDraft(kind: .phrase, phrase: ScriptedVoice.uiTestPhrase),
        steps: [StepDraft(kind: .notify, text: "Sleep well")]
    )
}
