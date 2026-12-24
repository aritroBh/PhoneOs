import Foundation
import JarvisCore

/// The past tasks in a backup, there only when the owner ticked them.
struct BackupHistory: Sendable, Equatable {
    /// Newest first.
    var records: [TaskRecord]
    /// Entries of the file that are none Jarvis wrote, or that this build cannot read.
    var refused = 0

    /// The part as a file holds it. Passwords, codes, card numbers and keys in the owner's or
    /// the model's words are blacked out, as the core does it for its own log.
    static func json(_ records: [TaskRecord]) throws -> String {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys]
        let safe = try records.prefix(maxRecords).map { record -> TaskRecord in
            var record = record
            record.task = try redactScreenText(text: String(record.task.prefix(maxTextCharacters)))
            record.summary = try redactScreenText(text: String(record.summary.prefix(maxTextCharacters)))
            return record
        }
        return String(decoding: try encoder.encode(File(records: safe)), as: UTF8.self)
    }

    /// The entries of a file, each checked: `nil` when the part is not one at all. Every text
    /// is one line without hidden characters, every number is in its range, and an entry says
    /// that it came from a backup. `now`: nothing was done after it.
    init?(json: String, now: Date) {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let file = try? decoder.decode(LenientFile.self, from: Data(json.utf8)) else { return nil }
        var ids: Set<String> = []
        records = file.records.compactMap(\.value).compactMap { Self.checked($0, now: now) }.filter { ids.insert($0.id).inserted }
        refused = file.records.count - records.count
        records.sort { $0.finishedAt > $1.finishedAt }
    }

    init(records: [TaskRecord]) {
        self.records = records
    }

    /// What happens when these are put into `current`, the phone's own list (newest first).
    struct Merged: Sendable, Equatable {
        /// The phone's entries, unchanged, with those of the file among them by time.
        var records: [TaskRecord]
        var added = 0
        /// The phone has an entry with this id: it stays.
        var here = 0
        /// The list keeps a limited number, and the phone's own go first.
        var noRoom = 0
    }

    func merged(into current: [TaskRecord], capacity: Int) -> Merged {
        let own = Set(current.map(\.id))
        let new = records.filter { !own.contains($0.id) }
        let fitting = new.prefix(max(0, capacity - current.count))
        // The phone's list keeps its order; an entry of the file goes before the first one
        // that is older.
        var merged: [TaskRecord] = []
        var rest = fitting[...]
        for record in current {
            while let next = rest.first, next.finishedAt > record.finishedAt { merged.append(rest.removeFirst()) }
            merged.append(record)
        }
        merged.append(contentsOf: rest)
        return Merged(records: merged, added: fitting.count, here: records.count - new.count, noRoom: new.count - fitting.count)
    }

    // MARK: - Checks

    /// What the history keeps (`TaskHistoryStore.capacity`).
    static let maxRecords = 200
    /// Far above a task typed by hand (the core's own log keeps 500).
    private static let maxTextCharacters = 2_000
    private static let maxNameCharacters = 100
    /// A workflow has at most 24 steps, each at most one session.
    private static let maxListed = 50

    private struct File: Codable {
        var records: [TaskRecord]
    }

    /// The same, where one entry that cannot be read does not take the others with it.
    private struct LenientFile: Decodable {
        var records: [Entry]

        struct Entry: Decodable {
            var value: TaskRecord?
            init(from decoder: any Decoder) throws { value = try? TaskRecord(from: decoder) }
        }
    }

    private static func checked(_ record: TaskRecord, now: Date) -> TaskRecord? {
        let ids = [record.id] + [record.workflowRunId].compactMap { $0 } + (record.sessionIds ?? [])
        guard ids.allSatisfy(isId), (record.sessionIds ?? []).count <= maxListed, record.apps.count <= maxListed,
              record.finishedAt > Date(timeIntervalSince1970: 0), record.finishedAt <= now else { return nil }
        func name(_ text: String?) -> String? { text.map { BackupText.oneLine($0, most: maxNameCharacters) } }
        func number(_ n: Int, most: Int) -> Int { min(max(n, 0), most) }
        var out = record
        out.task = BackupText.oneLine(record.task, most: maxTextCharacters)
        out.summary = BackupText.oneLine(record.summary, most: maxTextCharacters)
        out.steps = number(record.steps, most: 100_000)
        out.modelCalls = number(record.modelCalls, most: 100_000)
        out.durationMs = number(record.durationMs, most: 7 * 24 * 3_600_000)
        out.apps = record.apps.filter(BackupSettings.isApp)
        out.skillId = name(record.skillId)
        out.skillName = name(record.skillName)
        out.workflowName = name(record.workflowName)
        out.requestedBy = name(record.requestedBy)
        out.fromBackup = true
        return out
    }

    /// The shape of the ids Jarvis makes (UUIDs): letters, digits and `-`. An entry's id is
    /// only compared with others, never a file name.
    private static func isId(_ id: String) -> Bool {
        (1...64).contains(id.utf8.count) && !id.contains(".") && !id.contains("_") && BackupSettings.isApp(id)
    }
}
