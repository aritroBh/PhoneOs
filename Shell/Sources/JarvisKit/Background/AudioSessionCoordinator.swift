import Foundation
import Synchronization

// One owner of the phone's audio session. An app has a single `AVAudioSession`; voice needs
// it to listen and to speak, staying awake needs it to play silence, and each of them on its
// own would switch the other off. Here each says what it needs (`AudioClaim`), and the
// coordinator puts the session in the one state that serves all of them.

/// What the audio session is needed for.
public enum AudioClaim: String, Sendable, CaseIterable {
    /// The microphone: push to talk, the wake word, the stop words while a voice task runs.
    /// Speech is covered too.
    case voiceListening
    /// The microphone with the owner's setting to listen while other apps are used: their
    /// sound goes on.
    case voiceListeningBesideOthers
    /// Jarvis says something while nothing listens.
    case voiceSpeaking
    /// iOS must not suspend Jarvis (`KeepAlive`).
    case stayingAwake
}

/// The one state the audio session is put in.
public struct AudioSessionConfiguration: Sendable, Equatable {
    public enum Category: String, Sendable {
        case playback
        case playAndRecord
    }

    /// The options used, a subset of `AVAudioSession.CategoryOptions`.
    public struct Options: OptionSet, Sendable, Hashable {
        public let rawValue: Int
        public init(rawValue: Int) { self.rawValue = rawValue }
        /// Other apps' sound goes on beside Jarvis's.
        public static let mixWithOthers = Options(rawValue: 1 << 0)
        /// Other apps' sound goes on, lowered while Jarvis's session is active (iOS mixes
        /// with this option as well).
        public static let duckOthers = Options(rawValue: 1 << 1)
        /// With `playAndRecord`: the loudspeaker, not the receiver at the ear.
        public static let defaultToSpeaker = Options(rawValue: 1 << 2)
        /// With `playAndRecord`: sound may go to Bluetooth headphones (the microphone stays the
        /// phone's). Without it Jarvis reads an answer out of the loudspeaker although the owner
        /// wears them, and other apps' music leaves them as long as Jarvis listens.
        public static let allowBluetoothA2DP = Options(rawValue: 1 << 3)
    }

    public var category: Category
    public var options: Options
    public var isActive: Bool
    /// Silence is played: iOS suspends an app in the background unless it plays sound.
    public var playsSilence: Bool

    public init(category: Category, options: Options, isActive: Bool, playsSilence: Bool) {
        self.category = category
        self.options = options
        self.isActive = isActive
        self.playsSilence = playsSilence
    }

    /// Nothing needs the session.
    public static let inactive = AudioSessionConfiguration(category: .playback, options: [], isActive: false,
                                                           playsSilence: false)

    /// Whether other apps' sound goes on beside it. iOS also lets only such a session become
    /// active while the app is in the background.
    public var mixes: Bool { !options.isDisjoint(with: [.mixWithOthers, .duckOthers]) }

    /// What an active session does to other apps' sound, from the least to the most.
    enum Toll: Int, Comparable {
        case none, lowered, stopped
        static func < (a: Toll, b: Toll) -> Bool { a.rawValue < b.rawValue }
    }

    var toll: Toll {
        !isActive || options.contains(.mixWithOthers) ? .none : options.contains(.duckOthers) ? .lowered : .stopped
    }

    /// The state that serves every claim:
    ///
    /// | Claims | Category | Other apps' sound |
    /// |---|---|---|
    /// | listening (with anything) | play and record, loudspeaker or headphones | stops |
    /// | listening beside other apps | play and record, loudspeaker or headphones | goes on unchanged |
    /// | speaking (without listening) | playback | goes on, lowered |
    /// | staying awake alone | playback | goes on unchanged |
    ///
    /// Silence is played whenever staying awake is claimed, also while voice uses the
    /// session: between two recognitions the microphone is off, and nothing else would keep
    /// iOS from suspending Jarvis.
    public static func serving(_ claims: Set<AudioClaim>) -> AudioSessionConfiguration {
        guard !claims.isEmpty else { return .inactive }
        let awake = claims.contains(.stayingAwake)
        if claims.contains(.voiceListening) {
            return AudioSessionConfiguration(category: .playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP],
                                             isActive: true, playsSilence: awake)
        }
        if claims.contains(.voiceListeningBesideOthers) {
            return AudioSessionConfiguration(category: .playAndRecord,
                                             options: [.defaultToSpeaker, .allowBluetoothA2DP, .mixWithOthers],
                                             isActive: true, playsSilence: awake)
        }
        if claims.contains(.voiceSpeaking) {
            return AudioSessionConfiguration(category: .playback, options: [.duckOthers], isActive: true,
                                             playsSilence: awake)
        }
        return AudioSessionConfiguration(category: .playback, options: [.mixWithOthers], isActive: true,
                                         playsSilence: awake)
    }
}

