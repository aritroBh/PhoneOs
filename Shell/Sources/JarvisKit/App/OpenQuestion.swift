import Foundation

/// What Jarvis asks, as the screens show it: with its sheet, or, once the owner has swiped the sheet
/// down to look something up first, as the row "Jarvis waits for your answer" on every page.
///
/// Putting a question aside answers nothing and ends nothing. It stays open where it was asked
/// (`HumanPromptBroker`), with the time it had left, and nobody else sees a difference: not the
/// notification, not the Live Activity, not a paired device. Only the buttons of the sheet answer
/// it, and only Stop ends the task. None of this is kept: after a restart no question is open.
public struct OpenQuestion: Sendable, Equatable {
    /// The question that is open, put aside or not.
    public private(set) var prompt: HumanPrompt?
    /// The owner put it aside.
    public private(set) var isAside = false

    public init() {}

    /// The one whose sheet is up.
    public var onSheet: HumanPrompt? { isAside ? nil : prompt }

    /// Takes in what is open now (`HumanPromptBroker.pending`). Every question comes up with its
    /// sheet: a second one, and one that is asked anew after a lock.
    public mutating func follow(_ pending: HumanPrompt?) {
        guard pending != prompt else { return }
        prompt = pending
        isAside = false
    }

    /// The sheet of question `id` has gone and nobody touched a button on it. Nothing when another
    /// one is open by now: a sheet can report its end late.
    public mutating func putAside(_ id: HumanPrompt.ID) {
        guard prompt?.id == id else { return }
        isAside = true
    }

    /// The owner touched the row, or Jarvis's notification.
    public mutating func bringBack() { isAside = false }
}

/// What the owner has typed into the sheet of a question in words and not sent yet: it is there
/// again when they bring the question back, and never under another question.
public struct AnswerDraft: Sendable, Equatable {
    private var question: HumanPrompt.ID?
    private var typed = ""

    public init() {}

    public func words(for id: HumanPrompt.ID) -> String { question == id ? typed : "" }

    public mutating func keep(_ words: String, for id: HumanPrompt.ID) { (question, typed) = (id, words) }
}
