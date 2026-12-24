import Foundation

/// Which records Ask and Activity show.
extension TaskRecord {
    /// Whether the task's words are the owner's own, typed or confirmed on this phone: not a
    /// paired device's, not heard by the microphone, and not a workflow or one of its steps.
    public var isOwnersOwnTask: Bool {
        isWorkflow != true && !isWorkflowSession && requestedBy == nil && heardByVoice != true
    }

    /// The tasks Ask offers again, newest first, each once. A touch on one starts it as the
    /// owner's own words, so nobody else's are offered; and a workflow's name is no task.
    public static func suggestions(from history: [TaskRecord], limit: Int = 3) -> [String] {
        var tasks: [String] = []
        for record in history where record.isOwnersOwnTask && !tasks.contains(record.task) {
            tasks.append(record.task)
            if tasks.count == limit { break }
        }
        return tasks
    }

    /// What Activity lists, in the order of `history`: every task and every workflow. What a
    /// workflow's steps did stands under its entry; when that entry is missing they stand on
    /// their own, so that nothing Jarvis did is left out.
    public static func listed(in history: [TaskRecord]) -> [TaskRecord] {
        let runs = Set(history.filter { $0.isWorkflow == true }.map(\.id))
        return history.filter { record in
            guard record.isWorkflowSession, let run = record.workflowRunId else { return true }
            return !runs.contains(run)
        }
    }

    /// What the steps of this workflow's run did, first to last. By the run they belong to:
    /// the entry of a run that Jarvis did not live to finish names none of them.
    public func sessions(in history: [TaskRecord]) -> [TaskRecord] {
        guard isWorkflow == true else { return [] }
        let named = Set(sessionIds ?? [])
        return history.filter { $0.isWorkflowSession && ($0.workflowRunId == id || named.contains($0.id)) }.reversed()
    }
}
