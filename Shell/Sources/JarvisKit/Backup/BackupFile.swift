import Foundation
import JarvisCore

/// The backup as a file on the phone: its type and name, reading one that somebody hands over,
/// and the copy the share sheet needs.
public enum BackupFile {
    /// The file type's identifier (`UTExportedTypeDeclarations` in project.yml; a test compares
    /// them). It is not made from the bundle id: a new signing account changes that, and Jarvis
    /// then still has to know its own files.
    public static let typeIdentifier = "app.jarvis-phone-agent.backup"
    public static let fileExtension = "jarvisbackup"

    /// "Jarvis 2026-12-24.jarvisbackup", in the same digits and calendar on every phone.
    public static func name(for date: Date, timeZone: TimeZone = .current) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let day = calendar.dateComponents([.year, .month, .day], from: date)
        func padded(_ n: Int?, _ digits: Int) -> String {
            let text = String(max(0, n ?? 0))
            return String(repeating: "0", count: max(0, digits - text.count)) + text
        }
        return "Jarvis \(padded(day.year, 4))-\(padded(day.month, 2))-\(padded(day.day, 2)).\(fileExtension)"
    }

    /// The bytes of a file somebody hands over. One that is longer than any backup is refused
    /// after its first bytes over the limit; its name is not looked at.
    public static func read(_ url: URL) throws(BackupProblem) -> Data {
        let most = Int(clamping: backupMaxFileBytes())
        do {
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            var data = Data()
            // One read may return less than was asked for.
            while data.count <= most, let more = try handle.read(upToCount: most + 1 - data.count), !more.isEmpty { data.append(more) }
            guard data.count <= most else { throw BackupProblem.file(.TooLarge) }
            return data
        } catch let problem as BackupProblem {
            throw problem
        } catch {
            throw .storage(StoredFile.describe(error))
        }
    }

    /// Whether the file system already says that a file is longer than any backup. Known before
    /// a file in iCloud Drive is fetched for reading; `read` counts for itself.
    public static func isTooLarge(_ url: URL) -> Bool {
        guard let bytes = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize else { return false }
        return bytes > Int(clamping: backupMaxFileBytes())
    }

    /// Removes the copy iOS made for Jarvis when another app handed a file over: it lies in a
    /// folder of Jarvis's own whose name ends with "Inbox". A file anywhere else is somebody's
    /// and stays.
    public static func removeHandedOver(_ url: URL, home: URL = URL(fileURLWithPath: NSHomeDirectory(), isDirectory: true)) {
        let file = url.resolvingSymlinksInPath().standardizedFileURL
        let folder = file.deletingLastPathComponent()
        let own = home.resolvingSymlinksInPath().standardizedFileURL.path
        guard folder.lastPathComponent.hasSuffix("Inbox"), folder.path.hasPrefix(own.hasSuffix("/") ? own : own + "/") else { return }
        try? FileManager.default.removeItem(at: file)
    }

    // MARK: - The copy for the share sheet

    /// Writes `data` where the share sheet can take it from, in a folder of its own, and
    /// returns the file. It is there until `removeShared`.
    public static func share(_ data: Data, name: String, in temporary: URL = FileManager.default.temporaryDirectory) throws(BackupProblem) -> URL {
        do {
            removeShared(in: temporary)
            let folder = sharedFolder(in: temporary)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appendingPathComponent(name)
            #if canImport(Darwin)
            // Unreadable while the phone is locked, unless an app has it open already.
            try data.write(to: file, options: [.completeFileProtectionUnlessOpen])
            #else
            try data.write(to: file)
            #endif
            return file
        } catch {
            throw .storage(StoredFile.describe(error))
        }
    }

    /// Removes that copy: when the page goes, and at launch.
    public static func removeShared(in temporary: URL = FileManager.default.temporaryDirectory) {
        try? FileManager.default.removeItem(at: sharedFolder(in: temporary))
    }

    private static func sharedFolder(in temporary: URL) -> URL {
        temporary.appendingPathComponent("jarvis-backup", isDirectory: true)
    }
}
