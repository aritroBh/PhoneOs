import Foundation
import JarvisCore

/// Takes what Siri or a shortcut asks for, starts it, and waits for its end for as long as iOS
/// lets an intent run. The counterpart of `AskDesk`, which takes what is typed on Ask: here
/// nobody can be asked which skill is meant or for a missing value.
@MainActor
public struct ExternalDesk {
    private let workflows: WorkflowLibrary
    private let center: TaskCenter
    private let runner: WorkflowRunner
    private let scheduler: WorkflowScheduler
    private let settingsRefusal: @MainActor () -> String?
    private let now: @MainActor () -> LocalTime
    private let words: @MainActor (String) -> String
    private let onStart: @MainActor () -> Void

    /// `settingsRefusal`: why the owner's rules cannot be used now (`SettingsGate.refusal`).
    /// `words` turns the core's summary into the owner's words (`OwnerText.outcome`). `onStart` is called
    /// when something was started, before it has shown anything.
    public init(workflows: WorkflowLibrary, center: TaskCenter, runner: WorkflowRunner, scheduler: WorkflowScheduler,
                settingsRefusal: @escaping @MainActor () -> String? = { nil },
                now: @escaping @MainActor () -> LocalTime = { LocalTime(date: Date()) },
                words: @escaping @MainActor (String) -> String = { $0 },
                onStart: @escaping @MainActor () -> Void = {}) {
        self.workflows = workflows
        self.center = center
        self.runner = runner
        self.scheduler = scheduler
        self.settingsRefusal = settingsRefusal
        self.now = now
        self.words = words
        self.onStart = onStart
    }

    /// "Ask Jarvis": the words start a workflow or run under a skill only when the core picks
    /// exactly one with everything filled; otherwise they run as they are. Waits at most `limit`:
    /// a longer task goes on, and the answer says so.
    public func ask(_ text: String, limit: Duration) async -> ExternalAnswer {
        let task = text.trimmingCharacters(in: .whitespacesAndNewlines)
        var skill: SkillContext?
        switch try? workflows.resolve(task) {
        case .runWorkflow(let workflow)?: return await run(workflow, unasked: .siri, limit: limit)
        case .runSkill(_, let context)?: skill = context
        default: break
        }
        switch center.start(task, skill: skill, origin: .owner, unasked: .siri) {
        case .failure(let refusal):
            return .refused(StandingProblem(refusal))
        case .success(let run):
            onStart()
            guard let result = await value(of: run, within: limit) else { return .running(workflow: nil) }
            // It never began: the reason is a sentence of Jarvis's own, no text from the screen.
            if case .notStarted(let why) = result { return .refused(StandingProblem(words(why))) }
            return .ended(workflow: nil, summary: words(result.outcome.summary), succeeded: result.outcome.status == .success)
        }
    }

    /// Whether "Run Jarvis workflow" has to bring Jarvis to the front before it starts what `key`
    /// names. A task works in other apps, and what keeps Jarvis running there, the silence, may be
    /// started in front only (docs/research/iphone/audio-keepalive.md): begun behind another app,
    /// iOS may suspend the workflow half a minute later, in the middle of a step.
    ///
    /// Not for a workflow that only asks or notifies, not for a start that comes to nothing
    /// anyway, and not on a locked phone: there the run waits for the owner first.
    public func needsFront(_ key: String, scene: AppScene, phoneLocked: Bool) -> Bool {
        guard scene == .background, !phoneLocked, runner.blocked == nil,
              case .starts(let workflow) = workflows.find(key), workflow.runsTasks else { return false }
        return scheduler.externalRefusal(workflow, at: now()) == nil
    }

    /// "Run Jarvis workflow": the workflow that `key` names (`WorkflowLibrary.find`).
    public func runWorkflow(_ key: String, limit: Duration) async -> ExternalAnswer {
        if let why = WorkflowLibrary.externalUnavailable(settingsRefusal: settingsRefusal(), workflowsBlocked: workflows.isWriteBlocked) {
            return .notReady(why)
        }
        switch workflows.find(key) {
        case .unknown: return .unknown(key)
        case .startsOtherwise(let workflow): return .startsOtherwise(workflow)
        case .starts(let workflow):
            // The app recommends an automation for the time of a schedule: one run for that minute.
            if let started = scheduler.externalRefusal(workflow, at: now()) { return started }
            return await run(workflow, unasked: .shortcut, limit: limit)
        }
    }

    private func run(_ workflow: Workflow, unasked: UnaskedRun, limit: Duration) async -> ExternalAnswer {
        switch runner.start(id: workflow.id, unasked: unasked) {
        case .failure(let refusal):
            return .refused(StandingProblem(refusal))
        case .success(let task):
            onStart()
            // Returns at the limit without cancelling the workflow (a task group would wait
            // for it to end, and iOS would end the intent first).
            guard let outcome = await value(of: task, within: limit) else { return .running(workflow: workflow.name) }
            return .ended(workflow: workflow.name, summary: words(outcome.summary), succeeded: outcome.status == .succeeded,
                          asSet: outcome.status == .stopped || outcome.status == .completedWithFailures)
        }
    }
}
