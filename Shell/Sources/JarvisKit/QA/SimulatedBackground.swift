import Foundation
import Synchronization

// Stand-ins for the parts of iOS that keep Jarvis running and show a run outside the app. The
// tests drive them, and playground mode uses them, so the UI tests need no sound output, meet
// no system alert and change nothing on the lock screen that other tests look at.

/// An audio session that keeps iOS's rules as far as they are documented or reported:
///
/// - In the background only a session that mixes with other apps can be activated.
/// - During a call no session can be activated (a mixing one may be, which iOS does not
///   promise: `callAllowsMixing`).
/// - A session that does not mix stops other apps' sound, one that ducks lowers it; both last
///   until it is deactivated.
/// - Deactivating a session that still plays works, and reports an error.
/// - An interruption deactivates the session and stops its sound.
/// - The microphone's category can be activated in front only, and behind another app once after an
///   interruption that took it there from a session that mixes.
public final class SimulatedAudioSession: AudioSessionPort {
    public struct Refused: Error, Equatable, CustomStringConvertible {
        public var description: String
        public init(_ description: String) { self.description = description }
    }

    public struct State: Sendable {
        public var category = AudioSessionConfiguration.Category.playback
        public var options: AudioSessionConfiguration.Options = []
        public var isActive = false
        public var playsSilence = false
        /// Jarvis is in the background.
        public var inBackground = false
        public var inCall = false
        public var callAllowsMixing = false
        /// An interruption took the microphone from a session that mixes.
        var recordingMayResume = false
        /// Another app plays now, or waits to be told that it may go on.
        public var otherAppPlays = false
        public var otherAppWaits = false
        public var otherAppIsLowered = false
        /// The player went silent although it still says that it plays.
        public var playerIsDeaf = false
        /// Where the player is. Every look finds it a little further on while it sounds.
        public var position: TimeInterval = 0
        /// The next activations fail.
        public var failingActivations = 0
        public var failingSilence = 0
        /// Every call, in order.
        public var log: [String] = []

        var mixes: Bool { !options.isDisjoint(with: [.mixWithOthers, .duckOthers]) }
        /// iOS lets the process run although it is in the background.
        public var keepsRunning: Bool { isActive && playsSilence && !playerIsDeaf }
    }

    private let state = Mutex(State())
    private let stream: AsyncStream<AudioSystemEvent>
    private let sink: AsyncStream<AudioSystemEvent>.Continuation

    public init() {
        (stream, sink) = AsyncStream.makeStream(of: AudioSystemEvent.self)
    }

    public var now: State { state.withLock { $0 } }
    /// Changes what the phone does (a call comes in, another app plays).
    public func set(_ change: (inout State) -> Void) { state.withLock { change(&$0) } }

    public func events() -> AsyncStream<AudioSystemEvent> { stream }

    public func setCategory(_ category: AudioSessionConfiguration.Category,
                            options: AudioSessionConfiguration.Options) throws {
        state.withLock { s in
            s.log.append("category \(category.rawValue)")
            (s.category, s.options) = (category, options)
        }
    }

    public func activate() throws {
        try state.withLock { s in
            s.log.append("activate")
            if s.failingActivations > 0 {
                s.failingActivations -= 1
                s.isActive = false
                throw Refused("the audio service said no")
            }
            if s.inCall, !(s.callAllowsMixing && s.mixes) { throw Refused("a call has the audio") }
            if s.inBackground, !s.mixes { throw Refused("cannot stop other apps' sound from the background") }
            if s.inBackground, s.category == .playAndRecord, !s.recordingMayResume {
                throw Refused("cannot start recording from the background")
            }
            if !s.mixes, s.otherAppPlays { (s.otherAppPlays, s.otherAppWaits) = (false, true) }
            if s.options.contains(.duckOthers), s.otherAppPlays { s.otherAppIsLowered = true }
            (s.isActive, s.recordingMayResume) = (true, false)
        }
    }

    public func deactivate() throws {
        try state.withLock { s in
            s.log.append("deactivate")
            let wasPlaying = s.playsSilence
            (s.isActive, s.playsSilence, s.otherAppIsLowered) = (false, false, false)
            if s.otherAppWaits { (s.otherAppPlays, s.otherAppWaits) = (true, false) }
            if wasPlaying { throw Refused("the session was still playing") }
        }
    }

