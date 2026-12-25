import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// The line under the switch in Control (GAP-15): whether "Hey Jarvis" is heard now, and why not.
@Suite("Listening state", .timeLimit(.minutes(1)))
@MainActor
struct ListeningStateTests {
    private static func status(_ phase: VoicePhase = .idle, armed: Bool = false, recognizing: Bool = false,
                               interrupted: Bool = false, needsOwner: Bool = false, triesAgain: Bool = false) -> VoiceStatus {
        VoiceStatus(phase: phase, wakeArmed: armed, recognizing: recognizing, speaking: false, otherTaskRunning: false,
                    interrupted: interrupted, keepsMicrophone: false, needsOwner: needsOwner, triesAgain: triesAgain, canTry: false, trying: false)
    }

    /// Whatever else is true: never "not listening" while the orange dot is on, and never
    /// "listening" while the microphone is off or gives no sound.
    @Test func itNeverContradictsTheOrangeDot() {
        let microphones: [MicrophoneNow] = [
            MicrophoneNow(isOn: false, hears: false), MicrophoneNow(isOn: true, hears: false), MicrophoneNow(isOn: true, hears: true),
        ]
        let phases: [VoicePhase] = [.idle, .listening, .confirming(text: "x"), .starting, .taskRunning(questionPending: false)]
        var seen = 0
        for microphone in microphones {
            for phase in phases {
                for bits in 0..<4_096 {
                    let is_ = { (n: Int) in bits & (1 << n) != 0 }
                    let state = ListeningState(ListeningState.Facts(
                        isOn: is_(0), isPhoneTest: is_(1),
                        status: Self.status(phase, armed: is_(2), recognizing: is_(3), interrupted: is_(4), needsOwner: is_(5)),
                        microphone: microphone, isLocked: is_(6), isShut: is_(7), missing: is_(8) ? "x" : nil,
                        broken: is_(9) ? "x" : nil, problem: is_(10) ? .refused : nil, isInCall: is_(11)
                    ))
                    if case .notListening = state { #expect(!microphone.isOn) } else { #expect(microphone.isOn) }
                    #expect(!state.hears || microphone.hears)
                    seen += 1
                }
            }
        }
        #expect(seen == 3 * 5 * 4_096)
    }

    @Test func theWords() {
        let off = MicrophoneNow(isOn: false, hears: false)
        func text(_ change: (inout ListeningState.Facts) -> Void) -> String {
            var facts = ListeningState.Facts(status: Self.status(), microphone: off)
            change(&facts)
            return ListeningState(facts).text
        }
        #expect(text { $0.isOn = false } == "Not listening: switched off.")
        #expect(text { $0.isPhoneTest = true } == "Not listening while the phone test runs.")
        #expect(text { $0.isLocked = true } == "Not listening: the iPhone is locked.")
        #expect(text { $0.isShut = true } == "Not listening: Jarvis is not open.")
        #expect(text { $0.isInCall = true } == "Not listening: a call has the microphone.")
        #expect(text { $0.problem = .otherApp } == "Not listening: another app has the microphone.")
        #expect(text { ($0.problem, $0.status) = (.otherApp, Self.status(triesAgain: true)) }
            == "Not listening: another app has the microphone. Jarvis tries again in a moment.")
        #expect(text { ($0.isInCall, $0.status) = (true, Self.status(triesAgain: true)) } == "Not listening: a call has the microphone.")
        #expect(text { $0.problem = .refused } == "Not listening: iOS does not give Jarvis the microphone now.")
        #expect(text { $0.problem = .otherSound } == "Not listening: another app plays sound.")
        #expect(text { $0.problem = .failed("No audio input.") } == "Not listening. No audio input.")
        #expect(text { $0.missing = "The microphone is switched off for Jarvis." } == "Not listening. The microphone is switched off for Jarvis.")
        #expect(text { $0.status = Self.status(.confirming(text: "x")) } == "Not listening while your words wait for Start on Ask.")
        #expect(text { _ in } == "Not listening yet.")
        #expect(text { $0.microphone = MicrophoneNow(isOn: true, hears: false) } == "The microphone is on. Jarvis listens in a moment.")
        // The first thing that is in the way is named, not the last.
        #expect(text { ($0.isOn, $0.isLocked, $0.isInCall) = (false, true, true) } == "Not listening: switched off.")
    }

    // MARK: - On the phone

    private func phone(_ name: String, _ settings: VoiceSettings = wakeOn(), _ body: (ListeningPhone) async throws -> Void) async throws {
        let phone = try await ListeningPhone("listening-state-\(name)", settings)
        defer { phone.cleanUp() }
        try await phone.pass(1)
        try await body(phone)
    }

