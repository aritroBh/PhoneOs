import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Collects a coordinator's events.
final class AudioEvents: Sendable {
    private final class Seen: Sendable { let all = Mutex<[AudioSessionCoordinator.Event]>([]) }
    private let seen: Seen
    private let reader: Task<Void, Never>

    init(_ coordinator: AudioSessionCoordinator) {
        let (events, seen) = (coordinator.events(), Seen())
        self.seen = seen
        reader = Task { for await event in events { seen.all.withLock { $0.append(event) } } }
    }

    var all: [AudioSessionCoordinator.Event] { seen.all.withLock { $0 } }
    deinit { reader.cancel() }
}

@Suite("Audio session: one owner", .timeLimit(.minutes(1)))
struct AudioSessionCoordinatorTests {
    typealias Configuration = AudioSessionConfiguration

    private func make(clock: any MonotonicClock = SystemMonotonicClock()) async -> (AudioSessionCoordinator, SimulatedAudioSession) {
        let phone = SimulatedAudioSession()
        let coordinator = AudioSessionCoordinator(port: phone, clock: clock)
        await coordinator.start()
        return (coordinator, phone)
    }

    /// Every set of claims, and the state that serves it.
    struct Row: Sendable, CustomStringConvertible {
        var claims: Set<AudioClaim>
        var category: Configuration.Category
        var options: Configuration.Options
        var silence: Bool
        var description: String { claims.map(\.rawValue).sorted().joined(separator: "+") }
    }

