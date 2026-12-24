import Foundation
import JarvisCore

/// Takes a request typed on Ask: the core decides what it is (`WorkflowLibrary.resolve`), this
/// starts it, and says what became of it.
@MainActor
public struct AskDesk {
    /// What became of a request.
    public enum Answer: Sendable, Equatable {
        /// A task runs. `note`: what the owner should know about it.
        case startedTask(note: String?)
        case startedWorkflow
        /// The owner has to choose first: these, or just the words.
        case choose(workflows: [Workflow], skills: [SkillCandidate])
        /// The skill needs values first.
        case askArguments(SkillCandidate)
        /// Nothing runs, and why. `nil`: there was nothing to start.
        case refused(String?)

        /// Whether the words stay where they were typed. They do when nothing came of them:
        /// the owner may want to send them again once the reason is gone.
        public var keepsWords: Bool {
            if case .refused = self { return true }
            return false
        }
    }

    private let workflows: WorkflowLibrary
    private let center: TaskCenter
    private let runner: WorkflowRunner

    public init(workflows: WorkflowLibrary, center: TaskCenter, runner: WorkflowRunner) {
        self.workflows = workflows
        self.center = center
        self.runner = runner
    }

    public func ask(_ text: String) -> Answer {
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return .refused(nil) }
        // Before anything else: no sheet asks which skill while none could start.
        if let refusal = center.workflowRefusal { return .refused(refusal.description) }
        let route: AskRoute
        do {
            route = try workflows.resolve(words)
        } catch {
            // The matcher failing must not stop the owner's task: run it as words.
            return start(words, skill: nil,
                         note: "Jarvis could not look for a matching skill or workflow (\(OwnerText.problem(error))), so it did what you said.")
        }
        switch route {
        case .plain: return start(words, skill: nil, note: nil)
        case .runSkill(_, let context): return start(words, skill: context, note: nil)
        case .runWorkflow(let workflow):
            switch runner.start(id: workflow.id) {
            case .success: return .startedWorkflow
            case .failure(let refusal): return .refused(refusal.description)
            }
        // Skills and plain words run as tasks, and a task needs a model: without one no sheet asks
        // for something that would come to nothing. A workflow may need none.
        case .askArguments(let candidate):
            if let refusal = center.modelRefusal { return .refused(refusal.description) }
            return .askArguments(candidate)
        case .choose(let workflows, let skills):
            if let refusal = center.modelRefusal, workflows.allSatisfy(runner.waitsForModel) { return .refused(refusal.description) }
            return .choose(workflows: workflows, skills: skills)
        }
    }

    private func start(_ words: String, skill: SkillContext?, note: String?) -> Answer {
        switch center.start(words, skill: skill, origin: .owner) {
        case .success: return .startedTask(note: note)
        case .failure(.emptyTask): return .refused(nil)
        case .failure(let refusal): return .refused(refusal.description)
        }
    }
}
