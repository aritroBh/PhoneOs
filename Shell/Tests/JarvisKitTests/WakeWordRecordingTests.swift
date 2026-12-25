import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A recording played into the app's microphone path, a tenth of a second at a time: the
/// wake-word engine or the recogniser is given it as on the phone (`MicrophoneRoute`).
final class RecordedMicrophone: WakeMicrophone {
    static let bytesPerSecond = 32_000
    /// Cut at whole samples of two bytes.
    let route = MicrophoneRoute<Data>(cut: { Data($0.dropFirst(Int($1 * Double(bytesPerSecond)) / 2 * 2)) })

    func authorize() async -> Bool { true }
    func startWake(id: UInt64, sound: @escaping @Sendable (Data) -> Void,
                   failed: @escaping @Sendable (String) -> Void) throws {
        route.startEngine(id: id, sound)
    }
    func stopWake(id: UInt64, hearFrom: Double?) { route.stopEngine(id: id, hearFrom: hearFrom) }

    /// 16 kHz mono 16-bit, from `core/jarvis-wake/tests/sound` (what is said when:
    /// `scenes.json` there).
    static func recording(_ name: String) throws -> Data {
        var url = URL(fileURLWithPath: #filePath)
        for _ in 1...4 { url.deleteLastPathComponent() }
        return Data(try Data(contentsOf: url.appendingPathComponent("core/jarvis-wake/tests/sound/\(name)")).dropFirst(44))
    }
}

/// A recogniser that keeps the sound it is given. It takes `delay` pieces of sound to start.
final class ListeningRecognizer: SpeechRecognizing {
    private struct State {
        var sound = Data()
        var running: UInt64?
        var starting: (id: UInt64, pieces: Int)?
        var answered: UInt64?
    }

    private let state = Mutex(State())
    private let route: MicrophoneRoute<Data>
    private let delay: Int
    private let stream: AsyncStream<SpeechRecognitionEvent>
    private let sink: AsyncStream<SpeechRecognitionEvent>.Continuation

    init(route: MicrophoneRoute<Data>, delay: Int) {
        self.route = route
        self.delay = delay
        (stream, sink) = AsyncStream.makeStream(of: SpeechRecognitionEvent.self)
    }

    func isAvailable() async -> Bool { true }
    func events() -> AsyncStream<SpeechRecognitionEvent> { stream }
    func start(id: UInt64) async { state.withLock { $0.starting = (id, delay) } }
    func finish(id: UInt64) async {}
    func stop(id: UInt64) async {
        let mine = state.withLock { s in
            defer { (s.running, s.starting) = (nil, nil) }
            return s.running == id
        }
        if mine { route.stop() }
    }

    /// Another piece of sound was played.
    func pieceWasPlayed() {
        let id: UInt64? = state.withLock { s in
            guard let (id, left) = s.starting else { return nil }
            guard left == 0 else {
                s.starting = (id, left - 1)
                return nil
            }
            (s.starting, s.running, s.sound) = (nil, id, Data())
            return id
        }
        guard id != nil else { return }
        route.startRecogniser { [weak self] piece in self?.state.withLock { $0.sound.append(piece) } }
    }

    var sound: Data { state.withLock { $0.sound } }
    var running: UInt64? { state.withLock { $0.running } }
    /// The recognition that `final` ended last.
    var answered: UInt64? { state.withLock { $0.answered } }
    func final(_ text: String) {
        guard let id = running else { return }
        state.withLock { $0.answered = id }
        sink.yield(.final(id: id, text: text))
    }
}

/// Recorded sound through the real engine, the real service and the real core.
@MainActor
@Suite("Wake word over recorded sound", .timeLimit(.minutes(1)))
struct WakeWordRecordingTests {
    private struct Rig {
        let app: AppHarness
        let microphone = RecordedMicrophone()
        let engine: JarvisWake
        let recognizer: ListeningRecognizer
        let synth = FakeSynthesizer()
        let clock = ManualClock()
        let voice: VoiceService

        @MainActor
        init(_ name: String, settings: VoiceSettings = wakeOn()) async throws {
            app = AppHarness(name)
            let engine = try JarvisWake()
            self.engine = engine
            recognizer = ListeningRecognizer(route: microphone.route, delay: 3)
            voice = VoiceService(
                ports: VoicePorts(recognizer: recognizer, synthesizer: synth,
                                  wakeWord: KeywordWakeWord(engine: engine, microphone: microphone),
                                  audio: FakeAudioSession()),
                center: app.center, settings: settings, clock: clock, tickInterval: nil
            )
            await voice.start()
            try await eventually("armed") { [voice] in voice.status.wakeArmed && voice.isSettled }
        }