    static let rows: [Row] = [
        Row(claims: [.stayingAwake], category: .playback, options: [.mixWithOthers], silence: true),
        Row(claims: [.voiceSpeaking], category: .playback, options: [.duckOthers], silence: false),
        Row(claims: [.voiceSpeaking, .stayingAwake], category: .playback, options: [.duckOthers], silence: true),
        Row(claims: [.voiceListening], category: .playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP], silence: false),
        Row(claims: [.voiceListening, .voiceSpeaking], category: .playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP], silence: false),
        Row(claims: [.voiceListening, .stayingAwake], category: .playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP], silence: true),
        Row(claims: Set(AudioClaim.allCases), category: .playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP], silence: true),
    ]

    @Test("what each set of claims needs", arguments: rows)
    func table(row: Row) {
        let wanted = Configuration(category: row.category, options: row.options, isActive: true, playsSilence: row.silence)
        #expect(Configuration.serving(row.claims) == wanted)
        #expect(Configuration.serving([]) == .inactive)
        #expect(!Configuration.inactive.isActive && !Configuration.inactive.playsSilence)
    }

    @Test("while Jarvis only stays awake, other apps' sound goes on")
    func otherAppsGoOn() async throws {
        let (coordinator, phone) = await make()
        phone.set { $0.otherAppPlays = true }
        try await coordinator.claim(.stayingAwake)
        #expect(phone.now.otherAppPlays)
        #expect(phone.now.keepsRunning)
        await coordinator.release(.stayingAwake)
        #expect(phone.now.otherAppPlays)
        #expect(!phone.now.isActive && !phone.now.playsSilence)
    }

    /// The reason for one owner: voice's "deactivate" must not end what keeps Jarvis awake.
    @Test("voice ending does not switch the silence off, nor for a moment")
    func voiceEndsWhileAwake() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.stayingAwake)
        try await coordinator.claim(.voiceListening)
        #expect(phone.now.category == .playAndRecord)
        #expect(phone.now.keepsRunning)
        phone.set { $0.log = [] }
        await coordinator.release(.voiceListening, .voiceSpeaking)
        #expect(phone.now.category == .playback)
        #expect(phone.now.keepsRunning)
        // Nobody else was playing: the session was never deactivated on the way.
        #expect(!phone.now.log.contains("deactivate"), "\(phone.now.log)")
        #expect(!phone.now.log.contains("silence off"), "\(phone.now.log)")
    }

    @Test("staying awake ending does not switch the microphone off")
    func awakeEndsWhileListening() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.voiceListening)
        try await coordinator.claim(.stayingAwake)
        phone.set { $0.log = [] }
        await coordinator.release(.stayingAwake)
        #expect(phone.now.isActive && phone.now.category == .playAndRecord)
        #expect(phone.now.log == ["silence off"], "\(phone.now.log)")
    }

    /// Music a listening Jarvis stopped waits for a deactivation before it goes on.
    @Test("music that listening stopped goes on when voice ends, also when Jarvis stays awake")
    func musicGoesOn() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.stayingAwake)
        phone.set { $0.otherAppPlays = true }
        try await coordinator.claim(.voiceListening)
        #expect(!phone.now.otherAppPlays && phone.now.otherAppWaits)
        await coordinator.release(.voiceListening)
        #expect(phone.now.otherAppPlays, "the music was never told to go on")
        #expect(phone.now.keepsRunning, "telling it cost Jarvis the silence")
    }

    /// iOS lowers the others until the session is deactivated.
    @Test("music that speaking lowered is loud again when voice ends, also when Jarvis stays awake")
    func musicIsLoudAgain() async throws {
        let (coordinator, phone) = await make()
        phone.set { $0.otherAppPlays = true }
        try await coordinator.claim(.stayingAwake)
        try await coordinator.claim(.voiceSpeaking)
        #expect(phone.now.otherAppPlays && phone.now.otherAppIsLowered)
        await coordinator.release(.voiceSpeaking)
        #expect(phone.now.otherAppPlays && !phone.now.otherAppIsLowered)
        #expect(phone.now.keepsRunning)
    }

    /// iOS can refuse to activate even a session that mixes when the app has just given up
    /// what kept it running, and a run must not end for a song.
    @Test("in the background the music waits rather than Jarvis letting go of the session", arguments: [AudioClaim.voiceListening, .voiceSpeaking])
    func musicWaits(voice: AudioClaim) async throws {
        let (coordinator, phone) = await make()
        phone.set { $0.otherAppPlays = true }
        try await coordinator.claim(.stayingAwake)
        try await coordinator.claim(voice)
        await coordinator.setInFront(false)
        phone.set { ($0.inBackground, $0.log) = (true, []) }
        await coordinator.release(voice)
        #expect(!phone.now.log.contains("deactivate"), "\(phone.now.log)")
        #expect(phone.now.keepsRunning && phone.now.options == [.mixWithOthers])
        #expect(phone.now.otherAppWaits || phone.now.otherAppIsLowered)

        // Back in front it goes on, and Jarvis stays awake.
        phone.set { $0.inBackground = false }
        await coordinator.setInFront(true)
        #expect(phone.now.otherAppPlays && !phone.now.otherAppIsLowered)
        #expect(phone.now.keepsRunning)

        // Or when nothing needs the session any more, wherever Jarvis is.
        try await coordinator.claim(voice)
        await coordinator.setInFront(false)
        phone.set { $0.inBackground = true }
        await coordinator.release(voice)
        await coordinator.release(.stayingAwake)
        #expect(phone.now.otherAppPlays && !phone.now.otherAppIsLowered)
        #expect(!phone.now.isActive)
    }

    @Test("a microphone iOS refuses in the background does not cost Jarvis the silence")
    func refusedMicrophone() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.stayingAwake)
        phone.set { $0.inBackground = true }
        await #expect(throws: SimulatedAudioSession.Refused.self) { try await coordinator.claim(.voiceListening) }
        #expect(await coordinator.claims == [.stayingAwake])
        #expect(phone.now.keepsRunning)
        #expect(phone.now.category == .playback)
        // Speaking mixes with other apps: allowed there.
        try await coordinator.claim(.voiceSpeaking)
        #expect(phone.now.options == [.duckOthers])
        #expect(phone.now.keepsRunning)
    }

    @Test("a claim that failed is not held, and works when it is made again")
    func failedClaim() async throws {
        let (coordinator, phone) = await make()
        phone.set { $0.failingActivations = 1 }
        await #expect(throws: SimulatedAudioSession.Refused.self) { try await coordinator.claim(.stayingAwake) }
        #expect(await !coordinator.holds(.stayingAwake))
        #expect(await coordinator.applied == .inactive)
        try await coordinator.claim(.stayingAwake)
        #expect(phone.now.keepsRunning)
        // The player can fail too, with the session active.
        await coordinator.release(.stayingAwake)
        phone.set { $0.failingSilence = 1 }
        await #expect(throws: SimulatedAudioSession.Refused.self) { try await coordinator.claim(.stayingAwake) }
        #expect(!phone.now.isActive, "the session stayed active for nobody")
    }

    @Test("an interruption ends every claim and says which; they can be made again after it")
    func interruption() async throws {
        let (coordinator, phone) = await make()
        let events = AudioEvents(coordinator)
        try await coordinator.claim(.stayingAwake)
        try await coordinator.claim(.voiceListening)
        phone.interrupt()
        try await waitUntil { events.all.count == 1 }
        #expect(events.all == [.interruptionBegan(ended: [.stayingAwake, .voiceListening])])
        #expect(await coordinator.claims.isEmpty)
        #expect(await coordinator.applied == .inactive)
        await #expect(throws: SimulatedAudioSession.Refused.self) { try await coordinator.claim(.stayingAwake) }
        phone.endInterruption(shouldResume: false)
        try await waitUntil { events.all.count == 2 }
        #expect(events.all.last == .interruptionEnded(shouldResume: false))
        try await coordinator.claim(.stayingAwake)
        #expect(phone.now.keepsRunning)
    }

    @Test("silence that stops by itself is started again; when that fails the claims end")
    func silenceStops() async throws {
        let (coordinator, phone) = await make()
        let events = AudioEvents(coordinator)
        try await coordinator.claim(.stayingAwake)
        phone.report(.silenceStopped)
        try await waitUntil { phone.now.keepsRunning }
        #expect(await coordinator.holds(.stayingAwake))

        phone.set { $0.failingSilence = 1 }
        phone.report(.silenceStopped)
        try await waitUntil { events.all == [.lost([.stayingAwake])] }
        #expect(await coordinator.claims.isEmpty)
        #expect(!phone.now.isActive)
    }

    /// Leaving a car or losing the headphones can stop the player without a report, while it
    /// goes on saying that it plays.
    @Test("another output: the silence starts anew, whatever the player says")
    func outputChanges() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.stayingAwake)
        phone.set { $0.playerIsDeaf = true }
        #expect(phone.isPlayingSilence)
        phone.report(.outputChanged)
        try await waitUntil { phone.now.keepsRunning }
        #expect(await coordinator.holds(.stayingAwake))
        // Nothing to start when nobody needs it.
        await coordinator.release(.stayingAwake)
        phone.set { $0.log = [] }
        phone.report(.outputChanged)
        phone.report(.routeChanged)
        try await coordinator.claim(.voiceSpeaking)
        phone.report(.outputChanged)
        for _ in 0..<20 { await Task.yield() }
        #expect(!phone.now.log.contains("silence on"), "\(phone.now.log)")
    }

    /// The same without any report: only the place in the sound tells it.
    @Test("silence that stands still between two looks starts anew; two looks at the same moment say nothing")
    func standsStill() async throws {
        let clock = ManualClock()
        let (coordinator, phone) = await make(clock: clock)
        try await coordinator.claim(.stayingAwake)
        func starts() -> Int { phone.now.log.filter { $0 == "silence on" }.count }
        await coordinator.check()
        phone.set { $0.playerIsDeaf = true }
        // A player moves on in steps: the same place a moment later is no news.
        clock.advance(by: .milliseconds(100))
        await coordinator.check()
        #expect(starts() == 1)
        clock.advance(by: .seconds(1))
        await coordinator.check()
        clock.advance(by: .seconds(1))
        await coordinator.check()
        #expect(starts() == 2)
        #expect(phone.now.keepsRunning)
        for _ in 0..<10 {
            clock.advance(by: .seconds(1))
            await coordinator.check()
        }
        #expect(starts() == 2, "one that moves on is left alone")

        // Voice alone plays no silence: nothing to look at.
        await coordinator.release(.stayingAwake)
        try await coordinator.claim(.voiceSpeaking)
        phone.set { $0.playerIsDeaf = true }
        for _ in 0..<3 {
            clock.advance(by: .seconds(1))
            await coordinator.check()
        }
        #expect(starts() == 2)
    }

    /// Headphones in the middle of a run, with another app in front: iOS lets no microphone begin
    /// there, so the session it runs in is not started anew for the sake of the silence.
    @Test("behind another app the microphone's session is left alone when only the silence stopped")
    func outputChangesWhileItListensBehind() async throws {
        let clock = ManualClock()
        let (coordinator, phone) = await make(clock: clock)
        let events = AudioEvents(coordinator)
        try await coordinator.claim(.voiceListeningBesideOthers)
        try await coordinator.claim(.stayingAwake)
        phone.set { $0.inBackground = true }
        await coordinator.setInFront(false)
        phone.set { ($0.playerIsDeaf, $0.log) = (true, []) }
        phone.report(.outputChanged)
        try await waitUntil { phone.now.keepsRunning }
        #expect(phone.now.log == ["silence off", "silence on"])
        // One that stops without a report, too.
        phone.set { ($0.playerIsDeaf, $0.log) = (true, []) }
        for _ in 0..<3 {
            clock.advance(by: .seconds(1))
            await coordinator.check()
        }
        #expect(phone.now.keepsRunning && phone.now.log == ["silence off", "silence on"])
        #expect(events.all.isEmpty)
        #expect(await coordinator.claims == [.voiceListeningBesideOthers, .stayingAwake])
        // In front everything is applied again, as before.
        phone.set { ($0.inBackground, $0.playerIsDeaf, $0.log) = (false, true, []) }
        await coordinator.setInFront(true)
        phone.report(.outputChanged)
        try await waitUntil { phone.now.keepsRunning }
        #expect(phone.now.log == ["silence off", "category playAndRecord", "activate", "silence on"])
    }

    /// A new player that stays silent as well means that the session is gone.
    @Test("a new player that does not play either: the session is started anew, and what iOS refuses has ended")
    func theSessionWentWithTheSilence() async throws {
        let clock = ManualClock()
        let (coordinator, phone) = await make(clock: clock)
        let events = AudioEvents(coordinator)
        try await coordinator.claim(.voiceListeningBesideOthers)
        try await coordinator.claim(.stayingAwake)
        await coordinator.setInFront(false)
        await coordinator.check()
        phone.set { $0.inBackground = true }
        phone.dropSilently()
        clock.advance(by: .seconds(1))
        await coordinator.check()
        try await waitUntil { events.all == [.lost([.voiceListeningBesideOthers, .stayingAwake])] }
        #expect(await coordinator.claims.isEmpty)
        // Without the microphone the silence comes back.
        try await coordinator.claim(.stayingAwake)
        #expect(phone.now.keepsRunning)
    }

    @Test("a restart of the audio service reads as an interruption that is over")
    func servicesReset() async throws {
        let (coordinator, phone) = await make()
        let events = AudioEvents(coordinator)
        try await coordinator.claim(.stayingAwake)
        phone.report(.servicesReset)
        try await waitUntil { events.all.count == 2 }
        #expect(events.all == [.interruptionBegan(ended: [.stayingAwake]), .interruptionEnded(shouldResume: false)])
        try await coordinator.claim(.stayingAwake)
        #expect(phone.now.keepsRunning)
    }

    @Test("a session iOS took without a word is taken back by applying everything again")
    func reapply() async throws {
        let (coordinator, phone) = await make()
        try await coordinator.claim(.stayingAwake)
        phone.dropSilently()
        await coordinator.reapply()
        #expect(phone.now.keepsRunning)
        // With nothing claimed nothing is touched.
        await coordinator.release(.stayingAwake)
        phone.set { $0.log = [] }
        await coordinator.reapply()
        #expect(phone.now.log.isEmpty)
    }

    /// Whatever the order: the session always is what the held claims need, and nothing is
    /// left on when none is held.
    @Test("random orders of claims, releases and refusals", arguments: 0..<40)
    func randomOrders(seed: Int) async throws {
        var random = SeededRandom(seed: UInt64(seed) &+ 1)
        let (coordinator, phone) = await make()
        for step in 0..<60 {
            let claim = AudioClaim.allCases.randomElement(using: &random)!
            switch Int.random(in: 0..<11, using: &random) {
            case 0..<4: try? await coordinator.claim(claim)
            case 4..<8: await coordinator.release(claim)
            case 8:
                phone.set { $0.inBackground.toggle() }
                await coordinator.setInFront(!phone.now.inBackground)
            case 9: phone.set { $0.otherAppPlays = $0.otherAppPlays || !$0.isActive }
            default: phone.set { $0.failingActivations = 1 }
            }
            let (claims, applied) = (await coordinator.claims, await coordinator.applied)
            let now = phone.now
            #expect(applied == .serving(claims), "seed \(seed), step \(step): \(now.log.suffix(6))")
            #expect(now.isActive == !claims.isEmpty, "seed \(seed), step \(step): \(now.log.suffix(6))")
            #expect(now.playsSilence == claims.contains(.stayingAwake), "seed \(seed), step \(step)")
            if now.isActive { #expect(now.category == applied.category && now.options == applied.options) }
        }
        for claim in AudioClaim.allCases { await coordinator.release(claim) }
        #expect(!phone.now.isActive && !phone.now.playsSilence)
        #expect(!phone.now.otherAppWaits && !phone.now.otherAppIsLowered, "seed \(seed): other apps were never told to go on")
    }
}

