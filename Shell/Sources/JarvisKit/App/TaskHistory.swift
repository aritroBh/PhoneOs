import Foundation
import JarvisCore

/// One finished task as the Activity tab shows it.
public struct TaskRecord: Codable, Sendable, Equatable, Identifiable {
    public enum Status: String, Codable, Sendable {
        case success, failed, cancelled, blocked
        /// The phone stayed locked past the limit, or Jarvis was closed while it ran
        /// (`closedWhileRunning`); nothing is wrong with the task.
        case interrupted

        public init(_ status: OutcomeStatus) {
            switch status {
            case .success: self = .success
            case .failed: self = .failed
            case .cancelled: self = .cancelled
            case .blocked: self = .blocked
            case .interrupted: self = .interrupted
            }
        }

        /// A workflow's status in the same words: a `stopUnless` that did not hold reads
        /// "Stopped", like an owner's stop; finished with failures reads "Failed".
        public init(_ status: WorkflowStatus) {
            switch status {
            case .succeeded: self = .success
            case .completedWithFailures, .failed: self = .failed
            case .stopped, .cancelled: self = .cancelled
            case .blocked: self = .blocked
            case .interrupted: self = .interrupted
            }
        }
    }

    public var id: String
    public var task: String
    public var status: Status
    public var summary: String
    public var steps: Int
    /// Model calls (0 means the whole task replayed a learned flow).
    public var modelCalls: Int
    public var durationMs: Int
    /// Apps the steps ran in, in order of first use.
    public var apps: [String]
    public var finishedAt: Date
    /// The skill the task ran under (absent in records written before skills).
    public var skillId: String?
    public var skillName: String?
    /// `true` for the entry of a whole workflow run (its sessions are listed in
    /// `sessionIds`); absent for a task.
    public var isWorkflow: Bool?
    /// The workflow run this record belongs to: on a workflow entry its own id, on one of
    /// its sessions the run's id (Activity groups them by it).
    public var workflowRunId: String?
    public var workflowName: String?
    /// The workflow entry's sessions, in order.
    public var sessionIds: [String]?
    /// The paired device that asked for the task (remote control), by name.
    public var requestedBy: String?
    /// `true` when the microphone started the task without a touch (`TaskOrigin.voice`: not
    /// the owner's words); absent otherwise, and in records written before voice. Kept apart
    /// from `requestedBy` so no device name can read as voice.
    public var heardByVoice: Bool?
    /// `true` when Jarvis was closed (killed, crashed, the phone restarted) before the run's
    /// end was saved: written by the next launch (`TaskLedger`), with the status
    /// `interrupted`; absent otherwise.
    public var closedWhileRunning: Bool?
    /// `true` for scheduled times of a workflow that passed without a run (`MissedRun`), also with
    /// the status `interrupted`: a Jarvis from before it exists would not read a file with a
    /// status it does not know. Absent otherwise.
    public var didNotRun: Bool?
    /// `true` for an entry that came with a restored backup: this installation of Jarvis did
    /// not do it, and a file can say anything (`BackupHistory`); absent otherwise.
    public var fromBackup: Bool?
    /// `true` when something private in the words is masked (`safeToKeep`): they are no task to
    /// start again, for the mask would be typed as the password; absent otherwise.
    public var hidesWords: Bool?

    public init(id: String, task: String, status: Status, summary: String, steps: Int, modelCalls: Int,
                durationMs: Int, apps: [String] = [], finishedAt: Date, skillId: String? = nil, skillName: String? = nil,
                isWorkflow: Bool? = nil, workflowRunId: String? = nil, workflowName: String? = nil,
                sessionIds: [String]? = nil, requestedBy: String? = nil, heardByVoice: Bool? = nil,
                closedWhileRunning: Bool? = nil, didNotRun: Bool? = nil, fromBackup: Bool? = nil, hidesWords: Bool? = nil) {
        self.id = id
        self.task = task
        self.status = status
        self.summary = summary
        self.steps = steps
        self.modelCalls = modelCalls
        self.durationMs = durationMs
        self.apps = apps
        self.finishedAt = finishedAt
        self.skillId = skillId
        self.skillName = skillName
        self.isWorkflow = isWorkflow
        self.workflowRunId = workflowRunId
        self.workflowName = workflowName
        self.sessionIds = sessionIds
        self.requestedBy = requestedBy
        self.heardByVoice = heardByVoice
        self.closedWhileRunning = closedWhileRunning
        self.didNotRun = didNotRun
        self.fromBackup = fromBackup
        self.hidesWords = hidesWords
    }

