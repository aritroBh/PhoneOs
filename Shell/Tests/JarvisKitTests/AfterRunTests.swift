import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Says it is done after opening `opens`; `before` runs right before it says so.
private final class AnsweringModel: ModelProvider, Sendable {
    private let script: ScriptedModel
    private let calls = Mutex(0)
    private let opens: PhoneWithApps.App
    private let before: @Sendable () async -> Void
    var capabilities: ModelCapabilities { script.capabilities }

    init(opens app: PhoneWithApps.App = PhoneWithApps.weather, before: @escaping @Sendable () async -> Void = {}) {
        script = ScriptedModel(steps: [.openApp(app.id), .done("12 degrees and rain")])
        opens = app
        self.before = before
    }

    func generate(_ request: ModelRequest) async throws -> String {
        let call = calls.withLock { n -> Int in
            n += 1
            return n
        }
        if call == 2 { await before() }
        return try await script.generate(request)
    }
}

@MainActor
final class DarkDisplay: AwayDisplay {
    var brightness = 0.7 { didSet { all.append(brightness) } }
    var isIdleTimerDisabled = false
    var isProximityMonitoringEnabled = false
    /// Every brightness that was set.
    private(set) var all: [Double] = []
}

@Suite("After a run: what is in front")
struct AfterRunRuleTests {
    @Test("the owner's words say whether they wait for an answer, for an app, or for a deed", arguments: [
        ("When does my flight leave?", .answer), ("what's on my calendar today", .answer), ("Check the weather", .answer),
        ("Jarvis, can you tell me the score", .answer), (TryIt.task, .answer), ("Open the weather and tell me if I need an umbrella", .answer),
        ("Go to my bank and let me know what is left", .answer), ("Call Mom and tell her that I am late", .app), ("Call Anna and tell Melanie", .app), ("Will it rain tomorrow?", .answer), ("Wann fährt der nächste Zug?", .answer),
        ("Play my playlist", .app), ("Could you please open Maps?", .app), ("Show me the photos from Rome", .app), ("call Mom", .app),
        ("Turn off Wi-Fi", .deed), ("please add milk to the list", .deed), ("Schreib Mama, dass ich später komme", .deed),
        ("", .deed), ("?", .answer),
    ] as [(String, AfterRun.Wish)])
    func words(text: String, wish: AfterRun.Wish) {
        #expect(AfterRun.wish(text) == wish)
    }

    @Test("Jarvis comes to the front for an answer, after what was said to it, and in Away mode; not over an app that was asked for")
    func rule() {
        func shows(_ words: String?, voice: Bool = false, another: Bool = false, ok: Bool = true, away: Bool = false) -> Bool {
            AfterRun.showsJarvis(words: words, byVoice: voice, forAnother: another, succeeded: ok, inAwayMode: away)
        }
        #expect(shows("When does my flight leave?"))
        #expect(shows("Turn off Wi-Fi", voice: true) && !shows("Turn off Wi-Fi"))
        #expect(!shows("Play my playlist") && !shows("Play my playlist", voice: true))
        #expect(!shows("When does my flight leave?", ok: false), "there is nothing to read")
        #expect(!shows("When does my flight leave?", another: true), "the device gets it")
        #expect(!shows(nil) && !shows(nil, voice: true), "a workflow's name asks for nothing")
        #expect(shows(nil, away: true) && shows("Play my playlist", ok: false, away: true))
    }
}

@Suite("After a run: Jarvis comes back with the result", .timeLimit(.minutes(1)))
@MainActor
struct ComeBackTests {
    private static let jarvis = PhoneWithApps.jarvis.id
    private static let weather = PhoneWithApps.weather.id

    private func harness(_ name: String, _ phone: PhoneWithApps, away: AwayModeController? = nil,
                         model: AnsweringModel = AnsweringModel()) -> BackgroundHarness {
        BackgroundHarness(name, demoRunner: { _, _ in phone }, demoModel: { _ in model }, away: away)
    }

    /// As iOS reports it when the runner has opened Jarvis: a moment later.
    private func arrive(_ h: BackgroundHarness, _ phone: PhoneWithApps) async throws {
        try await eventually("Jarvis to be opened") { phone.launches.last == Self.jarvis }
        await Task.yield()
        h.open()
    }