/// What the system reports about the session.
public enum AudioSystemEvent: Sendable, Equatable {
    /// A call, Siri, an alarm or another app took the session: iOS has deactivated ours and
    /// stopped its sound.
    case interruptionBegan
    /// It is over; `shouldResume` is the system's hint. iOS does not promise to report it.
    case interruptionEnded(shouldResume: Bool)
    /// The output went away in a way that should stop speech (headphones unplugged).
    case routeChanged
    /// Another output is in use (headphones, a car, the loudspeaker again). That can stop a
    /// player without a report, and the player can go on saying that it plays.
    case outputChanged
    /// The silence may have stopped by itself.
    case silenceStopped
    /// The system's audio service restarted: the session and every player are gone.
    case servicesReset
}

/// The phone's audio session and the player of the silence, as plain steps. The app's
/// adapter is `AVAudioSession`; it decides nothing.
public protocol AudioSessionPort: Sendable {
    /// What the system reports, in order (one stream for the port's life).
    func events() -> AsyncStream<AudioSystemEvent>
    func setCategory(_ category: AudioSessionConfiguration.Category, options: AudioSessionConfiguration.Options) throws
    func activate() throws
    /// Deactivates the session and tells the apps it silenced that they may go on.
    func deactivate() throws
    /// Starts (or starts again) the silence.
    func startSilence() throws
    func stopSilence()
    /// What the player says about itself. It can say so for a while after its sound has ended.
    var isPlayingSilence: Bool { get }
    /// Where the player is in its sound, in seconds. It moves while the sound really plays; two
    /// looks up to some seconds apart find it at different places.
    var silencePosition: TimeInterval { get }
    /// Whether another app plays sound now.
    var isOtherAudioPlaying: Bool { get }
}

