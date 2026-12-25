import Foundation
import JarvisCore
import Synchronization

/// One line of remote control's audit log.
public struct RemoteAuditRecord: Codable, Sendable, Equatable, Identifiable {
    /// The part of the log a line belongs to (the core's `AuditShare`).
    public enum Share: String, Codable, Sendable, CaseIterable {
        /// Who connected, what was refused, who looked on.
        case rest
        /// What a device started.
        case started
        /// What a device decided, and what was decided about one: paired, confirmed, its
        /// permissions, removed.
        case decided

        init(_ share: AuditShare) {
            self = switch share {
            case .rest: .rest
            case .started: .started
            case .decided: .decided
            }
        }
    }

    public var id: UUID
    public var at: Date
    /// The device, by name when it is known.
    public var device: String?
    public var text: String
    /// A refusal, a failed handshake or a lockout (shown with the warning treatment).
    public var isWarning: Bool
    public var share: Share

    public init(id: UUID = UUID(), at: Date, device: String?, text: String, isWarning: Bool, share: Share = .rest) {
        self.id = id
        self.at = at
        self.device = device
        self.text = text
        self.isWarning = isWarning
        self.share = share
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        at = try c.decode(Date.self, forKey: .at)
        device = try c.decodeIfPresent(String.self, forKey: .device)
        text = try c.decode(String.self, forKey: .text)
        isWarning = try c.decode(Bool.self, forKey: .isWarning)
        // A line from before the log had parts, or of a part this version does not know.
        share = (try? c.decode(Share.self, forKey: .share)) ?? .rest
    }
}

/// The audit log: newest first, bounded, in a JSON file when `fileURL` is given. The core
/// keeps secrets out of audit entries; the shell adds only its own fixed texts and device
/// names.
///
/// Each part of it (`RemoteAuditRecord.Share`) has a third of the room for itself: a device that
/// connects, asks and is refused as often as it can never pushes out what it started or decided,
/// or that it was paired. Room that a part does not use is there for the others.
///
/// The file follows the store rules (`StoredFileRead`): while it cannot be read (before the
/// first unlock, an I/O error) new entries are kept in memory only and the file is not
/// touched; every later call reads it again, and once it can be read the entries collected
/// meanwhile are merged with the file's (newest first, bounded) and written. A damaged file
/// is set aside and `loadIssue` says where.
public final class RemoteAuditLog: Sendable {
    public let fileURL: URL?
    public let capacity: Int
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    private struct State {
        var records: [RemoteAuditRecord] = []
        /// The file has not been read yet (it could not be): entries are in memory only.
        var unread: Bool
        var issue: String?
    }

    private let state: Mutex<State>

    public convenience init(fileURL: URL? = nil, capacity: Int = 300, now: @escaping @Sendable () -> Date = Date.init) {
        self.init(fileURL: fileURL, capacity: capacity, files: DiskFiles(), now: now)
    }

    init(fileURL: URL?, capacity: Int = 300, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        self.fileURL = fileURL
        self.files = files
        self.capacity = max(1, capacity)
        self.now = now
        self.state = Mutex(State(unread: fileURL != nil))
        state.withLock { s in
            if syncIfUnread(&s) { persist(s.records) }
        }
    }

    /// The entries, newest first (reads the file again while it could not be read).
    public var entries: [RemoteAuditRecord] {
        state.withLock { s in
            if syncIfUnread(&s) { persist(s.records) }
            return s.records
        }
    }

    /// Why the log on disk could not be used as it was (unreadable now, or set aside).
    public var loadIssue: String? { state.withLock { $0.issue } }

    public func append(_ record: RemoteAuditRecord) {
        state.withLock { s in
            s.records.insert(record, at: 0)
            s.records = Self.fitting(s.records, capacity: capacity)
            _ = syncIfUnread(&s)
            if !s.unread { persist(s.records) }
        }
    }

    /// Empties the log. While the file cannot be read only the entries in memory go: what
    /// the file holds was not seen, so it is not removed.
    public func clear() {
        state.withLock { s in
            s.records = []
            _ = syncIfUnread(&s)
            guard !s.unread else { return }
            s.records = []
            if let fileURL { try? files.remove(fileURL) }
        }
    }