/// A small fixed-seed generator (SplitMix64), so a failing order can be run again.
struct SeededRandom: RandomNumberGenerator {
    private var state: UInt64
    init(seed: UInt64) { state = seed }

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}

/// Voice over the shared session (the app's wiring), on the real core.
@Suite("Audio session: voice shares it", .timeLimit(.minutes(1)))
@MainActor
struct SharedVoiceAudioTests {
    /// Reads voice's audio events.
    private func reading(_ audio: CoordinatedVoiceAudio) -> (Task<Void, Never>, () -> [AudioSessionEvent]) {
        let seen = Seen()
        let events = audio.events()
        let task = Task { for await event in events { seen.all.withLock { $0.append(event) } } }
        return (task, { seen.all.withLock { $0 } })
    }

    private final class Seen: Sendable { let all = Mutex<[AudioSessionEvent]>([]) }

    @Test("voice hears of an interruption only while it uses the session")
    func interruptionsForVoice() async throws {
        let phone = SimulatedAudioSession()
        let coordinator = AudioSessionCoordinator(port: phone)
        await coordinator.start()
        let all = AudioEvents(coordinator)
        let audio = CoordinatedVoiceAudio(coordinator: coordinator)
        let (reader, seen) = reading(audio)
        defer { reader.cancel() }

        try await coordinator.claim(.stayingAwake)
        phone.interrupt()
        phone.endInterruption()
        try await waitUntil { all.all.count == 2 }
        phone.report(.routeChanged)
        try await eventually("the route change alone") { seen() == [.routeChanged] }

        try await audio.activate()
        phone.interrupt()
        phone.endInterruption(shouldResume: true)
        try await eventually("the interruption") { seen().count == 3 }
        #expect(seen() == [.routeChanged, .interruptionBegan, .interruptionEnded(shouldResume: true)])
    }