    public func startSilence() throws {
        try state.withLock { s in
            s.log.append("silence on")
            if s.failingSilence > 0 {
                s.failingSilence -= 1
                throw Refused("the player did not start")
            }
            guard s.isActive else { throw Refused("the session is not active") }
            (s.playsSilence, s.playerIsDeaf) = (true, false)
        }
    }

    public func stopSilence() {
        state.withLock { s in
            guard s.playsSilence else { return }
            s.log.append("silence off")
            s.playsSilence = false
        }
    }

    public var isPlayingSilence: Bool { state.withLock { $0.playsSilence } }
    public var silencePosition: TimeInterval {
        state.withLock { s in
            if s.keepsRunning { s.position += 1 }
            return s.position
        }
    }
    public var isOtherAudioPlaying: Bool { state.withLock { $0.otherAppPlays } }

    /// A call, Siri or an alarm takes the session. `inCall`: until `endInterruption`.
    public func interrupt(inCall: Bool = true) {
        state.withLock { s in
            s.recordingMayResume = s.isActive && s.category == .playAndRecord && s.mixes
            (s.isActive, s.playsSilence, s.inCall) = (false, false, inCall)
        }
        sink.yield(.interruptionBegan)
    }

    /// `reported`: iOS does not always say that it is over.
    public func endInterruption(shouldResume: Bool = true, reported: Bool = true) {
        state.withLock { $0.inCall = false }
        if reported { sink.yield(.interruptionEnded(shouldResume: shouldResume)) }
    }

    /// iOS took the session without saying so (it suspended the app).
    public func dropSilently() {
        state.withLock { s in (s.isActive, s.playsSilence) = (false, false) }
    }

    public func report(_ event: AudioSystemEvent) {
        if event == .silenceStopped { state.withLock { $0.playsSilence = false } }
        if event == .servicesReset { dropSilently() }
        sink.yield(event)
    }
}

/// The seconds iOS grants at the switch to the background; a test uses them up.
@MainActor
public final class SimulatedBackgroundTime: BackgroundTimePort {
    public private(set) var asked = 0
    public private(set) var running: [Int: @MainActor () -> Void] = [:]
    /// The most that ever ran side by side: iOS counts them as one, so a second one brings no
    /// new time.
    public private(set) var mostAtOnce = 0
    public var refuses = false

    public init() {}

    public func begin(expired: @escaping @MainActor () -> Void) -> Int? {
        asked += 1
        guard !refuses else { return nil }
        running[asked] = expired
        mostAtOnce = max(mostAtOnce, running.count)
        return asked
    }

    public func end(_ id: Int) { running[id] = nil }

    /// They are used up.
    public func expire() {
        let all = running
        running = [:]
        all.values.forEach { $0() }
    }
}

/// Notifications, as the phone would show them.
public final class SimulatedNotices: NoticePort {
    public struct State: Sendable {
        /// On the lock screen, whoever posted it.
        public var shown: Set<OwnerNotice> { own.union(left) }
        var own: Set<OwnerNotice> = []
        /// Shown for a Jarvis that iOS has ended since.
        public internal(set) var left: Set<OwnerNotice> = []
        /// Waiting for their time.
        public var waiting: [OwnerNotice: Duration] = [:]
        /// The run that the button Stop of the last one of its kind stops.
        public var stops: [OwnerNotice: String] = [:]
        /// The owner allows none, or no banners.
        public var bannersAreOff = false
        /// Every one shown so far, in order: each of them made the phone sound.
        public var alerts: [OwnerNotice] = []
        /// Every call, in order: "post needsYourOK", "post interrupted in 60 s", "remove …".
        public var log: [String] = []
    }

    private let state = Mutex(State())
    /// Every call takes this long.
    private let delay: Duration

    public init(delay: Duration = .zero) { self.delay = delay }

    public var now: State { state.withLock { $0 } }
    public func turnBannersOff() { state.withLock { $0.bannersAreOff = true } }
    public func showsBanners() async -> Bool { !now.bannersAreOff }

