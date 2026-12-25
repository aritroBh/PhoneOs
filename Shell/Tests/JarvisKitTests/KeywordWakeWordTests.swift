import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A microphone a test plays sound into.
final class PlayedMicrophone: WakeMicrophone {
    struct Stop: Equatable {
        var id: UInt64
        var hearFrom: Double?
    }

    private struct State {
        var sound: (@Sendable (Data) -> Void)?
        var failed: (@Sendable (String) -> Void)?
        var started: [UInt64] = []
        var stopped: [Stop] = []
        var wasAsked = false
    }

    private let state = Mutex(State())
    private let allowed: Bool
    /// Held open by a test that wants to act during the permission question.
    private let asked: AsyncStream<Void>?

    init(allowed: Bool = true, asked: AsyncStream<Void>? = nil) {
        self.allowed = allowed
        self.asked = asked
    }

    func authorize() async -> Bool {
        state.withLock { $0.wasAsked = true }
        if let asked { for await _ in asked {} }
        return allowed
    }

    func startWake(id: UInt64, sound: @escaping @Sendable (Data) -> Void,
                   failed: @escaping @Sendable (String) -> Void) throws {
        state.withLock {
            $0.sound = sound
            $0.failed = failed
            $0.started.append(id)
        }
    }

    func stopWake(id: UInt64, hearFrom: Double?) {
        state.withLock { $0.stopped.append(Stop(id: id, hearFrom: hearFrom)) }
    }

    /// The permission question is open.
    var wasAsked: Bool { state.withLock { $0.wasAsked } }
    var started: [UInt64] { state.withLock { $0.started } }
    var stopped: [Stop] { state.withLock { $0.stopped } }
    /// The hardware delivers `seconds` of sound (the fake engine looks at its first byte).
    func play(_ mark: UInt8 = 0, seconds: Double = 0.1) {
        var piece = Data(count: Int(seconds * 32_000))
        piece[0] = mark
        state.withLock { $0.sound }?(piece)
    }
    func breakDown(_ reason: String) { state.withLock { $0.failed }?(reason) }
}

/// An engine that "hears" the phrase in a piece marked 1 (3: without being sure) and breaks on
/// one marked 2.
final class MarkedEngine: WakeEngine {
    private struct State {
        var heard = 0.0
        var pieces = 0
        var restarts = 0
    }

    private let state = Mutex(State())
    /// Held by a test that wants the engine to be slow.
    let gate = NSLock()

    func hear(_ sound: Data) throws -> [HeardPhrase] {
        gate.withLock {}
        let at = state.withLock { s in
            s.pieces += 1
            s.heard += Double(sound.count) / 32_000
            return s.heard
        }
        if sound.first == 2 { throw InjectedError(message: "broken") }
        return switch sound.first {
        case 1: [HeardPhrase(at: at, sure: true)]
        case 3: [HeardPhrase(at: at, sure: false)]
        default: []
        }
    }

    func restart() throws {
        state.withLock {
            $0.restarts += 1
            $0.heard = 0
        }
    }

    var pieces: Int { state.withLock { $0.pieces } }
    var restarts: Int { state.withLock { $0.restarts } }
}

/// Everything a wake word reported.
final class WakeReports: Sendable {
    private final class Seen: Sendable { let all = Mutex<[WakeWordEvent]>([]) }
    private let seen: Seen
    private let reader: Task<Void, Never>

    init(_ wake: any WakeWordDetecting) {
        let (events, seen) = (wake.events(), Seen())
        self.seen = seen
        reader = Task { for await event in events { seen.all.withLock { $0.append(event) } } }
    }

    deinit { reader.cancel() }

    var all: [WakeWordEvent] { seen.all.withLock { $0 } }
}

/// `KeywordWakeWord` with a stand-in for the engine: what is reported, what is handed to the
/// recogniser, and what happens when a part of it fails.
@Suite("Keyword wake word")
struct KeywordWakeWordTests {
    private let microphone = PlayedMicrophone()
    private let engine = MarkedEngine()

