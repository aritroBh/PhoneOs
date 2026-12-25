import Dispatch
import Foundation
import Synchronization

// The one microphone behind the wake word and the recogniser, and every decision about its
// hardware: when it is switched on and off, what happens when it stops by itself, and when it
// has to be given up (docs/ARCHITECTURE.md, *One microphone for every listen*).

/// A piece of the microphone's sound.
public protocol SoundPiece: Sendable {
    var seconds: Double { get }
    /// It holds nothing but zeros. A microphone that hears never gives that, in the quietest room
    /// neither: another app has it, or iOS has switched it off without a word.
    var isDead: Bool { get }
    func without(first seconds: Double) -> Self
}

/// The phone's microphone as plain steps. The app's is an `AVAudioEngine`; it decides nothing.
/// The calls come one at a time, from any thread.
public protocol MicrophoneHardware: Sendable {
    associatedtype Piece: SoundPiece
    /// Gives its sound to `receive`, piece by piece and in order on a thread of its own. Switches
    /// it on when it is off: from then on iOS shows the orange dot. Throws when iOS refuses.
    func listen(_ receive: @escaping @Sendable (Piece) -> Void) throws
    /// Gives its sound to nobody; it stays on.
    func rest()
    /// Off: the orange dot goes.
    func stop()
    /// It can stop by itself (another input, a call).
    var isRunning: Bool { get }
    /// iOS restarted its audio service: what was made before never runs again.
    func renew()
}

/// What the microphone does now, as the hardware says it.
public struct MicrophoneNow: Sendable, Equatable {
    /// It is switched on: iOS shows the orange dot.
    public var isOn: Bool
    /// Somebody listens to it, and its sound has come.
    public var hears: Bool

    public init(isOn: Bool, hears: Bool) {
        self.isOn = isOn
        self.hears = hears
    }
}

public enum MicrophoneEvent: Sendable, Equatable {
    /// It stopped behind another app and cannot be started again there. It is off, and nobody
    /// listens; whoever did is not told otherwise.
    case lost(reason: String)
}

/// The microphone as voice holds and watches it. None of the calls waits for the hardware.
public protocol MicrophoneHolding: Sendable {
    var now: MicrophoneNow { get }
    func events() -> AsyncStream<MicrophoneEvent>
    /// Whether it stays switched on while nobody listens for a moment. Behind another app iOS
    /// lets a microphone go on and never lets it start.
    func keepOn(_ yes: Bool)
    /// Locked: it goes off at once, whoever listens, and nothing switches it on.
    func setLocked(_ locked: Bool)
    /// Another app is in front.
    func setBehindAnotherApp(_ yes: Bool)
    /// The audio session is given up, or was taken: off, whoever listens. What is asked for after
    /// this call switches it on again.
    func close()
    /// Returns when what was asked for has reached the hardware.
    func settle() async
}

/// The one microphone, for the wake-word engine and the recogniser. They never listen at once
/// (the core never asks for both); whoever started last owns it. `MicrophoneRoute` says who is
/// given the sound, and keeps what was said between the wake phrase and the recogniser's start.
///
/// - **On while somebody listens.** Between two listeners it goes off, unless `keepOn`: then its
///   sound goes to nobody, and the next listener finds it running. It is on for no other reason.
/// - **Never while the phone is locked.** The lock switches it off without waiting for whoever
///   listens to stop.
/// - **It stops by itself** when the input changes (headphones) or another app takes it. The wake
///   word goes on with the new input at once; a recognition has one format and ends with a
///   failure, after which the core starts the next one. Watched every second as well, and so is
///   what it gives: nothing, or only zeros, is a microphone that does not hear.
/// - **Lost.** In front whoever listens is told of the failure, and the core tries again. Behind
///   another app iOS refuses a new start; when it stays that way for `lostAfter` (a call that is
///   the reason has been reported by then, and closes it), it is given up: `MicrophoneEvent.lost`.
///
/// No deadlock with the audio thread: `rest()` and `stop()` of the hardware wait for a piece that
/// is being handed over, so `heard` must never wait for a lock that somebody holds who calls them.
/// It puts the piece on `sound`, a serial queue, and returns.
public final class MicrophoneKeeper<Hardware: MicrophoneHardware>: MicrophoneHolding {
    public typealias Piece = Hardware.Piece

    private enum Listener: Equatable, Sendable {
        case wake(UInt64)
        case recogniser(ObjectIdentifier)
    }

