import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The demo phone, whose looks wait for the latch.
private final class PhoneBehindLatch: PhoneRunner {
    private let phone = DemoPhone()
    private let latch: Latch
    init(_ latch: Latch) { self.latch = latch }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        await latch.hang()
        return try await phone.snapshot(includeScreenshot: includeScreenshot)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await phone.perform(command) }
}

@Suite("Live Activity: what it shows", .timeLimit(.minutes(1)))
@MainActor
struct RunActivityContentTests {
    @Test("a task from start to end: steps, the question, the result, which goes away by itself")
    func wholeTask() async throws {
        let latch = Latch()
        defer { latch.release() }
        let h = BackgroundHarness("activity-task", rules: .init(approve: []), demoRunner: { _, _ in PhoneBehindLatch(latch) })
        defer { h.cleanUp() }
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        // Up from the first moment, before Jarvis has seen anything. (Without the latch the
        // question could be there before iOS had been asked for an activity.)
        try await eventually("the activity") { h.screen.now.up != nil }
        #expect(h.screen.now.history == ["working"])
        latch.release()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await h.beat(2)
        #expect(h.screen.now.up?.state == RunActivityState(phase: .needsOK, step: 1, maxSteps: 40))
        #expect(h.screen.now.up?.run == h.running.currentRun)
        h.app.owner.broker.approve(h.app.owner.broker.pending!.id)
        _ = try await value(of: task, "the run")
        try await h.settle()
        #expect(h.screen.now.up == nil)
        // Two taps, and saying that it is done: the core counts that as a step too.
        #expect(h.screen.now.history.last == "done 3/40", "\(h.screen.now.history)")
        #expect(h.screen.now.dismissAfter == RunActivityController.dismissAfter)
        #expect(h.screen.now.starts == 1)
    }

    /// IPH-19. Behind another app the engine rests up to two minutes within one step: without a word
    /// that looks like a Jarvis that hangs.
    @Test("a model that rests is shown as that, with the heat as its reason; then the model goes, and only then the sound")
    func modelRests() async throws {
        let latch = Latch()
        defer { latch.release() }
        let h = BackgroundHarness("activity-model-rests", demoRunner: { _, _ in PhoneBehindLatch(latch) })
        defer { h.cleanUp() }
        // "Hey Jarvis" listens during the run (iOS gives the microphone only in front).
        try await h.audio.claim(.voiceListeningBesideOthers)
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        h.leave()
        try await eventually("the silence") { h.phone.now.keepsRunning }
        // The clock goes on only when the activity is up: iOS is told at most once a second, and a
        // start that ended after the first beat made its news wait for the next.
        try await eventually("the activity") { h.screen.now.up != nil }
        try await h.settle()
        for (pause, phase) in [(.processorLimit, .resting), (.heat, .cooling), (nil, .working)] as [(ModelPause?, RunActivityState.Phase)] {
            h.model.state.withLock { $0.pause = pause }
            try await h.beat()
            #expect(h.screen.now.up?.state.phase == phase)
        }
        // The engine has to leave more room while the microphone is open.
        try await eventually("the microphone") { h.model.state.withLock { $0.microphone } == [true] }
        await h.audio.release(.voiceListeningBesideOthers)
        try await h.beat()
        try await eventually("no microphone") { h.model.state.withLock { $0.microphone } == [true, false] }

        #expect(h.model.state.withLock { $0.rests } == 0, "the model went while the run needs it")
        let heardAtRest = Mutex<[Bool]>([])
        h.model.onRest.withLock { $0 = { [phone = h.phone] in heardAtRest.withLock { $0.append(phone.now.keepsRunning) } } }
        latch.release()
        _ = try await value(of: task, "the run")
        try await eventually("the model to go") { heardAtRest.withLock { !$0.isEmpty } }
        #expect(heardAtRest.withLock { $0.first } == true, "the sound had stopped before: iOS may have suspended Jarvis with the model")
    }