        /// Plays `sound`, each tenth of a second when what the one before caused is done, and
        /// returns after `until` says so (or at the end).
        @MainActor
        func play(_ sound: Data, until: @MainActor (Int) -> Bool = { _ in false }) async throws {
            let piece = RecordedMicrophone.bytesPerSecond / 10
            for start in stride(from: 0, to: sound.count - piece, by: piece) {
                let listening = voice.status.wakeArmed
                let heard = try engine.work().heardSeconds
                microphone.route.deliver(sound.subdata(in: start..<start + piece), seconds: 0.1)
                if listening {
                    // The engine counts whole hundredths of a second.
                    try await eventually("the engine heard it") {
                        ((try? engine.work().heardSeconds) ?? 0) > heard + 0.08 || !voice.status.wakeArmed
                    }
                }
                try await eventually("settled") { voice.isSettled }
                recognizer.pieceWasPlayed()
                clock.advance(by: .milliseconds(100))
                voice.tick()
                if until(start + piece) { return }
            }
        }

        @MainActor
        func cleanUp() {
            voice.stop()
            app.cleanUp()
        }
    }

    @Test func aRequestInTheSameBreathReachesTheRecogniserWhole() async throws {
        let rig = try await Rig("wake-recording")
        defer { rig.cleanUp() }
        let sound = try RecordedMicrophone.recording("said.wav")
        // "Hey Jarvis," until 2.06 s, "set a timer for ten minutes." from 2.12 s to 3.39 s.
        var ended = 0
        try await rig.play(sound) { played in
            ended = played
            return played >= 35 * 3_200
        }
        #expect(rig.synth.cues.withLock { $0 } == [.listening])
        let given = rig.recognizer.sound
        // The engine is sure, so the recogniser hears what follows the phrase, although it began
        // only half a second later.
        let from = Double(ended - given.count) / 32_000
        #expect((2.0...2.12).contains(from), "the recogniser hears from \(from) s")
        #expect(given == sound.subdata(in: ended - given.count..<ended), "a gap, or sound out of order")

        rig.recognizer.final("Set a timer for ten minutes")
        try await eventually("the task") { rig.app.center.session != nil }
        #expect(rig.app.center.session?.text == "Set a timer for ten minutes")
        #expect(rig.app.center.session?.origin.isVoice == true, "never the owner's own words")
    }

    @Test func whatOnlySoundsLikeItStartsNothing() async throws {
        let rig = try await Rig("wake-recording-other")
        defer { rig.cleanUp() }
        // "Hey Travis, over here.", "The service was very slow.", the name in a sentence,
        // somebody reading a book. The engine is not sure of the first and asks the recogniser,
        // which writes what was said: no name in it.
        var asked = 0
        try await rig.play(RecordedMicrophone.recording("not-said.wav")) { played in
            if let running = rig.recognizer.running, running != rig.recognizer.answered {
                asked += 1
                #expect(played < 5 * RecordedMicrophone.bytesPerSecond, "only the first sounds like it")
                rig.recognizer.final("Hey Travis, over here.")
            }
            return false
        }
        #expect(asked <= 1)
        try await eventually("the engine listens again") { rig.voice.status.wakeArmed && rig.voice.isSettled }
        #expect(rig.synth.cues.withLock { $0 }.isEmpty)
        #expect(rig.voice.transcript == nil)
        #expect(rig.app.center.session == nil)
    }

    @Test func behindAnotherAppItHearsThePhraseWithTheSettingOnly() async throws {
        let sound = try RecordedMicrophone.recording("said.wav")
        let on = try await Rig("wake-recording-behind", settings: VoiceBehindOtherAppsTests.behind)
        defer { on.cleanUp() }
        on.voice.setScene(.background)
        try await eventually("settled") { on.voice.isSettled }
        try await on.play(sound) { _ in on.recognizer.running != nil }
        #expect(on.recognizer.running != nil)

        let off = try await Rig("wake-recording-not-behind")
        defer { off.cleanUp() }
        off.voice.setScene(.background)
        try await eventually("disarmed") { !off.voice.status.wakeArmed && off.voice.isSettled }
        #expect(!off.microphone.route.isWanted, "the microphone is off")
        try await off.play(sound)
        #expect(off.recognizer.sound.isEmpty)
        #expect(off.app.center.session == nil)
    }
}