    /// While the file has not been read: reads it and merges it with the entries collected
    /// in memory. Returns whether the merged list must be written.
    private func syncIfUnread(_ s: inout State) -> Bool {
        guard s.unread, let fileURL else { return false }
        let read = StoredFile.read(fileURL, files: files, now: now) { data in
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .iso8601
            return try decoder.decode([RemoteAuditRecord].self, from: data)
        }
        let onDisk: [RemoteAuditRecord]
        switch read {
        case .loaded(let records):
            onDisk = records
            s.issue = nil
        case .missing:
            onDisk = []
            s.issue = nil
        case .unreadable(let reason):
            s.issue = "The list of what devices did could not be read (\(reason)); new entries are kept until it can be."
            return false
        case .damaged(let reason, let setAside):
            guard let setAside else {
                s.issue = "The list of what devices did is damaged (\(reason)) and could not be set aside; it is not changed."
                return false
            }
            onDisk = []
            s.issue = "The list of what devices did was damaged (\(reason)) and was kept as \(setAside.lastPathComponent); nothing was deleted."
        }
        let collected = s.records
        s.unread = false
        s.records = Self.merge(collected, onDisk, capacity: capacity)
        if case .damaged = read { return true }
        return !collected.isEmpty
    }

    /// `collected` (newer, kept in memory) and `onDisk`, newest first by time (the
    /// collected entry first on a tie), without duplicates, bounded.
    static func merge(_ collected: [RemoteAuditRecord], _ onDisk: [RemoteAuditRecord], capacity: Int) -> [RemoteAuditRecord] {
        var seen = Set<UUID>()
        let all = (collected.enumerated().map { (0, $0.offset, $0.element) }
            + onDisk.enumerated().map { (1, $0.offset, $0.element) })
            .sorted { a, b in
                if a.2.at != b.2.at { return a.2.at > b.2.at }
                if a.0 != b.0 { return a.0 < b.0 }
                return a.1 < b.1
            }
            .map(\.2)
            .filter { seen.insert($0.id).inserted }
        return fitting(all, capacity: capacity)
    }

    /// `records` (newest first) without the oldest that are too many. Those of a part that
    /// holds more than its room go, `rest` first; no part is cut below its room for another.
    static func fitting(_ records: [RemoteAuditRecord], capacity: Int) -> [RemoteAuditRecord] {
        let capacity = max(1, capacity)
        let parts = RemoteAuditRecord.Share.allCases
        var kept = records
        while kept.count > capacity {
            let part = parts.first { part in
                kept.count { $0.share == part } > capacity / parts.count
            }
            guard let oldest = kept.lastIndex(where: { $0.share == part }) else { break }
            kept.remove(at: oldest)
        }
        return kept
    }

    /// Writes `records` (called under the lock, only once the file has been read).
    private func persist(_ records: [RemoteAuditRecord]) {
        guard let fileURL else { return }
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(records) else { return }
        try? StoredFile.write(data, to: fileURL, files: files)
    }
}

/// Owner-facing words for the hub's audit events and reasons.
public enum RemoteAuditText {
    /// An entry of the hub: its event, and how often the device did the same again in the minute
    /// after it when it stands for that.
    public static func describe(_ entry: AuditEntry, phoneTime: (UInt64) -> Date) -> (text: String, warning: Bool) {
        let (text, warning) = describe(entry.event, phoneTime: phoneTime)
        guard entry.more > 0 else { return (text, warning) }
        return ("\(text), \(entry.more) more \(entry.more == 1 ? "time" : "times")", warning)
    }

    /// `phoneTime`: a time of the hub as the phone's clock shows it.
    public static func describe(_ event: AuditEvent, phoneTime: (UInt64) -> Date = { Date(timeIntervalSince1970: Double($0) / 1_000) }) -> (text: String, warning: Bool) {
        switch event {
        case .pairingExpired: ("A pairing code ran out before it was used", false)
        case .paired(let name): ("Paired \u{201C}\(name)\u{201D}", false)
        case .pairingAbandoned: ("Pairing was cancelled", false)
        case .connected: ("Connected", false)
        case .closed(let reason): ("Disconnected: \(describe(reason))", reason != .peerClosed && reason != .idleTimeout)
        case .connectionRefused(let reason): ("Connection refused: \(describe(reason))", true)
        case .handshakeFailed(let failures):
            ("A connection was refused: wrong key or code (\(failures) \(failures == 1 ? "try" : "tries"))", true)
        case .preAuthSuppressed(let count, _):
            ("\(count) more failed \(count == 1 ? "try" : "tries") to connect", true)
        case .lockedOut(let untilMs):
            ("Too many failed tries: paused until \(phoneTime(untilMs).formatted(date: .omitted, time: .standard))", true)
        case .accepted(let request, let detail): (accepted(request, detail: detail), false)
        case .denied(let request, let reason): ("Refused \(wish(request)): \(describe(reason))", true)
        case .rejected(let request, let code): ((request.map { "Refused \(wish($0))" } ?? "Ignored a message") + ": \(describe(code))", true)
        case .revoked: ("Removed", false)
        case .permissionsChanged(let p): ("Allowed: \(describe(p))", false)
        case .deviceConfirmed: ("Confirmed on this phone", false)
        case .pendingExpired: ("Removed: not confirmed within 10 minutes", true)
        }
    }

