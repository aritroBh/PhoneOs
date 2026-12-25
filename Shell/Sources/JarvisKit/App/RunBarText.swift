/// What the bar in a sheet says about the run behind it.
public struct RunBarText: Sendable, Equatable {
    public let status: LiveRun.Status
    public let title: String
    /// The task or the workflow; when it is over, where its result is.
    public let detail: String

    /// `isRunning`: a task or a workflow runs. `startsSoon`: it is about to take the phone, and the
    /// owner can still stop it (`BackgroundRunning.startsAt`). `workflow`: the one whose view waits,
    /// `nil` for a task.
    @MainActor
    public init(isRunning: Bool, startsSoon: Bool = false, live: LiveRun, workflow: WorkflowRunner.Progress?) {
        let name = workflow?.workflow.name ?? live.task
        if isRunning {
            status = live.status(in: workflow)
            title = switch status {
            case .needsYou: "Jarvis needs you"
            case .locked: status.title
            default: startsSoon ? "Jarvis is about to use the iPhone" : "Jarvis is working"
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