    private struct State: Sendable {
        var listener: Listener?
        /// Called (once) when the hardware stops under the listener.
        var failed: (@Sendable (String) -> Void)?
        /// Switched on, and nobody has switched it off since. (It may have stopped by itself.)
        var shouldRun = false
        /// It runs, as of the last look.
        var isOn = false
        /// Its sound comes here; otherwise it rests.
        var gives = false
        var staysOn = false
        var isLocked = false
        var isBehind = false
        /// Off first, before anything else is done with it.
        var mustClose = false
        /// When sound last came, or began to be waited for.
        var soundAtMs: UInt64 = 0
        /// Some came since it is given here.
        var hasSound = false
        /// Behind another app: since when it stands still.
        var standsSinceMs: UInt64?
        /// It was started anew because it heard nothing, and has heard nothing since.
        var isRenewed = false
    }

    /// Without any sound for this long it does not hear. (The first comes a few tenths of a second
    /// after the start.) Short enough for the core to see a start that failed
    /// (`FAILED_START_MS`), not a listener that failed later.
    static var deafAfter: Duration { .milliseconds(1_500) }
    /// Behind another app it is given longer: the other app may be done soon, and nothing but
    /// waiting helps there.
    static var deafAfterBehind: Duration { .seconds(30) }
    /// Behind another app a microphone that stands still is given up after this long.
    static var lostAfter: Duration { .seconds(3) }

    private let hardware: Hardware
    private let clock: any MonotonicClock
    private let watches: Bool
    private let mayListen: @Sendable () async -> Bool
    private let converter: @Sendable () -> (@Sendable (Piece) -> Data?)
    private let route = MicrophoneRoute<Piece>(cut: { $0.without(first: $1) })
    private let state = Mutex(State())
    /// Held around every call of the hardware. Never taken by `heard`.
    private let hardwareLock = NSLock()
    /// Every piece goes through here, one at a time and in order.
    private let sound = DispatchQueue(label: "dev.jarvis.microphone.sound", qos: .userInitiated)
    /// Everything that nobody waits for, in order.
    private let work = DispatchQueue(label: "dev.jarvis.microphone.work", qos: .userInitiated)
    /// While it should run: looks every second whether it does.
    private let watch = Mutex<Watch?>(nil)
    private let stream: AsyncStream<MicrophoneEvent>
    private let sink: AsyncStream<MicrophoneEvent>.Continuation

    /// `authorize`: `WakeMicrophone.authorize`. `converter` makes what turns the pieces of one
    /// arming into the wake-word engine's sound (`WakeMicrophone.startWake`). `watches`: whether it
    /// looks after the hardware by itself (tests call `look()`).
    public init(hardware: Hardware, clock: any MonotonicClock = SystemMonotonicClock(), watches: Bool = true,
                authorize: @escaping @Sendable () async -> Bool,
                converter: @escaping @Sendable () -> (@Sendable (Piece) -> Data?)) {
        self.hardware = hardware
        self.clock = clock
        self.watches = watches
        mayListen = authorize
        self.converter = converter
        (stream, sink) = AsyncStream.makeStream(of: MicrophoneEvent.self)
    }

    deinit { sink.finish() }

    // MARK: - The recogniser

    /// Gives the sound to `receive`, first what was said right after a wake phrase that was just
    /// heard. `who`: names this recognition in `stopRecogniser`. `failed` is called (once, from any
    /// thread) when the microphone stops by itself; nothing comes after it.
    public func startRecogniser(_ who: ObjectIdentifier, _ receive: @escaping @Sendable (Piece) -> Void,
                                failed: @escaping @Sendable (String) -> Void) throws {
        try listen(as: .recogniser(who), failed) { route.startRecogniser(receive) }
    }

    /// Nothing happens when somebody else listens by now.
    public func stopRecogniser(_ who: ObjectIdentifier) {
        end(.recogniser(who)) {
            route.stop()
            return false
        }
    }

    // MARK: - Voice

    public var now: MicrophoneNow {
        let nowMs = clock.nowMs()
        return state.withLock { s in
            MicrophoneNow(isOn: s.isOn, hears: s.isOn && s.hasSound && s.listener != nil
                && nowMs &- s.soundAtMs < Self.deafAfter.wholeMilliseconds)
        }
    }

    public func events() -> AsyncStream<MicrophoneEvent> { stream }

    public func keepOn(_ yes: Bool) {
        let changed = state.withLock { s in
            defer { s.staysOn = yes }
            return s.staysOn != yes
        }
        if changed, !yes { work.async { self.tidyUp() } }
    }

    public func setLocked(_ locked: Bool) {
        state.withLock { s in
            s.isLocked = locked
            if locked { s.mustClose = true }
        }
        if locked { work.async { self.tidyUp() } }
    }

    public func setBehindAnotherApp(_ yes: Bool) {
        state.withLock { s in
            s.isBehind = yes
            s.standsSinceMs = nil
        }
    }

