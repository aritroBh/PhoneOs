import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Voice as in the app, from the microphone's hardware to the core, on a phone with iOS's rules:
/// an audio session and a microphone that go on behind another app and do not start there, and a
/// clock that a test moves.
@MainActor
final class ListeningPhone {
    let audio = SimulatedAudioSession()
    let microphone = FakeMicrophone()
    let clock = ManualClock()
    let engine = MarkedEngine()
    /// The recogniser as the wake word, where the engine is broken.
    let fallback = FakeWakeWord()
    let synth = FakeSynthesizer()
    let notices = SimulatedNotices()
    let app: AppHarness
    let keeper: MicrophoneKeeper<FakeMicrophone>
    let recogniser: KeptRecogniser
    let voice: VoiceService
    /// iOS lists a call.
    let isInCall: Shared<Bool>
    private var tenths = 0

    static var everywhere: VoiceSettings {
        VoiceSettings(wakeWord: true, speakAnswers: .never, confirmPushToTalk: true, listenInBackground: true)
    }

    init(_ name: String, _ settings: VoiceSettings = ListeningPhone.everywhere) async throws {
        let (engine, fallback, isInCall) = (engine, fallback, Shared(false))
        self.isInCall = isInCall
        app = AppHarness(name, rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting], decline: [], yes: true))
        let coordinator = AudioSessionCoordinator(port: audio, clock: clock)
        await coordinator.start()
        keeper = MicrophoneKeeper(hardware: microphone, clock: clock, watches: false, authorize: { true }, converter: { { $0.data } })
        recogniser = KeptRecogniser(keeper)
        voice = VoiceService(
            ports: VoicePorts(recognizer: recogniser, synthesizer: synth,
                              wakeWord: KeywordWakeWord(engine: engine, microphone: keeper, fallback: fallback),
                              audio: CoordinatedVoiceAudio(coordinator: coordinator), microphone: keeper,
                              isInCall: { isInCall.now }),
            center: app.center, settings: settings, clock: clock, tickInterval: nil
        )
        voice.notices = OwnerNotices(port: notices)
        await voice.start()
        try await until("started") { self.voice.status.wakeArmed == settings.wakeWord }
    }

    func cleanUp() {
        voice.stop()
        app.cleanUp()
    }

    func settle() async throws {
        await keeper.settle()
        try await until("voice to settle") { true }
    }

    func until(_ what: String, _ condition: @escaping @MainActor () -> Bool) async throws {
        try await eventually(what) { voice.isSettled && (voice.notices?.isSettled ?? true) && condition() }
        await keeper.settle()
    }

    /// The room is there for so long, and time passes for everybody.
    func pass(_ seconds: Double) async throws {
        for _ in 0..<Int(seconds * 5) {
            clock.advance(by: .milliseconds(200))
            microphone.sounds()
            tenths += 2
            if tenths % 10 == 0 {
                await keeper.settle()
                keeper.look()
            }
            voice.tick()
            try await settle()
        }
    }

    /// Another app comes to the front.
    func leave() async throws {
        voice.setScene(.inactive)
        try await settle()
        audio.set { $0.inBackground = true }
        microphone.set { $0.isBehind = true }
        voice.setScene(.background)
        try await settle()
    }

    /// The owner opens Jarvis.
    func open() async throws {
        audio.set { $0.inBackground = false }
        microphone.set { $0.isBehind = false }
        voice.setScene(.inactive)
        voice.setScene(.active)
        try await settle()
    }

    func callBegins() async throws {
        isInCall.change { $0 = true }
        try await isTaken()
    }

    /// Something has the sound for itself: a call, Siri, a timer that rings.
    func isTaken() async throws {
        microphone.breaksDown(taken: true)
        audio.interrupt()
        try await until("the call has the microphone") { !self.voice.status.wakeArmed && self.voice.status.interrupted }
    }

    /// `resumes`: iOS lets the microphone go on behind another app.
    func callEnds(resumes: Bool = true) async throws {
        isInCall.change { $0 = false }
        microphone.set { ($0.isTaken, $0.mayComeBack) = (false, resumes) }
        audio.endInterruption(shouldResume: true)
        try await settle()
    }

    /// "Hey Jarvis, …": the engine reports the phrase, the recogniser hears the rest, a task runs to
    /// its end, and Jarvis listens again.
    func heyJarvis(_ request: String, sourceLocation: SourceLocation = #_sourceLocation) async throws {
        let before = app.history.count
        // (Past the echo of what Jarvis said last.)
        try await pass(6)
        microphone.sounds(1)
        try await until("the recogniser listens") { self.recogniser.running != nil }
        #expect(microphone.now.isRunning, sourceLocation: sourceLocation)
        recogniser.writes(request)
        try await until("the task is over") { self.app.history.count > before && self.app.center.session == nil }
        #expect(app.history.first?.heardByVoice == true, sourceLocation: sourceLocation)
        try await until("listens again") { self.voice.status.wakeArmed }
    }

    /// iOS shows the orange dot.
    var dot: Bool { microphone.now.isRunning }
}

