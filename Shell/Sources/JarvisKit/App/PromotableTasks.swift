import Foundation
import JarvisCore
import Synchronization

/// Finds the finished tasks whose learned routine can become a skill ("Save as a skill" in
/// Activity). The core compares every task with every routine, which with years of use takes a
/// good part of a second, so an answer is kept for as long as the memory and the open routines
/// are the same, and a task that ends is the only one asked about. Not for the main thread.
public final class PromotableTasks: Sendable {
    typealias Lookup = @Sendable (_ tasks: [String], _ memoryJSON: String, _ flowIDs: [String]) -> [String: String]

    private struct Known {
        var memoryJSON: String
        var open: [String]
        /// Per task text its routine's id, `nil` for a task without one.
        var answers: [String: String?]
    }

    private let known = Mutex<Known?>(nil)
    private let lookup: Lookup

    public convenience init() {
        self.init(lookup: { SkillLibrary.learnedFlowIDs(forTasks: $0, memoryJSON: $1, flowIDs: $2) })
    }

    init(lookup: @escaping Lookup) { self.lookup = lookup }

    /// Task text to routine id, for the tasks of `history` that succeeded and have all their
    /// words (`TaskRecord.hidesWords`). `memoryJSON` and
    /// `routines` belong together (`JarvisCoordinator.memory()`); a routine that is a skill
    /// already is left out.
    public func find(in history: [TaskRecord], memoryJSON: String, routines: [MemorySnapshot.LearnedFlow], skills: [Skill]) -> [String: String] {
        let promoted = Set(skills.flatMap(\.flowKeys))
        let open = routines.filter { !promoted.contains($0.intentKey) }.map(\.id)
        let tasks = Set(history.lazy.filter { $0.status == .success && $0.isWorkflow != true && $0.hidesWords != true }.map(\.task))

        let before = known.withLock { $0 }
        var answers = before?.memoryJSON == memoryJSON && before?.open == open ? before?.answers ?? [:] : [:]
        // Only what the history still has: the owner may have deleted the rest.
        answers = answers.filter { tasks.contains($0.key) }
        let new = tasks.filter { answers[$0] == nil }
        if !new.isEmpty {
            let found = lookup(Array(new), memoryJSON, open)
            for task in new { answers[task] = .some(found[task]) }
        }
        let now = Known(memoryJSON: memoryJSON, open: open, answers: answers)
        known.withLock { $0 = now }
        return answers.compactMapValues { $0 }
    }
}
