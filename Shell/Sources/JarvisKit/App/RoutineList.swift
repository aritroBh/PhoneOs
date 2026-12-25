import Foundation
import JarvisCore
import Synchronization

/// The owner's list of learned routines: read, and forgotten, one or all.
extension JarvisCoordinator {
    private var memoryFile: FileMemoryStore { FileMemoryStore(fileURL: memoryURL, files: files) }

    /// The learned routines, the one used last first; `appNames` by bundle id, for the lines that
    /// say what they do. Throws when the memory cannot be read: then it is not known what is in it.
    public func routines(appNames: [String: String] = [:]) async throws -> [RoutineInfo] {
        try learnedRoutines(memoryJson: try await memoryFile.load(), appNames: appNames)
    }

    /// Forgets the routines `ids`. A task that is running keeps the memory it began with and
    /// saves it when it ends; it leaves them out then (`MemoryOfRun`).
    public func forgetRoutines(_ ids: [String]) async throws { try await forget { _ in ids } }

    /// Forgets every routine there is now.
    public func forgetAllRoutines() async throws {
        try await forget { json in try learnedRoutines(memoryJson: json, appNames: [:]).map(\.id) }
    }

    /// Forgets what was learned for `skill`, in every app: the words that start it would go on
    /// doing what it did.
    public func forgetRoutines(of skill: Skill) async throws {
        try await forget { json in try routinesOfSkill(memoryJson: json, skillId: skill.id, flowKeys: skill.flowKeys) }
    }

    /// Deletes a skill, and first what was learned for it. When that cannot be written the skill
    /// stays as well, so the owner can do it again.
    public func deleteSkill(id: String, from library: SkillLibrary) async throws {
        if let skill = library.skills.first(where: { $0.id == id }) { try await forgetRoutines(of: skill) }
        try library.remove(id: id)
    }

    /// `choose` gets the saved memory and says which routines are to go.
    private func forget(_ choose: @escaping @Sendable (String) throws -> [String]) async throws {
        try await changeMemory { json -> MemoryChanges.Change? in
            let gone = try choose(json)
            guard !gone.isEmpty else { return nil }
            return { try memoryWithoutRoutines(memoryJson: $0, ids: gone) }
        }
    }

    /// Takes something out of the saved memory for good. `choose` gets the memory and says what to
    /// do to it (`nil`: nothing); a run that is going on does the same to the one it saves.
    func changeMemory(_ choose: @escaping @Sendable (String) throws -> MemoryChanges.Change?) async throws {
        let changes = memoryChanges
        try await memoryFile.change { json in
            guard !json.isEmpty, let change = try choose(json) else { return nil }
            // Before the file is written, so that no run saves in between.
            changes.add(change)
            return try change(json)
        }
    }

    /// Takes out of the memory's file what this version does not keep. An older one stored typed
    /// codes, answers the model had written and words from screens; a task leaves them out as
    /// soon as it reads the memory, but the file has them until one ends. For the launch.
    /// Whether there was anything.
    @discardableResult
    public func cleanMemory() async -> Bool {
        (try? await memoryFile.change { try cleanedMemory(memoryJson: $0) }) ?? false
    }
}

/// What the owner had taken out of the memory since Jarvis was opened, in order.
final class MemoryChanges: Sendable {
    /// The memory's text to the one without it.
    typealias Change = @Sendable (String) throws -> String

    private let changes = Mutex<[Change]>([])

    var count: Int { changes.withLock { $0.count } }

    func add(_ change: @escaping Change) { changes.withLock { $0.append(change) } }

    /// The ones after the first `count`.
    func since(_ count: Int) -> [Change] { changes.withLock { Array($0.dropFirst(count)) } }
}

/// Where a run saves its memory at the end: without what was taken out since it read it. That
/// would come back otherwise.
struct MemoryOfRun: MemoryPersisting {
    let store: FileMemoryStore
    let changes: MemoryChanges
    /// `changes.count` before the run read the memory.
    let before: Int

    func save(_ memoryJSON: String) async throws {
        let (changes, before) = (changes, before)
        try await store.save { try changes.since(before).reduce(memoryJSON) { try $1($0) } }
    }
}