    @Test func switchedOnAndOff() async throws {
        try await phone("switch") { phone in
            #expect(phone.voice.listeningState == .listening)
            #expect(phone.voice.listeningState.text == "Listening for \u{201C}Hey Jarvis\u{201D}.")
            phone.voice.setSettings(defaultVoiceSettings())
            try await phone.settle()
            #expect(phone.voice.listeningState == .notListening(.switchedOff) && !phone.dot)
            // Push to talk works all the same.
            phone.voice.pushToTalk(pressed: true)
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .hearsYou && phone.dot)
        }
    }

    @Test func theLock() async throws {
        try await phone("lock") { phone in
            phone.voice.setLocked(true)
            try await phone.settle()
            #expect(phone.voice.listeningState == .notListening(.locked))
            phone.voice.setLocked(false)
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .listening)
        }
    }

    @Test func aCallAndATimerThatRings() async throws {
        try await phone("call") { phone in
            try await phone.callBegins()
            #expect(phone.voice.listeningState == .notListening(.call))
            // Longer than Jarvis asks for the microphone by itself.
            phone.audio.set { $0.failingActivations = 100 }
            try await phone.pass(60)
            #expect(phone.voice.listeningState == .notListening(.call))
            phone.audio.set { $0.failingActivations = 0 }
            try await phone.callEnds()
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .listening)

            try await phone.isTaken()
            #expect(phone.voice.listeningState == .notListening(.otherApp, again: true))
            try await phone.callEnds()
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .listening)
        }
    }

    /// The microphone runs and gives only zeros.
    @Test func anotherAppHasTheMicrophone() async throws {
        try await phone("deaf") { phone in
            phone.microphone.set { $0.isDeaf = true }
            try await phone.until("it is noticed") {
                phone.clock.advance(by: .milliseconds(200))
                phone.voice.tick()
                return !phone.voice.listeningState.hears
            }
            #expect(phone.voice.listeningState == .microphoneOn && phone.dot)
            // (It is started anew at once, and after a pause when that does not help.)
            try await phone.pass(4)
            #expect(phone.voice.listeningState == .notListening(.otherApp, again: true) && !phone.dot)
            try await phone.pass(30)
            #expect(phone.voice.listeningState == .notListening(.otherApp), "it is tried without end")
            // "Try it" is the owner's touch: it is tried anew.
            phone.microphone.set { $0.isDeaf = false }
            phone.voice.tryWakeWord(true)
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .listening && phone.voice.trial?.isOn == true)
        }
    }

    @Test func iOSDoesNotAllowIt() async throws {
        try await phone("permission") { phone in
            phone.recogniser.allowed.withLock { $0 = .microphoneOff }
            phone.voice.setScene(.active)
            try await phone.until("it is read again") { phone.voice.readiness == .microphoneOff && !phone.dot }
            #expect(phone.voice.listeningState.text == "Not listening. The microphone is switched off for Jarvis.")
            #expect(!phone.voice.canTry)
        }
    }

    @Test func anotherAppPlaysOrIOSRefuses() async throws {
        try await phone("refused") { phone in
            phone.audio.set { $0.failingActivations = 100 }
            try await phone.isTaken()
            try await phone.pass(4)
            #expect(phone.voice.listeningState == .notListening(.refused, again: true))
            try await phone.pass(30)
            #expect(phone.voice.listeningState == .notListening(.refused))
        }
        try await phone("music") { phone in
            phone.audio.set { $0.otherAppPlays = true }
            try await phone.isTaken()
            try await phone.pass(4)
            #expect(phone.voice.listeningState == .notListening(.otherSound, again: true))
        }
    }

    @Test func thePhoneTestKeepsItOff() async throws {
        try await phone("phone-test") { phone in
            phone.voice.isPhoneTestRunning = true
            phone.voice.setSettings(defaultVoiceSettings())
            try await phone.settle()
            #expect(phone.voice.listeningState == .notListening(.phoneTest))
        }
    }

    @Test func behindAnotherApp() async throws {
        try await phone("behind") { phone in
            try await phone.leave()
            #expect(phone.voice.listeningState == .notListening(.notInFront))
        }
        try await phone("behind-everywhere", ListeningPhone.everywhere) { phone in
            try await phone.leave()
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .listening)
            phone.voice.setLocked(true)
            try await phone.settle()
            #expect(phone.voice.listeningState == .notListening(.locked))
            phone.voice.setLocked(false)
            try await phone.pass(1)
            #expect(phone.voice.listeningState == .notListening(.notInFront), "it listens again when Jarvis is opened")
        }
    }

    @Test func aRequestATaskAndWordsThatWait() async throws {
        try await phone("exchange") { phone in
            phone.microphone.sounds(1)
            try await phone.until("the recogniser listens") { phone.recogniser.running != nil }
            try await phone.pass(0.4)
            #expect(phone.voice.listeningState == .hearsYou)
            phone.app.owner.rules.withLock { $0.approve = [] }
            phone.recogniser.writes("turn off Wi-Fi")
            try await phone.until("the task runs") {
                if case .taskRunning = phone.voice.status.phase { true } else { false }
            }
            try await phone.pass(0.4)
            #expect(phone.voice.listeningState == .hearsStop)
            phone.app.center.cancelSession()
            try await phone.until("it is over") { phone.app.center.session == nil && phone.voice.status.wakeArmed }

            phone.voice.pushToTalk(pressed: true)
            // (Past the echo of what Jarvis said last.)
            try await phone.pass(1)
            phone.recogniser.writes("write to Bob")
            try await phone.until("the words wait") { phone.voice.transcript?.needsConfirm == true }
            #expect(phone.voice.listeningState == .notListening(.wordsWait))
        }
    }

    // MARK: - Try it

    @Test func thePhraseIsShownAndStartsNothing() async throws {
        try await phone("try") { phone in
            #expect(phone.voice.trial == nil && phone.voice.canTry)
            phone.voice.tryWakeWord(true)
            try await phone.settle()
            #expect(phone.voice.trial?.text == "Say \u{201C}Hey Jarvis\u{201D}. Nothing starts while you try it.")
            phone.microphone.sounds(1)
            try await phone.until("it is heard") { phone.voice.trial?.times == 1 }
            #expect(phone.voice.trial?.text == "Heard you, clearly.")
            try await phone.pass(1)
            phone.microphone.sounds(3)
            try await phone.until("it is heard again") { phone.voice.trial?.times == 2 }
            #expect(phone.voice.trial?.text == "Heard you 2 times, the last time not clearly.")
            try await phone.pass(5)
            #expect(phone.recogniser.started.withLock { $0.isEmpty } && phone.voice.spoken.isEmpty)
            #expect(phone.app.center.session == nil && phone.app.history.isEmpty)
            phone.voice.tryWakeWord(false)
            #expect(phone.voice.trial == nil)
            try await phone.settle()
            #expect(phone.voice.trial == nil && phone.voice.canTry && phone.voice.status.wakeArmed)
            try await phone.heyJarvis("turn off Wi-Fi")
        }
    }

    @Test func whatCameOfItStaysUntilTheOwnerLeaves() async throws {
        try await phone("try-ends") { phone in
            phone.voice.tryWakeWord(true)
            try await phone.pass(31)
            #expect(phone.voice.trial?.isOn == false)
            #expect(phone.voice.trial?.text == "Jarvis did not hear it. Come closer, or say it a little louder.")
            // Once more, and it is heard, not clearly.
            phone.voice.tryWakeWord(true)
            try await phone.settle()
            #expect(phone.voice.trial == WakeWordTrial())
            phone.microphone.sounds(3)
            try await phone.until("it is heard") { phone.voice.trial?.times == 1 }
            #expect(phone.voice.trial?.text == "Heard you, but not clearly. Come closer, or say it a little slower.")
            try await phone.pass(31)
            #expect(phone.voice.trial == WakeWordTrial(isOn: false, times: 1, wasClear: false))
            phone.voice.tryWakeWord(false)
            #expect(phone.voice.trial == nil)
        }
    }

    /// The engine is broken and the recogniser stands in: its text holds the phrase.
    @Test func withoutTheEngineTheWordsAreRead() async throws {
        try await phone("try-fallback") { phone in
            phone.microphone.sounds(2)
            try await phone.until("the engine broke") { !phone.voice.status.wakeArmed }
            try await phone.pass(6)
            #expect(phone.fallback.armed != nil)
            phone.voice.tryWakeWord(true)
            try await phone.settle()
            phone.fallback.hear("Hey Jarvis open Settings")
            try await phone.until("it is heard") { phone.voice.trial?.times == 1 }
            #expect(phone.voice.trial?.wasClear == true)
            try await phone.pass(5)
            #expect(phone.voice.trial?.times == 1 && phone.app.center.session == nil && phone.app.history.isEmpty)
        }
    }
}
