import Foundation
@testable import JarvisKit

/// iOS's check of the owner, as the test says. At first the phone has no passcode.
@MainActor
final class FakeOwner: OwnerCheckPort {
    var hasPasscode = false
    /// What iOS answers.
    var isThere = false
    /// What iOS's page said, one entry a question.
    private(set) var asked: [String] = []
    /// Runs while the page is up.
    var whileAsked: (@MainActor () async -> Void)?

    func isOwner(_ reason: String) async -> Bool {
        asked.append(reason)
        await whileAsked?()
        return isThere
    }

    /// From now on the phone has a passcode, and it is the owner who is asked, or not.
    func locks(isThere: Bool) {
        hasPasscode = true
        self.isThere = isThere
    }
}
