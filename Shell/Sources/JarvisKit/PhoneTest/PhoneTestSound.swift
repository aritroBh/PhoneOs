import Foundation

/// The silent sound that keeps Jarvis running behind another app.
@MainActor
public protocol PhoneTestSound: AnyObject {
    /// Plays it from now on, until `letGo()`. When Jarvis is suspended or ended all the same, a
    /// notification calls the owner.
    func hold()
    func letGo()
    func isPlaying() async -> Bool
    /// Takes the sound away as a phone call does. Whoever holds it is expected to get it back.
    func interrupt() async
    /// Tries to start it now: 0 when it plays, else the number of iOS's error.
    func errorCode() async -> Int
}

/// The sound exactly as a task uses it (`KeepAlive`), so that the test measures what Jarvis relies
/// on and not a copy of it.
@MainActor
public final class PhoneTestKeepAlive: PhoneTestSound {
    private let keepAlive: KeepAlive
    private let audio: AudioSessionCoordinator

    public init(_ keepAlive: KeepAlive, audio: AudioSessionCoordinator) {
        self.keepAlive = keepAlive
        self.audio = audio
    }

    public func hold() { keepAlive.set(.phoneTest, true) }
    public func letGo() { keepAlive.set(.phoneTest, false) }
    public func isPlaying() async -> Bool { await audio.applied.playsSilence }
    public func interrupt() async { await audio.interrupt() }

    public func errorCode() async -> Int {
        do {
            try await audio.claim(.stayingAwake)
            return 0
        } catch {
            return (error as NSError).code
        }
    }
}