    /// A record of a driver run.
    public init(task: TaskSpec, result: RunResult, apps: [String] = [], skill: SkillContext? = nil,
                origin: TaskOrigin = .owner, finishedAt: Date = Date()) {
        self.init(
            id: task.id, task: task.text, status: Status(result.outcome.status), summary: result.outcome.summary,
            steps: Int(result.outcome.steps), modelCalls: result.modelCalls,
            durationMs: Int(clamping: result.outcome.durationMs), apps: apps, finishedAt: finishedAt,
            skillId: skill?.id, skillName: skill?.name,
            workflowRunId: origin.workflow?.runId, workflowName: origin.workflow?.name,
            requestedBy: origin.remoteDeviceName, heardByVoice: origin.isVoice ? true : nil
        )
    }

    /// The entry of a finished workflow run, grouping `sessionIds`.
    public init(workflowRun runId: String, name: String, outcome: WorkflowOutcome, sessionIds: [String],
                durationMs: Int, requestedBy: String? = nil, heardByVoice: Bool = false, finishedAt: Date = Date()) {
        self.init(
            id: runId, task: name, status: Status(outcome.status), summary: outcome.summary,
            steps: Int(outcome.stepsRun), modelCalls: 0, durationMs: durationMs, apps: [], finishedAt: finishedAt,
            isWorkflow: true, workflowRunId: runId, workflowName: name, sessionIds: sessionIds, requestedBy: requestedBy,
            heardByVoice: heardByVoice ? true : nil
        )
    }

    /// Who asked, as Activity shows it: "by voice" for a task the microphone started, "from
    /// <device>" for a paired device's, nil for the owner's own.
    public var requesterText: String? {
        if heardByVoice == true { return "by voice" }
        if let requestedBy { return "from \(requestedBy)" }
        return nil
    }

    /// The words Activity shows in place of the status for a run that Jarvis did not live to
    /// finish, and for one that never was; nil for every other run.
    public var closedText: String? {
        if didNotRun == true { return "Did not run" }
        return closedWhileRunning == true ? "Interrupted, Jarvis was closed" : nil
    }

    /// How long it took; nil for what never ran.
    public var tookText: String? { didNotRun == true ? nil : OwnerText.duration(ms: durationMs) }

    /// Whether the summary says more than the status above it: the answer to a question, what was
    /// done, or why it did not work out.
    public var hasAnswer: Bool { Self.isAnswer(summary) }

