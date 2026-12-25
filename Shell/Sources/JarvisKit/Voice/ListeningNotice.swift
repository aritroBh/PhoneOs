import Foundation

/// Tells the owner once that Jarvis does not hear "Hey Jarvis" behind other apps any more
/// (`OwnerNotice.notListening`). iOS opens the microphone again in front only, so opening Jarvis
/// is what helps, and it is what takes the notification away.
///
/// - **Lost for good**: told at once. Taken by something that may give it back (a call, Siri, an
///   alarm): after `patience`. By then iOS has often suspended Jarvis, so the notification is left
///   with iOS when the microphone goes, and taken back when it is there again.
/// - **Ended by iOS** (or suspended) while it listened: nobody would say it. So one always waits
///   `ahead`, and is moved on as long as Jarvis lives.
/// - **Not told**: after the phone was locked, which always ends it, as the text at the switch
///   says (an owner who locks the phone fifty times a day would read it fifty times); while a run
///   goes on, which has notifications of its own; when Jarvis has not listened before.
@MainActor
final class ListeningNotice {
    /// What there is to know now.
    struct Look {
        /// Jarvis is in front, be it halfway: what it says about itself stands there.
        var isSeen: Bool
        /// The owner counts on it: the setting is on, and the phone was not locked since.
        var isExpected: Bool
        /// Something runs.
        var isBusy: Bool
        var listens: Bool
        /// It will not listen again by itself.
        var needsOwner: Bool
    }

    static let patience: Duration = .seconds(60)
    static let ahead: Duration = .seconds(600)
    /// Moving it costs iOS a little work, so seldom.
    static let movedEvery: Duration = .seconds(300)

    private let notices: OwnerNotices
    /// Jarvis listened, and since then nothing has ended it that the owner knows of.
    private var hasListened = false
    /// When iOS shows the one that waits.
    private var due: (atMs: UInt64, isLoss: Bool)?
    /// It was shown.
    private var told = false

    init(notices: OwnerNotices) { self.notices = notices }

    func follow(_ look: Look, atMs now: UInt64) {
        if let due, now >= due.atMs { (self.due, told) = (nil, true) }
        if look.listens { hasListened = true }
        if look.isSeen {
            // Whoever posted it: a Jarvis that iOS has ended since, too.
            notices.remove(.notListening)
            (due, told) = (nil, false)
        } else if !look.isExpected {
            hasListened = false
            takeBack()
        } else if look.isBusy || !hasListened {
            takeBack()
        } else if look.listens {
            // It is there again although it was told, or was about to be.
            if told || due?.isLoss == true { return takeBack() }
            if let due, due.atMs &- now > (Self.ahead - Self.movedEvery).wholeMilliseconds { return }
            post(after: Self.ahead, isLoss: false, now)
        } else if told {
            return
        } else if look.needsOwner {
            notices.post(.notListening)
            (due, told) = (nil, true)
        } else if due?.isLoss != true {
            post(after: Self.patience, isLoss: true, now)
        }
    }

    private func post(after delay: Duration, isLoss: Bool, _ now: UInt64) {
        notices.post(.notListening, after: delay)
        due = (now &+ delay.wholeMilliseconds, isLoss)
    }

    private func takeBack() {
        guard told || due != nil else { return }
        notices.takeBack(.notListening)
        (due, told) = (nil, false)
    }
}
