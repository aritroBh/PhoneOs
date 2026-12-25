import Foundation
import JarvisCore
import Synchronization

/// The microphone as the wake-word engine needs it. The app's is `Microphone`
/// (App/Jarvis/Platform/VoiceAdapters.swift); tests play recordings.
public protocol WakeMicrophone: Sendable {
    /// Asks for what listening needs (the microphone, and speech recognition for the words
    /// that follow), once each; whether both are allowed.
    func authorize() async -> Bool
    /// Starts giving the microphone's sound to `sound` for arming `id`: 16 kHz mono, 16-bit
    /// little endian, in pieces of any length, one at a time and in order, on any thread.
    /// `failed` is called (once) when the microphone stops by itself.
    func startWake(id: UInt64, sound: @escaping @Sendable (Data) -> Void,
                   failed: @escaping @Sendable (String) -> Void) throws
    /// Stops it. `hearFrom`: the phrase was heard; whoever listens next (the recogniser)
    /// should hear from this second of the arming's sound on: the phrase, and a request said in
    /// the same breath.
    func stopWake(id: UInt64, hearFrom: Double?)
}

/// The phrase in the engine's sound.
public struct HeardPhrase: Sendable, Equatable {
    /// About its end, in seconds since `restart()`.
    public var at: Double
    /// The engine can be believed alone.
    public var sure: Bool

    public init(at: Double, sure: Bool) {
        self.at = at
        self.sure = sure
    }
}

/// The engine as `KeywordWakeWord` uses it (`JarvisWake`, the core's; tests may stand in).
public protocol WakeEngine: Sendable {
    /// The next sound; where the phrase was heard in it.
    func hear(_ sound: Data) throws -> [HeardPhrase]
    func restart() throws
}

extension JarvisWake: WakeEngine {
    public func hear(_ sound: Data) throws -> [HeardPhrase] {
        try feed(pcm: sound).map { HeardPhrase(at: $0.atSeconds, sure: $0.sure) }
    }
    public func restart() throws { try reset() }
}

/// The wake word as a small keyword engine on this phone (`core/jarvis-wake`): it hears the
/// microphone and reports "Hey Jarvis", without words. The speech recogniser runs only after
/// that, for the phrase once more and what is said next.
///
/// - The sound goes from the microphone to the engine in memory and is dropped there; nothing
///   is written, logged or sent.
/// - The engine runs on its own queue, never on the microphone's: a slow moment never holds
///   the sound up. Should it fall `maxPieces` behind, the oldest sound is given up.
/// - On a detection the core disarms it and starts the recogniser, which is given what was said
///   after the phrase; when the engine was not sure, from shortly before the phrase on
///   (`WakeMicrophone.stopWake`). When the core lets one pass (Jarvis is covered, an answer
///   still echoes) it goes on listening.
/// - Where the engine cannot run (it caught an internal error), `fallback` listens instead:
///   the recogniser as the wake word, as before the engine existed. In front only: behind other
///   apps it would write down for hours what is said in the room, and cost the battery for it.
public final class KeywordWakeWord: WakeWordDetecting {
    private struct State {
        /// Made for the first arming (`make`).
        var engine: (any WakeEngine)?
        /// The arming that listens.
        var armed: UInt64?
        /// Seconds of sound given to the engine in this arming.
        var sound = 0.0
        /// The phrase last heard in it.
        var heard: HeardPhrase?
        /// The fallback listens for the current arming.
        var fellBack = false
        var engineWorks = true
        /// Pieces given to the queue and not heard yet.
        var behind = 0
        /// Another app is in front.
        var isBehindAnotherApp = false
    }

    static let onlyInFront = "Behind other apps Jarvis cannot hear \u{201C}Hey Jarvis\u{201D} until you close it and open it again."

    /// When the engine is not sure, the recogniser hears from this long before the end of the
    /// phrase on: the core looks for the name in its text. People take half a second to a second
    /// for the phrase. When the engine is sure, it hears from the end of the phrase on, because
    /// then it gets the request right more often (core/jarvis-wake/measure/README.md).
    static let lead = 1.6
    /// The core answers a detection within milliseconds; a phrase longer ago than this is not
    /// why the wake word was disarmed.
    static let fresh = 1.0
    /// About five seconds of sound at the usual 100 ms a piece.
    static let maxPieces = 50

    private let make: @Sendable () -> (any WakeEngine)?
    private let microphone: any WakeMicrophone
    private let fallback: (any WakeWordDetecting)?
    private let queue = DispatchQueue(label: "dev.jarvis.wake", qos: .userInitiated)
    private let state = Mutex(State())
    private let stream: AsyncStream<WakeWordEvent>
    private let sink: AsyncStream<WakeWordEvent>.Continuation

    /// `engine` is made for the first arming, not here: its network is 3 MB, and Jarvis's first
    /// screen does not wait for it.
    public init(engine: @autoclosure @escaping @Sendable () -> (any WakeEngine)?, microphone: any WakeMicrophone,
                fallback: (any WakeWordDetecting)? = nil) {
        make = engine
        self.microphone = microphone
        self.fallback = fallback
        (stream, sink) = AsyncStream.makeStream(of: WakeWordEvent.self)
        if let fallback {
            // The fallback's reports carry the arming's id like the engine's.
            let sink = sink
            let events = fallback.events()
            Task { for await event in events { sink.yield(event) } }
        }
    }