    /// While a task runs behind another app Jarvis is awake now, so it says its fixed lines
    /// there. A session that stops other apps' sound is refused in the background; before
    /// voice said what it needs the session for, "Done." ended in "The audio session could
    /// not start".
    @Test("a line said in the background needs no microphone session, and voice goes on")
    func speaksFromTheBackground() async throws {
        let phone = SimulatedAudioSession()
        let coordinator = AudioSessionCoordinator(port: phone)
        await coordinator.start()
        let app = AppHarness("voice-background")
        defer { app.cleanUp() }
        let (recognizer, wake, synth) = (FakeRecognizer(), FakeWakeWord(), FakeSynthesizer())
        let clock = ManualClock()
        let voice = VoiceService(
            ports: VoicePorts(recognizer: recognizer, synthesizer: synth, wakeWord: wake,
                              audio: CoordinatedVoiceAudio(coordinator: coordinator)),
            center: app.center, settings: wakeOn(), clock: clock, tickInterval: nil
        )
        defer { voice.stop() }
        await voice.start()
        try await eventually("the wake word") { wake.armed != nil }
        #expect(phone.now.category == .playAndRecord, "listening uses the microphone's category")

        // The first-use question stays open, so the task still runs when Jarvis leaves.
        app.owner.rules.withLock { $0.approve = [] }
        try await coordinator.claim(.stayingAwake)
        wake.hear("Hey Jarvis, turn off Wi-Fi")
        try await eventually("the question") { app.owner.broker.pending != nil }
        voice.setScene(.background)
        phone.set { $0.inBackground = true }
        try await eventually("nothing listens") { voice.isSettled && recognizer.running == nil && wake.armed == nil }
        #expect(phone.now.keepsRunning)

        app.center.cancelSession()
        try await eventually("the closing line") { synth.texts.last == "Stopped." && voice.isSettled }
        #expect(voice.lastError == nil, "\(voice.lastError ?? "")")
        try await eventually("the session given back") { phone.now.options == [.mixWithOthers] }
        #expect(phone.now.keepsRunning)
    }
}