    public func close() {
        state.withLock { $0.mustClose = true }
        work.async { self.tidyUp() }
    }

    public func settle() async {
        // (What was heard may have something to do as well.)
        await withCheckedContinuation { done in sound.async { done.resume() } }
        await withCheckedContinuation { done in work.async { done.resume() } }
    }

    // MARK: - What the hardware reports

    /// It stopped by itself, or may have: the input changed.
    public func hardwareChanged() {
        work.async { self.lookAfter("The audio input changed.") }
    }

    /// iOS restarted its audio service. Who listened hears of it from the audio session (as of an
    /// interruption that is over at once).
    public func servicesWereReset() {
        hardwareLock.withLock {
            hardware.renew()
            isOff()
        }
    }

    /// One look at the hardware. (The watch does it every second.)
    func look() { work.sync { self.lookAfter("The microphone stopped.") } }

    // MARK: - Listening

    private func listen(as who: Listener, _ failed: @escaping @Sendable (String) -> Void, _ begin: () -> Void) throws {
        try hardwareLock.withLock {
            closeIfAsked()
            let isLocked = state.withLock { s in
                if !s.isLocked { (s.listener, s.failed) = (who, failed) }
                return s.isLocked
            }
            guard !isLocked else { throw MicrophoneRefusal.locked }
            begin()
            do {
                try giveSound()
            } catch {
                switchOff()
                throw error
            }
        }
    }

    /// `who` stops listening, through `finish`, which returns whether the sound is wanted all the
    /// same (a wake phrase was heard and the recogniser is about to start).
    private func end(_ who: Listener, _ finish: () -> Bool) {
        hardwareLock.withLock {
            let mine = state.withLock { s in
                guard s.listener == who else { return false }
                (s.listener, s.failed) = (nil, nil)
                return true
            }
            if mine, !finish() { nobodyListens() }
        }
    }

    /// The tap's callback. It waits for nothing.
    private func heard(_ piece: Piece) {
        sound.async { [weak self] in self?.deliver(piece) }
    }

    private func deliver(_ piece: Piece) {
        if !piece.isDead {
            let nowMs = clock.nowMs()
            state.withLock { s in
                // (A piece may come late, after it was switched off.)
                s.hasSound = s.gives
                s.soundAtMs = nowMs
                s.isRenewed = false
            }
        }
        let waited = route.isWanted
        route.deliver(piece, seconds: piece.seconds)
        // A wake phrase was heard and the recogniser never came.
        if waited, !route.isWanted { work.async { self.tidyUp() } }
    }

    /// Seconds of sound held now (tests: nothing is held that nobody waits for).
    var secondsHeld: Double { route.secondsHeld }

    // MARK: - The hardware (all of this with `hardwareLock` held)

    /// It runs, and its sound comes here.
    private func giveSound() throws {
        if state.withLock({ $0.shouldRun && $0.gives }), hardware.isRunning { return }
        try hardware.listen { [weak self] in self?.heard($0) }
        let nowMs = clock.nowMs()
        state.withLock { s in
            (s.shouldRun, s.isOn, s.gives, s.hasSound) = (true, true, true, false)
            (s.soundAtMs, s.standsSinceMs) = (nowMs, nil)
        }
        startWatching()
    }

    private func nobodyListens() {
        if state.withLock({ $0.staysOn && $0.shouldRun && !$0.isLocked }) {
            hardware.rest()
            state.withLock { ($0.gives, $0.hasSound) = (false, false) }
        } else {
            switchOff()
        }
    }

    private func switchOff() {
        hardware.stop()
        isOff()
    }

    private func isOff() {
        route.stop()
        stopWatching()
        state.withLock { s in
            (s.listener, s.failed) = (nil, nil)
            (s.shouldRun, s.isOn, s.gives, s.hasSound) = (false, false, false, false)
            (s.isRenewed, s.standsSinceMs) = (false, nil)
        }
    }

    private func closeIfAsked() {
        let asked = state.withLock { s in
            defer { s.mustClose = false }
            return s.mustClose
        }
        if asked { switchOff() }
    }

    // MARK: - Looking after it (on `work`)

    private func tidyUp() {
        hardwareLock.withLock {
            closeIfAsked()
            let nobody = state.withLock { $0.listener == nil && $0.shouldRun }
            if nobody, !route.isWanted { nobodyListens() }
        }
    }

    private enum Outcome {
        case fine
        case failed((@Sendable (String) -> Void)?, String)
        case lost(String)
    }

