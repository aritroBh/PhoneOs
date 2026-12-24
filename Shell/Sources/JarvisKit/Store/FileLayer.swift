import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// The file calls Jarvis's stores make, one per step of a save or a load. The app uses
/// `DiskFiles`; the tests put a layer in front of it that ends the process, fills the disk or
/// cuts the power at any one of these calls (`FaultyFiles`).
protocol FileLayer: Sendable {
    /// The file's bytes. Throws when it cannot be read, also when there is none.
    func read(_ url: URL) throws -> Data
    func exists(_ url: URL) -> Bool
    /// The names in `directory`, in no particular order. Throws when it cannot be read; a
    /// directory that does not exist has none.
    func names(in directory: URL) throws -> [String]
    /// Makes `directory` and the ones above it (nothing when it is there).
    func createDirectory(_ directory: URL) throws
    /// Creates the file, or empties the one that is there, and writes `data` to it.
    func write(_ data: Data, to url: URL) throws
    /// Returns once what the file (or directory) holds would still be there after a power
    /// loss.
    func sync(_ url: URL) throws
    /// Moves `url` to `target` in one step; a file at `target` is replaced.
    func rename(_ url: URL, to target: URL) throws
    func remove(_ url: URL) throws
}

/// The phone's (or this computer's) own files.
struct DiskFiles: FileLayer {
    func read(_ url: URL) throws -> Data { try Data(contentsOf: url) }

    func exists(_ url: URL) -> Bool { FileManager.default.fileExists(atPath: url.path) }

    func names(in directory: URL) throws -> [String] {
        guard exists(directory) else { return [] }
        return try FileManager.default.contentsOfDirectory(atPath: directory.path)
    }

    func createDirectory(_ directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    func write(_ data: Data, to url: URL) throws {
        #if canImport(Darwin)
        // Readable by the background agent after the first unlock; encrypted before it.
        try data.write(to: url, options: [.completeFileProtectionUntilFirstUserAuthentication])
        #else
        try data.write(to: url, options: [])
        #endif
    }

    func sync(_ url: URL) throws {
        let descriptor = open(url.path, O_RDONLY)
        guard descriptor >= 0 else { throw Self.posixError(url) }
        defer { close(descriptor) }
        #if canImport(Darwin)
        // `fsync` hands the bytes to the storage in no order. The barrier keeps them ahead of
        // the rename that follows, which is what a save needs, without waiting for the whole
        // drive cache (`F_FULLFSYNC`).
        if fcntl(descriptor, F_BARRIERFSYNC) == 0 { return }
        #endif
        guard fsync(descriptor) == 0 else { throw Self.posixError(url) }
    }

    func rename(_ url: URL, to target: URL) throws {
        // rename(2) replaces the target in one step; `FileManager.moveItem` refuses an
        // existing target and `replaceItemAt` goes through several files.
        #if canImport(Darwin)
        let result = Darwin.rename(url.path, target.path)
        #else
        let result = Glibc.rename(url.path, target.path)
        #endif
        guard result == 0 else { throw Self.posixError(target) }
    }

    func remove(_ url: URL) throws { try FileManager.default.removeItem(at: url) }

    /// The last system error, with the file's name and in the system's words.
    private static func posixError(_ url: URL) -> any Error {
        let code = errno
        return NSError(domain: NSPOSIXErrorDomain, code: Int(code), userInfo: [
            NSLocalizedDescriptionKey: "\(url.lastPathComponent): \(String(cString: strerror(code)))",
        ])
    }
}
