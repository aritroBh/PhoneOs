import Foundation
import JarvisCore

/// What the screens show of Jarvis's files: read, compared and worked out in one go. With years
/// of use that takes a while, so it is made on another thread and handed to the app model whole,
/// which then draws each screen once.
public struct ScreenNews: Sendable {
    public let history: [TaskRecord]
    /// `history` as Activity lists it; `nil` when that is on the screen already.
    public let activity: ActivityList?
    public let suggestions: [AskSuggestion]
    public let memory: MemorySnapshot
    /// The text `memory` was read from.
    public let memoryJSON: String
    public let tools: [ToolSpec]

    /// `shown`: the history on the screen, `nil` when `activity` is wanted in any case.
    /// `offers`: tasks for Ask instead of the newest past ones.
    public init(coordinator: JarvisCoordinator, skills: SkillLibrary, workflows: WorkflowLibrary, shown: [TaskRecord]?,
                offers: [String]? = nil) async {
        history = coordinator.ledger.records()
        activity = history == shown ? nil : ActivityList(history)
        let saved = await coordinator.memory()
        memory = saved.snapshot
        memoryJSON = saved.json
        suggestions = offers.map { AskSuggestion.make($0, routines: saved.snapshot.flows) }
            ?? AskSuggestion.recent(history, routines: saved.snapshot.flows)
        // Listed here once, so that the main thread finds the lists made (`SkillLibrary.skills`).
        _ = (skills.skills, workflows.workflows)
        tools = await coordinator.toolSpecs()
    }
}