/// The one owner of the audio session: claims in, one configuration out.
///
/// - `claim` throws when the session cannot be put in the state the claim needs. A claim
///   that threw is not held, and the claims that were held before it are served again: a
///   microphone iOS refuses does not cost Jarvis the silence that keeps it running.
/// - **An interruption ends every claim** (iOS has taken the session): whoever still needs it
///   claims it again. Voice does so when the core asks for the session again, `KeepAlive` when
///   the interruption ends and every few seconds until then (iOS does not promise to report
///   the end). A claim that succeeds meanwhile says nothing about the others: silence that
///   mixes may be allowed during a call, the microphone is not.
/// - Other apps' sound that voice stopped or lowered is told to go on when voice ends, also when
///   Jarvis stays awake: only a deactivation tells them, so the session is deactivated for a
///   moment and activated again. Not in the background: iOS may refuse the activation there,
///   and the run would end for a song. They go on when Jarvis is in front again or nothing
///   needs the session any more (seconds after the run).
///
/// The port's calls block for a moment (`setActive` waits for the audio service), so they run
/// on this actor and never on the main thread; being plain calls inside the actor, two
/// changes never overlap.
public actor AudioSessionCoordinator {
    /// What claimants are told, after the coordinator's own state has followed.
    public enum Event: Sendable, Equatable {
        /// The session was taken, and with it the claims held until then.
        case interruptionBegan(ended: Set<AudioClaim>)
        /// The session can be claimed again.
        case interruptionEnded(shouldResume: Bool)
        case routeChanged
        /// The session could not be kept in the state these claims need: they have ended.
        case lost(Set<AudioClaim>)
    }

    public private(set) var claims: Set<AudioClaim> = []
    /// The state the session is in, as far as the port's answers tell.
    public private(set) var applied = AudioSessionConfiguration.inactive

    private let port: any AudioSessionPort
    private let clock: any MonotonicClock
    /// Where the silence was at the last look, and when that was.
    private var looked: (position: TimeInterval, atMs: UInt64)?
    /// Two looks closer together than this say nothing: a player moves on in steps, a piece of
    /// sound at a time.
    static let lookApart: Duration = .milliseconds(300)
    /// What was done to other apps' sound since the last deactivation, which is what ends it.
    private var owed = AudioSessionConfiguration.Toll.none
    private var inFront = true
    /// Only the silence was started anew, and it has not been seen to move since.
    private var isRestarted = false
    /// Between a reported interruption and its end.
    private var interrupted = false
    private var pump: Task<Void, Never>?
    /// Continuations of `events()`; behind a lock because a subscriber registers from
    /// anywhere, without waiting for the actor.
    private let subscribers = Mutex<[Int: AsyncStream<Event>.Continuation]>([:])
    private let nextSubscriber = Mutex(0)

    public init(port: any AudioSessionPort, clock: any MonotonicClock = SystemMonotonicClock()) {
        self.port = port
        self.clock = clock
    }

    deinit {
        pump?.cancel()
        subscribers.withLock { $0.values.forEach { $0.finish() } }
    }

    /// Starts reading the system's reports (once; later calls do nothing).
    public func start() {
        guard pump == nil else { return }
        let reports = port.events()
        pump = Task { [weak self] in
            for await report in reports {
                guard let self else { return }
                await self.handle(report)
            }
        }
    }

    /// The events from now on, in order, for one more listener.
    public nonisolated func events() -> AsyncStream<Event> {
        let (stream, sink) = AsyncStream.makeStream(of: Event.self)
        let id = nextSubscriber.withLock { next -> Int in
            defer { next += 1 }
            return next
        }
        subscribers.withLock { $0[id] = sink }
        sink.onTermination = { [weak self] _ in
            self?.subscribers.withLock { _ = $0.removeValue(forKey: id) }
        }
        return stream
    }

    public func holds(_ claim: AudioClaim) -> Bool { claims.contains(claim) }

    /// Whether voice has the microphone, in front or beside other apps.
    public var isListening: Bool { claims.contains(.voiceListening) || claims.contains(.voiceListeningBesideOthers) }

    /// Whether another app plays sound now.
    public var isOtherAudioPlaying: Bool { port.isOtherAudioPlaying }

    /// Holds `claim` and puts the session in the state all held claims need. Throws, and does
    /// not hold it, when iOS refuses.
    public func claim(_ claim: AudioClaim) throws {
        claims.insert(claim)
        do {
            try apply()
        } catch {
            claims.remove(claim)
            serveTheRest()
            throw error
        }
    }

    /// Gives claims back; the session follows the ones that are left.
    public func release(_ released: AudioClaim...) {
        let before = claims
        claims.subtract(released)
        guard claims != before else { return }
        serveTheRest()
    }

    /// Whether Jarvis is in front with nothing over it: only there the session is deactivated
    /// for a moment to let other apps' sound go on.
    public func setInFront(_ new: Bool) {
        guard new != inFront else { return }
        inFront = new
        if new, !claims.isEmpty, owed > .none { serveTheRest() }
    }

    /// Applies everything again for the held claims, with a new player whatever the old one says
    /// about itself. After iOS suspended Jarvis the session may be gone without a report.
    public func reapply() {
        guard !claims.isEmpty else { return }
        port.stopSilence()
        applied.isActive = false
        serveTheRest()
    }

    /// Whether the silence that should play does play; when not, everything is applied again
    /// with a new player. `KeepAlive` asks on every beat: a player can stop without a report and
    /// go on saying that it plays (headphones, a car), and a Jarvis that only believes it plays
    /// is suspended seconds later. So its position is looked at too: it must have moved.
    public func check() {
        guard applied.playsSilence else { return }
        let (position, now) = (port.silencePosition, clock.nowMs())
        var stands = false
        if let last = looked {
            guard now &- last.atMs >= Self.lookApart.wholeMilliseconds || !port.isPlayingSilence else { return }
            stands = position == last.position
        }
        looked = (position, now)
        guard stands || !port.isPlayingSilence else {
            isRestarted = false
            return
        }
        restartSilence()
    }

    /// The silence stopped, or may have: a new player. That the session went with it nobody has
    /// said, so everything is applied again too, except while Jarvis listens behind another app.
    /// A microphone goes on there and iOS lets none begin, so the session it runs in is left alone
    /// unless the new player does not help.
    private func restartSilence() {
        if isListening, !inFront, applied.isActive, !isRestarted {
            isRestarted = true
            looked = nil
            port.stopSilence()
            if (try? port.startSilence()) != nil { return }
        }
        isRestarted = false
        reapply()
    }

    /// Ends everything as an interruption by iOS does, the session included. For the phone test,
    /// which measures how soon the claims are served again.
    public func interrupt() {
        let ended = sessionGone()
        try? port.deactivate()
        publish(.interruptionBegan(ended: ended))
    }

    // MARK: - The system's reports

    private func handle(_ report: AudioSystemEvent) {
        switch report {
        case .interruptionBegan:
            interrupted = true
            publish(.interruptionBegan(ended: sessionGone()))
        case .interruptionEnded(let shouldResume):
            // The end of an interruption whose beginning was never reported (Jarvis was
            // suspended): what is still claimed may be gone.
            if !interrupted { reapply() }
            interrupted = false
            publish(.interruptionEnded(shouldResume: shouldResume))
        case .routeChanged:
            publish(.routeChanged)
        case .outputChanged:
            guard applied.playsSilence else { return }
            isRestarted = false
            restartSilence()
        case .silenceStopped:
            // Late news when nobody stays awake any more, or it was started again already.
            check()
        case .servicesReset:
            // As an interruption that is over at once: everyone claims again. Without "go on":
            // Apple asks that nothing records again before the owner does something.
            interrupted = false
            publish(.interruptionBegan(ended: sessionGone()))
            publish(.interruptionEnded(shouldResume: false))
        }
    }

    /// The session is not Jarvis's any more; returns the claims that ended with it.
    private func sessionGone() -> Set<AudioClaim> {
        port.stopSilence()
        defer { claims = [] }
        applied = .inactive
        owed = .none
        return claims
    }

    private func publish(_ event: Event) {
        let all = subscribers.withLock { Array($0.values) }
        all.forEach { $0.yield(event) }
    }

    // MARK: - Applying

    /// The claims left after one went: when the session cannot serve them, they end too and
    /// their holders are told.
    private func serveTheRest() {
        do {
            try apply()
        } catch {
            let ended = sessionGone()
            try? port.deactivate()
            publish(.lost(ended))
        }
    }

    /// Takes the session from `applied` to what `claims` need. `applied` follows every single
    /// step, so after an error it still says what the session is.
    private func apply() throws {
        let wanted = AudioSessionConfiguration.serving(claims)
        guard wanted.isActive else {
            deactivate()
            return
        }
        if applied.isActive, owed > wanted.toll, inFront { deactivate() }

        if !applied.isActive || applied.category != wanted.category || applied.options != wanted.options {
            if wanted.toll > owed, port.isOtherAudioPlaying { owed = wanted.toll }
            // Until both calls have succeeded the session counts as not active, so a claim
            // that comes after a failure applies all of it again.
            applied.isActive = false
            try port.setCategory(wanted.category, options: wanted.options)
            applied.category = wanted.category
            applied.options = wanted.options
            try port.activate()
            applied.isActive = true
        }
        if wanted.playsSilence {
            if !port.isPlayingSilence {
                looked = nil
                try port.startSilence()
            }
            applied.playsSilence = true
        } else if applied.playsSilence {
            port.stopSilence()
            applied.playsSilence = false
        }
    }

    private func deactivate() {
        // Before the session: iOS reports an error for a session that still plays.
        if applied.playsSilence { port.stopSilence() }
        // Tried also when `applied` says inactive after a failure half way: harmless then.
        if applied != .inactive { try? port.deactivate() }
        applied = .inactive
        owed = .none
    }
}

