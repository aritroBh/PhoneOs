import Foundation

/// What a Notify step says: the owner's words, and what the last task answered when the step
/// passes that on ("Weather: 12 degrees, rain").
public struct WorkflowNote: Sendable, Equatable {
    /// All of it.
    public let text: String
    /// The same without the answer ("Weather: Open Jarvis to read it."): an answer can hold what
    /// was on a screen, and nothing of that stands on a locked phone. Equal to `text` when there
    /// is none in it.
    public let openText: String

    public init(_ text: String, openText: String? = nil) {
        self.text = text
        self.openText = openText ?? text
    }

    /// The body of the notification. `isHiddenWhileLocked`: iOS shows it to nobody before the
    /// owner has unlocked the phone (Settings > Notifications > Show Previews > When Unlocked).
    /// Every other setting, and one that is not known, counts as read by others.
    public func body(isHiddenWhileLocked: Bool) -> String {
        // iOS reads the body like a printf format and leaves out what looks like one ("70% rain").
        (isHiddenWhileLocked ? text : openText).replacingOccurrences(of: "%", with: "%%")
    }
}
