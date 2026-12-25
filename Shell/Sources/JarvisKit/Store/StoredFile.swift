import Foundation
import Synchronization

/// What reading one of Jarvis's JSON files found. The three cases are kept apart on purpose:
///
/// - `missing`: there is no file. Normal on first use: the store starts from its defaults.
/// - `unreadable`: the file is there but could not be read. On iOS this is every read before
///   the first unlock after a restart (the files are written with
///   `.completeFileProtectionUntilFirstUserAuthentication`), or a transient I/O error. The
///   file is probably fine: nothing may overwrite it, and the next call reads it again.
/// - `damaged`: the bytes were read but are not valid for the schema. The file was renamed
///   aside (`<name>.corrupt-<ms>`, never deleted, never overwritten) and `setAside` says
///   where it went; `nil` when it could not be renamed (then nothing may overwrite it).
public enum StoredFileRead<Value> {
    case loaded(Value)
    case missing
    case unreadable(reason: String)
    case damaged(reason: String, setAside: URL?)

    /// The value: loaded, or `fallback` when there is none to use.
    public func value(or fallback: @autoclosure () -> Value) -> Value {
        if case .loaded(let value) = self { return value }
        return fallback()
    }

    /// Whether writing a new file at that path keeps everything the owner had: true when
    /// the file was loaded, missing, or damaged and set aside.
    public var mayWrite: Bool {
        switch self {
        case .loaded, .missing: true
        case .unreadable: false
        case .damaged(_, let setAside): setAside != nil
        }
    }
}

extension StoredFileRead: Sendable where Value: Sendable {}
extension StoredFileRead: Equatable where Value: Equatable {}

/// A store refused to write because the file on disk could not be read (or was damaged and
/// could not be set aside): writing would overwrite what the owner had.
public enum StoredFileError: Error, Sendable, Equatable, CustomStringConvertible {
    case unreadable(file: String, reason: String)
    case damagedNotSetAside(file: String, reason: String)

    public var description: String {
        switch self {
        case .unreadable(let file, let reason):
            "\(file) could not be read (\(reason)); it was not changed, so nothing in it is lost. Try again once the phone has been unlocked."
        case .damagedNotSetAside(let file, let reason):
            "\(file) is damaged (\(reason)) and could not be set aside; it was not changed."
        }
    }
}

/// The file rules every JSON store here shares: read with the three outcomes above, rename a
/// damaged file aside, save so that the old or the new content is there whenever the process
/// or the power goes. Everything takes the `FileLayer` it works on.
enum StoredFile {
    /// Reads `url` and decodes it with `decode`. A damaged file is renamed aside.
    static func read<Value>(_ url: URL, files: any FileLayer = DiskFiles(), now: () -> Date = Date.init,
                            decode: (Data) throws -> Value) -> StoredFileRead<Value> {
        // Under the file's lock: a save between reading damaged bytes and renaming the file
        // would have its new, good file renamed aside.
        exclusively(url) {
            let data: Data
            switch readData(url, files: files) {
            case .missing: return .missing
            case .unreadable(let reason): return .unreadable(reason: reason)
            case .damaged(let reason, let setAside): return .damaged(reason: reason, setAside: setAside)
            case .loaded(let bytes): data = bytes
            }
            do {
                return .loaded(try decode(data))
            } catch {
                let reason = describe(error)
                return .damaged(reason: reason, setAside: try? setAside(url, files: files, now: now))
            }
        }
    }

    /// The bytes of `url`: `missing` only when there is no file at all.
    static func readData(_ url: URL, files: any FileLayer = DiskFiles()) -> StoredFileRead<Data> {
        do {
            return .loaded(try files.read(url))
        } catch {
            if isNoSuchFile(error), !files.exists(url) { return .missing }
            return .unreadable(reason: describe(error))
        }
    }

    /// Renames `url` to `<name>.corrupt-<ms>` (with `-n` when taken) and returns the new URL.
    static func setAside(_ url: URL, files: any FileLayer = DiskFiles(), now: () -> Date) throws -> URL {
        try exclusively(url) {
            let stamp = (now().timeIntervalSince1970 * 1_000).clampedInt
            var target = url.appendingPathExtension("corrupt-\(stamp)")
            var n = 1
            while files.exists(target) {
                target = url.appendingPathExtension("corrupt-\(stamp)-\(n)")
                n += 1
            }
            try files.rename(url, to: target)
            return target
        }
    }

    /// Whether a damaged file of this name was set aside before: a missing one is then not the
    /// first there would be.
    static func wasSetAside(_ url: URL, files: any FileLayer = DiskFiles()) -> Bool {
        let beside = (try? files.names(in: url.deletingLastPathComponent())) ?? []
        return beside.contains { $0.hasPrefix(url.lastPathComponent + ".corrupt-") }
    }

    /// Throws unless `read` allows writing a new file in place of the one it read.
    static func requireWritable<Value>(_ read: StoredFileRead<Value>, _ url: URL) throws {
        switch read {
        case .loaded, .missing: return
        case .unreadable(let reason):
            throw StoredFileError.unreadable(file: url.lastPathComponent, reason: reason)
        case .damaged(let reason, let setAside):
            if setAside == nil { throw StoredFileError.damagedNotSetAside(file: url.lastPathComponent, reason: reason) }
        }
    }

