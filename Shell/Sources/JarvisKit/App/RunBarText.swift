/// What the bar in a sheet says about the run behind it.
public struct RunBarText: Sendable, Equatable {
    public let status: LiveRun.Status
    public let title: String
    /// The task or the workflow; when it is over, where its result is.
    public let detail: String

    /// `isRunning`: a task or a workflow runs. `workflow`: the one whose view waits, `nil` for a
    /// task.
    @MainActor
    public init(isRunning: Bool, live: LiveRun, workflow: WorkflowRunner.Progress?) {
        let name = workflow?.workflow.name ?? live.task
        if isRunning {
            // Between a workflow's steps there is no session, but it works.
            status = live.isRunning ? live.status : .driving
            title = switch status {
            case .needsYou: "Jarvis needs you"
            case .locked: status.title
            default: "Jarvis is working"
            }
            detail = name
        } else {
            let good = workflow.map { $0.outcome?.status == .succeeded } ?? (live.status == .done)
            status = good ? .done : .stopped
            title = good ? "Jarvis is done" : "Jarvis has stopped"
            detail = name.isEmpty ? "Close this to see the result." : "\(name). Close this to see the result."
        }
    }
}