    static func isAnswer(_ summary: String) -> Bool {
        !["", "Done", "Done.", "Done (saved routine)."].contains(summary.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// One line of a past task's page.
    public struct Fact: Sendable, Equatable, Identifiable {
        public var name: String
        public var value: String
        public var id: String { name }
    }

    /// What a past task's page says besides the words and the answer.
    public func facts(appName: (String) -> String = { $0 }) -> [Fact] {
        var facts = [Fact(name: "When", value: finishedAt.formatted(date: .long, time: .shortened))]
        if let tookText { facts.append(Fact(name: "Took", value: tookText)) }
        if let stepsText { facts.append(Fact(name: "Steps", value: stepsText)) }
        if !apps.isEmpty { facts.append(Fact(name: apps.count == 1 ? "App" : "Apps", value: apps.map(appName).joined(separator: ", "))) }
        if let skillName { facts.append(Fact(name: "Skill", value: skillName)) }
        if let workflowName, isWorkflow != true { facts.append(Fact(name: "Workflow", value: workflowName)) }
        if let requesterText { facts.append(Fact(name: "Started", value: requesterText)) }
        if fromBackup == true { facts.append(Fact(name: "Comes", value: "from a backup")) }
        return facts
    }

    /// "2 steps", "2 steps, as learned"; nil for a task that did not get to one.
    public var stepsText: String? {
        if isWorkflow == true { return steps > 0 ? "\(OwnerText.steps(steps)) ran" : nil }
        let shown = OwnerText.stepsTaken(steps, succeeded: status == .success, modelCalls: modelCalls)
        guard shown > 0 else { return nil }
        return OwnerText.steps(shown) + (status == .success && modelCalls == 0 ? ", as learned" : "")
    }

    /// Whether this is one session of a workflow run (Activity shows it under the run).
    public var isWorkflowSession: Bool { isWorkflow != true && workflowRunId != nil }

    /// `m:ss`.
    public var durationText: String {
        let seconds = max(0, durationMs) / 1_000
        return "\(seconds / 60):" + String(format: "%02d", seconds % 60)
    }
}

/// The task records in one JSON file, newest first, bounded. Follows the store rules
/// (`StoredFileRead`): a file that cannot be read is never overwritten (`append` throws and
/// changes nothing until it can be read again); a damaged one is set aside and `read()`
/// says where. No password, code or card number is in the file or comes out of it
/// (`TaskRecord.safeToKeep`).
public struct TaskHistoryStore: Sendable {
    public let fileURL: URL
    public let capacity: Int
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    public init(fileURL: URL, capacity: Int = 200, now: @escaping @Sendable () -> Date = Date.init) {
        self.init(fileURL: fileURL, capacity: capacity, files: DiskFiles(), now: now)
    }

    init(fileURL: URL, capacity: Int = 200, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        self.fileURL = fileURL
        self.capacity = max(1, capacity)
        self.files = files
        self.now = now
    }

    /// The records, newest first, and which case the file was in. A damaged file is renamed
    /// to `<name>.corrupt-<ms>`.
    public func read() -> StoredFileRead<[TaskRecord]> {
        StoredFile.read(fileURL, files: files, now: now) { data in
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .iso8601
            let records = try decoder.decode([TaskRecord].self, from: data)
            let safe = records.map { $0.safeToKeep() }
            // Written by an earlier Jarvis, which kept the words as they were typed. When it cannot
            // be written now, the next reading tries again.
            if safe != records, let data = try? Self.encoded(safe) { try? StoredFile.write(data, to: fileURL, files: files) }
            return safe
        }
    }

    /// The records, newest first (empty when there are none to show; `read()` says why).
    public func load() -> [TaskRecord] {
        read().value(or: [])
    }

    /// Adds `record` in front and returns the new list. Throws `StoredFileError` (nothing
    /// written) while the file cannot be read; a damaged file is set aside first and the
    /// list starts again from `record`.
    @discardableResult
    public func append(_ record: TaskRecord) throws -> [TaskRecord] {
        try append([record])
    }

    /// Adds `new` (oldest first) in one save; a record with an id that is there replaces it.
    @discardableResult
    func append(_ new: [TaskRecord]) throws -> [TaskRecord] {
        // Read, change and write as one: two savers at once would each write back a list
        // without the other's record.
        try StoredFile.exclusively(fileURL) {
            let current = read()
            try StoredFile.requireWritable(current, fileURL)
            var records = current.value(or: [])
            let ids = Set(new.map(\.id))
            records.removeAll { ids.contains($0.id) }
            records.insert(contentsOf: new.reversed().map { $0.safeToKeep() }, at: 0)
            if records.count > capacity { records.removeLast(records.count - capacity) }
            try StoredFile.write(try Self.encoded(records), to: fileURL, files: files)
            return records
        }
    }

    /// Takes the records with these ids out and returns the new list. Throws like `append`.
    @discardableResult
    func remove(_ ids: Set<String>) throws -> [TaskRecord] {
        try StoredFile.exclusively(fileURL) {
            let current = read()
            try StoredFile.requireWritable(current, fileURL)
            let records = current.value(or: [])
            let left = records.filter { !ids.contains($0.id) }
            if left.count < records.count { try StoredFile.write(try Self.encoded(left), to: fileURL, files: files) }
            return left
        }
    }

    /// Removes the file, and the damaged ones that were set aside: they hold past tasks too.
    func removeAll() throws {
        try StoredFile.removeWithCopies(fileURL, files: files)
    }

    /// What the file holds for `records`.
    static func encoded(_ records: [TaskRecord]) throws -> Data {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(records.map { $0.safeToKeep() })
    }
}

/// What the Activity tab reads out of the core's memory JSON (`MemoryStore`): the task log,
/// the learned flows and the approved apps. Tolerant: unknown or missing fields are skipped.
public struct MemorySnapshot: Sendable, Equatable {
    public struct LogEntry: Sendable, Equatable {
        public var task: String
        public var outcome: String
        public var summary: String
        public var steps: Int
        public var apps: [String]
        public var durationMs: Int
    }

    public struct LearnedFlow: Sendable, Equatable, Identifiable {
        public var id: String
        public var intentKey: String
        public var app: String
        public var steps: Int
        public var successes: Int
        public var failures: Int
        /// It stopped fitting and is not used.
        public var retired = false
    }

    public var log: [LogEntry]
    public var flows: [LearnedFlow]
    public var approvedApps: [String]
    /// Hosts of the sites and names of the tools the owner allowed once (`OnceAllowed`).
    public var approvedSites: [String]
    public var approvedTools: [String]

    public static let empty = MemorySnapshot(log: [], flows: [], approvedApps: [])

    /// Parses memory JSON; empty or invalid input gives `.empty`.
    public init(json: String) {
        guard !json.isEmpty, let root = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] else {
            self = .empty
            return
        }
        self.init(root: root)
    }

    /// From the parsed document. A value of another type than expected reads as missing.
    private init(root: [String: Any]) {
        func object(_ value: Any?) -> [String: Any] { value as? [String: Any] ?? [:] }
        func list(_ value: Any?) -> [Any] { value as? [Any] ?? [] }
        func text(_ value: Any?) -> String { value as? String ?? "" }
        func int(_ value: Any?) -> Int { ((value as? NSNumber)?.doubleValue ?? 0).clampedInt }

        log = list(object(root["log"])["entries"]).map { entry in
            let e = object(entry)
            let steps = list(e["steps"])
            var apps: [String] = []
            for step in steps {
                let app = text(object(step)["app"])
                if !app.isEmpty, !apps.contains(app) { apps.append(app) }
            }
            return LogEntry(
                task: text(e["task"]),
                outcome: text(e["outcome"]),
                summary: text(e["summary"]),
                steps: steps.count,
                apps: apps,
                durationMs: max(0, int(e["finished_ms"]).subtractingReportingOverflow(int(e["started_ms"])).partialValue)
            )
        }.reversed()
        flows = list(object(root["flows"])["flows"]).map { flow in
            let f = object(flow)
            return LearnedFlow(
                id: text(f["id"]),
                intentKey: text(f["intent_key"]),
                app: text(f["app_bundle_id"]),
                steps: list(f["steps"]).count,
                successes: int(f["successes"]),
                failures: int(f["failures"]),
                retired: f["retired"] as? Bool ?? false
            )
        }
        func texts(_ value: Any?) -> [String] { list(value).compactMap { $0 as? String } }
        approvedApps = texts(root["approved_apps"])
        approvedSites = texts(root["approved_sites"])
        approvedTools = texts(root["approved_tools"])
    }

    public init(log: [LogEntry], flows: [LearnedFlow], approvedApps: [String], approvedSites: [String] = [], approvedTools: [String] = []) {
        self.log = log
        self.flows = flows
        self.approvedApps = approvedApps
        self.approvedSites = approvedSites
        self.approvedTools = approvedTools
    }
}
