import Foundation
import JarvisCore
import Synchronization

/// Keeps the history true to what ran, whatever stops Jarvis: one entry per run.
///
/// Before a run (a task's session, or a whole workflow) acts, the entry the history gets if
/// Jarvis does not live to its end is written to a file of its own, `running/<id>.json`
/// (`open`; `update` brings it up to date after every step). When the run has ended, its real
/// entry goes into the history and the file is removed (`close`). So:
///
/// - Killed while it ran: the next launch finds the file and puts its entry, "interrupted",
///   into the history (`recover`). Nothing of the run is started again.
/// - Killed between the history and the removal: the history has the entry already, only the
///   file goes.
/// - The history cannot be written (a full disk): the entry stays in memory and, if there is
///   room, in the run's file, and is tried again with every later call; `problem` says so.
///
/// A run whose file cannot be written runs all the same: the owner may be asking Jarvis to
/// make room.
///
/// No file here and nothing `records()` gives has a password, a code or a card number from a
/// task's words (`TaskRecord.safeToKeep`).
public final class TaskLedger: Sendable {
    public let store: TaskHistoryStore
    private let directory: URL
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    private struct State {
        /// The runs of this process that have not ended.
        var open: Set<String> = []
        /// Ended, and not in the history file yet, oldest first.
        var unsaved: [TaskRecord] = []
        /// Everything an earlier launch left open is in the history.
        var recovered = false
        var saved: Saved?
    }

    /// What the history file held when it was last read or written here, newest first, with the
    /// stamp of that very file. As long as the file has this stamp it is not read again; one that
    /// somebody else put in its place (a restored backup) has another, so the list never has an
    /// entry the file has lost.
    private struct Saved {
        var records: [TaskRecord]
        /// `nil`: there was no file.
        var stamp: FileStamp?
    }

    private let state = Mutex(State())
    /// Beside `state`, which is locked while a file is written: the screen asks for this one.
    private let unsavedProblem = Mutex<String?>(nil)

    init(paths: JarvisPaths, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        store = TaskHistoryStore(fileURL: paths.history, files: files, now: now)
        directory = paths.running
        self.files = files
        self.now = now
    }

    /// The entries, newest first, with those that could not be saved yet in front.
    public func records() -> [TaskRecord] {
        recover()
        return state.withLock { s in
            flush(&s)
            let saved = saved(&s)
            guard !s.unsaved.isEmpty else { return saved }
            let unsaved = Set(s.unsaved.map(\.id))
            return s.unsaved.reversed() + saved.filter { !unsaved.contains($0.id) }
        }
    }

    /// The entries of the history file: as they were read last, or read now when the file is
    /// another one.
    private func saved(_ s: inout State) -> [TaskRecord] {
        // Before the reading: a file replaced in between has another stamp the next time.
        let stamp = ModelFile.stamp(store.fileURL)
        if let saved = s.saved, saved.stamp == stamp { return saved.records }
        switch store.read() {
        case .loaded(let records): s.saved = Saved(records: records, stamp: stamp)
        case .missing, .damaged(_, .some): s.saved = Saved(records: [], stamp: nil)
        // Read again the next time.
        case .unreadable, .damaged(_, nil): s.saved = nil
        }
        return s.saved?.records ?? []
    }

    /// Adds `entries` to the history file and keeps what it holds now.
    private func append(_ entries: [TaskRecord], _ s: inout State) throws {
        // Nobody else puts another file there between the writing and the look at its stamp.
        s.saved = try StoredFile.exclusively(store.fileURL) {
            Saved(records: try store.append(entries), stamp: ModelFile.stamp(store.fileURL))
        }
    }

    /// Why finished runs are not in the history file, in the owner's words; `nil` when all are.
    public var problem: String? { unsavedProblem.withLock { $0 } }

    // MARK: - A run

    /// A run is about to act. `entry` is what the history says if Jarvis does not live to its
    /// end (`TaskRecord.unfinished`).
    func open(_ entry: TaskRecord) {
        state.withLock { s in
            s.open.insert(entry.id)
            try? write(entry)
        }
    }

    /// The run got further (the same entry, brought up to date).
    func update(_ entry: TaskRecord) {
        state.withLock { s in
            guard s.open.contains(entry.id) else { return }
            try? write(entry)
        }
    }

    /// The run has ended: `entry` is its place in the history.
    func close(_ entry: TaskRecord) {
        state.withLock { s in
            s.open.remove(entry.id)
            s.unsaved.append(entry.safeToKeep())
            flush(&s)
        }
    }

