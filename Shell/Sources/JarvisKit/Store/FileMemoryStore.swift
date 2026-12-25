import Foundation
import Dispatch
import Synchronization

/// Errors of `FileMemoryStore`.
public enum MemoryStoreError: Error, Equatable, Sendable, CustomStringConvertible {
    /// Reading, writing or renaming failed.
    case io(String)

    public var description: String {
        switch self {
        case .io(let message): "memory store: \(message)"
        }
    }
}

/// The session memory JSON in one file.
///
/// - Saves follow `StoredFile.write`: a crash leaves the old or the new memory, never half a file.
/// - A file that is not a JSON object, or holds more than reading it could end the app for
///   (`maxValues`), is renamed aside (`<name>.corrupt-<timestamp>`) and `load()` returns `""`
///   (fresh memory) instead of failing; call `quarantine()` yourself when the core rejects
///   bytes that are valid JSON (an incompatible schema).
/// - On Apple platforms the file gets complete-until-first-user-authentication data
///   protection, so the background agent can read it while the phone is locked after the
///   first unlock.
/// - All file work runs on a serial queue, never on the Swift concurrency pool. Every store
///   for the same path shares one queue, so saves land in the order they were asked for: a
///   save abandoned by an earlier run (still waiting on a slow disk) cannot overwrite a newer
///   one from another `FileMemoryStore` instance.
public final class FileMemoryStore: MemoryPersisting {
    /// The memory file.
    public let fileURL: URL
    private let queue: DispatchQueue
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    /// A store for `fileURL`; its directory is created on the first save. `now` names
    /// quarantined files (injectable for tests).
    public convenience init(fileURL: URL, now: @escaping @Sendable () -> Date = Date.init) {
        self.init(fileURL: fileURL, files: DiskFiles(), now: now)
    }

    init(fileURL: URL, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        self.fileURL = fileURL
        self.queue = Self.queue(for: fileURL)
        self.files = files
        self.now = now
    }

    /// The saved memory JSON, or `""` when there is none or the file was corrupt (and has
    /// been quarantined).
    public func load() async throws -> String {
        try await onQueue { try self.loadSync() }
    }

    /// The saved memory JSON with which case the file was in: `missing`, `loaded`,
    /// `unreadable` (the file is there but could not be read; it is left untouched) or
    /// `damaged` (not a JSON object, or too much in it; renamed aside, `setAside` says where).
    /// Never throws.
    public func read() async -> StoredFileRead<String> {
        do {
            return try await onQueue { self.readSync() }
        } catch {
            return .unreadable(reason: String(describing: error))
        }
    }

    /// Writes `memoryJSON` atomically, replacing the previous file.
    public func save(_ memoryJSON: String) async throws {
        try await onQueue { try self.saveSync(memoryJSON) }
    }

    /// Writes what `make` returns when its turn comes, after everything asked for before.
    func save(_ make: @escaping @Sendable () throws -> String) async throws {
        try await onQueue { try self.saveSync(try make()) }
    }

    /// Changes the saved memory in one go: nothing is saved between the reading and the writing.
    /// `change` gets the saved text (`""` when there is none) and returns the new one, or `nil`
    /// to leave the file as it is. Whether something was written. Throws when the file cannot
    /// be read: what is in it is never written over unseen.
    @discardableResult
    func change(_ change: @escaping @Sendable (String) throws -> String?) async throws -> Bool {
        try await onQueue {
            guard let changed = try change(try self.loadSync()) else { return false }
            try self.saveSync(changed)
            return true
        }
    }

    /// Renames the current file aside (if any) and returns the quarantine file's URL.
    @discardableResult
    public func quarantine() async throws -> URL? {
        try await onQueue { try self.quarantineSync() }
    }

    // MARK: - Synchronous parts (on `queue` only)

    private func loadSync() throws -> String {
        switch readSync() {
        case .loaded(let text): return text
        case .missing: return ""
        case .unreadable(let reason): throw MemoryStoreError.io("cannot read \(fileURL.lastPathComponent): \(reason)")
        case .damaged(let reason, let setAside):
            if setAside == nil { throw MemoryStoreError.io("cannot quarantine \(fileURL.lastPathComponent): \(reason)") }
            return ""
        }
    }

    private func readSync() -> StoredFileRead<String> {
        let data: Data
        switch StoredFile.readData(fileURL, files: files) {
        case .missing: return .missing
        case .unreadable(let reason): return .unreadable(reason: reason)
        case .damaged(let reason, let setAside): return .damaged(reason: reason, setAside: setAside)
        case .loaded(let bytes): data = bytes
        }
        let reason: String
        if Self.holdsMoreValues(than: Self.maxValues, data) {
            reason = "far more in it than Jarvis can have learned"
        } else if (try? JSONSerialization.jsonObject(with: data)) is [String: Any], let text = String(data: data, encoding: .utf8) {
            return .loaded(text)
        } else {
            reason = "not a JSON object"
        }
        do {
            return .damaged(reason: reason, setAside: try quarantineSync())
        } catch {
            return .damaged(reason: "\(reason); \(error)", setAside: nil)
        }
    }

    /// Most values (texts, numbers, lists, …) a memory file is read with. The most Jarvis can
    /// have learned is about 240,000: 200,000 in the routines (the core's `MAX_STORED_VALUES`)
    /// and a log of 100 tasks.
    /// Reading one takes some hundred bytes of the app's memory, so a file with millions,
    /// whatever made it, would end the app at every task; it counts as damaged.
    static let maxValues = 500_000

    /// Whether `json` holds more than `limit` values, told without reading them into memory:
    /// each follows a comma or an opening bracket that is not inside a text.
    static func holdsMoreValues(than limit: Int, _ json: Data) -> Bool {
        json.withUnsafeBytes { bytes in
            var values = 0
            var inText = false, escaped = false
            for byte in bytes {
                if inText {
                    if escaped {
                        escaped = false
                    } else if byte == UInt8(ascii: "\\") {
                        escaped = true
                    } else if byte == UInt8(ascii: "\"") {
                        inText = false
                    }
                    continue
                }
                switch byte {
                case UInt8(ascii: "\""): inText = true
                case UInt8(ascii: ","), UInt8(ascii: "["), UInt8(ascii: "{"):
                    values += 1
                    if values > limit { return true }
                default: break
                }
            }
            return false
        }
    }

    private func saveSync(_ memoryJSON: String) throws {
        do {
            try StoredFile.write(Data(memoryJSON.utf8), to: fileURL, files: files)
        } catch {
            throw MemoryStoreError.io("cannot write \(fileURL.lastPathComponent): \(StoredFile.describe(error))")
        }
    }

    private func quarantineSync() throws -> URL? {
        guard files.exists(fileURL) else { return nil }
        do {
            return try StoredFile.setAside(fileURL, files: files, now: now)
        } catch {
            throw MemoryStoreError.io("cannot quarantine \(fileURL.lastPathComponent): \(StoredFile.describe(error))")
        }
    }

    /// One serial queue per file path, shared by every store of that path.
    private static let queues = Mutex<[String: DispatchQueue]>([:])

    static func queue(for url: URL) -> DispatchQueue {
        let key = url.standardizedFileURL.path
        return queues.withLock { all in
            if let existing = all[key] { return existing }
            let queue = DispatchQueue(label: "JarvisKit.FileMemoryStore")
            all[key] = queue
            return queue
        }
    }

    /// Whether `other` serialises its file work with this store (same path).
    func sharesQueue(with other: FileMemoryStore) -> Bool { queue === other.queue }

    private func onQueue<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                continuation.resume(with: Result { try work() })
            }
        }
    }
}
