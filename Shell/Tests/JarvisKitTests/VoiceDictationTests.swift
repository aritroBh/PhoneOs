import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// Push to talk over the real service and core: what the owner dictated is not lost, whatever
// the recogniser does with its text, and whatever becomes of the start
// (docs/reviews/2026-12-24: VOICE-1, VOICE-18, VOICE-19, VOICE-21, APP-13).

@MainActor
@Suite("Voice: what was dictated is kept")
struct VoiceDictationTests {
    static let approving = ScriptedOwner.Rules(approve: [.firstUse, .systemSetting], decline: [], yes: true)

    /// The owner tapped the microphone button and dictates `parts`, thinking after each. The
    /// recogniser is one like Apple's on the phone: after about two seconds of silence it
    /// sends the utterance once more and then starts its text over.
    private func dictate(_ parts: [String], _ h: VoiceHarness) async throws {
        await h.service.start()
        h.service.pushToTalk(pressed: true)
        try await eventually("the recogniser runs") { h.recognizer.running != nil && h.service.isSettled }
        for n in parts.indices {
            h.recognizer.partial(parts[n])
            let said = parts[...n].joined(separator: " ")
            try await eventually("heard: \(said)") { h.service.transcript?.text == said && h.service.isSettled }
            h.pass(1_900)
            h.recognizer.partial(parts[n])
            h.pass(600)
            try await eventually("nothing more") { h.service.transcript?.text == said && h.service.isSettled }
        }
    }

    @Test(arguments: ["", "tomorrow at nine", "Remind me to call the dentist tomorrow at nine"])
    func theRowHoldsEverythingSaidBetweenTheTwoTaps(lastResult: String) async throws {
        let h = VoiceHarness("voice-dictation", settings: defaultVoiceSettings())
        defer { h.cleanUp() }
        try await dictate(["Remind me to call the dentist", "tomorrow at nine"], h)
        h.service.pushToTalk(pressed: false)
        try await eventually("finished") { !h.recognizer.finished.withLock { $0 }.isEmpty && h.service.isSettled }
        h.recognizer.final(lastResult)
        try await eventually("the row waits") { h.service.transcript?.needsConfirm == true && h.service.isSettled }
        #expect(h.service.transcript?.text == "Remind me to call the dentist tomorrow at nine")
        #expect(h.specs.isEmpty)
    }

    /// A headset is plugged in: the input changes and the recognition fails.
    @Test func aFailureWhileDictatingKeepsWhatWasHeard() async throws {
        let h = VoiceHarness("voice-dictation-failure", settings: defaultVoiceSettings())
        defer { h.cleanUp() }
        try await dictate(["Send a message to Bob that I will be late"], h)
        h.recognizer.fail("The audio input changed.")
        try await eventually("the row waits") { h.service.transcript?.needsConfirm == true && h.service.isSettled }
        #expect(h.service.transcript?.text == "Send a message to Bob that I will be late")
        #expect(h.synth.texts.isEmpty, "\(h.synth.texts)")
        #expect(h.specs.isEmpty)
    }

    /// Start on the row is refused (the rules file is damaged; a task began in between): the
    /// row is back with the words as the owner left them, and Start works when it may.
    @Test(arguments: [TaskCenter.Refusal.settingsUnavailable("The rules file is damaged."), .busy])
    func aRefusedStartBringsTheCorrectedRowBack(refusal: TaskCenter.Refusal) async throws {
        let app = AppHarness("voice-dictation-refused", rules: Self.approving)
        let recognizer = FakeRecognizer()
        let synth = FakeSynthesizer()
        let center = app.center
        var refusals = [refusal]
        var started: [(String, TaskOrigin)] = []
        let service = VoiceService(
            ports: VoicePorts(recognizer: recognizer, synthesizer: synth, wakeWord: FakeWakeWord(),
                              audio: FakeAudioSession()),
            center: center, settings: defaultVoiceSettings(), clock: ManualClock(), tickInterval: nil,
            startTask: { text, origin, request in
                guard refusals.isEmpty else { return refusals.removeFirst() }
                started.append((text, origin))
                return if case .failure(let refusal) = center.start(text, origin: origin, voiceRequest: request) { refusal } else { nil }
            }
        )
        defer {
            service.stop()
            app.cleanUp()
        }
        await service.start()
        service.pushToTalk(pressed: true)
        try await eventually("the recogniser runs") { recognizer.running != nil && service.isSettled }
        recognizer.partial("Turn off Bluetooth")
        service.pushToTalk(pressed: false)
        recognizer.final("Turn off Bluetooth")
        try await eventually("the row waits") { service.transcript?.needsConfirm == true && service.isSettled }
        service.confirmTranscript("Turn off Wi-Fi")
        try await eventually("refused") { !synth.texts.isEmpty && service.isSettled }
        #expect(service.transcript?.text == "Turn off Wi-Fi")
        #expect(service.transcript?.needsConfirm == true)
        #expect(started.isEmpty)
        // What the row shows takes the words over, also when the owner did not change them.
        var draft = TranscriptDraft()
        try draft.show(#require(service.transcript))
        #expect(draft.text == "Turn off Wi-Fi" && draft.canStart)

        service.confirmTranscript("Turn off Wi-Fi")
        try await eventually("started") { started.count == 1 && service.isSettled }
        #expect(started[0].0 == "Turn off Wi-Fi" && started[0].1 == .owner)
        try await eventually("ended") { center.session == nil && service.status.phase == .idle && service.isSettled }
        #expect(service.transcript == nil)
    }
}