    /// Entries about something that never ran, oldest first.
    func add(_ entries: [TaskRecord]) {
        state.withLock { s in
            s.unsaved += entries
            flush(&s)
        }
    }

    /// Tries once more to save what could not be saved (`problem`); nothing to do otherwise. The
    /// app calls it every few seconds: Jarvis may be ended before Activity is opened or another
    /// task ends, and the next launch would tell of a finished task as cut off. It writes a whole
    /// file, so not on the main thread.
    public func saveAgain() {
        guard problem != nil else { return }
        state.withLock { flush(&$0) }
    }

    // MARK: - Deleting

    /// Takes the entries with these ids out for good. Throws when the history cannot be read or
    /// written: then they are all still there.
    func remove(_ ids: Set<String>) throws {
        recover()
        try state.withLock { s in
            s.saved = try StoredFile.exclusively(store.fileURL) {
                Saved(records: try store.remove(ids), stamp: ModelFile.stamp(store.fileURL))
            }
            // The file of its own that an entry has until it is in the history: the next launch
            // would bring it back.
            for entry in s.unsaved where ids.contains(entry.id) { try? files.remove(fileURL(entry.id)) }
            s.unsaved.removeAll { ids.contains($0.id) }
            if s.unsaved.isEmpty { unsavedProblem.withLock { $0 = nil } }
        }
    }

    /// Deletes every past task for good, also what was set aside as damaged and what an earlier
    /// launch left. The runs that go on keep their files.
    func removeAll() throws {
        try state.withLock { s in
            // First what the next launch would make past tasks of.
            for name in try files.names(in: directory) where !s.open.contains(where: { name.contains($0) }) {
                try files.remove(directory.appendingPathComponent(name))
            }
            s.unsaved = []
            unsavedProblem.withLock { $0 = nil }
            s.recovered = true
            s.saved = nil
            try store.removeAll()
        }
    }

    /// Adds the ended runs to the history file and removes their own files.
    private func flush(_ s: inout State) {
        guard !s.unsaved.isEmpty else { return }
        do {
            try append(s.unsaved, &s)
            for entry in s.unsaved { try? files.remove(fileURL(entry.id)) }
            s.unsaved = []
            unsavedProblem.withLock { $0 = nil }
        } catch {
            // Its own file says how it ended from now on: the next launch adds it as it is.
            for entry in s.unsaved { try? write(entry) }
            let what = s.unsaved.count == 1 ? "The last task" : "The last \(s.unsaved.count) tasks"
            let problem = "\(what) could not be added to Activity (\(StoredFile.describe(error))). Jarvis keeps trying."
            unsavedProblem.withLock { $0 = problem }
        }
    }

    // MARK: - After a restart

    /// Puts the runs an earlier launch did not live to finish into the history, oldest first,
    /// and returns them. Once done it does nothing; while a file cannot be read (before the
    /// first unlock after a restart) or the history cannot be written, the next call tries
    /// again.
    @discardableResult
    func recover() -> [TaskRecord] {
        state.withLock { s in
            guard !s.recovered, let names = try? files.names(in: directory) else { return [] }
            var left: [TaskRecord] = []
            var waiting = false
            for name in names.sorted() where name.hasSuffix(Self.fileSuffix) {
                let id = String(name.dropLast(Self.fileSuffix.count))
                if s.open.contains(id) { continue }
                switch StoredFile.read(fileURL(id), files: files, now: now, decode: Self.decode) {
                // An earlier Jarvis wrote the words as they were typed.
                case .loaded(let entry): left.append(entry.safeToKeep())
                case .missing: break
                case .unreadable: waiting = true
                // Set aside; that something ran is all that is known.
                case .damaged: left.append(.unfinished(id: id, task: "A task whose details could not be read", at: now()))
                }
            }
            // Nearly every launch: nothing was cut off, and the history need not be read for it.
            guard !left.isEmpty else {
                s.recovered = !waiting
                return []
            }
            let saved: [TaskRecord]
            switch store.read() {
            case .loaded(let records): saved = records
            case .missing, .damaged(_, .some): saved = []
            // What is in it already is not known: later.
            case .unreadable, .damaged(_, nil): return []
            }
            // An entry that is in the history already lost only its file's removal.
            let known = Set(saved.map(\.id))
            var added = left.filter { !known.contains($0.id) }.sorted { $0.finishedAt < $1.finishedAt }
            Self.group(&added, with: saved)
            if !added.isEmpty, (try? append(added, &s)) == nil { return [] }
            for entry in left { try? files.remove(fileURL(entry.id)) }
            s.recovered = !waiting
            return added
        }
    }

