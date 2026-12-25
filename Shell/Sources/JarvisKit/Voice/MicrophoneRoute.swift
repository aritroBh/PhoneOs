import Foundation
import Synchronization

/// Who gets the microphone's sound, piece by piece: the wake-word engine or the speech
/// recogniser, never both, from the app's one microphone tap (`Microphone`).
///
/// The one hard part is the change from the first to the second. People say "Hey Jarvis, what
/// is the weather" in one breath: by the time the phrase is detected and the recogniser is
/// asked for, "what is" has been said. So while the engine listens the last
/// `keptSeconds` of sound are kept here, in memory, and once a phrase was heard the sound goes
/// on being kept until the recogniser takes it, for at most `waitSeconds`. The recogniser then
/// gets everything from the asked second on, in order and without a gap; without a
/// detection it gets nothing old. What is not taken is dropped.
///
/// `Piece` is the hardware's buffer type; nothing here looks inside one but `cut`. Callers
/// deliver pieces one at a time, in order (`Microphone` does it on one serial queue), and every
/// other call may come from any thread.
public final class MicrophoneRoute<Piece: Sendable>: Sendable {
    /// What a piece is worth to whoever asked for the sound.
    public typealias Receiver = @Sendable (Piece) -> Void
    /// A piece without its first seconds.
    public typealias Cut = @Sendable (Piece, _ seconds: Double) -> Piece

    private struct Kept: Sendable {
        var piece: Piece
        /// Seconds of sound before this piece's beginning and its end, since the engine began to
        /// listen.
        var begin: Double
        var end: Double
    }

    private enum Target: Sendable {
        case nobody
        /// The engine, as arming `id`.
        case engine(id: UInt64, Receiver)
        /// Nobody yet: a phrase was heard, and the recogniser is about to ask.
        case waiting(from: Double)
        case recogniser(Receiver)
    }

    private struct State: Sendable {
        var target = Target.nobody
        var kept: [Kept] = []
        /// Seconds of sound delivered since the engine began to listen.
        var heard = 0.0

        mutating func keep(_ piece: Piece, _ seconds: Double) {
            kept.append(Kept(piece: piece, begin: heard, end: heard + seconds))
            heard += seconds
        }
    }

    /// How much sound is kept while the engine listens: the phrase with a little before it
    /// (`KeywordWakeWord.lead`), and the moment until the engine's report has come back.
    public static var keptSeconds: Double { 2.5 }
    /// How long a heard phrase waits for the recogniser before its sound is dropped.
    public static var waitSeconds: Double { 2.0 }

    private let state = Mutex(State())
    private let cut: Cut

    /// `cut` makes the recogniser's sound begin at the asked second: iOS gives pieces of a tenth
    /// of a second and more, and the end of "Jarvis" in front of a request spoils its first word
    /// (core/jarvis-wake/measure/README.md).
    public init(cut: @escaping Cut) {
        self.cut = cut
    }

    /// The wake-word engine listens, as arming `id`.
    public func startEngine(id: UInt64, _ receive: @escaping Receiver) {
        state.withLock { $0 = State(target: .engine(id: id, receive)) }
    }

    /// The engine stops listening as arming `id` (a later arming is left alone). `hearFrom`:
    /// it stopped because it heard the phrase, and whoever listens next should hear from this
    /// second on (counted as the engine counts, from its start). Returns whether the
    /// microphone is still wanted: true while such a phrase waits for the recogniser.
    @discardableResult
    public func stopEngine(id: UInt64, hearFrom: Double? = nil) -> Bool {
        state.withLock { s in
            guard case .engine(let current, _) = s.target, current == id else {
                if case .nobody = s.target { return false }
                return true
            }
            guard let hearFrom else {
                s = State()
                return false
            }
            s.target = .waiting(from: hearFrom)
            s.kept.removeAll { $0.end <= hearFrom }
            return true
        }
    }

    /// The recogniser listens. It is given first what was said right after a phrase that was
    /// just heard, then every piece as it comes.
    public func startRecogniser(_ receive: @escaping Receiver) {
        state.withLock { s in
            if case .waiting(let from) = s.target {
                // Under the lock, so that no newer piece can overtake these.
                for k in s.kept where k.end > from { receive(k.begin < from ? cut(k.piece, from - k.begin) : k.piece) }
            }
            s = State(target: .recogniser(receive))
        }
    }

    /// Nobody listens; everything kept is dropped.
    public func stop() {
        state.withLock { $0 = State() }
    }

    /// The hardware delivered `piece`, `seconds` long.
    public func deliver(_ piece: Piece, seconds: Double) {
        let receiver: Receiver? = state.withLock { s in
            switch s.target {
            case .nobody:
                return nil
            case .recogniser(let receive):
                return receive
            case .engine(_, let receive):
                s.keep(piece, seconds)
                let oldest = s.heard - Self.keptSeconds
                s.kept.removeAll { $0.end <= oldest }
                return receive
            case .waiting(let from):
                s.keep(piece, seconds)
                // The recogniser never came.
                if s.heard - from > Self.waitSeconds + Self.keptSeconds { s = State() }
                return nil
            }
        }
        receiver?(piece)
    }

    /// Whether anybody wants the microphone's sound (the wait for the recogniser included).
    public var isWanted: Bool {
        state.withLock { s in
            if case .nobody = s.target { return false }
            return true
        }
    }

    /// Seconds of sound held now (tests: nothing is held that is not needed).
    var secondsHeld: Double {
        state.withLock { s in
            guard let first = s.kept.first else { return 0 }
            return s.heard - first.end
        }
    }
}
