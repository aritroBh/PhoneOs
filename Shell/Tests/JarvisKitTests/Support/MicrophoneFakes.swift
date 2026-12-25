import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

/// A microphone that keeps iOS's rules as far as they are documented or reported
/// (docs/research/iphone/speech.md):
///
/// - Behind another app it goes on when it runs, and it does not start. Only after something took
///   it there (a call) it may start once more.
/// - While something else has it, it does not start, or it gives only zeros.
/// - It stops by itself without a word.
final class FakeMicrophone: MicrophoneHardware {
    struct Sound: SoundPiece {
        /// 0: the room. 1 and 3: the wake phrase (`MarkedEngine`).
        var mark: UInt8 = 0
        var seconds = 0.1
        var isDead = false
        func without(first seconds: Double) -> Sound { self }
        /// As the wake-word engine hears it.
        var data: Data {
            var data = Data(count: Int(seconds * 32_000))
            data[0] = mark
            return data
        }
    }

    struct Refused: Error, LocalizedError {
        var errorDescription: String? { "what" }
    }

    struct State {
        /// iOS shows the orange dot.
        var isRunning = false
        var receive: (@Sendable (Sound) -> Void)?
        var starts = 0
        /// Asked for and refused.
        var refusals = 0
        var renewals = 0
        var isBehind = false
        var mayComeBack = false
        var isLocked = false
        /// It ran, or was asked for, on a locked phone after the lock was dealt with.
        var isTaken = false
        /// It runs and gives only zeros.
        var isDeaf = false
    }

    private let state = Mutex(State())
    var now: State { state.withLock { $0 } }
    func set(_ change: (inout State) -> Void) { state.withLock { change(&$0) } }

    func listen(_ receive: @escaping @Sendable (Sound) -> Void) throws {
        try state.withLock { s in
            if !s.isRunning {
                guard !s.isTaken, !s.isBehind || s.mayComeBack, !s.isLocked else {
                    s.refusals += 1
                    throw Refused()
                }
                (s.isRunning, s.mayComeBack) = (true, false)
                s.starts += 1
            }
            s.receive = receive
        }
    }

    func rest() { state.withLock { $0.receive = nil } }
    func stop() { state.withLock { ($0.isRunning, $0.receive) = (false, nil) } }
    var isRunning: Bool { state.withLock { $0.isRunning } }
    func renew() {
        state.withLock { s in
            s.renewals += 1
            (s.isRunning, s.receive) = (false, nil)
        }
    }

    /// The room sounds, for one piece.
    func sounds(_ mark: UInt8 = 0) {
        let (receive, sound) = state.withLock { s in
            (s.isRunning ? s.receive : nil, Sound(mark: s.isDeaf ? 0 : mark, isDead: s.isDeaf))
        }
        receive?(sound)
    }

    /// It stops by itself. `taken`: and does not start again before that is over.
    func breaksDown(taken: Bool = false) {
        state.withLock { ($0.isRunning, $0.isTaken) = (false, taken) }
    }
}

/// A recogniser on the kept microphone, as the app's `Recognition` uses it. A test says what it
/// writes.
final class KeptRecogniser: SpeechRecognizing {
    /// Names one recognition to the keeper.
    private final class Run: Sendable {
        let id: UInt64
        let heard = Mutex<[FakeMicrophone.Sound]>([])
        init(_ id: UInt64) { self.id = id }
    }

    private let microphone: MicrophoneKeeper<FakeMicrophone>
    private let stream: AsyncStream<SpeechRecognitionEvent>
    private let sink: AsyncStream<SpeechRecognitionEvent>.Continuation
    private let current = Mutex<Run?>(nil)
    /// What iOS allows now.
    let allowed = Mutex(VoiceReadiness.ready)
    /// Every recognition started, in order.
    let started = Mutex<[UInt64]>([])

    init(_ microphone: MicrophoneKeeper<FakeMicrophone>) {
        self.microphone = microphone
        (stream, sink) = AsyncStream.makeStream(of: SpeechRecognitionEvent.self)
    }

    func isAvailable() async -> Bool { await readiness() == .ready }
    func readiness() async -> VoiceReadiness { allowed.withLock { $0 } }
    func events() -> AsyncStream<SpeechRecognitionEvent> { stream }
    func start(id: UInt64) async {
        let run = Run(id)
        started.withLock { $0.append(id) }
        current.withLock { $0 = run }
        do {
            try microphone.startRecogniser(ObjectIdentifier(run), { piece in run.heard.withLock { $0.append(piece) } },
                                           failed: { [weak self] reason in self?.end(run, .failed(id: id, reason: reason)) })
        } catch {
            end(run, .failed(id: id, reason: "The microphone could not start (\(error.localizedDescription))."))
        }
    }

    func finish(id: UInt64) async {}
    func stop(id: UInt64) async {
        guard let run = current.withLock({ run in
            defer { if run?.id == id { run = nil } }
            return run?.id == id ? run : nil
        }) else { return }
        microphone.stopRecogniser(ObjectIdentifier(run))
    }

    private func end(_ run: Run, _ event: SpeechRecognitionEvent) {
        let mine = current.withLock { current in
            defer { if current === run { current = nil } }
            return current === run
        }
        guard mine else { return }
        microphone.stopRecogniser(ObjectIdentifier(run))
        sink.yield(event)
    }

    var running: UInt64? { current.withLock { $0?.id } }
    /// The pieces the recognition that runs was given.
    var heard: [FakeMicrophone.Sound] { current.withLock { $0?.heard.withLock { $0 } ?? [] } }

    func writes(_ text: String) {
        guard let run = current.withLock({ $0 }) else { return }
        end(run, .final(id: run.id, text: text))
    }
}
