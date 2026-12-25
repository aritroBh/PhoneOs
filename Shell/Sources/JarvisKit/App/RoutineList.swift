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
        let forgotten = forgotten
        try await memoryFile.change { json in
            let gone = try choose(json)
            guard !gone.isEmpty else { return nil }
            // Before the file is written, so that no run saves in between.
            forgotten.add(gone)
            return try memoryWithoutRoutines(memoryJson: json, ids: gone)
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

/// The routines the owner had Jarvis forget since it was opened, in order.
final class ForgottenRoutines: Sendable {
    private let ids = Mutex<[String]>([])

    var count: Int { ids.withLock { $0.count } }

    func add(_ more: [String]) { ids.withLock { $0 += more } }

    /// The ones after the first `count`.
    func since(_ count: Int) -> [String] { ids.withLock { Array($0.dropFirst(count)) } }
}

/// Where a run saves its memory at the end: without the routines that were forgotten since it
/// read it. They would come back otherwise.
struct MemoryOfRun: MemoryPersisting {
    let store: FileMemoryStore
    let forgotten: ForgottenRoutines
    /// `forgotten.count` before the run read the memory.
    let before: Int

    func save(_ memoryJSON: String) async throws {
        let (forgotten, before) = (forgotten, before)
        try await store.save {
            let gone = forgotten.since(before)
            return gone.isEmpty ? memoryJSON : try memoryWithoutRoutines(memoryJson: memoryJSON, ids: gone)
        }
    }
}
