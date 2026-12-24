import Foundation

/// A task Ask offers, with whether Jarvis has learned it. Made when the history or the learned
/// routines change, not when something is drawn: Ask is drawn again while the owner types.
public struct AskSuggestion: Sendable, Equatable {
    public let task: String
    /// A learned routine does it without the model.
    public let isLearned: Bool

    /// The `count` newest different tasks of `history`.
    public static func recent(_ history: [TaskRecord], routines: [MemorySnapshot.LearnedFlow], count: Int = 3) -> [AskSuggestion] {
        var tasks: [String] = []
        for record in history where !tasks.contains(record.task) {
            tasks.append(record.task)
            if tasks.count == count { break }
        }
        return make(tasks, routines: routines)
    }

    /// `tasks` as they are. The core's own key also folds spelling variants; comparing the words
    /// in lower case is enough for a badge.
    public static func make(_ tasks: [String], routines: [MemorySnapshot.LearnedFlow]) -> [AskSuggestion] {
        guard !tasks.isEmpty else { return [] }
        let keys = routines.map { words($0.intentKey) }.filter { !$0.isEmpty }
        return tasks.map { task in
            let text = words(task)
            return AskSuggestion(task: task, isLearned: keys.contains { text.contains($0) })
        }
    }

    private static func words(_ text: String) -> String {
        text.lowercased().split { !$0.isLetter && !$0.isNumber }.joined(separator: " ")
    }
}
