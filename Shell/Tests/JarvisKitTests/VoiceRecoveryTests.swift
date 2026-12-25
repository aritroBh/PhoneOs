import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// What takes the microphone from Jarvis, over the real service and core: voice comes back,
// says why it does not listen, and does not take the audio session again and again
// (docs/reviews/2026-12-24: VOICE-5, VOICE-7, VOICE-12, VOICE-20, VOICE-23 to VOICE-25).

@MainActor
@Suite("Voice: what takes the microphone away")
struct VoiceRecoveryTests {
    /// Seconds pass, tick after tick.
    private func pass(seconds: Int, _ h: VoiceHarness) async throws {
        for _ in 0..<seconds * 2 {
            h.pass(500)
            try await eventually("settled") { h.service.isSettled }
        }
    }

    private func started(_ name: String, _ settings: VoiceSettings) async throws -> VoiceHarness {
        let h = VoiceHarness(name, settings: settings)
        await h.service.start()
        try await eventually("started") { h.service.isSettled && (h.wake.armed != nil) == settings.wakeWord }
        return h
    }

    /// VOICE-5. iOS does not promise to report the end of an interruption.
    @Test func voiceComesBackAfterACallWhoseEndIsNeverReported() async throws {
        let h = try await started("voice-call", wakeOn())
        defer { h.cleanUp() }
        h.audio.failActivation.withLock { $0 = true }
        h.audio.interrupt()
        try await eventually("interrupted") { h.wake.armed == nil && h.service.isSettled }
        h.service.setScene(.background)
        try await pass(seconds: 30, h)
        #expect(h.wake.arms.withLock { $0.count } == 1, "nothing is tried behind another app")
        h.audio.failActivation.withLock { $0 = false }
        h.service.setScene(.active)
        try await eventually("armed again") { h.wake.armed != nil && h.service.isSettled }

        // In front it comes back by itself.
        h.audio.failActivation.withLock { $0 = true }
        h.audio.interrupt()
        try await eventually("interrupted") { h.wake.armed == nil && h.service.isSettled }
        try await pass(seconds: 2, h)
        #expect(h.wake.armed == nil)
        #expect(h.service.lastError?.contains("Voice is paused.") == true)
        h.audio.failActivation.withLock { $0 = false }
        try await pass(seconds: 2, h)
        #expect(h.wake.armed != nil)
        #expect(h.service.lastError == nil)
    }

    /// The owner began a song while Jarvis was in front: it is not stopped for "Hey Jarvis".
    @Test func anotherAppsSoundIsNotStoppedByItself() async throws {
        let h = try await started("voice-song", wakeOn())
        defer { h.cleanUp() }
        h.audio.otherAppPlays.withLock { $0 = true }
        h.audio.interrupt()
        try await eventually("interrupted") { h.wake.armed == nil && h.service.isSettled }
        try await pass(seconds: 30, h)
        #expect(h.audio.activations.withLock { $0 } == 1)
        #expect(h.service.lastError == "Another app is playing sound. Voice is paused.")
        // The microphone button does stop it.
        h.service.pushToTalk(pressed: true)
        try await eventually("listens") { h.recognizer.running != nil && h.service.isSettled }
        #expect(h.service.lastError == nil)
    }

    /// VOICE-12, VOICE-25. A touch during a call: the reason, no sound that says "I am
    /// listening", and nothing that listens. Before, the reason stayed for good.
    @Test func aRefusedTouchSaysWhyUntilVoiceWorksAgain() async throws {
        let h = try await started("voice-refused", defaultVoiceSettings())
        defer { h.cleanUp() }
        h.audio.failActivation.withLock { $0 = true }
        h.service.pushToTalk(pressed: true)
        try await eventually("refused") { h.service.lastError != nil && h.service.isSettled }
        #expect(h.service.lastError?.contains("Voice is paused.") == true)
        #expect(h.service.status.phase == .idle)
        #expect(h.recognizer.started.withLock { $0.isEmpty })
        #expect(h.synth.cues.withLock { $0.isEmpty } && h.synth.texts.isEmpty)
        h.audio.failActivation.withLock { $0 = false }
        h.service.pushToTalk(pressed: true)
        try await eventually("listens") { h.recognizer.running != nil && h.service.isSettled }
        #expect(h.service.lastError == nil)
    }