/// Voice's audio port over the coordinator: voice activates and deactivates as if it were
/// alone, and the coordinator keeps the session active for the others.
public final class CoordinatedVoiceAudio: AudioSessionControlling {
    private static let claims: Set<AudioClaim> = [.voiceListening, .voiceListeningBesideOthers, .voiceSpeaking]

    private let coordinator: AudioSessionCoordinator
    private let stream: AsyncStream<AudioSessionEvent>
    private let reader: Task<Void, Never>

    public init(coordinator: AudioSessionCoordinator) {
        self.coordinator = coordinator
        let (stream, sink) = AsyncStream.makeStream(of: AudioSessionEvent.self)
        self.stream = stream
        let events = coordinator.events()
        reader = Task {
            // Voice hears of an interruption only while it uses the session, as when it was
            // the session's only user (iOS reports none for a session that is not active):
            // told of one it had no part in, it would wait for an end that may never come.
            var told = false
            for await event in events {
                switch event {
                case .interruptionBegan(let ended):
                    guard !ended.isDisjoint(with: Self.claims) else { continue }
                    told = true
                    sink.yield(.interruptionBegan)
                case .interruptionEnded(let resume):
                    guard told else { continue }
                    told = false
                    sink.yield(.interruptionEnded(shouldResume: resume))
                case .routeChanged:
                    sink.yield(.routeChanged)
                case .lost(let ended):
                    guard !ended.isDisjoint(with: Self.claims) else { continue }
                    // An interruption that ended without "go on": voice listens again when
                    // the owner acts (the mic button, the settings, back in Jarvis).
                    sink.yield(.interruptionBegan)
                    sink.yield(.interruptionEnded(shouldResume: false))
                }
            }
            sink.finish()
        }
    }

    deinit { reader.cancel() }

    public func events() -> AsyncStream<AudioSessionEvent> { stream }

    public func activate() async throws { try await activate(for: .listening) }

    public func isOtherAudioPlaying() async -> Bool { await coordinator.isOtherAudioPlaying }

    public func activate(for use: VoiceAudioUse) async throws {
        switch use {
        case .speaking:
            try await coordinator.claim(.voiceSpeaking)
        // One way to listen at a time; the new one is held before the old one goes, so the
        // session never drops in between.
        case .listening:
            try await coordinator.claim(.voiceListening)
            await coordinator.release(.voiceListeningBesideOthers)
        case .listeningBesideOthers:
            try await coordinator.claim(.voiceListeningBesideOthers)
            await coordinator.release(.voiceListening)
        }
    }

    public func deactivate() async {
        await coordinator.release(.voiceListening, .voiceListeningBesideOthers, .voiceSpeaking)
    }
}
