extension LiveRun {
    /// Where the whole run stands when this is the task that `workflow` runs now. The workflow's
    /// own question waits for the owner as a task's does; between its steps no task runs, but it
    /// works.
    public func status(in workflow: WorkflowRunner.Progress?) -> Status {
        if case .asking? = workflow?.activity { return .needsYou }
        return isRunning ? status : .driving
    }

    /// It waits for something that only the owner can do on the phone: the unlock, or Face ID in
    /// an app. A card says so.
    public var waitsForOwner: Bool { isRunning && (status == .locked || ownerReason != nil) }
}

/// What a workflow does now, in one line for its page.
public struct WorkflowNow: Sendable, Equatable {
    public let status: LiveRun.Status
    public let text: String

    /// `live`: the task that the workflow runs now, or the last one.
    public init(_ progress: WorkflowRunner.Progress, live: LiveRun) {
        let status = live.status(in: progress)
        self.status = status
        text = switch progress.activity {
        case .starting: "Starting…"
        case .session(let task):
            switch status {
            case .locked: status.title
            case .needsYou: "Needs you: \(task)"
            default: "Doing: \(task)"
            }
        case .asking(let question): "Asking you: \(question)"
        case .notifying(let text): "Notifying: \(text)"
        case .waiting: "Waiting…"
        case .finished: "Finished"
        }
    }
}
