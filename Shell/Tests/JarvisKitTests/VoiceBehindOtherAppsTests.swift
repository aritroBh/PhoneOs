import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// "Listen while I use other apps": the setting, the audio session it needs, and the wake
/// word behind another app, over the real core and the simulated audio system.
@MainActor
@Suite("Voice behind other apps", .timeLimit(.minutes(1)))
struct VoiceBehindOtherAppsTests {
    static var behind: VoiceSettings {
        VoiceSettings(wakeWord: true, speakAnswers: .never, confirmPushToTalk: true, listenInBackground: true)
    }

    // MARK: - The setting

    @Test func itIsOffByDefaultAndAValueThatCannotBeReadIsOff() throws {
        func decode(_ json: String) throws -> JarvisSettings {
            try JSONDecoder().decode(JarvisSettings.self, from: Data(json.utf8))
        }
        #expect(!JarvisSettings().voiceListenInBackground)
        #expect(!JarvisSettings().voice.listenInBackground)
        #expect(try !decode("{}").voiceListenInBackground)
        #expect(try !decode(#"{"voice_listen_in_background": "yes"}"#).voiceListenInBackground)
        #expect(try decode(#"{"voice_listen_in_background": true}"#).voice.listenInBackground)
        var on = JarvisSettings()
        on.voiceListenInBackground = true
        #expect(try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(on)) == on)
        // On its own it changes nothing: the wake word is what listens.
        #expect(!on.voice.listensBehindOtherApps)
        on.voiceWakeWord = true
        #expect(on.voice.listensBehindOtherApps)
    }

    // MARK: - The audio session

    @Test func listeningBesideOtherAppsLetsTheirSoundGoOn() {
        let quiet = AudioSessionConfiguration.serving([.voiceListeningBesideOthers])
        #expect(quiet.category == .playAndRecord && quiet.isActive && quiet.mixes && !quiet.playsSilence)
        #expect(quiet.options == [.defaultToSpeaker, .allowBluetoothA2DP, .mixWithOthers])
        // While a run keeps Jarvis awake the microphone's session stays as it is.
        var awake = quiet
        awake.playsSilence = true
        #expect(AudioSessionConfiguration.serving([.voiceListeningBesideOthers, .stayingAwake]) == awake)
        #expect(AudioSessionConfiguration.serving([.voiceListeningBesideOthers, .voiceSpeaking]) == quiet)
    }

    /// Voice over the real core, the coordinator and the simulated phone.
    private struct Rig {
        let phone = SimulatedAudioSession()
        let coordinator: AudioSessionCoordinator
        let app: AppHarness
        let recognizer = FakeRecognizer()
        let wake = FakeKeywordEngine()
        let synth = FakeSynthesizer()
        let clock = ManualClock()
        let voice: VoiceService

        @MainActor
        init(_ name: String, settings: VoiceSettings) async {
            coordinator = AudioSessionCoordinator(port: phone)
            await coordinator.start()
            app = AppHarness(name)
            voice = VoiceService(
                ports: VoicePorts(recognizer: recognizer, synthesizer: synth, wakeWord: wake,
                                  audio: CoordinatedVoiceAudio(coordinator: coordinator)),
                center: app.center, settings: settings, clock: clock, tickInterval: nil
            )
            await voice.start()
        }

        @MainActor
        func goBehind() {
            voice.setScene(.inactive)
            voice.setScene(.background)
            phone.set { $0.inBackground = true }
        }

        @MainActor
        func pass(_ seconds: Int) {
            clock.advance(by: .seconds(seconds))
            voice.tick()
        }

        @MainActor
        func cleanUp() {
            voice.stop()
            app.cleanUp()
        }
    }

    @Test func theWakeWordGoesOnBehindAnotherAppInTheSessionStartedInFront() async throws {
        let rig = await Rig("voice-behind", settings: Self.behind)
        defer { rig.cleanUp() }
        rig.phone.set { $0.otherAppPlays = true }
        try await eventually("armed") { rig.wake.armed != nil && rig.voice.isSettled }
        #expect(rig.phone.now.otherAppPlays, "the owner's music goes on")
        let before = rig.phone.now.log

        rig.goBehind()
        try await eventually("settled") { rig.voice.isSettled }
        #expect(rig.wake.armed != nil)
        #expect(rig.phone.now.log == before, "iOS would refuse to start the microphone here")

        rig.wake.detect()
        try await eventually("the recogniser hears what follows") { rig.recognizer.running != nil && rig.wake.armed == nil }
        rig.recognizer.final("turn off Wi-Fi")
        try await eventually("a task starts") { rig.app.center.session != nil }
        #expect(rig.app.center.session?.origin.isVoice == true, "never the owner's own words")
        #expect(rig.phone.now.isActive && rig.phone.now.category == .playAndRecord)
    }