/// One microphone for every listen (IPH-14): "Listen while I use other apps", over the real
/// service, the real core and the keeper of the hardware.
@Suite("One microphone for every listen (IPH-14)", .timeLimit(.minutes(2)))
@MainActor
struct OneMicrophoneTests {
    @Test func itIsSwitchedOnOnceForManyListensInFrontAndBehind() async throws {
        let phone = try await ListeningPhone("one-microphone")
        defer { phone.cleanUp() }
        phone.audio.set { $0.otherAppPlays = true }
        #expect(phone.dot)
        try await phone.heyJarvis("turn off Wi-Fi")
        try await phone.leave()
        let log = phone.audio.now.log
        try await phone.heyJarvis("turn off Wi-Fi")
        try await phone.heyJarvis("turn off Bluetooth")
        // A phrase and nothing after it.
        try await phone.pass(6)
        phone.microphone.sounds(1)
        try await phone.until("the recogniser listens") { phone.recogniser.running != nil }
        try await phone.pass(10)
        #expect(phone.voice.status.wakeArmed && phone.dot)
        try await phone.open()
        try await phone.leave()
        try await phone.heyJarvis("turn off Wi-Fi")
        #expect(phone.microphone.now.starts == 1 && phone.microphone.now.refusals == 0)
        #expect(phone.audio.now.log == log, "the audio session was touched behind another app")
        #expect(phone.audio.now.otherAppPlays, "the owner's music goes on")
    }

    @Test func withoutTheSettingItIsOffWhenNobodyListensAndBehindOtherApps() async throws {
        let phone = try await ListeningPhone("one-microphone-off", wakeOn())
        defer { phone.cleanUp() }
        phone.voice.pushToTalk(pressed: true)
        try await phone.until("listens") { phone.recogniser.running != nil }
        phone.recogniser.writes("write to Bob")
        try await phone.until("the row waits") { phone.voice.transcript?.needsConfirm == true }
        #expect(!phone.dot, "nobody listens")
        phone.voice.discardTranscript()
        try await phone.until("listens again") { phone.voice.status.wakeArmed }
        #expect(phone.dot)
        try await phone.leave()
        #expect(!phone.dot && !phone.audio.now.isActive)
        try await phone.pass(120)
        #expect(!phone.dot && phone.microphone.now.refusals == 0)
        #expect(phone.notices.now.log.allSatisfy { !$0.hasPrefix("post") }, "nobody expects it to listen there")
    }

    /// The recogniser writes for minutes at a time and costs the battery; the engine does not.
    @Test func theRecogniserRunsOnlyAfterThePhrase() async throws {
        let phone = try await ListeningPhone("one-microphone-engine")
        defer { phone.cleanUp() }
        try await phone.leave()
        try await phone.pass(300)
        #expect(phone.recogniser.started.withLock { $0.isEmpty } && phone.fallback.arms.withLock { $0.isEmpty })
        #expect(phone.engine.pieces > 1_000 && phone.keeper.secondsHeld < 3)
    }

