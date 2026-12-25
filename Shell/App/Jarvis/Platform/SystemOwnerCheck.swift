import Foundation
import LocalAuthentication
import JarvisKit

/// Face ID, Touch ID or the passcode, on a page that iOS draws.
@MainActor
final class SystemOwnerCheck: OwnerCheckPort {
    /// Kept while the page is up (it goes with the context). A new one each time: iOS keeps a yes
    /// in the one it was given to.
    private var context: LAContext?

    // A simulator has no passcode to set. Whatever its page would take, a test that runs the app
    // itself would wait at it for nobody.
    #if targetEnvironment(simulator)
    private static let isSimulator = true
    #else
    private static let isSimulator = false
    #endif

    var hasPasscode: Bool {
        guard !Self.isSimulator else { return false }
        var why: NSError?
        if LAContext().canEvaluatePolicy(.deviceOwnerAuthentication, error: &why) { return true }
        // Any other reason is none to go on without the owner: iOS is asked then, and says no.
        return why?.code != LAError.passcodeNotSet.rawValue
    }

    func isOwner(_ reason: String) async -> Bool {
        let context = LAContext()
        self.context = context
        defer { self.context = nil }
        return await withCheckedContinuation { answer in
            context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { isOwner, _ in
                answer.resume(returning: isOwner)
            }
        }
    }
}

/// The playground's phone has no passcode: a test meets no page of iOS. With
/// `-jarvis-owner-refuses` it has one, and iOS says that it is not the owner.
struct PlaygroundOwnerCheck: OwnerCheckPort {
    var refuses: Bool
    var hasPasscode: Bool { refuses }
    func isOwner(_ reason: String) async -> Bool { false }
}
