import Foundation
import JarvisCore
import Observation

/// What the run view draws: the state of the run and the Live view's timeline.
///
/// Whoever reads one of the properties is drawn again when it is set, so they are set only when
/// they changed, all in the same turn: one drawing for an event at most, none for an event that
/// changes nothing on the screen. While `isHeld` (Jarvis is in the background and nobody sees
/// it) the events are taken in and nothing is set; `release()` then shows where the run stands
/// in one go. iOS ends background apps that compute too much, and drawing for nobody is the
/// easiest part to leave out.
@MainActor
@Observable
public final class RunScreen {
    public private(set) var live = LiveRun()
    public private(set) var timeline = CoreViewerTimeline.empty
    /// The core's picture of the confirmation that is open (the approval sheet).
    public private(set) var approvalTarget: CoreApprovalTarget?
    /// The Live view's logic; a new one for every run.
    public private(set) var viewer = LiveViewModel()
    /// The workflow run this task belongs to; `nil` for a task of its own and for the empty view.
    public private(set) var workflowRun: String?

    /// What a task has found.
    public struct Answer: Sendable, Equatable {
        public let task: String
        public let text: String
    }

    /// What the tasks right before this one found, oldest first, when this one waited for them
    /// (`WaitingRequests`): it took the page with their results before the owner could read them.
    public private(set) var before: [Answer] = []

    /// Where the run stands, also while nothing is shown.
    @ObservationIgnored private var newest = LiveRun()
    @ObservationIgnored private var log = RunLog()
    @ObservationIgnored public private(set) var isHeld = false

    public init() {}

    /// A run starts, or its view goes: `run` with the empty Live view `viewer`
    /// (`JarvisCoordinator.makeLiveView`: one made without the app's own ids would show
    /// Jarvis's own screen, here and on the devices that watch). `workflowRun`: the one the task
    /// is a step of. `follows`: it waited for the run whose page this is.
    public func reset(to run: LiveRun = LiveRun(), of workflowRun: String? = nil, viewer: LiveViewModel, follows: Bool = false) {
        let answers = follows ? before + [answer].compactMap { $0 } : []
        if before != answers { before = answers }
        newest = run
        log = RunLog()
        self.viewer = viewer
        if self.workflowRun != workflowRun { self.workflowRun = workflowRun }
        show()
    }

    /// Whether the page of `workflow` shows this task: a step of it that runs, or the one that ran
    /// last, to play again. Not a task of its own that began over that page, nothing of a run the
    /// owner has left, and no task that never got to a step: there is nothing to look at.
    public func belongs(to workflow: WorkflowRunner.Progress) -> Bool {
        workflowRun == workflow.runId && (live.result == nil || !live.steps.isEmpty)
    }

    /// One event of the run. `feed` hands it to the Live view and says whether that changed (while
    /// remote control is on the same call streams it to the devices that watch).
    public func apply(_ event: RunEvent, feed: (LiveViewModel, RunEvent) -> Bool = { $0.apply($1) }) {
        newest.apply(event)
        log.apply(event, steps: newest.steps.count)
        _ = feed(viewer, event)
        show()
    }

    private var answer: Answer? {
        guard let summary = newest.result?.outcome.summary, TaskRecord.isAnswer(summary) else { return nil }
        return Answer(task: newest.task, text: summary)
    }

    /// What Jarvis did in this run so far, what it asked and what the owner answered, for the
    /// task's page in Activity (`JarvisCoordinator.keepLog`).
    public func log(appName: (String) -> String) -> [RunLog.Line] {
        log.lines(steps: newest.shownSteps(captions: viewer.timeline.steps.map(\.caption)), appName: appName)
    }

    /// Nothing is shown from now on.
    public func hold() { isHeld = true }

    /// Shows where the run stands, and every change from now on.
    public func release() {
        isHeld = false
        show()
    }

    private func show() {
        guard !isHeld else { return }
        if live != newest { live = newest }
        let timeline = viewer.timeline
        if self.timeline != timeline { self.timeline = timeline }
        let target = viewer.approvalTarget
        if approvalTarget != target { approvalTarget = target }
    }
}
