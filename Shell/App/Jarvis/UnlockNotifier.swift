import Foundation
import JarvisCore
import UIKit
import UserNotifications
import JarvisKit

/// `OwnerAttention` for the app: when a run waits for something only the owner can do while
/// Jarvis is not in front — an unlock, or a step of their own (Face ID, a password, a
/// purchase) — post a local notification. Permission is never asked here (the system cannot
/// show the alert in the background or on a locked phone): `AppModel` asks in the foreground,
/// and without it nothing is posted. The notification is removed when the wait ends.
struct UnlockNotifier: OwnerAttention {
    static let identifier = "jarvis.unlock-to-continue"
    static let ownStepIdentifier = "jarvis.your-step"

    func awaitUnlock(reason: String, waitedMs: UInt64) async {
        await Self.post(Self.identifier, title: "Unlock to continue", body: reason)
    }

    func unlockWaitEnded() async {
        await Self.clear(Self.identifier)
    }

    /// The words are fixed: whoever looks at the locked phone reads them, so they name neither
    /// the app nor what is needed. They lead into Jarvis, not to the page in front: only Jarvis
    /// says where the owner would type something, and what speaks against it.
    func awaitOwner(need: OwnerNeed, waitedMs: UInt64) async {
        await Self.post(Self.ownStepIdentifier, title: "Jarvis needs you",
                        body: "The next step is one only you can do. Open Jarvis to see what it is and where.")
    }

    func ownerWaitEnded() async {
        await Self.clear(Self.ownStepIdentifier)
    }

    @MainActor
    private static func post(_ identifier: String, title: String, body: String) async {
        guard UIApplication.shared.applicationState != .active else { return }
        guard await NotificationPermission.current() == .allowed else { return }
        let center = UNUserNotificationCenter.current()
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
        try? await center.add(request)
    }

    @MainActor
    private static func clear(_ identifier: String) async {
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: [identifier])
        center.removeDeliveredNotifications(withIdentifiers: [identifier])
    }
}
