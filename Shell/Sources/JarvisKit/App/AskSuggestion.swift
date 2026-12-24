import Foundation

/// A task Ask offers, with whether Jarvis has learned it. Made when the history or the learned
/// routines change, not when something is drawn: Ask is drawn again while the owner types.
public struct AskSuggestion: Sendable, Equatable {
    public let task: String
    /// A learned routine does it without the model.
    public let isLearned: Bool

    /// The `count` newest different tasks of `history`. A touch on one starts it as the owner's
    /// own words, so nobody else's are offered; and a workflow's name is no task.
    /// `memoryJSON`: the text `routines` were read from.
    public static func recent(_ history: [TaskRecord], routines: [MemorySnapshot.LearnedFlow], memoryJSON: String,
                              count: Int = 3) -> [AskSuggestion] {
        var tasks: [String] = []
        for record in history where record.isOwnersOwnTask && !tasks.contains(record.task) {
            tasks.append(record.task)
            if tasks.count == count { break }
        }
        return make(tasks, routines: routines, memoryJSON: memoryJSON)
    }

    /// `tasks` as they are. Whether one is learned the core says, which would use the routine: its
    /// key for "Turn off Wi-Fi" is "disable wifi", so comparing words is wrong more often than right.
    public static func make(_ tasks: [String], routines: [MemorySnapshot.LearnedFlow], memoryJSON: String) -> [AskSuggestion] {
        guard !tasks.isEmpty else { return [] }
        let learned = SkillLibrary.learnedFlowIDs(forTasks: tasks, memoryJSON: memoryJSON, flowIDs: routines.map(\.id))
        return tasks.map { AskSuggestion(task: $0, isLearned: learned[$0] != nil) }
    }
}

extension TaskRecord {
    /// Whether the task's words are the owner's own, typed or confirmed on this phone: not a
    /// paired device's, not heard by the microphone, and not a workflow or one of its steps.
    public var isOwnersOwnTask: Bool {
        isWorkflow != true && !isWorkflowSession && requestedBy == nil && heardByVoice != true
    }
}
