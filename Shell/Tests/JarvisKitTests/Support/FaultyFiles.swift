import Foundation
import Synchronization
@testable import JarvisKit

/// A file layer that goes wrong at a chosen call. It works on real files, so what a "killed"
/// save leaves on the disk is really there for the next launch (new stores over `DiskFiles`,
/// or over another `FaultyFiles`).
final class FaultyFiles: FileLayer {
    /// What happens at one call.
    enum Fault: Sendable, Equatable, CaseIterable {
        /// The process ends before the call. Every later call does nothing.
        case kill
        /// The process ends in the middle of a write: half of its bytes are in the file
        /// (another call than a write: as `kill`).
        case killHalfway
        /// The power goes before the call. Bytes that were not synced are gone (their files
        /// are empty); renames are on the disk.
        case powerCut
        /// The same, and renames whose directory was not synced are gone too.
        case powerCutLosingRenames
        /// The disk is full: a write leaves half of its bytes and fails, making a directory
        /// fails; other calls work.
        case full
        /// The call fails with an I/O error and does nothing.
        case ioError
    }

    /// One call, by file name only.
    enum Call: Sendable, Equatable {
        case read(String), names(String), createDirectory(String), write(String), sync(String)
        case rename(String, to: String), remove(String)

        /// Whether the call changes something on the disk.
        var changes: Bool {
            switch self {
            case .read, .names: false
            default: true
            }
        }
    }

    struct ProcessEnded: Error, CustomStringConvertible { var description: String { "the process has ended" } }

    private struct State {
        var calls: [Call] = []
        var dead = false
        /// Written, not synced.
        var unsynced: Set<String> = []
        /// Renames since the directory was synced, with what the target held before.
        var renames: [(from: String, to: String, replaced: Data?, moved: Data?)] = []
    }

    private let state = Mutex(State())
    /// The fault of a call, from its number (0 is the first) and what it is.
    private let fault: Mutex<@Sendable (Int, Call) -> Fault?>
    private let disk = DiskFiles()
    /// Runs before a call is carried out, outside every lock of this layer (two savers that
    /// must meet at one step).
    let before = Mutex<(@Sendable (Call) -> Void)?>(nil)
    /// Runs when a file was read, before the reader has its bytes, in the same way.
    let afterRead = Mutex<(@Sendable () -> Void)?>(nil)

    /// Whether the machine under the tests has to write its own disk. What a power cut would
    /// lose is worked out here either way; a test that saves thousands of times goes without.
    private let syncsDisk: Bool

    init(syncsDisk: Bool = true, _ fault: @escaping @Sendable (Int, Call) -> Fault? = { _, _ in nil }) {
        self.syncsDisk = syncsDisk
        self.fault = Mutex(fault)
    }

    /// `fault` at call number `n`, nothing before or after.
    convenience init(_ fault: Fault, at n: Int, syncsDisk: Bool = true) {
        self.init(syncsDisk: syncsDisk) { i, _ in i == n ? fault : nil }
    }

    /// Changes what goes wrong from now on.
    func setFault(_ new: @escaping @Sendable (Int, Call) -> Fault?) { fault.withLock { $0 = new } }

    var calls: [Call] { state.withLock { $0.calls } }
    var isDead: Bool { state.withLock { $0.dead } }

    /// The process ends now.
    func kill() { state.withLock { $0.dead = true } }

