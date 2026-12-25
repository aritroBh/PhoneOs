import Foundation
import JarvisCore

/// When the sheet of a question comes up: once the run's events have said what is asked, so that
/// its picture is there from the first moment.
///
/// A question reaches the main thread by a shorter way than the event that was sent before it. The
/// sheet came up at half height without its picture, and grew to its full height a moment later:
/// Decline and Approve moved away under the finger. (Seen on a recording of the UI tests on iOS
/// 27.) So the sheet waits for the event, but never longer than `patience`: a question that
/// stayed away would hold up the task, and it can be answered without a picture.
public struct QuestionArrival: Sendable {
    /// The event is on its way when the question comes, a few turns of the main thread behind it.
    /// A quarter of a second is long for that, and hardly noticed by the owner.
    public static let patience = Duration.milliseconds(250)

    /// What the events said is asked.
    private var announced: ConfirmRequest?

    public init() {}

    /// Takes in one event of the run. Returns whether it says what is asked.
    public mutating func take(_ event: RunEvent) -> Bool {
        guard case .update(.confirmationPending(let request)) = event else { return false }
        announced = request
        return true
    }

    /// Whether what is open (`HumanPromptBroker.pending`) can be shown now. Nothing, and a question
    /// in words, which has no picture, always can.
    public func isComplete(_ prompt: HumanPrompt?) -> Bool {
        guard case .confirm(_, let request)? = prompt else { return true }
        return request == announced
    }

    /// The question is gone. The next one has an event of its own, also when it asks the same.
    public mutating func forget() { announced = nil }
}