    /// Whatever the task, the question and the screen say: the words are nowhere in what iOS is
    /// given. There is no field for them, and the app's name is off.
    @Test("no word of the task, the question, the screen or the answer")
    func noContent() async throws {
        let h = BackgroundHarness("activity-private", rules: .init(approve: []))
        defer { h.cleanUp() }
        #expect(Mirror(reflecting: RunActivityState(phase: .working)).children.compactMap(\.label).sorted()
            == ["appName", "maxSteps", "phase", "step"], "a new field: can it carry words from the task or the screen?")
        let task = try h.app.center.start("Delete my account at Nordlicht Bank").get()
        var states: [String] = []
        var questions = 0
        while h.app.center.isBusy {
            if let prompt = h.app.owner.broker.pending {
                questions += 1
                h.pumpQuestions()
                try await h.beat(2)
                h.app.owner.broker.approve(prompt.id)
            }
            if let up = h.screen.now.up { states.append(String(describing: up.state)) }
            try await h.beat()
        }
        _ = try await value(of: task, "the run")
        #expect(questions == 2 && !states.isEmpty)
        let told = (states + h.screen.now.history + h.notices.now.log).joined(separator: "\n")
        for word in ["Nordlicht", "Bank", "account", "Delete", "Demo", "Settings", "tap", "Let Jarvis"] {
            #expect(!told.localizedCaseInsensitiveContains(word), "\(word) in: \(told)")
        }
    }

    @Test("the app's name only with the setting, and only a name the owner or Jarvis gave it")
    func appName() async throws {
        var settings = JarvisSettings()
        settings.appTrust = [AppTrust(bundleIdPrefix: "com.Bank.app", name: "My  bank\nCall +49 123", level: .guarded),
                             AppTrust(bundleIdPrefix: "com.empty", name: "  ", level: .guarded)]
        let known = [AppInfo(bundleId: "com.apple.mobilenotes", name: "Notes"), AppInfo(bundleId: "com.bank.app", name: "Bank")]
        func name(_ id: String) -> String? { RunActivityState.name(ofApp: id, settings: settings, knownApps: known) }
        #expect(name("com.apple.mobilenotes") == "Notes")
        #expect(name("com.bank.app") == "My bank Call +49 123", "the owner's name first, on one line")
        #expect(name("com.bank.app.robber") == nil, "a name is one app's, not that of every id that goes on after it")
        #expect(name("com.bank.application") == nil)
        #expect(name("com.evil.app") == nil, "its own name for itself is text from the screen")
        #expect(name("com.empty") == nil)
        settings.appTrust = [AppTrust(bundleIdPrefix: "com.long", name: String(repeating: "x", count: 200), level: .guarded)]
        #expect(name("com.long")?.count == RunActivityState.longestAppName)

        // Off by default; switched on in the middle of a run it shows, off again it goes.
        let h = BackgroundHarness("activity-app", rules: .init(approve: []))
        defer { h.cleanUp() }
        #expect(!h.settings.liveActivityAppName)
        _ = h.app.center.start("Turn off Wi-Fi")
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        try await h.beat(2)
        #expect(h.screen.now.up?.state.appName == nil)
        h.settings.liveActivityAppName = true
        h.running.settingsChanged()
        try await h.beat(2)
        #expect(h.screen.now.up?.state.appName == DemoPhone.appName)
        h.settings.liveActivityAppName = false
        h.running.settingsChanged()
        try await h.beat(2)
        #expect(h.screen.now.up?.state.appName == nil)
    }

    @Test("a workflow is one activity; between its tasks there is no step to show")
    func workflow() async throws {
        let h = BackgroundHarness("activity-workflow", rules: .init(approve: [.firstUse], yes: nil))
        defer { h.cleanUp() }
        let step = StepDraft(kind: .runTask, text: "Turn off Wi-Fi")
        let workflow = try h.app.library.save(WorkflowDraft(name: "Evening", steps: [step, StepDraft(kind: .askOwner, text: "Go on?"), step]))
        let task = try h.app.runner.start(id: workflow.id).get()
        try await eventually("the workflow's question") { h.app.owner.broker.pending != nil && h.app.center.session == nil }
        h.pumpQuestions()
        try await h.beat(2)
        #expect(h.screen.now.up?.state == RunActivityState(phase: .needsOK))
        if case .yesNo(let id, _)? = h.app.owner.broker.pending { h.app.owner.broker.answerYesNo(id, yes: true) }
        _ = try await value(of: task, "the workflow")
        try await h.settle()
        #expect(h.screen.now.starts == 1, "\(h.screen.now.history)")
        #expect(h.screen.now.history.last?.hasPrefix("done") == true, "\(h.screen.now.history)")
        #expect(h.screen.now.history.allSatisfy { !$0.contains("Evening") })
    }

    @Test("how a run ended, in one of three words")
    func endings() {
        #expect(RunActivityTracker.phase(OutcomeStatus.success) == .done)
        #expect(RunActivityTracker.phase(OutcomeStatus.cancelled) == .stopped)
        for status in [OutcomeStatus.failed, .blocked, .interrupted] { #expect(RunActivityTracker.phase(status) == .failed) }
        for status in [WorkflowStatus.succeeded, .completedWithFailures] { #expect(RunActivityTracker.phase(status) == .done) }
        for status in [WorkflowStatus.stopped, .cancelled] { #expect(RunActivityTracker.phase(status) == .stopped) }
        for status in [WorkflowStatus.failed, .blocked, .interrupted] { #expect(RunActivityTracker.phase(status) == .failed) }
        #expect(RunActivityState.Phase.allCases.filter(\.isOver) == [.done, .stopped, .failed])
    }
}

/// iOS, whose `slow`th start of an activity hangs until the latch is released and may be refused
/// then: it was asked for before Jarvis was in front.
private final class SlowStart: RunActivityPort {
    private struct Refused: Error {}
    private let slow: Int
    private let refuses: Bool
    private let latch: Latch
    private let starts = Mutex(0)

    init(_ slow: Int, refuses: Bool, _ latch: Latch) {
        (self.slow, self.refuses, self.latch) = (slow, refuses, latch)
    }

    func start(run: String, since: Date, _ state: RunActivityState, staleAfter: Duration) async throws {
        let n = starts.withLock { n -> Int in
            n += 1
            return n
        }
        guard n == slow else { return }
        await latch.hang()
        if refuses { throw Refused() }
    }

    func removeAll() async {}
    func update(_ state: RunActivityState, staleAfter: Duration) async {}
    func end(_ state: RunActivityState, dismissAfter: Duration) async {}
}

@Suite("Live Activity: when iOS is told", .timeLimit(.minutes(1)))
@MainActor
struct RunActivityPacingTests {
    private struct Rig {
        let port: SimulatedRunActivity
        let clock = ManualClock()
        let controller: RunActivityController
        @MainActor init(delay: Duration = .zero) {
            port = SimulatedRunActivity(delay: delay)
            controller = RunActivityController(port: port, clock: clock)
            controller.start()
        }
        @MainActor func settle() async throws { try await eventually("iOS to be told") { controller.isSettled } }
        @MainActor func second() async throws {
            clock.advance(by: .seconds(1))
            controller.tick()
            try await settle()
        }
    }

    private func working(_ step: Int) -> RunActivityState { RunActivityState(phase: .working, step: step, maxSteps: 40) }

    @Test("at most one update a second, and the newest state always arrives")
    func pacing() async throws {
        let r = Rig()
        r.controller.show(working(0), for: "a")
        try await r.settle()
        // Fifty changes in five seconds.
        for i in 1...50 {
            r.clock.advance(by: .milliseconds(100))
            r.controller.show(working(i), for: "a")
            try await r.settle()
        }
        #expect(r.port.now.updates <= 5, "\(r.port.now.updates) updates in five seconds")
        try await r.second()
        #expect(r.port.now.up?.state == working(50))
    }

    @Test("the end does not wait for its turn, and brings the result")
    func end() async throws {
        let r = Rig()
        r.controller.show(working(1), for: "a")
        try await r.settle()
        r.controller.show(RunActivityState(phase: .failed, step: 1, maxSteps: 40), for: "a")
        try await r.settle()
        #expect(r.port.now.up == nil)
        #expect(r.port.now.history == ["working 1/40", "failed 1/40"])
        // Said again on every beat: nothing more happens.
        for _ in 0..<100 { try await r.second() }
        #expect(r.port.now.history.count == 2)
        #expect(r.port.now.starts == 1)
    }

    /// A run can be over before iOS has answered the start.
    @Test("a run that ends while its activity is starting leaves none up")
    func endedWhileStarting() async throws {
        let r = Rig(delay: .milliseconds(10))
        r.controller.show(working(0), for: "a")
        await Task.yield()
        r.controller.show(RunActivityState(phase: .done), for: "a")
        try await r.settle()
        #expect(r.port.now.up == nil, "\(r.port.now.history)")
    }

    @Test("at launch what a closed Jarvis left is removed, once")
    func leftOvers() async throws {
        let port = SimulatedRunActivity()
        try await port.start(run: "from before", since: Date(), RunActivityState(phase: .working, step: 7, maxSteps: 40), staleAfter: .seconds(1))
        let controller = RunActivityController(port: port, clock: ManualClock())
        controller.start()
        try await eventually("iOS to be told") { controller.isSettled }
        #expect(port.now.up == nil)
        #expect(port.now.removals == 1)
        controller.tick()
        try await eventually("iOS to be told") { controller.isSettled }
        #expect(port.now.removals == 1)
    }

    @Test("a new run takes the result of the last one off the lock screen: one activity at a time")
    func oneAtATime() async throws {
        let r = Rig()
        r.controller.show(working(1), for: "a")
        try await r.settle()
        r.controller.show(RunActivityState(phase: .done), for: "a")
        try await r.settle()
        let before = r.port.now.removals
        r.controller.show(working(0), for: "b")
        try await r.settle()
        #expect(r.port.now.removals == before + 1)
        #expect(r.port.now.up?.run == "b")
        // Also when the end of the first was never sent.
        r.controller.show(RunActivityState(phase: .working, step: 1, maxSteps: 3), for: "c")
        try await r.settle()
        #expect(r.port.now.up?.run == "c")
    }

    /// iOS allows a start only from the front: a schedule's run gets its activity later.
    @Test("refused in the background: tried once more when Jarvis comes to the front, and never after the end")
    func refused() async throws {
        let r = Rig()
        r.port.set { $0.refuses = true }
        r.controller.show(working(0), for: "a")
        for i in 1...5 {
            r.controller.show(working(i), for: "a")
            try await r.second()
        }
        #expect(r.port.now.starts == 0 && r.port.now.updates == 0)
        r.port.set { $0.refuses = false }
        try await r.second()
        #expect(r.port.now.up == nil, "not from the background")
        r.controller.cameToFront()
        try await r.settle()
        #expect(r.port.now.up?.state == working(5))

        r.port.set { $0.refuses = true }
        r.controller.show(working(0), for: "b")
        try await r.settle()
        r.controller.show(RunActivityState(phase: .done), for: "b")
        r.port.set { $0.refuses = false }
        r.controller.cameToFront()
        try await r.settle()
        #expect(r.port.now.up == nil, "a run that is over needs none")
    }

    /// Siri starts a run while Jarvis is on its way to the front.
    @Test("Jarvis comes to the front while iOS is starting the activity: it is up afterwards, also when that start is refused",
          arguments: [(false, false), (true, false), (false, true), (true, true)])
    func frontDuringTheStart(refused: Bool, afterAnother: Bool) async throws {
        let latch = Latch()
        defer { latch.release() }
        let clock = ManualClock()
        let port = SimulatedRunActivity(passingOnTo: SlowStart(afterAnother ? 2 : 1, refuses: refused, latch))
        let controller = RunActivityController(port: port, clock: clock)
        controller.start()
        if afterAnother {
            controller.show(working(3), for: "before")
            try await eventually("the activity of the run before") { port.now.up?.run == "before" && controller.isSettled }
        }
        controller.show(working(0), for: "a")
        try await waitUntil { latch.entered == 1 }
        controller.cameToFront()
        latch.release()
        try await eventually("iOS to be told") { controller.isSettled }
        #expect(port.now.up?.run == "a")
        // And it goes on from there.
        controller.show(working(1), for: "a")
        clock.advance(by: .seconds(2))
        controller.tick()
        try await eventually("iOS to be told") { controller.isSettled }
        #expect(port.now.up?.state == working(1))
    }

    /// Developers report that iOS drops what an app says that runs in the background only
    /// because it plays sound, without an error.
    @Test("what iOS may have dropped in the background is told again in front")
    func droppedInTheBackground() async throws {
        let r = Rig()
        r.controller.show(working(1), for: "a")
        try await r.settle()
        r.port.set { $0.drops = true }
        r.clock.advance(by: .seconds(1))
        r.controller.show(working(2), for: "a")
        try await r.settle()
        #expect(r.port.now.up?.state == working(1), "dropped")
        r.port.set { $0.drops = false }
        r.controller.cameToFront()
        try await r.second()
        #expect(r.port.now.up?.state == working(2))
        let updates = r.port.now.updates
        try await r.second()
        #expect(r.port.now.updates == updates, "once")

        // The end was dropped: the activity would say "Working" for hours.
        r.port.set { $0.drops = true }
        r.controller.show(RunActivityState(phase: .done, step: 3, maxSteps: 40), for: "a")
        try await r.settle()
        #expect(r.port.now.up != nil, "dropped")
        r.port.set { $0.drops = false }
        r.controller.cameToFront()
        try await r.settle()
        #expect(r.port.now.up == nil)
    }

    @Test("switched off it goes at once; switched on again it comes back")
    func setting() async throws {
        let r = Rig()
        r.controller.isOn = false
        r.controller.show(working(1), for: "a")
        try await r.settle()
        #expect(r.port.now.starts == 0)
        r.controller.isOn = true
        try await r.settle()
        #expect(r.port.now.up?.state == working(1))
        r.controller.isOn = false
        try await r.settle()
        #expect(r.port.now.up == nil)
        #expect(r.port.now.dismissAfter == .zero)
    }

    /// iOS may drop what is told from behind another app. What the activity shows then is out of
    /// date within seconds, and it says only since when the task runs.
    @Test("told again well before iOS calls it out of date, and not on every beat")
    func refresh() async throws {
        let r = Rig()
        r.controller.show(working(3), for: "a")
        try await r.settle()
        for _ in 0..<60 { try await r.second() }
        #expect(r.port.now.updates == 12, "every 5 s for a minute")
        #expect(r.port.now.history == ["working 3/40"])
        // Two may get lost before it is out of date, and what was true when Jarvis left the front
        // is not up for longer than a quarter of a minute.
        #expect(RunActivityController.refreshEvery * 3 <= RunActivityController.staleAfter)
        #expect(RunActivityController.staleAfter <= .seconds(15))
    }

    @Test("the clock counts from the start of the run, also when the activity comes later")
    func since() async throws {
        let r = Rig()
        r.port.set { $0.refuses = true }
        let began = Date(timeIntervalSinceNow: -600)
        r.controller.show(working(0), for: "a", since: began)
        try await r.settle()
        r.port.set { $0.refuses = false }
        r.controller.cameToFront()
        try await r.settle()
        #expect(r.port.now.since == began)

        // The run's own start, not the last event's.
        let h = BackgroundHarness("activity-since", rules: .init(approve: []))
        defer { h.cleanUp() }
        let before = Date()
        _ = try h.app.center.start("Turn off Wi-Fi")
        let after = Date()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        try await h.beat(2)
        let since = try #require(h.screen.now.since)
        #expect(since >= before && since <= after)
    }
}

@Suite("Opened by a control or the widget")
struct AskEntryTests {
    private func now(busy: Bool = false, front: Bool = true, may: Bool = true, ready: Bool = true) -> AskOpening.Now {
        AskOpening.Now(isBusy: busy, isInFront: front, mayListen: may, voiceIsReady: ready)
    }

    @Test("only the two links, exactly")
    func links() {
        #expect(AskEntry.allCases.map { $0.url.absoluteString } == ["jarvis://type", "jarvis://talk"])
        for entry in AskEntry.allCases { #expect(AskEntry(url: entry.url) == entry) }
        for bad in ["jarvis://run", "jarvis://type?task=pay", "jarvis://talk/x", "JARVIS://type", "https://type", "jarvis:type"] {
            #expect(AskEntry(url: URL(string: bad)!) == nil, "\(bad)")
        }
    }

    @Test("type opens the keyboard; talk listens; a run is shown instead of either")
    func steps() {
        var opening = AskOpening()
        #expect(opening.next(now(), atMs: 0) == nil, "nothing was opened")
        opening.opened(.type, atMs: 0)
        #expect(opening.next(now(), atMs: 0) == .type)
        #expect(opening.next(now(), atMs: 0) == nil, "once")
        opening.opened(.talk, atMs: 0)
        #expect(opening.next(now(), atMs: 0) == .listen)
        for entry in AskEntry.allCases {
            opening.opened(entry, atMs: 0)
            #expect(opening.next(now(busy: true), atMs: 0) == .showRun)
        }
    }

    @Test("without the permission the owner types, and is not asked for it")
    func noPermission() {
        var opening = AskOpening()
        opening.opened(.talk, atMs: 0)
        #expect(opening.next(now(may: false, ready: false), atMs: 0) == .type)
    }

    @Test("listening waits for voice and the front, and not for ever")
    func waits() {
        var opening = AskOpening()
        opening.opened(.talk, atMs: 1_000)
        #expect(opening.next(now(ready: false), atMs: 1_500) == nil)
        #expect(opening.next(now(front: false), atMs: 2_000) == nil)
        #expect(opening.isOpen)
        #expect(opening.next(now(), atMs: 2_500) == .listen)
        opening.opened(.talk, atMs: 1_000)
        #expect(opening.next(now(ready: false), atMs: 5_999) == nil)
        #expect(opening.next(now(ready: false), atMs: 6_000) == .type)
        #expect(!opening.isOpen)
    }
}

@Suite("Settings: the Live Activity")
struct LiveActivitySettingsTests {
    private func decode(_ json: String) throws -> JarvisSettings {
        try JSONDecoder().decode(JarvisSettings.self, from: Data(json.utf8))
    }

    @Test("on, without the app's name; an older file reads the same; a broken value costs no rule")
    func defaults() throws {
        #expect(JarvisSettings().liveActivity && !JarvisSettings().liveActivityAppName)
        #expect(try decode("{}") == JarvisSettings())
        for bad in ["null", "7", "\"yes\"", "[]"] {
            let s = try decode(#"{"live_activity": \#(bad), "live_activity_app_name": \#(bad), "max_steps": 12}"#)
            #expect(s.liveActivity && !s.liveActivityAppName && s.maxSteps == 12, "\(bad)")
        }
        var s = JarvisSettings()
        (s.liveActivity, s.liveActivityAppName) = (false, true)
        #expect(try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(s)) == s)
    }
}