    /// Gives an interrupted workflow its sessions: those in the history and the one that was
    /// cut off. Activity shows a workflow's sessions only under its entry.
    private static func group(_ added: inout [TaskRecord], with saved: [TaskRecord]) {
        let sessions = (saved.reversed() + added).filter(\.isWorkflowSession)
        for i in added.indices where added[i].isWorkflow == true {
            let own = sessions.filter { $0.workflowRunId == added[i].workflowRunId }
            added[i].sessionIds = own.map(\.id)
            added[i].steps = own.count
            added[i].finishedAt = own.map(\.finishedAt).reduce(added[i].finishedAt, max)
        }
    }

    // MARK: - A run's file

    private static let fileSuffix = ".json"

    /// Ids are made by Jarvis (UUIDs), never taken from outside.
    private func fileURL(_ id: String) -> URL { directory.appendingPathComponent(id + Self.fileSuffix) }

    private func write(_ entry: TaskRecord) throws {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try StoredFile.write(try encoder.encode(entry.safeToKeep()), to: fileURL(entry.id), files: files)
    }

    private static func decode(_ data: Data) throws -> TaskRecord {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode(TaskRecord.self, from: data)
    }
}

extension TaskRecord {
    /// What the history says about a run Jarvis did not live to finish. It also covers a run
    /// that had ended and whose end could not be saved: both read the same to the next launch.
    static let unfinishedSummary =
        "Jarvis was closed before the end of this was saved. What it had done stays done; nothing goes on by itself."

    /// The entry of a run that started and whose end is not known.
    static func unfinished(id: String, task: String, at date: Date) -> TaskRecord {
        TaskRecord(id: id, task: task, status: .interrupted, summary: unfinishedSummary, steps: 0, modelCalls: 0,
                   durationMs: 0, finishedAt: date, closedWhileRunning: true)
    }

    /// The same for a session that is about to run `task`.
    static func unfinished(_ task: TaskSpec, skill: SkillContext?, origin: TaskOrigin, at date: Date) -> TaskRecord {
        TaskRecord(id: task.id, task: task.text, status: .interrupted, summary: unfinishedSummary, steps: 0, modelCalls: 0,
                   durationMs: 0, finishedAt: date, skillId: skill?.id, skillName: skill?.name,
                   workflowRunId: origin.workflow?.runId, workflowName: origin.workflow?.name,
                   requestedBy: origin.remoteDeviceName, heardByVoice: origin.isVoice ? true : nil, closedWhileRunning: true)
    }

    /// The same for a whole workflow run.
    static func unfinished(workflowRun runId: String, name: String, origin: TaskOrigin, at date: Date) -> TaskRecord {
        TaskRecord(id: runId, task: name, status: .interrupted, summary: unfinishedSummary, steps: 0, modelCalls: 0,
                   durationMs: 0, finishedAt: date, isWorkflow: true, workflowRunId: runId, workflowName: name,
                   sessionIds: [], requestedBy: origin.remoteDeviceName, heardByVoice: origin.isVoice ? true : nil,
                   closedWhileRunning: true)
    }

    /// The entry of a workflow that an automation wanted to start and that did not begin.
    static func heldBack(workflowRun runId: String, name: String, summary: String, at date: Date) -> TaskRecord {
        TaskRecord(id: runId, task: name, status: .interrupted, summary: summary, steps: 0, modelCalls: 0, durationMs: 0, finishedAt: date,
                   isWorkflow: true, workflowRunId: runId, workflowName: name, sessionIds: [], didNotRun: true)
    }

    /// The entry for scheduled times of a workflow that passed without a run. Its id names the
    /// first of them: when the next one is missed too, the entry is replaced, not added to.
    static func missed(_ run: MissedRun, workflow id: String, name: String, at date: Date) -> TaskRecord {
        let entry = "missed-\(id)-\(run.first)"
        return TaskRecord(id: entry, task: name, status: .interrupted, summary: run.sentence(), steps: 0, modelCalls: 0,
                          durationMs: 0, finishedAt: date, isWorkflow: true, workflowRunId: entry, workflowName: name,
                          sessionIds: [], didNotRun: true)
    }
}
