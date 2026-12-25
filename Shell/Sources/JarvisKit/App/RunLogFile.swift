import Foundation

/// What Jarvis did in a past task, as a text file that the owner passes on.
///
/// It has the lines of the task's page and nothing else: they are kept masked (`RunLog`), typed and
/// answered words as a length only. Neither the task's own words nor its answer nor a picture is in
/// it, and its name says nothing of the task.
public enum RunLogFile {
    public static let name = "Jarvis steps.txt"

    /// One numbered line for each step or question. A line break inside one, which a name on a screen
    /// can have, is a space here: a page cannot add a step or an answer of its own.
    public static func text(_ lines: [RunLog.Line]) -> String {
        lines.enumerated().map { number, line in
            let words = line.text + (line.note.map { " (\($0))" } ?? "")
            return "\(number + 1). \(words.split(whereSeparator: \.isWhitespace).joined(separator: " "))\n"
        }.joined()
    }

    /// Writes the file where the share sheet can take it from. It is there until `removeShared`.
    public static func share(_ lines: [RunLog.Line], in temporary: URL = FileManager.default.temporaryDirectory) throws -> URL {
        try copy.write(Data(text(lines).utf8), name: name, in: temporary)
    }

    /// Removes that copy: when the page goes, and at launch.
    public static func removeShared(in temporary: URL = FileManager.default.temporaryDirectory) { copy.remove(in: temporary) }

    private static let copy = SharedCopy(folder: "jarvis-steps")
}

/// A file made for the share sheet, alone in a folder of its own.
struct SharedCopy: Sendable {
    let folder: String

    func write(_ data: Data, name: String, in temporary: URL) throws -> URL {
        remove(in: temporary)
        let folder = temporary.appendingPathComponent(folder, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(name)
        #if canImport(Darwin)
        // Unreadable while the phone is locked, unless an app has it open already.
        try data.write(to: file, options: [.completeFileProtectionUnlessOpen])
        #else
        try data.write(to: file)
        #endif
        return file
    }

    func remove(in temporary: URL) {
        try? FileManager.default.removeItem(at: temporary.appendingPathComponent(folder, isDirectory: true))
    }
}