    public func post(_ notice: OwnerNotice, after wait: Duration, stops run: String?) async {
        if delay > .zero { try? await Task.sleep(for: delay) }
        state.withLock { s in
            s.log.append("post \(notice)" + (wait > .zero ? " in \(wait.components.seconds) s" : ""))
            s.stops[notice] = run
            s.own.remove(notice)
            s.waiting[notice] = nil
            if wait > .zero {
                s.waiting[notice] = wait
            } else {
                s.own.insert(notice)
                s.alerts.append(notice)
            }
        }
    }

    public func takeBack(_ notice: OwnerNotice) async {
        if delay > .zero { try? await Task.sleep(for: delay) }
        state.withLock { s in
            s.log.append("take back \(notice)")
            s.own.remove(notice)
            s.waiting[notice] = nil
        }
    }

    public func remove(_ notice: OwnerNotice) async {
        if delay > .zero { try? await Task.sleep(for: delay) }
        state.withLock { s in
            s.log.append("remove \(notice)")
            s.own.remove(notice)
            s.left.remove(notice)
            s.waiting[notice] = nil
        }
    }

    /// The waiting ones reach their time (iOS shows them, whatever Jarvis does).
    public func timePasses() {
        state.withLock { s in
            s.own.formUnion(s.waiting.keys)
            s.alerts += s.waiting.keys
            s.waiting = [:]
        }
    }

    /// A Jarvis that iOS has ended since had posted it.
    public func leftBehind(_ notice: OwnerNotice) {
        state.withLock { _ = $0.left.insert(notice) }
    }
}

/// The lock screen's Live Activity. With `real` it passes every call on, and is the record of
/// what iOS was told (a UI test of the real one cannot read the lock screen).
public final class SimulatedRunActivity: RunActivityPort {
    public struct State: Sendable {
        /// What is up now, and for which run.
        public var up: (run: String, state: RunActivityState)?
        /// Everything it showed, in order: "working", "working 1/40", "needsOK 1/40", "done".
        /// The same told again is not repeated.
        public var history: [String] = []
        public var since: Date?
        /// How long the last result stays.
        public var dismissAfter: Duration?
        public var removals = 0
        public var starts = 0
        public var updates = 0
        /// iOS refuses to start one (Jarvis is not in front, or they are off in Settings).
        public var refuses = false
        /// iOS drops updates, the end and a removal without an error.
        public var drops = false
    }

    public struct Refused: Error {}

    private let state = Mutex(State())
    private let delay: Duration
    private let real: (any RunActivityPort)?

    public init(delay: Duration = .zero, passingOnTo real: (any RunActivityPort)? = nil) {
        self.delay = delay
        self.real = real
    }

    public var now: State { state.withLock { $0 } }
    public func set(_ change: (inout State) -> Void) { state.withLock { change(&$0) } }

    /// One state in a word and its step, with the app when it is named.
    public static func text(_ s: RunActivityState) -> String {
        let step = s.step > 0 ? " \(s.step)/\(s.maxSteps)" : ""
        return s.phase.rawValue + step + (s.appName.map { " in \($0)" } ?? "")
    }

    private func pause() async {
        if delay > .zero { try? await Task.sleep(for: delay) }
    }

    public func removeAll() async {
        await pause()
        await real?.removeAll()
        state.withLock { s in
            s.removals += 1
            if !s.drops { s.up = nil }
        }
    }

    public func start(run: String, since: Date, _ new: RunActivityState, staleAfter: Duration) async throws {
        await pause()
        try await real?.start(run: run, since: since, new, staleAfter: staleAfter)
        try state.withLock { s in
            if s.refuses { throw Refused() }
            s.starts += 1
            s.up = (run, new)
            s.since = since
            s.history.append(Self.text(new))
        }
    }

    public func update(_ new: RunActivityState, staleAfter: Duration) async {
        await pause()
        await real?.update(new, staleAfter: staleAfter)
        state.withLock { s in
            guard let run = s.up?.run, !s.drops else { return }
            s.updates += 1
            if s.up?.state != new { s.history.append(Self.text(new)) }
            s.up = (run, new)
        }
    }

    public func end(_ last: RunActivityState, dismissAfter: Duration) async {
        await pause()
        await real?.end(last, dismissAfter: dismissAfter)
        state.withLock { s in
            guard s.up != nil, !s.drops else { return }
            s.up = nil
            s.dismissAfter = dismissAfter
            if dismissAfter > .zero { s.history.append(Self.text(last)) }
        }
    }
}