    /// VOICE-7. Before: twelve armings a minute, and no reason.
    @Test func aMicrophoneThatIsNotAllowedIsNamedAndNotTriedAgain() async throws {
        let h = VoiceHarness("voice-not-allowed", settings: wakeOn())
        defer { h.cleanUp() }
        h.wake.fails.withLock { $0 = "Speech recognition or the microphone is not allowed." }
        h.recognizer.allowed.withLock { $0 = .notAsked }
        await h.service.start()
        // The owner answers iOS's question with no.
        h.recognizer.allowed.withLock { $0 = .microphoneOff }
        try await eventually("not allowed") { !h.service.isAvailable && h.service.isSettled }
        try await pass(seconds: 60, h)
        #expect(h.wake.arms.withLock { $0.count } == 1)
        #expect(h.service.lastError == "The microphone is switched off for Jarvis.")
        // Allowed in Settings, and back.
        h.wake.fails.withLock { $0 = nil }
        h.recognizer.allowed.withLock { $0 = .ready }
        h.service.setScene(.background)
        h.service.setScene(.active)
        try await eventually("armed") { h.wake.armed != nil && h.service.isSettled }
        #expect(h.service.lastError == nil)
    }

    /// VOICE-20. Siri and Dictation are switched off: every start fails, and iOS says that
    /// recognition is available. Before: 693 activations of the audio session in an hour.
    @Test func whatFailsAgainAndAgainIsNamedAndNotTriedForEver() async throws {
        let h = VoiceHarness("voice-fails", settings: wakeOn())
        defer { h.cleanUp() }
        let reason = "Siri and Dictation are disabled"
        h.wake.fails.withLock { $0 = reason }
        await h.service.start()
        try await pass(seconds: 60, h)
        #expect(h.audio.activations.withLock { $0 } == 3)
        #expect(h.service.lastError == reason)
        h.wake.fails.withLock { $0 = nil }
        h.service.setScene(.inactive)
        h.service.setScene(.active)
        try await eventually("armed") { h.wake.armed != nil && h.service.isSettled }
        try await pass(seconds: 4, h)
        #expect(h.service.lastError == nil)
    }

    /// VOICE-7. Before: "I did not catch that.", as if it had listened.
    @Test func theButtonSaysThatJarvisCannotListen() async throws {
        let h = try await started("voice-button-fails", defaultVoiceSettings())
        defer { h.cleanUp() }
        h.service.pushToTalk(pressed: true)
        try await eventually("listens") { h.recognizer.running != nil && h.service.isSettled }
        h.recognizer.fail("Speech recognition or the microphone is not allowed.")
        try await eventually("said") { !h.synth.texts.isEmpty && h.service.isSettled }
        #expect(h.synth.texts == ["I cannot listen now. The reason is on your phone."])
        #expect(h.service.lastError == "Speech recognition or the microphone is not allowed.")
    }

    /// VOICE-23. The first touch brings up iOS's two questions, and the owner reads them.
    /// Before: "That was too long.", when they were answered.
    @Test func iOSsQuestionsDoNotCountAsSpeaking() async throws {
        let h = try await started("voice-questions", defaultVoiceSettings())
        defer { h.cleanUp() }
        let answered = Mutex(false)
        h.recognizer.questions.withLock {
            $0 = { while !answered.withLock({ $0 }) { try? await Task.sleep(for: .milliseconds(5)) } }
        }
        h.service.pushToTalk(pressed: true)
        for _ in 0..<60 { h.pass(500) }
        #expect(h.recognizer.started.withLock { $0.isEmpty })
        answered.withLock { $0 = true }
        try await eventually("listens") { h.recognizer.running != nil && h.service.isSettled }
        h.pass(500)
        try await eventually("settled") { h.service.isSettled }
        #expect(h.service.status.phase == .listening)
        #expect(h.synth.texts.isEmpty, "\(h.synth.texts)")
    }

    /// VOICE-24. "Hey Jarvis" is on, and iOS does not allow it.
    @Test(arguments: [VoiceReadiness.speechOff, .microphoneOff, .blocked, .notOnThisPhone])
    func whatIsNotAllowedIsNamed(missing: VoiceReadiness) async throws {
        let h = VoiceHarness("voice-missing", settings: wakeOn())
        defer { h.cleanUp() }
        h.recognizer.allowed.withLock { $0 = missing }
        await h.service.start()
        try await eventually("started") { h.service.isSettled }
        let reason = VoiceCheck.state(missing).sentence.text
        #expect(h.service.lastError == reason)
        #expect(h.wake.arms.withLock { $0.isEmpty })
        // The button says it when it is touched; there is none where nothing can be allowed.
        #expect(h.service.canPushToTalk == (missing != .notOnThisPhone))
        // An owner who does not want "Hey Jarvis" is not told again and again.
        h.service.setSettings(defaultVoiceSettings())
        #expect(h.service.lastError == nil)
        h.service.setSettings(wakeOn())
        #expect(h.service.lastError == reason)
        // Allowed (or its model has come) without a restart of the app.
        h.recognizer.allowed.withLock { $0 = .ready }
        h.service.setScene(.active)
        try await eventually("armed") { h.wake.armed != nil && h.service.isSettled }
        #expect(h.service.lastError == nil && h.service.canPushToTalk)
    }
}
