import Foundation
import JarvisCore

/// The owner's yes to a question, given with the button on Jarvis's own sheet.
///
/// With "Face ID before payments, purchases and account changes" on
/// (`JarvisSettings.ownerCheckBeforePaying`), a yes to such a question counts once iOS has made
/// sure that it is the owner (`OwnerCheck`): whoever holds the unlocked phone could give it, too.
/// A check that fails or is cancelled answers nothing, so the question stays open for the time it
/// has left. One check is good for one question and only while that one is open. A no needs none.
@MainActor
public final class CheckedYes {
    /// What the sheet says when a yes did not count.
    public nonisolated static let refusedText = "Not approved: iOS did not confirm that it is you."

    private let broker: HumanPromptBroker
    private let owner: OwnerCheck
    private let settings: @MainActor () -> JarvisSettings
    private let refused: @MainActor (HumanPrompt.ID?) -> Void
    /// The question that iOS's page is up for.
    private var checking: HumanPrompt.ID?

    /// `settings`: read at every yes. `refused`: the question whose yes did not count, `nil` when
    /// there is nothing (more) to say.
    public init(broker: HumanPromptBroker, owner: OwnerCheck, settings: @escaping @MainActor () -> JarvisSettings,
                refused: @escaping @MainActor (HumanPrompt.ID?) -> Void) {
        self.broker = broker
        self.owner = owner
        self.settings = settings
        self.refused = refused
    }

    /// The owner touched Approve.
    public func approve(_ prompt: HumanPrompt) {
        guard case .confirm(let id, let request) = prompt, checking != id else { return }
        let about: Set<String> = settings().needsOwnerCheck(before: request) ? ["question.\(id)"] : []
        refused(nil)
        guard !owner.isFree(about) else {
            broker.approve(id)
            return
        }
        checking = id
        Task {
            // The broker takes it for this question only, and only while it is open.
            if await owner.passes(.approval, about: about) { broker.approve(id) } else { refused(id) }
            if checking == id { checking = nil }
        }
    }
}

extension JarvisSettings {
    /// Whether the yes to `request` takes iOS's check of the owner.
    ///
    /// A question names the riskiest thing it is about. Riskier than an account change are only
    /// money, a deletion and a password; the last two may be such a change as well ("Delete
    /// account"), and then only the phone may approve them (`phoneOnly`). It says the same where
    /// the core could not read all of it: that is no reason to go without the check.
    func needsOwnerCheck(before request: ConfirmRequest) -> Bool {
        guard ownerCheckBeforePaying, let category = RiskCategoryOption(request.category) else { return false }
        return category.needsOwnerCheck || (category == .delete || category == .credential) && request.phoneOnly
    }
}