    deinit { sink.finish() }

    public func events() -> AsyncStream<WakeWordEvent> { stream }

    /// The engine listens (false: the fallback does, or nothing).
    public var usesEngine: Bool { state.withLock { $0.engineWorks } }

    public func arm(id: UInt64) async {
        // Armed before the permission await, so a `disarm(id)` in that window wins.
        let works = state.withLock { s in
            s.armed = id
            s.sound = 0
            s.heard = nil
            s.fellBack = false
            return s.engineWorks
        }
        guard works else {
            await fall(back: id)
            return
        }
        // On the engine's queue, after everything still queued from an earlier arming.
        let ready: Bool = await withCheckedContinuation { done in
            queue.async { done.resume(returning: self.restartEngine()) }
        }
        guard isArmed(id) else { return }
        guard ready else {
            state.withLock { $0.engineWorks = false }
            await fall(back: id)
            return
        }
        let allowed = await microphone.authorize()
        guard isArmed(id) else { return }
        guard allowed else {
            fail(id, "Speech recognition or the microphone is not allowed.")
            return
        }
        do {
            try microphone.startWake(
                id: id,
                sound: { [weak self] sound in self?.received(sound, id: id) },
                failed: { [weak self] reason in self?.fail(id, reason) }
            )
        } catch {
            fail(id, "The microphone could not start (\(error.localizedDescription)).")
            return
        }
        // Disarmed while it started: take it down again.
        if !isArmed(id) { microphone.stopWake(id: id, hearFrom: nil) }
    }

    public func disarm(id: UInt64) async {
        let (mine, heard, fellBack) = state.withLock { s in
            guard s.armed == id else { return (false, HeardPhrase?.none, false) }
            s.armed = nil
            let heard = s.heard.flatMap { s.sound - $0.at <= Self.fresh ? $0 : nil }
            return (true, heard, s.fellBack)
        }
        guard mine else { return }
        if fellBack {
            await fallback?.disarm(id: id)
        } else {
            microphone.stopWake(id: id, hearFrom: heard.map { $0.sure ? $0.at : max(0, $0.at - Self.lead) })
        }
    }

    public func setBehindAnotherApp(_ yes: Bool) {
        let id = state.withLock { s in
            s.isBehindAnotherApp = yes
            return yes && s.fellBack ? s.armed : nil
        }
        guard let id else { return }
        fail(id, Self.onlyInFront)
        Task { [fallback] in await fallback?.disarm(id: id) }
    }

    /// On the queue: the engine has forgotten what it heard; false when there is none.
    private func restartEngine() -> Bool {
        if state.withLock({ $0.engine == nil }) {
            let made = make()
            state.withLock { $0.engine = made }
        }
        guard let engine = state.withLock({ $0.engine }) else { return false }
        return (try? engine.restart()) != nil
    }

    private func isArmed(_ id: UInt64) -> Bool {
        state.withLock { $0.armed == id }
    }

    /// The microphone's sound, on its queue: handed on at once.
    private func received(_ sound: Data, id: UInt64) {
        let take = state.withLock { s in
            guard s.armed == id, s.behind < Self.maxPieces else { return false }
            s.behind += 1
            // Two bytes a sample.
            s.sound += Double(sound.count) / 32_000
            return true
        }
        guard take else { return }
        queue.async { [weak self] in self?.hear(sound, id: id) }
    }

    private func hear(_ sound: Data, id: UInt64) {
        defer { state.withLock { $0.behind -= 1 } }
        guard let engine = state.withLock({ $0.armed == id ? $0.engine : nil }) else { return }
        do {
            guard let heard = try engine.hear(sound).last else { return }
            let mine = state.withLock { s in
                guard s.armed == id else { return false }
                s.heard = heard
                return true
            }
            if mine { sink.yield(.detected(id: id, sure: heard.sure)) }
        } catch {
            // The engine caught an internal error and does not run again. The core arms the
            // wake word anew after its delay, and then the fallback listens.
            state.withLock { $0.engineWorks = false }
            microphone.stopWake(id: id, hearFrom: nil)
            fail(id, "The wake-word engine stopped (\(CoreErrorMessage(error).message)).")
        }
    }

    private func fail(_ id: UInt64, _ reason: String) {
        let mine = state.withLock { s in
            guard s.armed == id else { return false }
            s.armed = nil
            return true
        }
        if mine { sink.yield(.failed(id: id, reason: reason)) }
    }

    private func fall(back id: UInt64) async {
        guard let fallback else {
            fail(id, "The wake-word engine is not available.")
            return
        }
        let (still, isBehind) = state.withLock { s in
            guard s.armed == id else { return (false, false) }
            s.fellBack = !s.isBehindAnotherApp
            return (true, s.isBehindAnotherApp)
        }
        guard still else { return }
        guard !isBehind else {
            fail(id, Self.onlyInFront)
            return
        }
        await fallback.arm(id: id)
        // Disarmed while it started.
        if !isArmed(id) { await fallback.disarm(id: id) }
    }
}
