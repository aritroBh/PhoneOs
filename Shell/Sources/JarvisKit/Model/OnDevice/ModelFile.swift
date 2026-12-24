import Foundation
#if canImport(Glibc)
import Glibc
#elseif canImport(Darwin)
import Darwin
#endif

/// What tells one file on disk from another at one moment: a file put in its place has
/// another number (inode), a file written to has another size or date.
struct FileStamp: Sendable, Equatable {
    var device: UInt64
    var inode: UInt64
    var bytes: Int64
    /// Last change of the contents, in nanoseconds since 1970.
    var modifiedNs: Int64
}

/// Why a model file could not be read or written, in words for the owner's details line.
struct ModelFileError: Error, Equatable, CustomStringConvertible {
    var description: String
    /// The storage is full (the owner is told so, not a system message).
    var isStorageFull = false

    /// The error the last system call left.
    static func system(_ doing: String) -> ModelFileError {
        let code = errno
        return ModelFileError(description: "\(doing): \(String(cString: strerror(code)))", isStorageFull: code == ENOSPC || code == EDQUOT)
    }
}

/// Reading, comparing and moving model files. Everything here blocks: the long calls run on
/// a `BlockingWorker`.
enum ModelFile {
    /// Bytes read or written at a time.
    private static let chunk = 1 << 20

    /// The stamp of the plain file at `url`; `nil` when there is none (a folder or a link is
    /// not a model file).
    static func stamp(_ url: URL) -> FileStamp? {
        var info = stat()
        guard lstat(url.path, &info) == 0 else { return nil }
        return stamp(info)
    }

    private static func stamp(_ info: stat) -> FileStamp? {
        guard info.st_mode & S_IFMT == S_IFREG else { return nil }
        #if canImport(Darwin)
        let changed = info.st_mtimespec
        #else
        let changed = info.st_mtim
        #endif
        return FileStamp(device: UInt64(truncatingIfNeeded: info.st_dev), inode: UInt64(info.st_ino),
                         bytes: Int64(info.st_size),
                         modifiedNs: Int64(changed.tv_sec) * 1_000_000_000 + Int64(changed.tv_nsec))
    }

    static func size(_ url: URL) -> Int64? { stamp(url)?.bytes }

    /// Reads the whole file and returns its SHA-256 with the stamp of the file that was read.
    /// Throws when it changed meanwhile, and `CancellationError` once `stop` is set.
    static func digest(of url: URL, stop: StopFlag) throws -> (sha256: String, stamp: FileStamp) {
        let file = open(url.path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW)
        guard file >= 0 else { throw ModelFileError.system("the file could not be opened") }
        defer { close(file) }
        let before = try openStamp(file)
        var hash = SHA256Stream()
        try forEachChunk(of: file, stop: stop) { hash.update($0) }
        guard try openStamp(file) == before else { throw ModelFileError(description: "the file changed while it was read") }
        return (hash.hex(), before)
    }

    /// Appends all of `source` to `target` (made when missing).
    static func append(_ source: URL, to target: URL, stop: StopFlag) throws {
        let input = open(source.path, O_RDONLY | O_CLOEXEC)
        guard input >= 0 else { throw ModelFileError.system("the file could not be opened") }
        defer { close(input) }
        let output = open(target.path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0o600)
        guard output >= 0 else { throw ModelFileError.system("the file could not be written") }
        defer { close(output) }
        try forEachChunk(of: input, stop: stop) { bytes in
            var rest = bytes[...]
            while !rest.isEmpty {
                let part = UnsafeRawBufferPointer(rebasing: rest)
                let written = write(output, part.baseAddress, part.count)
                if written < 0 {
                    if errno == EINTR { continue }
                    throw ModelFileError.system("the file could not be written")
                }
                rest = rest.dropFirst(written)
            }
        }
    }

    /// Cuts `url` to `bytes`.
    static func cut(_ url: URL, to bytes: Int64) throws {
        guard truncate(url.path, off_t(bytes)) == 0 else { throw ModelFileError.system("the file could not be cut") }
    }

    /// Puts `source` in place of whatever is at `target`, in one step: at every moment there
    /// is either the old file or the whole new one.
    static func move(_ source: URL, over target: URL) throws {
        guard rename(source.path, target.path) == 0 else { throw ModelFileError.system("the file could not be moved") }
    }

    /// The first bytes of every GGUF file (the format llama.cpp loads).
    static func looksLikeGGUF(_ url: URL) -> Bool {
        let file = open(url.path, O_RDONLY | O_CLOEXEC)
        guard file >= 0 else { return false }
        defer { close(file) }
        var magic = [UInt8](repeating: 0, count: 4)
        return read(file, &magic, 4) == 4 && magic == Array("GGUF".utf8)
    }

    /// Model files can be downloaded again, so they stay out of the owner's backup, and they
    /// must be readable while the phone is locked during a task: after the first unlock, like
    /// Jarvis's other files.
    static func setAttributes(_ url: URL) {
        #if canImport(Darwin)
        var url = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        try? FileManager.default.setAttributes([.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
                                               ofItemAtPath: url.path)
        #endif
    }

    private static func openStamp(_ file: Int32) throws -> FileStamp {
        var info = stat()
        guard fstat(file, &info) == 0, let stamp = stamp(info) else { throw ModelFileError.system("the file could not be read") }
        return stamp
    }

    private static func forEachChunk(of file: Int32, stop: StopFlag, _ body: (UnsafeRawBufferPointer) throws -> Void) throws {
        let buffer = UnsafeMutableRawBufferPointer.allocate(byteCount: chunk, alignment: 16)
        defer { buffer.deallocate() }
        while true {
            try stop.check()
            let count = read(file, buffer.baseAddress, buffer.count)
            if count < 0 {
                if errno == EINTR { continue }
                throw ModelFileError.system("the file could not be read")
            }
            if count == 0 { return }
            try body(UnsafeRawBufferPointer(rebasing: buffer[0..<count]))
        }
    }
}