    @Test func withoutTheSettingNothingListensThere() async throws {
        let rig = await Rig("voice-not-behind", settings: wakeOn())
        defer { rig.cleanUp() }
        try await eventually("armed") { rig.wake.armed != nil && rig.voice.isSettled }
        rig.goBehind()
        try await eventually("nothing listens") { rig.wake.armed == nil && rig.voice.isSettled }
        #expect(!rig.phone.now.isActive)
    }

    @Test func aFailureThereIsTriedAgainInTheSameSession() async throws {
        let rig = await Rig("voice-behind-retry", settings: Self.behind)
        defer { rig.cleanUp() }
        try await eventually("armed") { rig.wake.armed != nil && rig.voice.isSettled }
        rig.goBehind()
        let first = try #require(rig.wake.armed)
        let before = rig.phone.now.log
        rig.wake.fail("The audio input changed.")
        try await eventually("not armed") { !rig.voice.status.wakeArmed && rig.voice.isSettled }
        rig.pass(6)
        try await eventually("armed again") { (rig.wake.armed ?? 0) > first && rig.voice.isSettled }
        #expect(rig.phone.now.log == before)
        #expect(rig.voice.lastError == nil)
    }

    @Test func lockingEndsItAndOnlyJarvisInFrontStartsItAgain() async throws {
        let rig = await Rig("voice-behind-lock", settings: Self.behind)
        defer { rig.cleanUp() }
        try await eventually("armed") { rig.wake.armed != nil && rig.voice.isSettled }
        rig.goBehind()
        rig.voice.setLocked(true)
        try await eventually("nothing listens") { rig.wake.armed == nil && rig.voice.isSettled }
        #expect(!rig.phone.now.isActive)
        // Unlocked with another app in front: iOS would refuse the microphone, so it is not asked
        // for. (Before IPH-14 it was, once, and Control showed an error of the audio session.)
        let before = rig.phone.now.log
        rig.voice.setLocked(false)
        for _ in 1...5 {
            rig.pass(6)
            try await eventually("settled") { rig.voice.isSettled }
        }
        #expect(rig.phone.now.log == before)
        #expect(!rig.voice.status.wakeArmed && rig.voice.status.needsOwner)
        #expect(rig.voice.lastError == nil)

        rig.phone.set { $0.inBackground = false }
        rig.voice.setScene(.active)
        try await eventually("armed in front") { rig.voice.status.wakeArmed && rig.voice.isSettled }
        #expect(rig.phone.now.isActive)
    }

    @Test func changingTheSettingChangesTheSessionAtOnce() async throws {
        let rig = await Rig("voice-behind-switch", settings: wakeOn())
        defer { rig.cleanUp() }
        try await eventually("armed") { rig.wake.armed != nil && rig.voice.isSettled }
        #expect(!rig.phone.now.options.contains(.mixWithOthers))
        // In front, where the switch is: behind another app it would be too late.
        rig.voice.setSettings(Self.behind)
        try await eventually("mixes") { rig.phone.now.options.contains(.mixWithOthers) && rig.voice.isSettled }
        #expect(rig.phone.now.isActive && rig.phone.now.category == .playAndRecord)
        #expect(!rig.phone.now.log.contains("deactivate"))
        rig.voice.setSettings(wakeOn())
        try await eventually("as before") { !rig.phone.now.options.contains(.mixWithOthers) && rig.voice.isSettled }
        #expect(rig.phone.now.isActive)
        rig.voice.setSettings(defaultVoiceSettings())
        try await eventually("given back") { !rig.phone.now.isActive }
    }
}

/// A wake-word engine a test speaks for: it reports the phrase without words.
final class FakeKeywordEngine: WakeWordDetecting {
    private let stream: AsyncStream<WakeWordEvent>
    private let sink: AsyncStream<WakeWordEvent>.Continuation
    private let current = Mutex<UInt64?>(nil)

    init() { (stream, sink) = AsyncStream.makeStream(of: WakeWordEvent.self) }

    func events() -> AsyncStream<WakeWordEvent> { stream }
    func arm(id: UInt64) async { current.withLock { $0 = id } }
    func disarm(id: UInt64) async { current.withLock { if $0 == id { $0 = nil } } }

    var armed: UInt64? { current.withLock { $0 } }
    func detect(sure: Bool = true) { if let id = armed { sink.yield(.detected(id: id, sure: sure)) } }
    func fail(_ reason: String) {
        guard let id = current.withLock({ id in defer { id = nil }; return id }) else { return }
        sink.yield(.failed(id: id, reason: reason))
    }
}