    @Test("a question asked behind another app: the end is announced with Jarvis in front, and no notification tells it")
    func answer() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let h = harness("back-answer", phone)
        defer { h.cleanUp() }
        var sceneAtTheEnd: AppScene?
        h.app.center.observe { if case .sessionFinished = $0 { sceneAtTheEnd = h.running.keepAlive.scene } }
        let task = try h.app.center.start("What is the weather?").get()
        h.leave()
        try await arrive(h, phone)
        #expect(try await value(of: task, "the run").outcome.status == .success)
        #expect(phone.launches == [Self.weather, Self.jarvis])
        #expect(sceneAtTheEnd == .front, "voice reads an answer only then")
        #expect(h.notices.now.alerts.isEmpty, "\(h.notices.now.log)")
        try await h.expectReleased("an answer")
    }

    @Test("asked for an app, or for a deed: the other app stays, and the end is told", arguments: ["Open the weather", "Turn on the rain alert"])
    func stays(words: String) async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let h = harness("back-stays", phone)
        defer { h.cleanUp() }
        let task = try h.app.center.start(words).get()
        h.leave()
        #expect(try await value(of: task, "the run").outcome.status == .success)
        #expect(phone.launches == [Self.weather])
        try await h.expectReleased(words, told: .done)
    }

    @Test("said to Jarvis: it comes back after a deed too")
    func voice() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let h = harness("back-voice", phone)
        defer { h.cleanUp() }
        let task = try h.app.center.start("Turn on the rain alert", origin: .voice).get()
        h.leave()
        try await arrive(h, phone)
        _ = try await value(of: task, "the run")
        #expect(phone.launches.last == Self.jarvis)
    }

    @Test("an owner who has gone on to another app keeps it")
    func ownerWentOn() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let h = harness("back-other", phone, model: AnsweringModel(before: {
            // After Jarvis has looked at Weather for the last time.
            phone.open(PhoneWithApps.messages)
        }))
        defer { h.cleanUp() }
        let task = try h.app.center.start("What is the weather?").get()
        h.leave()
        _ = try await value(of: task, "the run")
        #expect(!phone.launches.contains(Self.jarvis), "\(phone.calls)")
        try await h.expectReleased("an owner who went on", told: .done)
    }

    @Test("not on a locked phone, not over itself, not with a runner that would start it anew; and one that does not come holds nobody up")
    func whenNot() async throws {
        func opened(_ phone: PhoneWithApps, from app: String? = nil) async -> Bool {
            let h = harness("back-when", phone)
            defer { h.cleanUp() }
            var told = 0
            let was = await h.app.coordinator.comeForward(from: app, settings: JarvisSettings()) { told += 1 }
            #expect(told == (phone.launches.isEmpty ? 0 : 1), "Away mode hears of it right before")
            return was
        }
        #expect(await opened(PhoneWithApps(front: PhoneWithApps.weather)))
        #expect(await opened(PhoneWithApps(front: PhoneWithApps.weather), from: Self.weather))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.messages), from: Self.weather))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.weather, locked: true)))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.weather, knowsItsLock: false)))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.jarvis)))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.weather, opensAppsAsTheyAre: false)))
        #expect(await !opened(PhoneWithApps(front: PhoneWithApps.weather, ownLaunch: .fails)))

        // The runner says that Jarvis is open, and iOS never says so to Jarvis.
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let h = harness("back-never", phone)
        defer { h.cleanUp() }
        let task = try h.app.center.start("What is the weather?").get()
        h.leave()
        #expect(try await value(of: task, "the run").outcome.status == .success)
        try await h.expectReleased("a Jarvis that never arrives", told: .done)
    }

    // MARK: - Away mode

    @Test("Away mode goes on through a workflow: dark the whole time, and the black screen is back when it has ended")
    func awayThroughAWorkflow() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let display = DarkDisplay()
        let away = AwayModeController(display: display, acknowledged: true, proximity: true, clock: ManualClock())
        away.request()
        #expect(display.brightness == 0 && display.isProximityMonitoringEnabled)
        let h = BackgroundHarness("away-workflow", demoRunner: { _, _ in phone },
                                  demoModel: { _ in AnsweringModel() }, away: away)
        defer { h.cleanUp() }
        let step = StepDraft(kind: .runTask, text: "Check the weather")
        let workflow = try h.app.library.save(WorkflowDraft(name: "Morning", steps: [step, step]))
        let run = try h.app.runner.start(id: workflow.id).get()
        #expect(away.phase == .working)
        #expect(!display.isProximityMonitoringEnabled, "covered, the display would go off under the other app, and touches with it")
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        // Before each task that does not mean the app in front, and with the result.
        #expect(phone.launches.last == Self.jarvis && phone.launches.filter { $0 == Self.jarvis }.count == 2, "\(phone.launches)")
        #expect(away.phase == .on)
        #expect(display.brightness == 0 && display.isProximityMonitoringEnabled)
        #expect(display.all == [0], "the room was lit up: \(display.all)")
        away.exit()
        #expect(display.brightness == 0.7)
    }

    @Test("the owner opens Jarvis in the middle of a run: Away mode is over, the display is theirs again")
    func ownerComes() {
        let (display, clock) = (DarkDisplay(), ManualClock())
        let away = AwayModeController(display: display, acknowledged: true, clock: clock)
        var phases: [AwayModeController.Phase] = []
        away.onChange = { phases.append(away.phase) }
        away.request()
        away.runBegan()
        // A system alert over Jarvis's own page: nobody came or went.
        away.appLeftForeground()
        away.appReturnedToForeground()
        #expect(away.phase == .working && display.brightness == 0)
        // Jarvis opens itself in between.
        away.appLeftForeground()
        away.appWentBehind()
        away.opensItself()
        away.appReturnedToForeground()
        #expect(away.phase == .working && display.brightness == 0)
        // It says so, and does not come; much later the owner does.
        away.appLeftForeground()
        away.appWentBehind()
        away.opensItself()
        // (It runs all the time: a gap would be a suspension.)
        for _ in 0..<60 {
            clock.advance(by: .seconds(1))
            away.stillRuns()
        }
        away.appReturnedToForeground()
        #expect(away.phase == .off && display.brightness == 0.7)
        away.runEnded()
        #expect(away.phase == .off)
        #expect(phases == [.on, .working, .off])
    }

    /// A suspended process that is opened goes on with its timer, which is long due. That Jarvis is
    /// in front iOS says some tenths of a second later.
    @Test("the same as a phone does it: the first beat comes before Jarvis is in front")
    func wokenByBeingOpened() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis)
        let (display, clock, thinking) = (DarkDisplay(), ManualClock(), Latch())
        let away = AwayModeController(display: display, acknowledged: true, clock: clock)
        away.request()
        let h = BackgroundHarness("away-woken", demoRunner: { _, _ in phone }, demoModel: { _ in AnsweringModel(before: { await thinking.hang() }) },
                                  away: away, clock: clock)
        defer { thinking.release(); h.cleanUp() }
        let run = try h.app.center.start("Check the weather").get()
        try await eventually("the model at work behind another app") { thinking.entered == 1 }
        away.appLeftForeground()
        h.leave()
        try await h.beat(3)
        clock.advance(by: .seconds(300))
        h.running.keepAlive.beat()
        clock.advance(by: .milliseconds(400))
        away.appReturnedToForeground()
        h.open()
        #expect(away.phase == .working && display.brightness == 0, "the room was lit up in the middle of the night")
        // The owner is not the runner: opened again later, Away mode is over.
        away.appLeftForeground()
        h.leave()
        try await h.beat(30)
        away.appReturnedToForeground()
        h.open()
        #expect(away.phase == .off && display.brightness == 0.7)
        run.cancel()
    }

    @Test("Jarvis was suspended in the middle of a run and is in front again: the runner may have opened it, so it stays dark")
    func openedAfterASuspension() {
        let (display, clock) = (DarkDisplay(), ManualClock())
        let away = AwayModeController(display: display, acknowledged: true, clock: clock)
        away.request()
        away.runBegan()
        away.appLeftForeground()
        away.appWentBehind()
        clock.advance(by: .seconds(300))
        away.appReturnedToForeground()
        #expect(away.phase == .working && display.brightness == 0)
    }

    @Test("a run that ended without Jarvis back in front: the owner's brightness, and black again when Jarvis is opened")
    func notBack() {
        let display = DarkDisplay()
        let away = AwayModeController(display: display, acknowledged: true, clock: ManualClock())
        away.request()
        away.runBegan()
        away.appLeftForeground()
        away.appWentBehind()
        #expect(display.brightness == 0)
        away.runEnded()
        #expect(away.phase == .on && display.brightness == 0.7 && !display.isIdleTimerDisabled)
        away.appReturnedToForeground()
        #expect(display.brightness == 0)
    }

    @Test("the page in front: the run, then the black screen over its result, then the result")
    func covers() {
        var covers = RunCovers()
        covers.show(.away)
        #expect(covers.shown == .away)
        covers.show(.task)
        #expect(covers.shown == .task)
        covers.darken()
        #expect(covers.shown == .away && covers.last == .away)
        covers.show(.workflow)
        #expect(covers.shown == .workflow)
        covers.darken()
        covers.leave(.away)
        #expect(covers.shown == .workflow && covers.last == .workflow)
        covers.leave(.workflow)
        covers.darken()
        #expect(covers.shown == nil, "without Away mode there is nothing to darken")
    }
}