    /// What a request the phone accepted did: "Started a task: turn off Wi-Fi". `request` is
    /// the core's name for it (`ClientMessage::name`, `ViewerRequest::name`); one that is not
    /// known here keeps that name.
    static func accepted(_ request: String, detail: String?) -> String {
        let done: String
        switch request {
        case "hello": done = "Connected"
        case "start_task": done = "Started a task"
        case "run_skill": done = "Started a skill"
        case "run_workflow": done = "Started a workflow"
        case "cancel": done = "Stopped the task"
        case "decision":
            // The detail is "request 7 approved": the number says nothing to the owner.
            guard let detail else { return "Answered a question" }
            return detail.hasSuffix("approved") ? "Approved a question" : "Declined a question"
        case "subscribe": done = "Started following the task"
        case "unsubscribe": done = "Stopped following the task"
        case "list_skills": done = "Asked for the list of skills"
        case "ping": done = "Checked the connection"
        case "start_watching": return "Started watching the screen layout"
        case "viewer_resync": return "Asked for the screen layout again"
        case "stop_watching":
            return detail == "permission revoked"
                ? "Stopped watching the screen layout: the permission was turned off"
                : "Stopped watching the screen layout"
        case "watch_screen_permission":
            return "Watch the screen layout: \(detail == "on" ? "on" : "off")"
        default: done = "Accepted \(request)"
        }
        return detail.map { "\(done): \($0)" } ?? done
    }

    /// What a request wanted, after "Refused": "to start a task".
    static func wish(_ request: String) -> String {
        switch request {
        case "hello": "to connect"
        case "start_task": "to start a task"
        case "run_skill": "to run a skill"
        case "run_workflow": "to run a workflow"
        case "cancel": "to stop the task"
        case "decision": "an answer to a question"
        case "subscribe", "unsubscribe": "to show what Jarvis does"
        case "list_skills": "to list the skills"
        case "ping": "to check the connection"
        case "start_watching", "stop_watching", "viewer_resync": "to show the screen layout"
        default: request
        }
    }

    public static func describe(_ reason: CloseReason) -> String {
        switch reason {
        case .authFailed: "wrong key or code"
        case .replayed: "an old message came a second time"
        case .lockedOut: "too many failed tries"
        case .handshakeTimeout: "connecting took too long"
        case .idleTimeout: "nothing happened for a while"
        case .tooManyConnections: "too many connections"
        case .duplicateConnection: "it connected again"
        case .tooLarge: "a message was too large"
        case .revoked: "the device was removed"
        case .tooManyDevices: "too many devices"
        case .badEntropy: "the phone's random source failed"
        case .peerClosed: "closed by the device"
        case .internal: "an internal error"
        }
    }

    public static func describe(_ reason: DenyReason) -> String {
        switch reason {
        case .notPermitted: "not allowed for this device"
        case .busy: "Jarvis is busy"
        case .notRunning: "nothing is running"
        case .staleRequest: "the question had changed"
        case .notRemotelyApprovable: "this can only be approved on the phone"
        case .unknownSkill: "not in the list your devices may run"
        }
    }

    public static func describe(_ code: RemoteErrorCode) -> String {
        switch code {
        case .malformed: "it could not be read"
        case .unknownMessage: "this Jarvis does not know it"
        case .rateLimited: "too many at once"
        case .invalidRequest: "it was empty or too long"
        case .tooLarge: "it was too large"
        }
    }

    public static func describe(_ p: RemotePermissions) -> String {
        var on: [String] = []
        if p.startTasks { on.append("start and stop tasks") }
        if p.seeProgress { on.append("see progress") }
        if p.seeScreenText { on.append("see what Jarvis sees") }
        if p.approve { on.append("approve for you") }
        return on.isEmpty ? "nothing" : on.joined(separator: ", ")
    }
}
