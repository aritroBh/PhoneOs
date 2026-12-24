import Foundation

/// Whether something runs on the main actor, for tests that count what holds up the screen.
/// `Thread.isMainThread` does not say it: on Linux another thread runs the main queue, and with
/// it everything of the main actor. So the queue has a mark.
enum MainQueue {
    private static let mark: DispatchSpecificKey<Bool> = {
        let key = DispatchSpecificKey<Bool>()
        DispatchQueue.main.setSpecific(key: key, value: true)
        return key
    }()

    static var isCurrent: Bool { DispatchQueue.getSpecific(key: mark) == true }
}