    /// Replaces what `url` holds with `data`, protected until the first unlock on Apple
    /// platforms. Whatever stops it, the file holds the old or the new content afterwards:
    ///
    /// 1. `data` goes to a second file beside it (`temporaryURL(of:)`),
    /// 2. which is synced, so its bytes are on the disk before its name is,
    /// 3. and renamed over `url` in one step;
    /// 4. the directory is synced, so the rename itself survives a power loss.
    ///
    /// The second file has a fixed name: one a killed save left behind is written over by the
    /// next save, and `removeLeftovers(in:)` removes it at launch.
    static func write(_ data: Data, to url: URL, files: any FileLayer = DiskFiles()) throws {
        try exclusively(url) {
            let directory = url.deletingLastPathComponent()
            let temporary = temporaryURL(of: url)
            try files.createDirectory(directory)
            do {
                try files.write(data, to: temporary)
                try files.sync(temporary)
                try files.rename(temporary, to: url)
            } catch {
                try? files.remove(temporary)
                throw error
            }
            // The new content is in place: a directory that cannot be synced is no failed save.
            try? files.sync(directory)
        }
    }

    /// Where a save of `url` writes before the rename.
    static func temporaryURL(of url: URL) -> URL {
        url.deletingLastPathComponent().appendingPathComponent(".\(url.lastPathComponent)\(temporarySuffix)")
    }

    private static let temporarySuffix = ".saving"

    /// Removes what saves that were killed left in `directory`: this type's second files and
    /// those of `Data.write(options: .atomic)` (`.dat.nosync…`), which the stores used before
    /// and which nobody else removes. They hold the owner's data. For the launch, before
    /// anything saves.
    static func removeLeftovers(in directory: URL, files: any FileLayer = DiskFiles()) {
        for name in (try? files.names(in: directory)) ?? []
        where name.hasPrefix(".") && (name.hasSuffix(temporarySuffix) || name.hasPrefix(".dat.nosync")) {
            try? files.remove(directory.appendingPathComponent(name))
        }
    }

    /// Removes `url` and what is beside it under its name: damaged files that were set aside
    /// (`setAside`) and what a killed save left. For what the owner deletes for good. Goes on to
    /// the last one, then throws the first error.
    static func removeWithCopies(_ url: URL, files: any FileLayer = DiskFiles()) throws {
        try exclusively(url) {
            let directory = url.deletingLastPathComponent(), name = url.lastPathComponent
            var failure: (any Error)?
            for other in try files.names(in: directory)
            where other == name || other.hasPrefix(name + ".corrupt-") || other == temporaryURL(of: url).lastPathComponent {
                do {
                    try files.remove(directory.appendingPathComponent(other))
                } catch {
                    if failure == nil { failure = error }
                }
            }
            if let failure { throw failure }
        }
    }

    /// Runs `body` while no other thread of this process reads, sets aside or saves `url`
    /// through these functions. A store that reads, changes and writes wraps all three, so two
    /// savers at once both keep their change. The same thread may enter again.
    static func exclusively<T>(_ url: URL, _ body: () throws -> T) rethrows -> T {
        let key = url.standardizedFileURL.path
        let lock = locks.withLock { all -> NSRecursiveLock in
            all[key, default: (NSRecursiveLock(), 0)].users += 1
            return all[key]!.lock
        }
        lock.lock()
        defer {
            lock.unlock()
            locks.withLock { all in
                all[key]!.users -= 1
                if all[key]!.users == 0 { all[key] = nil }
            }
        }
        return try body()
    }

    /// One lock per file that somebody uses or waits for now. Not kept longer: every run has a
    /// file of its own (`TaskLedger`).
    private static let locks = Mutex<[String: (lock: NSRecursiveLock, users: Int)]>([:])

    /// Whether somebody uses `url` or waits for it now.
    static func isInUse(_ url: URL) -> Bool { locks.withLock { $0[url.standardizedFileURL.path] != nil } }

    /// Why a read, a decode or a save failed, in one line for the owner: an error of Jarvis's
    /// own in its own words, one of the system in the words it has for people. Never the
    /// system's dump of an error, which has its domain, its code and the file's whole path.
    static func describe(_ error: any Error) -> String {
        if let decoding = error as? DecodingError {
            switch decoding {
            case .dataCorrupted(let c), .keyNotFound(_, let c), .typeMismatch(_, let c), .valueNotFound(_, let c):
                return "not valid JSON for this file: \(c.debugDescription)"
            @unknown default:
                return "not valid JSON for this file"
            }
        }
        let ns = error as NSError
        let underlying = ns.userInfo[NSUnderlyingErrorKey] as? NSError
        if isNoSpace(ns) || underlying.map(isNoSpace) == true { return "No space left on this phone" }
        // What a system error says when it is printed is the dump.
        let isOfTheSystem = type(of: error) is NSError.Type || error is CocoaError || error is POSIXError
        if !isOfTheSystem { return String(describing: error) }
        if ns.domain == NSCocoaErrorDomain, let underlying {
            return "\(ns.localizedDescription) (\(underlying.domain) \(underlying.code))"
        }
        return ns.localizedDescription
    }

    private static func isNoSpace(_ error: NSError) -> Bool {
        switch error.domain {
        case NSCocoaErrorDomain: error.code == CocoaError.fileWriteOutOfSpace.rawValue
        case NSPOSIXErrorDomain: error.code == Int(ENOSPC) || error.code == Int(EDQUOT)
        default: false
        }
    }

    private static func isNoSuchFile(_ error: any Error) -> Bool {
        let ns = error as NSError
        if ns.domain == NSCocoaErrorDomain, ns.code == CocoaError.fileReadNoSuchFile.rawValue || ns.code == CocoaError.fileNoSuchFile.rawValue {
            return true
        }
        if ns.domain == NSPOSIXErrorDomain, ns.code == Int(ENOENT) { return true }
        if let underlying = ns.userInfo[NSUnderlyingErrorKey] as? NSError,
           underlying.domain == NSPOSIXErrorDomain, underlying.code == Int(ENOENT) {
            return true
        }
        return false
    }
}