    private static func noSpace(_ name: String) -> any Error {
        NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC), userInfo: [NSLocalizedDescriptionKey: "\(name): No space left on device"])
    }

    private static func ioError(_ name: String) -> any Error {
        NSError(domain: NSPOSIXErrorDomain, code: Int(EIO), userInfo: [NSLocalizedDescriptionKey: "\(name): Input/output error"])
    }

    /// Counts the call and applies its fault; returns whether only half of a write is made.
    private func enter(_ call: Call, _ name: String) throws -> Fault? {
        before.withLock { $0 }?(call)
        let number = try state.withLock { s -> Int in
            if s.dead { throw ProcessEnded() }
            s.calls.append(call)
            return s.calls.count - 1
        }
        let planned = fault.withLock { $0 }(number, call)
        switch planned {
        case nil: return nil
        case .kill?:
            kill()
            throw ProcessEnded()
        case .killHalfway?:
            if case .write = call { return .killHalfway }
            kill()
            throw ProcessEnded()
        case .powerCut?, .powerCutLosingRenames?:
            cutPower(losingRenames: planned == .powerCutLosingRenames)
            throw ProcessEnded()
        case .full?:
            switch call {
            case .write: return .full
            case .createDirectory: throw Self.noSpace(name)
            default: return nil
            }
        case .ioError?: throw Self.ioError(name)
        }
    }

    /// The power goes: what was not synced is lost, and the process with it.
    func cutPower(losingRenames: Bool) {
        state.withLock { s in
            guard !s.dead else { return }
            s.dead = true
            if losingRenames {
                for r in s.renames.reversed() {
                    let to = URL(fileURLWithPath: r.to)
                    if let replaced = r.replaced { try? replaced.write(to: to) } else { try? FileManager.default.removeItem(at: to) }
                    if let moved = r.moved { try? moved.write(to: URL(fileURLWithPath: r.from)) }
                    if s.unsynced.remove(r.to) != nil { s.unsynced.insert(r.from) }
                }
            }
            for path in s.unsynced where FileManager.default.fileExists(atPath: path) {
                try? Data().write(to: URL(fileURLWithPath: path))
            }
        }
    }

    // MARK: - FileLayer

    func read(_ url: URL) throws -> Data {
        _ = try enter(.read(url.lastPathComponent), url.lastPathComponent)
        let bytes = try disk.read(url)
        afterRead.withLock { $0 }?()
        return bytes
    }

    func exists(_ url: URL) -> Bool { disk.exists(url) }

    func names(in directory: URL) throws -> [String] {
        _ = try enter(.names(directory.lastPathComponent), directory.lastPathComponent)
        return try disk.names(in: directory)
    }

    func createDirectory(_ directory: URL) throws {
        // A directory that is there needs no room.
        if disk.exists(directory) {
            if isDead { throw ProcessEnded() }
            return
        }
        _ = try enter(.createDirectory(directory.lastPathComponent), directory.lastPathComponent)
        try disk.createDirectory(directory)
    }

    func write(_ data: Data, to url: URL) throws {
        let halved = try enter(.write(url.lastPathComponent), url.lastPathComponent)
        try put(halved != nil ? data.prefix(data.count / 2) : data, to: url)
        state.withLock { _ = $0.unsynced.insert(url.path) }
        if halved == .killHalfway {
            kill()
            throw ProcessEnded()
        }
        if halved == .full { throw Self.noSpace(url.lastPathComponent) }
    }

    /// Foundation's own write waits for the disk as well.
    private func put(_ data: Data, to url: URL) throws {
        if syncsDisk { return try disk.write(data, to: url) }
        guard let file = fopen(url.path, "w") else { throw Self.ioError(url.lastPathComponent) }
        let written = data.withUnsafeBytes { fwrite($0.baseAddress, 1, $0.count, file) }
        guard fclose(file) == 0, written == data.count else { throw Self.ioError(url.lastPathComponent) }
    }

    func sync(_ url: URL) throws {
        _ = try enter(.sync(url.lastPathComponent), url.lastPathComponent)
        if syncsDisk { try disk.sync(url) }
        state.withLock { s in
            if s.unsynced.remove(url.path) == nil {
                s.renames.removeAll { ($0.to as NSString).deletingLastPathComponent == url.path }
            }
        }
    }

    func rename(_ url: URL, to target: URL) throws {
        _ = try enter(.rename(url.lastPathComponent, to: target.lastPathComponent), target.lastPathComponent)
        let replaced = try? disk.read(target)
        let moved = try? disk.read(url)
        try disk.rename(url, to: target)
        state.withLock { s in
            s.renames.append((url.path, target.path, replaced, moved))
            if s.unsynced.remove(url.path) != nil { s.unsynced.insert(target.path) }
        }
    }

    func remove(_ url: URL) throws {
        _ = try enter(.remove(url.lastPathComponent), url.lastPathComponent)
        try disk.remove(url)
        state.withLock { _ = $0.unsynced.remove(url.path) }
    }
}