    /// The engine has caught an internal error: the recogniser listens in its place, where the
    /// owner looks at Jarvis.
    @Test func aBrokenEngineIsReplacedInFrontOnly() async throws {
        let phone = try await ListeningPhone("one-microphone-broken")
        defer { phone.cleanUp() }
        phone.microphone.sounds(2)
        try await phone.until("broken") { !phone.voice.status.wakeArmed }
        try await phone.pass(6)
        #expect(phone.fallback.armed != nil)
        try await phone.leave()
        try await phone.pass(30)
        #expect(phone.fallback.armed == nil && phone.recogniser.running == nil && !phone.dot)
        #expect(phone.voice.status.needsOwner && phone.notices.now.alerts == [.notListening])
        try await phone.open()
        try await phone.pass(1)
        #expect(phone.fallback.armed != nil)
    }

    // MARK: - The lock

    @Test func aLockEndsItUntilJarvisIsOpenedAndIsNotTold() async throws {
        let phone = try await ListeningPhone("one-microphone-lock")
        defer { phone.cleanUp() }
        try await phone.leave()
        try await phone.pass(2)
        phone.voice.setLocked(true)
        try await phone.settle()
        #expect(!phone.dot && !phone.audio.now.isActive)
        #expect(phone.notices.now.waiting.isEmpty, "a notice comes on the locked phone")
        try await phone.pass(700)
        phone.voice.setLocked(false)
        try await phone.pass(700)
        #expect(!phone.dot && phone.microphone.now.refusals == 0, "iOS refuses it there")
        #expect(phone.notices.now.alerts.isEmpty && phone.notices.now.waiting.isEmpty)
        try await phone.open()
        #expect(phone.dot && phone.voice.status.wakeArmed)
        try await phone.leave()
        try await phone.heyJarvis("turn off Wi-Fi")
    }

    // MARK: - Lost all the same

    @Test func aCallTakesItAndIOSLetsItGoOn() async throws {
        let phone = try await ListeningPhone("one-microphone-call")
        defer { phone.cleanUp() }
        try await phone.leave()
        try await phone.pass(1)
        try await phone.callBegins()
        #expect(!phone.dot && phone.notices.now.waiting == [.notListening: .seconds(60)])
        try await phone.pass(30)
        #expect(phone.notices.now.alerts.isEmpty)
        try await phone.callEnds()
        try await phone.until("listens again") { phone.voice.status.wakeArmed }
        #expect(phone.dot)
        try await phone.pass(120)
        #expect(phone.notices.now.alerts.isEmpty && phone.notices.now.waiting == [.notListening: .seconds(600)])
        try await phone.heyJarvis("turn off Wi-Fi")
    }

    @Test func aCallTakesItAndIOSDoesNotGiveItBack() async throws {
        let phone = try await ListeningPhone("one-microphone-call-lost")
        defer { phone.cleanUp() }
        try await phone.leave()
        try await phone.callBegins()
        try await phone.pass(20)
        phone.audio.set { $0.failingActivations = 1_000 }
        try await phone.callEnds()
        try await phone.pass(25)
        #expect(phone.voice.status.needsOwner && !phone.dot)
        #expect(phone.notices.now.alerts == [.notListening])
        // Once, however long it lasts.
        try await phone.pass(1_300)
        #expect(phone.notices.now.alerts == [.notListening] && phone.notices.now.waiting.isEmpty)
        #expect(OwnerNotice.notListening.text == "Jarvis does not hear you now. It listens again when you open it.")
        #expect(!OwnerNotice.notListening.makesSound)
        phone.audio.set { $0.failingActivations = 0 }
        try await phone.open()
        #expect(phone.dot && phone.voice.status.wakeArmed && phone.notices.now.shown.isEmpty)
    }

    /// iOS suspends Jarvis in the call, and shows what was left with it.
    @Test func aLongCallIsToldByIOSAndTakenBackWhenItListensAgain() async throws {
        let phone = try await ListeningPhone("one-microphone-long-call")
        defer { phone.cleanUp() }
        try await phone.leave()
        try await phone.callBegins()
        // Suspended: only the clock goes on.
        phone.clock.advance(by: .seconds(900))
        phone.notices.timePasses()
        #expect(phone.notices.now.shown == [.notListening])
        try await phone.callEnds()
        try await phone.until("listens again") { phone.voice.status.wakeArmed }
        try await phone.pass(1)
        #expect(phone.notices.now.shown.isEmpty && phone.notices.now.alerts == [.notListening])
        // Lost again: that is news.
        try await phone.callBegins()
        #expect(phone.notices.now.waiting == [.notListening: .seconds(60)])
    }

