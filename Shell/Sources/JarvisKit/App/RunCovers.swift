import Foundation

/// Which view covers the tabs, from what `TaskCenter` reports: a task's run view (it stays with
/// the result until the owner leaves it), a workflow's (the same), or the Away screen. The newest
/// run is in front, and any run is in front of the Away screen; its result is behind it (`darken`).
public struct RunCovers: Sendable, Equatable {
    public enum Cover: Sendable, Equatable {
        case task, workflow
        /// The black screen of Away mode, or its explanation.
        case away
    }

    /// A task runs, or its result has not been left.
    public private(set) var task = false
    /// A workflow runs, or its outcome has not been left.
    public private(set) var workflow = false
    /// Away mode is on, or explained.
    public private(set) var away = false
    /// The black screen lies over the result of a run that ended in Away mode.
    public private(set) var isDark = false

    public init() {}

    /// The view in front, if any.
    public var shown: Cover? { isDark ? .away : task ? .task : workflow ? .workflow : away ? .away : nil }
    /// The view in front, or the one that was last: what a cover on its way out still shows.
    public private(set) var last: Cover = .task

    public mutating func apply(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session):
            // A workflow's own task is shown inside the workflow's view.
            if session.origin.workflow == nil { show(.task) }
        case .workflowStarted:
            show(.workflow)
        case .session, .sessionFinished, .workflowFinished,
             .sessionRefused, .workflowRefused:
            // A start that came to nothing leaves what was in front.
            break
        }
    }

    /// Brings the view of what runs to the front (it started, or the owner tapped a
    /// notification about it), or the Away screen, which stays behind a run.
    public mutating func show(_ cover: Cover) {
        defer { last = cover }
        switch cover {
        case .task:
            task = true
            isDark = false
        case .workflow:
            workflow = true
            isDark = false
            // A finished task's result may still be open. It would cover the workflow, and
            // while the workflow uses the live run the result is gone from it anyway (it is in
            // Activity). No task can be running here: a workflow does not start beside one.
            task = false
        case .away:
            away = true
        }
    }

    /// The run has ended and Away mode goes on: nobody is there to read the result. It is there
    /// when the owner leaves Away mode.
    public mutating func darken() {
        guard away else { return }
        isDark = true
        last = .away
    }

    /// The owner left `cover`.
    public mutating func leave(_ cover: Cover) {
        defer { last = shown ?? last }
        switch cover {
        case .task: task = false
        case .workflow: workflow = false
        case .away: (away, isDark) = (false, false)
        }
    }
}

extension LiveRun {
    /// The buttons under the run view.
    public enum Controls: Sendable, Equatable {
        case stop
        /// "New task", and "Run again" when there is something to run again.
        case leave(runAgain: Bool)
    }

    /// `isBusy`: whether something runs (`TaskCenter.isBusy`). It decides, not what this value
    /// has seen of the run: a view with nothing running can always be left.
    public func controls(isBusy: Bool) -> Controls {
        isBusy ? .stop : .leave(runAgain: !task.isEmpty)
    }
}
