import Foundation

/// The red line on Ask and on the Workflows tab: why the last thing the owner asked for did not
/// happen. It is there for as long as that is true and not until the next request: "Jarvis is
/// already running a task." on an idle phone sends the owner looking for one.
public struct StandingProblem: Sendable, Equatable {
    /// What has to change for it to be over.
    public enum Cause: Sendable, Equatable {
        /// A task or a workflow runs.
        case busy
        /// No model can run a task.
        case model
        /// The owner's rules cannot be used.
        case rules
        /// A change of the rules is not saved.
        case unsaved
        /// The request itself: only the next one takes it away.
        case request
    }

    public let text: String
    public let cause: Cause

    public init(_ text: String, _ cause: Cause = .request) {
        self.text = text
        self.cause = cause
    }

    public init(_ refusal: TaskCenter.Refusal) {
        let cause: Cause = switch refusal {
        case .busy, .workflowRunning: .busy
        case .modelUnavailable: .model
        case .settingsUnavailable: .rules
        case .emptyTask, .taskTooLong, .workflowUnavailable: .request
        }
        self.init(refusal.description, cause)
    }

    public init(_ refusal: WorkflowRunner.StartRefusal) {
        let cause: Cause = switch refusal {
        case .alreadyRunning, .busy: .busy
        case .modelUnavailable: .model
        case .settingsUnavailable: .rules
        case .notFound, .core: .request
        }
        self.init(refusal.description, cause)
    }

    /// Whether it is over, with what is true now: something runs, why no model can run a task, why
    /// the rules cannot be used, why a change of them is not saved.
    public func isOver(isBusy: Bool, model: String?, rules: String?, unsaved: String?) -> Bool {
        switch cause {
        case .busy: !isBusy
        case .model: model == nil
        case .rules: rules == nil
        case .unsaved: unsaved == nil
        case .request: false
        }
    }
}
