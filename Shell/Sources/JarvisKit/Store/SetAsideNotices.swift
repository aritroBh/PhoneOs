import Foundation

/// The damaged files Jarvis set aside (`<name>.corrupt-<ms>`, see `StoredFile`) that the
/// owner has not been told about yet.
///
/// What was set aside is read from the folder itself, so the notice needs no second write: a
/// kill right after the rename cannot lose it, and it is there at every launch until the
/// owner has seen it. What was seen is one small file; when that cannot be read or written,
/// the notices come back rather than disappear.
public struct SetAsideNotices: Sendable {
    /// One damaged file.
    public struct Notice: Sendable, Equatable, Identifiable {
        /// The name the file is kept under.
        public let id: String
        /// What it held, what happened and what that means, in the owner's words.
        public let text: String
    }

    private let directory: URL
    private let files: any FileLayer

    public init(paths: JarvisPaths) {
        self.init(directory: paths.directory, files: DiskFiles())
    }

    init(directory: URL, files: any FileLayer) {
        self.directory = directory
        self.files = files
    }

    /// The notices the owner has not seen, oldest first. The rules file is left out: its
    /// notice is the review `SettingsGate` asks for.
    public func unseen() -> [Notice] {
        let seen = seenNames()
        return setAsideNames()
            .filter { !seen.contains($0) }
            .compactMap { name in Self.text(for: name).map { Notice(id: name, text: $0) } }
    }

    /// The owner has seen `notices`: they are not shown again.
    public func markSeen(_ notices: [Notice]) throws {
        try markSeen(names: notices.map(\.id))
    }

    /// The newest file set aside from `fileName` that was not marked as seen.
    func newestUnseen(of fileName: String) -> String? {
        let seen = seenNames()
        return setAsideNames().last { Self.original(of: $0) == fileName && !seen.contains($0) }
    }

    /// When the newest file was set aside from `fileName`, seen or not; `nil` when none was.
    func newest(of fileName: String) -> Date? {
        setAsideNames().last { Self.original(of: $0) == fileName }
            .map { Date(timeIntervalSince1970: Double(Self.time(of: $0).0) / 1_000) }
    }

    /// Marks everything set aside from `fileName` as seen.
    func markSeen(of fileName: String) throws {
        try markSeen(names: setAsideNames().filter { Self.original(of: $0) == fileName })
    }

    private func markSeen(names: [String]) throws {
        try StoredFile.exclusively(seenURL) {
            // Names whose file is gone are dropped, so the list stays as short as the folder.
            let kept = seenNames().union(names).intersection(setAsideNames())
            try StoredFile.write(JSONEncoder().encode(kept.sorted()), to: seenURL, files: files)
        }
    }

    // MARK: - The folder

    private static let marker = ".corrupt-"

    private var seenURL: URL { directory.appendingPathComponent("set-aside-seen.json") }

    /// Damaged itself, it reads as "nothing seen yet".
    private func seenNames() -> Set<String> {
        guard let data = try? files.read(seenURL), let names = try? JSONDecoder().decode([String].self, from: data) else { return [] }
        return Set(names)
    }

    /// Every file set aside in the folder, oldest first (the names end in their time).
    private func setAsideNames() -> [String] {
        ((try? files.names(in: directory)) ?? [])
            .filter { Self.original(of: $0) != nil }
            .sorted { Self.time(of: $0) < Self.time(of: $1) }
    }

    private static func original(of name: String) -> String? {
        name.range(of: marker).map { String(name[..<$0.lowerBound]) }
    }

    /// The time in the name, then its counter.
    private static func time(of name: String) -> (Int, Int) {
        let tail = name.range(of: marker).map { name[$0.upperBound...] } ?? ""
        let parts = tail.split(separator: "-").map { Int($0) ?? 0 }
        return (parts.first ?? 0, parts.count > 1 ? parts[1] : 0)
    }

    private static func text(for name: String) -> String? {
        let paths = JarvisPaths(directory: URL(fileURLWithPath: "/"))
        let what: String
        let then: String
        switch original(of: name) {
        case paths.history.lastPathComponent:
            (what, then) = ("The list of past tasks", "A new list was started.")
        case paths.runLog.lastPathComponent:
            (what, then) = ("The list of what Jarvis did in the last tasks", "The tasks and their answers are still in Activity.")
        case paths.waitingRequests.lastPathComponent:
            (what, then) = ("The list of what you wanted done next", "Type it again.")
        case paths.memory.lastPathComponent, paths.demoMemory.lastPathComponent:
            (what, then) = ("What Jarvis had learned (tasks, and the apps you allowed)",
                            "Jarvis learns again, and asks again before it acts in an app.")
        case paths.skills.lastPathComponent:
            (what, then) = ("The file with your skills", "Skills you had are not in the list now.")
        case paths.workflows.lastPathComponent:
            (what, then) = ("The file with your workflows", "Workflows you had are not in the list now.")
        case paths.workflowSchedule.lastPathComponent:
            (what, then) = ("The record of which scheduled workflows ran", "Times missed before it was found are not caught up.")
        case paths.remoteAudit.lastPathComponent:
            (what, then) = ("Remote control's log", "A new log was started.")
        case paths.alarms.lastPathComponent:
            (what, then) = ("The list of the alarms and timers that Jarvis has set",
                            "Those that are set still ring, but Jarvis no longer knows what they are called. You can cancel them in Connections.")
        default:
            return nil
        }
        return "\(what) was damaged and could not be read. \(then) The damaged file was kept as \(name); nothing was deleted."
    }
}