    @Test func anotherAppHasItForLong() async throws {
        let phone = try await ListeningPhone("one-microphone-film")
        defer { phone.cleanUp() }
        try await phone.leave()
        phone.microphone.set { $0.isDeaf = true }
        try await phone.pass(20)
        #expect(phone.notices.now.alerts.isEmpty && phone.microphone.now.starts == 1)
        try await phone.pass(15)
        try await phone.until("given up") { phone.voice.status.needsOwner }
        #expect(!phone.dot && !phone.audio.now.isActive)
        try await phone.pass(1)
        #expect(phone.notices.now.alerts == [.notListening])
        let refusals = phone.microphone.now.refusals
        phone.microphone.set { $0.isDeaf = false }
        try await phone.pass(600)
        #expect(phone.microphone.now.refusals == refusals && phone.notices.now.alerts.count == 1)
        try await phone.open()
        #expect(phone.dot && phone.voice.status.wakeArmed && phone.notices.now.shown.isEmpty)
    }

    @Test func theAudioServiceRestarts() async throws {
        let phone = try await ListeningPhone("one-microphone-reset")
        defer { phone.cleanUp() }
        try await phone.leave()
        phone.keeper.servicesWereReset()
        phone.audio.report(.servicesReset)
        try await phone.until("given up") { phone.voice.status.needsOwner }
        #expect(!phone.dot && phone.microphone.now.renewals == 1)
        try await phone.pass(1)
        #expect(phone.notices.now.alerts == [.notListening])
        try await phone.open()
        #expect(phone.dot && phone.voice.status.wakeArmed)
        try await phone.heyJarvis("turn off Wi-Fi")
    }

    /// Headphones: the hardware stops, and iOS lets it start again only in front.
    @Test func anotherInputBehindAnotherApp() async throws {
        let phone = try await ListeningPhone("one-microphone-input")
        defer { phone.cleanUp() }
        // In front it goes on.
        phone.microphone.breaksDown()
        phone.keeper.hardwareChanged()
        try await phone.settle()
        #expect(phone.dot && phone.voice.status.wakeArmed)
        try await phone.leave()
        phone.microphone.breaksDown()
        phone.keeper.hardwareChanged()
        try await phone.pass(5)
        try await phone.until("given up") { phone.voice.status.needsOwner }
        try await phone.pass(1)
        #expect(phone.notices.now.alerts == [.notListening] && !phone.audio.now.isActive)
        try await phone.open()
        #expect(phone.dot && phone.voice.status.wakeArmed)
    }

    // MARK: - Telling it

    /// iOS ends Jarvis while it listens: the notification that waits is the only one who can say so.
    @Test func aNotificationWaitsForTheCaseThatIOSEndsJarvis() async throws {
        let phone = try await ListeningPhone("one-microphone-ended")
        defer { phone.cleanUp() }
        #expect(phone.notices.now.waiting.isEmpty, "in front there is nothing to tell")
        try await phone.leave()
        #expect(phone.notices.now.waiting == [.notListening: .seconds(600)])
        try await phone.pass(290)
        let posts = { phone.notices.now.log.filter { $0.hasPrefix("post") }.count }
        #expect(posts() == 1, "iOS is asked again and again")
        try await phone.pass(20)
        #expect(posts() == 2 && phone.notices.now.alerts.isEmpty)
        try await phone.open()
        #expect(phone.notices.now.waiting.isEmpty)
        // The owner switches it off, in Jarvis, and leaves.
        phone.voice.setSettings(wakeOn())
        try await phone.leave()
        try await phone.pass(700)
        #expect(phone.notices.now.waiting.isEmpty && phone.notices.now.alerts.isEmpty)
    }

