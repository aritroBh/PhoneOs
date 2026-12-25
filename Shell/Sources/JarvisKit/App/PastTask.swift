import Foundation
import JarvisCore

/// What is kept of a past task, how it is shown, and what the owner is told before one is deleted.
extension TaskRecord {
    /// The record as it may stand in a file: no password, code, card or account number in the
    /// task's words and in the answer. The core decides (`keptTask`), as it does for its own log:
    /// what shows that it is private is masked, where only the owner can tell it from the other
    /// words ("with the password swordfish") nothing of them is kept, and the answer does not
    /// repeat what the words hide. A workflow's entry has the workflow's name, which stands on the
    /// Workflows screen as well.
    func safeToKeep() -> TaskRecord {
        let isTask = isWorkflow != true
        // Refused by the core: then nothing of it is kept.
        let kept = (try? keptTask(words: isTask ? task : "", answers: [summary]))
            ?? KeptTask(words: OwnerText.hiddenText, hides: true, answers: [])
        var record = self
        if isTask {
            record.task = kept.words
            if kept.hides { record.hidesWords = true }
        }
        record.summary = kept.answers.first ?? OwnerText.hiddenText
        return record
    }

    /// The task's words for the screen.
    public var title: String { task == OwnerText.hiddenText ? "A private task" : OwnerText.masked(task) }

    /// Why words are missing in the title, for the task's page; `nil` when none are.
    public var titleNote: String? {
        guard hidesWords == true else { return nil }
        return task == OwnerText.hiddenText
            ? "What you asked named a password, a code or a number like that. Jarvis does not keep such words."
            : "What is hidden was a password, a code or a number like that. Jarvis does not keep them."
    }

    /// What deleting this entry takes away and what it leaves, for the question before it.
    public var deletionText: String {
        let gone = isWorkflow == true
            ? "This run goes for good, with its tasks, their answers and their steps."
            : "What was asked, the answer and the steps go for good."
        let device = requestedBy == nil ? "" : " “What devices did” in Remote control still says that it was asked for."
        return gone + " What Jarvis learned from it stays." + device
    }

    /// The same for all of them.
    public static let deleteAllText =
        "What was asked, the answers and the steps of all past tasks go for good. "
        + "What Jarvis has learned, your skills and your workflows stay."

    /// Why a past task, or all of them, could not be deleted.
    public static func notDeleted(_ error: any Error) -> String { "This could not be deleted: \(StoredFile.describe(error))" }
}

extension OwnerText {
    /// What the core puts in place of a text it hides as a whole.
    static let hiddenText = "[redacted secret]"

    /// What the core puts where something private stood.
    static let masks = ["[redacted card]", "[redacted number]", "[redacted key]", "[redacted account]", hiddenText]

    /// `text` with the core's masks in the owner's words.
    static func masked(_ text: String) -> String {
        guard text.contains("[redacted ") else { return text }
        return masks.reduce(text) { $0.replacingOccurrences(of: $1, with: "(hidden)") }
    }
}

extension JarvisCoordinator {
    /// Deletes a past task for good, a workflow's run with its tasks: its entry, the steps kept of
    /// it, and what the core's own log says of it. What was learned from it stays. Throws when a
    /// file cannot be read or written: then the entry is still there.
    public func delete(_ record: TaskRecord) async throws {
        let all = ledger.records()
        let gone = all.filter { $0.id == record.id || ($0.isWorkflowSession && $0.workflowRunId == record.id) }
        guard !gone.isEmpty else { return }
        let ids = Set(gone.map(\.id))
        // The core's log knows a task by its words alone: those of another entry stay in it. Words
        // it hides it cannot tell apart.
        let left = Set(all.filter { !ids.contains($0.id) }.map(\.task))
        let words = gone.filter { $0.hidesWords == true || !left.contains($0.task) }.map(\.task)
        if !words.isEmpty { try await forgetTasks(words) }
        try ledger.remove(ids)
        // Steps that cannot be written now go with the next save of the list, which looks for their task.
        try? RunLogStore(paths: paths, files: files).remove(ids)
    }

    /// Deletes every past task for good. A task that runs now stays, and gets its entry when it
    /// ends. Throws when a file cannot be read, written or removed.
    public func deleteAllTasks() async throws {
        try await forgetTasks(nil)
        try RunLogStore(paths: paths, files: files).removeAll()
        try ledger.removeAll()
    }

    /// Takes out of the core's own log what it says of tasks with these words, or of all (`nil`).
    private func forgetTasks(_ words: [String]?) async throws {
        let change: MemoryChanges.Change = { try memoryWithoutTasks(memoryJson: $0, tasks: words) }
        try await changeMemory { _ in change }
    }
}