    /// Puts it right when it does not run although it should, or does not hear.
    private func lookAfter(_ reason: String) {
        let outcome = hardwareLock.withLock { () -> Outcome in
            closeIfAsked()
            let s = state.withLock { $0 }
            guard s.shouldRun else { return .fine }
            let runs = hardware.isRunning
            let silentMs = clock.nowMs() &- s.soundAtMs
            let limit = s.isBehind && !s.isRenewed ? Self.deafAfterBehind : Self.deafAfter
            let isDeaf = s.gives && silentMs >= limit.wholeMilliseconds
            if runs, !isDeaf {
                state.withLock { ($0.isOn, $0.standsSinceMs) = (true, nil) }
                return .fine
            }
            state.withLock { $0.isOn = false }
            return isDeaf ? revive(s) : startAgain(s, reason)
        }
        switch outcome {
        case .fine: break
        case .failed(let failed, let why): failed?(why)
        case .lost(let why): sink.yield(.lost(reason: why))
        }
    }

    /// It runs and hears nothing.
    private func revive(_ s: State) -> Outcome {
        // In front the core starts it anew, and says why when that does not help.
        guard s.isBehind else {
            switchOff()
            return .failed(s.failed, MicrophoneRefusal.otherApp)
        }
        // There it is the last try, and iOS will hardly allow it.
        hardware.stop()
        guard !s.isRenewed, (try? hardware.listen { [weak self] in self?.heard($0) }) != nil else {
            switchOff()
            return .lost(MicrophoneRefusal.otherApp)
        }
        let nowMs = clock.nowMs()
        state.withLock { ($0.isOn, $0.hasSound, $0.soundAtMs, $0.isRenewed) = (true, false, nowMs, true) }
        return .fine
    }

    /// It stopped by itself. The wake word goes on with the new input, and so does a microphone
    /// that is only kept on; a recognition cannot.
    private func startAgain(_ s: State, _ reason: String) -> Outcome {
        hardware.stop()
        let isRecognition = if case .recogniser? = s.listener { true } else { false }
        if isRecognition, !s.staysOn {
            switchOff()
            return .failed(s.failed, reason)
        }
        guard (try? hardware.listen { [weak self] in self?.heard($0) }) != nil else {
            guard s.isBehind else {
                switchOff()
                return .failed(s.failed, reason)
            }
            let nowMs = clock.nowMs()
            let since = s.standsSinceMs ?? nowMs
            guard nowMs &- since < Self.lostAfter.wholeMilliseconds else {
                switchOff()
                return .lost(reason)
            }
            state.withLock { $0.standsSinceMs = since }
            return .fine
        }
        let nowMs = clock.nowMs()
        state.withLock { s in
            (s.isOn, s.gives, s.hasSound) = (true, true, false)
            (s.soundAtMs, s.standsSinceMs) = (nowMs, nil)
        }
        if isRecognition {
            // The core starts the next one, on the microphone that runs.
            route.stop()
            state.withLock { ($0.listener, $0.failed) = (nil, nil) }
        }
        if s.listener == nil || isRecognition, !route.isWanted { nobodyListens() }
        return isRecognition ? .failed(s.failed, reason) : .fine
    }

    // MARK: - The watch

    /// The timer. Not marked as `Sendable` by Dispatch; it is set up before anybody else has it.
    private struct Watch: @unchecked Sendable {
        let timer: any DispatchSourceTimer
    }

    private func startWatching() {
        guard watches else { return }
        watch.withLock { watch in
            guard watch == nil else { return }
            let timer = DispatchSource.makeTimerSource(queue: work)
            timer.schedule(deadline: .now() + .milliseconds(1_500), repeating: .seconds(1), leeway: .milliseconds(100))
            timer.setEventHandler { [weak self] in self?.lookAfter("The microphone stopped.") }
            timer.resume()
            watch = Watch(timer: timer)
        }
    }

    private func stopWatching() {
        watch.withLock { watch in
            watch?.timer.cancel()
            watch = nil
        }
    }
}

public enum MicrophoneRefusal: Error, LocalizedError, Equatable {
    case locked

    /// The reason that is given for a microphone that runs and gives no sound.
    static let otherApp = "Another app has the microphone."

    public var errorDescription: String? { "the phone is locked" }
}

extension MicrophoneKeeper: WakeMicrophone {
    public func authorize() async -> Bool { await mayListen() }

    public func startWake(id: UInt64, sound: @escaping @Sendable (Data) -> Void,
                          failed: @escaping @Sendable (String) -> Void) throws {
        let convert = converter()
        try listen(as: .wake(id), failed) {
            route.startEngine(id: id) { piece in
                if let data = convert(piece) { sound(data) }
            }
        }
    }

    public func stopWake(id: UInt64, hearFrom: Double?) {
        end(.wake(id)) { route.stopEngine(id: id, hearFrom: hearFrom) }
    }
}