    /// A run has notifications of its own; two at once say less than one.
    @Test func whileARunGoesOnItsNotificationsAreEnough() async throws {
        let phone = try await ListeningPhone("one-microphone-run")
        defer { phone.cleanUp() }
        try await phone.leave()
        // Its question stays open.
        phone.app.owner.rules.withLock { $0.approve = [] }
        guard case .success = phone.app.center.start("Turn off Wi-Fi", unasked: nil) else {
            Issue.record("refused")
            return
        }
        try await phone.until("runs") { phone.voice.status.otherTaskRunning }
        try await phone.callBegins()
        try await phone.pass(100)
        #expect(phone.notices.now.waiting.isEmpty && phone.notices.now.alerts.isEmpty)
        phone.app.center.cancelSession()
        try await phone.until("over") { phone.app.center.session == nil }
        try await phone.pass(1)
        #expect(phone.notices.now.waiting == [.notListening: .seconds(60)])
    }

    // MARK: - Whatever happens

    /// The orange dot and what Jarvis says about itself never differ, nothing listens on a locked
    /// phone, and iOS is not asked in vain.
    @Test(arguments: 1...8) func theDotAndJarvisSayTheSame(seed: Int) async throws {
        let phone = try await ListeningPhone("one-microphone-day-\(seed)")
        defer { phone.cleanUp() }
        var dice = SeededLuck(state: UInt64(seed) &* 7_919)
        func below(_ n: Int) -> Int { Int.random(in: 0..<n, using: &dice) }
        var (locked, inCall, behind, all) = (false, false, false, true)
        for step in 1...60 {
            var told = ""
            let refusals = phone.microphone.now.refusals
            switch below(12) {
            case 0, 1:
                told = "leaves"
                if !behind { try await phone.leave() }
                behind = true
            case 2 where !locked, 3 where !locked:
                told = "opens"
                if behind { try await phone.open() }
                behind = false
            case 4:
                locked.toggle()
                told = locked ? "locks" : "unlocks"
                phone.voice.setLocked(locked)
            case 5 where !inCall && phone.audio.now.isActive:
                told = "a call"
                inCall = true
                phone.microphone.breaksDown(taken: true)
                phone.audio.interrupt()
            case 6 where inCall:
                inCall = false
                let resumes = below(3) > 0
                told = "the call ends, \(resumes ? "and it may go on" : "for good")"
                if !resumes { phone.audio.set { $0.failingActivations = 8 } }
                try await phone.callEnds(resumes: resumes)
            case 7 where !inCall:
                told = "another input"
                phone.microphone.breaksDown()
                phone.keeper.hardwareChanged()
            case 8 where !inCall:
                let deaf = below(2) == 0
                told = "another app has it: \(deaf)"
                phone.microphone.set { $0.isDeaf = deaf }
            case 9:
                all.toggle()
                told = "everywhere \(all)"
                if !behind { phone.voice.setSettings(all ? ListeningPhone.everywhere : wakeOn()) }
            case 10:
                told = "the phrase"
                phone.microphone.sounds(1)
            default:
                told = "time"
                try await phone.pass(Double(1 + below(45)))
            }
            try await phone.settle()
            // The look every second, twice: what just happened is known.
            try await phone.pass(4)
            let status = phone.voice.status
            let says = status.wakeArmed || status.recognizing || status.keepsMicrophone
            #expect(!phone.dot || says, "\(step) \(told): the dot is on, and Jarvis says that it does not listen")
            let line = phone.voice.listeningState
            if case .notListening = line { #expect(!phone.dot, "\(step) \(told): the dot is on, and Control says: \(line.text)") }
            #expect(!line.hears || phone.dot, "\(step) \(told): the microphone is off, and Control says: \(line.text)")
            #expect(!phone.dot || !locked, "\(step) \(told): on while the phone is locked")
            #expect(!(phone.dot && status.needsOwner), "\(step) \(told)")
            if status.needsOwner { #expect(!phone.audio.now.isActive || status.speaking, "\(step) \(told)") }
            #expect(phone.microphone.now.refusals - refusals < 12, "\(step) \(told): asks iOS in vain")
        }
    }
}
