import Foundation
import JarvisCore

/// Takes a request typed on Ask, or said there and confirmed with Start: the core decides what it
/// is (`WorkflowLibrary.resolve`), this starts it, and says what became of it.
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
        case refused(StandingProblem?)
        /// Nothing runs: something a task needs is missing. The setup says what, with the
        /// button that fixes it.
        case missing

        /// Whether the words stay where they were typed. They do when nothing came of them:
        /// the owner may want to send them again once the reason is gone.
        public var keepsWords: Bool {
            switch self {
            case .refused, .missing: true
            case .startedTask, .startedWorkflow, .choose, .askArguments: false
            }
        }
    }

    private let workflows: WorkflowLibrary
    private let center: TaskCenter
    private let runner: WorkflowRunner
    private let isMissing: @MainActor () -> Bool

    /// `isMissing`: whether something a task needs is known to be missing (`ReadinessReport`).
    /// It only keeps a sheet from opening in vain; every start looks for itself.
    public init(workflows: WorkflowLibrary, center: TaskCenter, runner: WorkflowRunner,
                isMissing: @escaping @MainActor () -> Bool = { false }) {
        self.workflows = workflows
        self.center = center
        self.runner = runner
        self.isMissing = isMissing
    }

    /// `unasked`: what began it when the owner has not just touched the phone for it (a request
    /// that waited, `WaitingRequests`).
    public func ask(_ text: String, unasked: UnaskedRun? = nil) -> Answer {
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return .refused(nil) }
        // Before anything else: no sheet asks which skill while none could start.
        if let refusal = center.workflowRefusal { return .refused(StandingProblem(refusal)) }
        let route: AskRoute
        do {
            route = try workflows.resolve(words)
        } catch {
            // The matcher failing must not stop the owner's task: run it as words.
            return start(words, skill: nil, unasked: unasked,
                         note: "Jarvis could not look for a matching skill or workflow (\(OwnerText.problem(error))), so it did what you said.")
        }
        switch route {
        case .plain: return start(words, skill: nil, unasked: unasked, note: nil)
        case .runSkill(_, let context): return start(words, skill: context, unasked: unasked, note: nil)
        case .runWorkflow(let workflow):
            switch runner.start(id: workflow.id, unasked: unasked) {
            case .success: return .startedWorkflow
            case .failure(let refusal): return .refused(StandingProblem(refusal))
            }
        // Skills and plain words run as tasks, and a task needs a model and more: without them no
        // sheet asks for something that would come to nothing. A workflow may need none.
        case .askArguments(let candidate):
            if isMissing() { return .missing }
            if let refusal = center.modelRefusal { return .refused(StandingProblem(refusal)) }
            return .askArguments(candidate)
        case .choose(let workflows, let skills):
            if isMissing(), workflows.allSatisfy(\.runsTasks) { return .missing }
            if let refusal = center.modelRefusal, workflows.allSatisfy(runner.waitsForModel) { return .refused(StandingProblem(refusal)) }
            return .choose(workflows: workflows, skills: skills)
        }
    }

    // MARK: - Said into the microphone

    /// Who takes a transcript that the owner confirmed with Start.
    public enum SpokenRoute: Sendable, Equatable {
        /// Voice, as its own task (`startSpoken`): it says "On it." and how it went.
        case voice
        /// `ask`, like typed words: they are a workflow's phrase, or the owner has to choose or
        /// to fill in a value first. Voice would wait for a task that never begins.
        case ask
    }

    /// The owner read the words and touched Start, so they do what they do when they are typed.
    public func route(ofConfirmed text: String) -> SpokenRoute {
        switch try? workflows.resolve(text.trimmingCharacters(in: .whitespacesAndNewlines)) {
        case .runWorkflow?, .askArguments?, .choose?: .ask
        // The matcher failing must not stop the owner's task (see `ask`).
        case .plain?, .runSkill?, nil: .voice
        }
    }

    /// The start that voice asks for (`VoiceService.StartTask`), confirmed with a touch or only
    /// heard. A workflow's phrase starts the workflow and a skill's phrase the skill, with
    /// everything it holds Jarvis to: what they do is what the owner has written down. Anybody in
    /// the room may have said a phrase that was only heard. So it starts nothing that asks less
    /// than the owner would be asked anew (`TaskOrigin.isOwnersRequest`), and words for which the
    /// owner would have to choose, or to fill in a value, run as plain words: nobody is there to
    /// touch a sheet.
    public func startSpoken(_ text: String, origin: TaskOrigin, request: UInt64) -> TaskCenter.Refusal? {
        var skill: SkillContext?
        switch try? workflows.resolve(text.trimmingCharacters(in: .whitespacesAndNewlines)) {
        case .runWorkflow(let workflow)?:
            return switch runner.start(id: workflow.id, origin: origin, unasked: origin.unasked, voiceRequest: request) {
            case .success: nil
            case .failure(let refusal): TaskCenter.Refusal(refusal)
            }
        case .runSkill(_, let context)?: skill = context
        case .plain?, .askArguments?, .choose?, nil: break
        }
        return switch center.start(text, skill: skill, origin: origin, voiceRequest: request, unasked: origin.unasked) {
        case .success: nil
        case .failure(let refusal): refusal
        }
    }

    private func start(_ words: String, skill: SkillContext?, unasked: UnaskedRun?, note: String?) -> Answer {
        switch center.start(words, skill: skill, origin: .owner, unasked: unasked) {
        case .success: return .startedTask(note: note)
        case .failure(.emptyTask): return .refused(nil)
        case .failure(let refusal): return .refused(StandingProblem(refusal))
        }
    }
}

extension TaskCenter.Refusal {
    /// Why the workflow that voice asked for does not start, as voice and the phone say it.
    init(_ refusal: WorkflowRunner.StartRefusal) {
        self = switch refusal {
        case .alreadyRunning(let name): .workflowRunning(name)
        case .busy: .busy
        case .settingsUnavailable(let why): .settingsUnavailable(why)
        case .modelUnavailable(let why): .modelUnavailable(why)
        case .notFound, .core: .workflowUnavailable(refusal.description)
        }
    }
}