    @Test func aPhraseIsReportedForItsArmingAndTheRecogniserHearsFromItsEnd() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let reports = WakeReports(wake)
        await wake.arm(id: 7)
        #expect(microphone.started == [7])
        for _ in 1...19 { microphone.play() }
        microphone.play(1)
        try await eventually("the phrase is reported") { reports.all == [.detected(id: 7, sure: true)] }
        await wake.disarm(id: 7)
        let stop = try #require(microphone.stopped.first)
        #expect(stop.id == 7)
        #expect(abs((stop.hearFrom ?? 0) - 2.0) < 0.001)
        #expect(microphone.stopped.count == 1)
    }

    @Test func withoutAPhraseNothingIsHandedOver() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        await wake.arm(id: 1)
        microphone.play()
        await wake.disarm(id: 1)
        #expect(microphone.stopped == [.init(id: 1, hearFrom: nil)])
    }

    @Test func aPhraseTheCoreLetPassIsNotHandedOverLater() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let reports = WakeReports(wake)
        await wake.arm(id: 1)
        microphone.play(1)
        try await eventually("reported") { reports.all.count == 1 }
        // The core did nothing with it (Jarvis was covered); it goes on listening.
        for _ in 1...15 { microphone.play() }
        await wake.disarm(id: 1)
        #expect(microphone.stopped == [.init(id: 1, hearFrom: nil)])
    }

    @Test func everyArmingStartsAfresh() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let reports = WakeReports(wake)
        await wake.arm(id: 1)
        microphone.play(1)
        try await eventually("the first") { reports.all.count == 1 }
        await wake.disarm(id: 1)
        await wake.arm(id: 2)
        #expect(engine.restarts == 2)
        microphone.play()
        microphone.play(1)
        try await eventually("the second") { reports.all.count == 2 }
        #expect(reports.all == [.detected(id: 1, sure: true), .detected(id: 2, sure: true)])
        // An old id disarms nothing.
        await wake.disarm(id: 1)
        #expect(microphone.stopped.count == 1)
        await wake.disarm(id: 2)
        #expect(abs((microphone.stopped.last?.hearFrom ?? 9) - 0.2) < 0.001)
    }

    /// Its network is three megabytes: Jarvis's first screen does not wait for it.
    @Test func theEngineIsMadeForTheFirstArmingAndOnce() async {
        final class Made: Sendable { let times = Mutex(0) }
        let (made, engine) = (Made(), engine)
        @Sendable func make() -> (any WakeEngine)? {
            made.times.withLock { $0 += 1 }
            return engine
        }
        let wake = KeywordWakeWord(engine: make(), microphone: microphone)
        #expect(made.times.withLock { $0 } == 0)
        for id in 1...3 as ClosedRange<UInt64> {
            await wake.arm(id: id)
            await wake.disarm(id: id)
        }
        #expect(made.times.withLock { $0 } == 1)
        #expect(engine.restarts == 3)
    }

    @Test func disarmingWhileThePermissionIsAskedWins() async throws {
        let (asked, answer) = AsyncStream.makeStream(of: Void.self)
        let microphone = PlayedMicrophone(asked: asked)
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let arming = Task { await wake.arm(id: 1) }
        try await eventually("the question") { microphone.wasAsked }
        await wake.disarm(id: 1)
        answer.finish()
        await arming.value
        #expect(microphone.started.isEmpty)
    }

    @Test func withoutPermissionItSaysSo() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: PlayedMicrophone(allowed: false))
        let reports = WakeReports(wake)
        await wake.arm(id: 3)
        try await eventually("failed") { !reports.all.isEmpty }
        guard case .failed(3, let reason) = reports.all[0] else {
            Issue.record("\(reports.all)")
            return
        }
        #expect(reason.contains("not allowed"))
    }

    @Test func aMicrophoneThatStopsIsReportedOnce() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let reports = WakeReports(wake)
        await wake.arm(id: 1)
        microphone.breakDown("The audio input changed.")
        microphone.breakDown("The microphone stopped.")
        try await eventually("failed") { !reports.all.isEmpty }
        #expect(reports.all == [.failed(id: 1, reason: "The audio input changed.")])
    }

    @Test func aBrokenEngineIsReportedAndTheRecogniserListensInstead() async throws {
        let fallback = FakeWakeWord()
        let wake = KeywordWakeWord(engine: engine, microphone: microphone, fallback: fallback)
        let reports = WakeReports(wake)
        await wake.arm(id: 1)
        microphone.play(2)
        try await eventually("failed") { reports.all.count == 1 }
        guard case .failed(1, _) = reports.all[0] else {
            Issue.record("\(reports.all)")
            return
        }
        #expect(microphone.stopped == [.init(id: 1, hearFrom: nil)])
        #expect(!wake.usesEngine)
        // The core arms it again after its delay.
        await wake.arm(id: 2)
        #expect(fallback.armed == 2)
        #expect(microphone.started == [1])
        fallback.hear("Hey Jarvis, what time is it")
        try await eventually("the words arrive") { reports.all.count == 2 }
        #expect(reports.all[1] == .final(id: 2, text: "Hey Jarvis, what time is it"))
        await wake.disarm(id: 2)
        #expect(fallback.armed == nil)
    }

    @Test func withoutAnEngineTheRecogniserListensFromTheStart() async {
        let fallback = FakeWakeWord()
        let wake = KeywordWakeWord(engine: nil, microphone: microphone, fallback: fallback)
        await wake.arm(id: 1)
        #expect(fallback.armed == 1)
        #expect(microphone.started.isEmpty)
    }

    @Test func aSlowEngineNeverHoldsTheMicrophoneUp() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        await wake.arm(id: 1)
        // Returns although the engine is stuck: a microphone that waited would hang here.
        engine.gate.withLock { for _ in 1...200 { microphone.play() } }
        try await eventually("the engine caught up") { engine.pieces == KeywordWakeWord.maxPieces }
        microphone.play()
        try await eventually("and hears on") { engine.pieces == KeywordWakeWord.maxPieces + 1 }
    }

    @Test func whenTheEngineIsNotSureTheRecogniserHearsThePhraseToo() async throws {
        let wake = KeywordWakeWord(engine: engine, microphone: microphone)
        let reports = WakeReports(wake)
        // Said two seconds after listening began, and half a second after.
        for (id, before, from) in [(1, 19, 2.0 - KeywordWakeWord.lead), (2, 4, 0)] as [(UInt64, Int, Double)] {
            await wake.arm(id: id)
            for _ in 0..<before { microphone.play() }
            microphone.play(3)
            try await eventually("reported") { reports.all.last == .detected(id: id, sure: false) }
            await wake.disarm(id: id)
            #expect(abs((microphone.stopped.last?.hearFrom ?? 9) - from) < 0.001, "\(id)")
        }
    }
}
