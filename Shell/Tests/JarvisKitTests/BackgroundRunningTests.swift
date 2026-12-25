import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// `BackgroundRunning` over the real `TaskCenter`, broker, workflow runner and core (demo
/// phone and scripted model), with simulated iOS parts, a clock and beats the test drives.
@MainActor
final class BackgroundHarness {
    let app: AppHarness
    let phone: SimulatedAudioSession
    let time = SimulatedBackgroundTime()
    let notices: SimulatedNotices
    let screen: SimulatedRunActivity
    let clock = ManualClock()
    let running: BackgroundRunning
    var settings = JarvisSettings()
    /// The model on this phone.
    let model = FakeRunningModel()
    let audio: AudioSessionCoordinator
    /// Whether Jarvis was awake at every event of every run so far.
    private(set) var heldAtEveryEvent = true
    private(set) var runEvents = 0
    /// Whether the reason to stay awake was gone when the run was reported over.
    private(set) var droppedAtTheEnd = false

    /// `delay`: every call to iOS takes this long.
    init(_ name: String, rules: ScriptedOwner.Rules = ScriptedOwner.Rules(), delay: Duration = .zero,
         phone: SimulatedAudioSession = SimulatedAudioSession(),
         settingsProblem: @escaping @MainActor () -> String? = { nil }, gate: StartGate? = nil, device: (any DevicePort)? = nil,
         demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)? = nil,
         demoModel: (@Sendable (String) -> any ModelProvider)? = nil, away: AwayModeController? = nil) {
        self.phone = phone
        app = AppHarness(name, rules: rules, settingsProblem: settingsProblem, gate: gate, device: device, demoRunner: demoRunner,
                         demoModel: demoModel)
        notices = SimulatedNotices(delay: delay)
        screen = SimulatedRunActivity(delay: delay)
        audio = AudioSessionCoordinator(port: phone)
        let app = app
        let box = Box()
        running = BackgroundRunning(
            center: app.center,
            ports: BackgroundPorts(audio: audio, time: time, notices: notices, activity: screen),
            settings: { box.harness?.settings ?? JarvisSettings() },
            stopRun: { if app.runner.isRunning { app.runner.cancel() } else { app.center.cancelSession() } },
            workflowNotified: { app.runner.progress?.notes.isEmpty == false },
            model: model, away: away, clock: clock, beats: false
        )
        box.harness = self
        running.start()
        app.center.observe { [weak self] event in self?.seen(event) }
    }

    @MainActor private final class Box { weak var harness: BackgroundHarness? }

    private func seen(_ event: TaskCenter.Event) {
        // Registered after `running`, so it has heard of the event already.
        switch event {
        case .sessionFinished, .workflowFinished:
            droppedAtTheEnd = !app.center.isBusy && running.keepAlive.reasons.isEmpty
        default:
            runEvents += 1
            heldAtEveryEvent = heldAtEveryEvent && running.keepAlive.reasons.contains(.run)
        }
    }

    /// The broker's changes reach the app through its `onChange`; here by asking.
    func pumpQuestions() { running.questionChanged() }

    func beat(_ seconds: Int = 1) async throws {
        for _ in 0..<seconds {
            clock.advance(by: .seconds(1))
            running.keepAlive.beat()
            try await settle()
        }
    }

    func settle() async throws {
        try await eventually("iOS to be told") { running.activity.isSettled }
        for _ in 0..<20 { await Task.yield() }
    }

    /// Everything a run held is given back, seconds after its end. `told`: the one notification
    /// that is left, how the run ended.
    func expectReleased(_ comment: String, told: OwnerNotice? = nil, sourceLocation: SourceLocation = #_sourceLocation) async throws {
        #expect(running.keepAlive.reasons.isEmpty, "\(comment): \(running.keepAlive.reasons)", sourceLocation: sourceLocation)
        try await eventually("the silence to end after \(comment)") {
            clock.advance(by: .seconds(1))
            running.keepAlive.beat()
            return running.keepAlive.state == .off && !phone.now.isActive && !phone.now.playsSilence
        }
        let left = Set([told].compactMap { $0 })
        try await eventually("the notifications and the activity to go after \(comment)") {
            notices.now.shown == left && notices.now.waiting.isEmpty && screen.now.up == nil
        }
        #expect(time.running.isEmpty, "\(comment): a background task was left running", sourceLocation: sourceLocation)
    }

    func leave() {
        phone.set { $0.inBackground = true }
        running.setScene(.covered)
        running.setScene(.background)
    }

    func open() {
        phone.set { $0.inBackground = false }
        running.setScene(.front)
    }

    func cleanUp() { app.cleanUp() }
}

@Suite("Background running: at launch", .timeLimit(.minutes(1)))
@MainActor
struct BackgroundLaunchTests {
    /// What the Jarvis before left behind when iOS ended it with a question open.
    @Test("the notifications of a question and a start and the activity go; what became of the last run stays unless Jarvis is in front",
          arguments: [AppScene.front, .covered, .background])
    func leftBehind(scene: AppScene) async throws {
        let app = AppHarness("launch-\(scene)")
        defer { app.cleanUp() }
        let (notices, screen) = (SimulatedNotices(), SimulatedRunActivity())
        for notice in [OwnerNotice.needsYourOK, .interrupted, .started, .done] { notices.leftBehind(notice) }
        try await screen.start(run: "before", since: Date(), RunActivityState(phase: .needsOK, step: 4, maxSteps: 40), staleAfter: .seconds(1))
        let running = BackgroundRunning(
            center: app.center,
            ports: BackgroundPorts(audio: AudioSessionCoordinator(port: SimulatedAudioSession()), time: SimulatedBackgroundTime(),
                                   notices: notices, activity: screen),
            settings: { JarvisSettings() }, stopRun: {}, clock: ManualClock(), beats: false
        )
        running.setScene(scene)
        running.start()
        try await eventually("what nothing runs for to go") { notices.now.shown.isDisjoint(with: [.needsYourOK, .started]) }
        try await eventually("the activity to go") { screen.now.up == nil && running.activity.isSettled }
        if scene == .background {
            #expect(notices.now.shown == [.interrupted, .done])
            running.setScene(.front)
        }
        try await eventually("the other notifications to go") { notices.now.shown.isEmpty }
    }
}

/// The demo phone, which notes with every command whether iOS would let Jarvis go on running now.
private final class NotingPhone: PhoneRunner {
    private let phone = DemoPhone()
    private let sound: SimulatedAudioSession
    let awakeAtCommand = Mutex<[Bool]>([])

    init(_ sound: SimulatedAudioSession) { self.sound = sound }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        try await phone.snapshot(includeScreenshot: includeScreenshot)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        awakeAtCommand.withLock { $0.append(sound.now.keepsRunning) }
        return try await phone.perform(command)
    }
}

/// The demo phone under a notification that stays until `refusals` touches have met it, as the
/// runner reports it (`BannerGate`).
private final class CoveredPhone: PhoneRunner {
    private let phone = DemoPhone()
    private let left: Mutex<Int>

    init(refusals: Int) { left = Mutex(refusals) }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        try await phone.snapshot(includeScreenshot: includeScreenshot)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        let isCovered = BannerGate.synthesizesEvent(command) && left.withLock { left in
            defer { left = max(0, left - 1) }
            return left > 0
        }
        return isCovered ? BannerGate.refusal(waited: .zero, bannerLeft: false) : try await phone.perform(command)
    }
}

/// A phone whose every read fails.
private final class BrokenPhone: PhoneRunner {
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw InjectedError(message: "no runner") }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { throw InjectedError(message: "no runner") }
}

@Suite("Background running: awake for a run and not longer", .timeLimit(.minutes(2)))
@MainActor
struct AwakeForARunTests {
    /// Every way a task can end. Each case starts one, ends it its way, and nothing may keep
    /// Jarvis awake afterwards.
    enum Ending: String, CaseIterable, Sendable {
        case done, declined, stopped, taskCancelled, phoneFails, notStarted, refused, questionWithdrawn
    }

    @Test("released however a task ends", arguments: Ending.allCases)
    func everyEnding(_ ending: Ending) async throws {
        var rules = ScriptedOwner.Rules()
        switch ending {
        case .declined: rules = .init(approve: [], decline: [.firstUse])
        case .stopped, .taskCancelled, .questionWithdrawn: rules = .init(approve: [])
        default: break
        }
        let h = BackgroundHarness(
            "awake-\(ending.rawValue)", rules: rules,
            settingsProblem: { ending == .refused ? "Jarvis cannot read your rules yet." : nil },
            demoRunner: ending == .phoneFails ? { @Sendable _, _ in BrokenPhone() } : nil
        )
        defer { h.cleanUp() }
        if ending == .notStarted {
            // The memory file cannot be read (a folder is in its place): the run throws
            // before its first step and is reported as not started.
            try FileManager.default.createDirectory(at: h.app.coordinator.memoryURL, withIntermediateDirectories: true)
        }

        let started = h.app.center.start("Turn off Wi-Fi")
        if ending == .refused {
            guard case .failure = started else { Issue.record("it started"); return }
            #expect(h.running.keepAlive.reasons.isEmpty)
            #expect(h.phone.now.log.isEmpty, "a run that was refused never made a sound")
            return
        }
        let task = try started.get()
        #expect(h.running.keepAlive.reasons.contains(.run), "awake from the first moment")
        h.leave()
        switch ending {
        case .stopped, .taskCancelled, .questionWithdrawn:
            try await eventually("the question") { h.app.owner.broker.pending != nil }
            h.pumpQuestions()
            #expect(h.running.keepAlive.reasons == [.run, .question])
            try await eventually("the silence") { h.phone.now.keepsRunning }
            if ending == .stopped { h.app.center.cancelSession() }
            if ending == .taskCancelled { task.cancel() }
            if ending == .questionWithdrawn { h.app.owner.broker.cancelAll() }
        default:
            break
        }
        let outcome = try await value(of: task, "the run (\(ending))")
        #expect(h.heldAtEveryEvent && h.runEvents > 0)
        #expect(h.droppedAtTheEnd, "still held when the run was reported over")
        switch ending {
        case .done: #expect(outcome.outcome.status == .success)
        case .stopped, .taskCancelled: #expect(outcome.outcome.status == .cancelled)
        case .notStarted: #expect({ if case .notStarted = outcome { true } else { false } }(), "\(outcome)")
        default: #expect(outcome.outcome.status != .success, "\(outcome.outcome)")
        }
        let told: OwnerNotice = switch ending {
        case .done: .done
        case .stopped, .taskCancelled: .stopped
        case .declined, .phoneFails, .notStarted, .refused, .questionWithdrawn: .failed
        }
        try await h.expectReleased(ending.rawValue, told: told)
    }

    @Test("awake through a whole workflow, also between its tasks and at its question; released however it ends",
          arguments: ["done", "stopped", "answered no"])
    func workflow(_ ending: String) async throws {
        let h = BackgroundHarness("awake-workflow", rules: .init(approve: [.firstUse], yes: ending == "answered no" ? false : nil))
        defer { h.cleanUp() }
        let workflow = try h.app.library.save(WorkflowDraft(
            name: "Evening",
            steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .askOwner, text: "Go on?"),
                    StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]
        ))
        let task = try h.app.runner.start(id: workflow.id).get()
        h.leave()
        if ending != "answered no" {
            try await eventually("the question") { h.app.owner.broker.pending != nil && h.app.center.session == nil }
            h.pumpQuestions()
            // Between two tasks no session runs; the workflow does.
            #expect(h.running.keepAlive.reasons == [.run, .question])
            try await eventually("the silence") { h.phone.now.keepsRunning }
            if ending == "stopped" {
                h.app.runner.cancel()
            } else if case .yesNo(let id, _)? = h.app.owner.broker.pending {
                h.app.owner.broker.answerYesNo(id, yes: true)
            }
        }
        _ = try await value(of: task, "the workflow (\(ending))")
        #expect(h.heldAtEveryEvent && h.droppedAtTheEnd)
        // A no is an answer like a yes: without an "only continue if" the workflow goes on.
        try await h.expectReleased("workflow \(ending)", told: ending == "stopped" ? .stopped : .done)
    }

    @Test("awake while the owner's unlock is awaited, whatever becomes of it", arguments: [true, false])
    func unlock(comes: Bool) async throws {
        let h = BackgroundHarness("awake-unlock", demoRunner: { _, _ in DemoPhone(lockedPolls: comes ? 3 : 10_000) })
        defer { h.cleanUp() }
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        h.leave()
        try await eventually("the wait") { h.running.keepAlive.reasons.contains(.unlock) }
        try await h.beat()
        #expect(h.screen.now.up?.state.phase == .needsUnlock)
        if !comes { h.app.center.cancelSession() }
        let outcome = try await value(of: task, "the run")
        #expect(outcome.outcome.status == (comes ? .success : .cancelled))
        try await h.expectReleased("unlock \(comes)", told: comes ? .done : .stopped)
    }

    /// Apple asks apps to start their sound in front, and may refuse it from behind another app.
    @Test("a run leaves the front only when the silence plays; without it, it goes on after a second", arguments: [true, false])
    func leavesAwake(plays: Bool) async throws {
        let sound = SimulatedAudioSession()
        let phone = NotingPhone(sound)
        let h = BackgroundHarness("awake-leave", phone: sound, demoRunner: { _, _ in phone })
        defer { h.cleanUp() }
        if !plays { sound.set { $0.failingActivations = .max } }
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        if !plays {
            try await eventually("the first command") {
                h.clock.advance(by: .seconds(1))
                return !phone.awakeAtCommand.withLock { $0.isEmpty }
            }
        }
        #expect(try await value(of: task, "the run").outcome.status == .success)
        #expect(phone.awakeAtCommand.withLock { $0 } == [plays, plays])
    }

    @Test("a step that is the owner's own: awake, and the Live Activity says so without saying what")
    func ownerStep() async throws {
        let h = BackgroundHarness("awake-owner", demoRunner: { _, _ in DemoPhone(ownerLooks: 10_000) })
        defer { h.cleanUp() }
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        h.leave()
        // iOS is told at most once a second, on the beat.
        let deadline = ContinuousClock.now + .seconds(20)
        while h.screen.now.up?.state.phase != .needsYou, ContinuousClock.now < deadline { try await h.beat() }
        #expect(h.screen.now.up?.state.phase == .needsYou, "\(h.screen.now.history)")
        #expect(h.running.keepAlive.reasons == [.run])
        let told = h.screen.now.history.joined(separator: " ") + String(describing: h.screen.now.up)
        for word in ["Face", "passcode", "Demo"] { #expect(!told.localizedCaseInsensitiveContains(word), "\(told)") }
        h.app.center.cancelSession()
        _ = try await value(of: task, "the run")
        try await h.expectReleased("owner step", told: .stopped)
    }

    /// The beat asks what is true: even an event that never came cannot keep Jarvis awake.
    @Test("a reason nothing backs any more goes with the next beat")
    func selfHealing() async throws {
        let h = BackgroundHarness("awake-heal")
        defer { h.cleanUp() }
        h.running.keepAlive.set(.run, true)
        h.running.keepAlive.set(.question, true)
        h.running.keepAlive.set(.unlock, true)
        try await h.beat()
        try await h.expectReleased("reasons without a run")
    }
}

@Suite("Background running: a question reaches the owner", .timeLimit(.minutes(1)))
@MainActor
struct QuestionNoticeTests {
    private func posts(_ h: BackgroundHarness) -> Int { h.notices.now.alerts.count { $0 == .needsYourOK } }

    /// Starts a task whose first-use question stays open.
    private func asking(_ h: BackgroundHarness) async throws -> Task<TaskRunOutcome, Never> {
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await h.settle()
        return task
    }

    private func approve(_ h: BackgroundHarness) {
        guard let prompt = h.app.owner.broker.pending else { Issue.record("no question"); return }
        h.app.owner.broker.approve(prompt.id)
        h.pumpQuestions()
    }

    @Test("asked behind another app: one notification, gone when it is answered")
    func behindAnotherApp() async throws {
        let h = BackgroundHarness("ask-background", rules: .init(approve: []))
        defer { h.cleanUp() }
        h.leave()
        let task = try await asking(h)
        try await eventually("the notification") { h.notices.now.shown == [.needsYourOK] }
        try await h.beat(30)
        #expect(posts(h) == 1, "the same question alerts once: \(h.notices.now.log)")
        approve(h)
        try await eventually("the notification to go") { !h.notices.now.shown.contains(.needsYourOK) }
        _ = try await value(of: task, "the run")
        try await h.expectReleased("an answered question", told: .done)
    }

    @Test("in front, or under Control Centre: the sheet is there, no notification")
    func inFront() async throws {
        let h = BackgroundHarness("ask-front", rules: .init(approve: []))
        defer { h.cleanUp() }
        _ = try await asking(h)
        h.running.setScene(.covered)
        try await h.beat(3)
        #expect(posts(h) == 0)
        // The owner goes away with the question open.
        h.running.setScene(.background)
        try await eventually("the notification") { h.notices.now.shown == [.needsYourOK] }
        // Back in Jarvis, on the sheet.
        h.open()
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        #expect(h.app.owner.broker.pending != nil, "opening Jarvis answers nothing")
    }

    @Test("a second question alerts again")
    func secondQuestion() async throws {
        let h = BackgroundHarness("ask-twice", rules: .init(approve: []))
        defer { h.cleanUp() }
        let task = Task { @MainActor in try h.app.center.start("Delete my account").get() }
        let run = try await task.value
        h.leave()
        var answered: Set<Int> = []
        for n in 1...2 {
            try await eventually("question \(n)") { h.app.owner.broker.pending.map { !answered.contains($0.id) } ?? false }
            h.pumpQuestions()
            try await eventually("notification \(n)") { posts(h) == n && h.notices.now.shown == [.needsYourOK] }
            answered.insert(h.app.owner.broker.pending!.id)
            approve(h)
        }
        _ = try await value(of: run, "the run")
        try await h.expectReleased("two questions", told: .done)
    }

    @Test("withdrawn with the run: the notification goes, also when iOS is slow")
    func withdrawn() async throws {
        let h = BackgroundHarness("ask-withdrawn", rules: .init(approve: []), delay: .milliseconds(3))
        defer { h.cleanUp() }
        h.leave()
        let task = try await asking(h)
        h.app.center.cancelSession()
        _ = try await value(of: task, "the run")
        try await eventually("the notification to go") { !h.notices.now.shown.contains(.needsYourOK) }
        try await h.expectReleased("a withdrawn question", told: .stopped)
    }
}

@Suite("Background running: a run that begins behind another app reaches the owner", .timeLimit(.minutes(1)))
@MainActor
struct StartNoticeTests {
    /// iOS starts no Live Activity from there, and the owner may be using the phone.
    @Test("told once, a moment after the start; gone with the end, which is told instead")
    func behindAnotherApp() async throws {
        let h = BackgroundHarness("start-background", rules: .init(approve: []))
        defer { h.cleanUp() }
        #expect(OwnerNotice.started.text == "Jarvis started a task. Open it to stop it.")
        h.leave()
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await eventually("the notifications") { h.notices.now.shown == [.needsYourOK] && h.notices.now.waiting[.started] == KeepAlive.wakeGrace }
        try await h.beat(3)
        h.notices.timePasses()
        #expect(h.notices.now.shown.isSuperset(of: [.started, .needsYourOK]))
        h.app.center.cancelSession()
        _ = try await value(of: task, "the run")
        try await h.expectReleased("a run that began behind another app", told: .stopped)
        #expect(h.notices.now.log.filter { $0.hasPrefix("post started") } == ["post started in 2 s"])
    }

    @Test("a workflow is told once, whatever it holds")
    func workflow() async throws {
        let h = BackgroundHarness("start-workflow")
        defer { h.cleanUp() }
        let task = StepDraft(kind: .runTask, text: "Turn off Wi-Fi")
        let workflow = try h.app.library.save(WorkflowDraft(name: "Two", steps: [task, task]))
        h.leave()
        let run = try h.app.runner.start(id: workflow.id).get()
        _ = try await value(of: run, "the workflow")
        try await h.expectReleased("a workflow that began behind another app", told: .done)
        #expect(h.notices.now.log.filter { $0.hasPrefix("post started") }.count == 1)
    }

    @Test("not told when Jarvis is in front, or comes there with the task")
    func inFront() async throws {
        let h = BackgroundHarness("start-front", rules: .init(approve: []))
        defer { h.cleanUp() }
        // Siri: the task begins while Jarvis is on its way.
        h.leave()
        _ = try h.app.center.start("Turn off Wi-Fi").get()
        try await h.settle()
        h.open()
        try await eventually("nothing to tell") { h.notices.now.waiting[.started] == nil }
        h.notices.timePasses()
        #expect(!h.notices.now.shown.contains(.started))
        h.app.center.cancelSession()
        try await eventually("the end") { !h.app.center.isBusy }

        _ = try h.app.center.start("Turn off Wi-Fi").get()
        h.leave()
        try await h.beat(3)
        #expect(h.notices.now.log.filter { $0.hasPrefix("post started") }.count == 1, "only the first one began behind another app")
        h.app.center.cancelSession()
        try await eventually("the end") { !h.app.center.isBusy }
    }
}

/// TIME-7 (docs/reviews/2026-12-24/time-limits.md): the owner only had to swipe it away, and never
/// learned that.
@Suite("Background running: a notification that is in the way reaches the owner", .timeLimit(.minutes(1)))
@MainActor
struct BannerNoticeTests {
    private func posts(_ h: BackgroundHarness) -> Int { h.notices.now.log.filter { $0.hasPrefix("post inTheWay") }.count }

    @Test("told once, and gone when the run goes on")
    func goesOn() async throws {
        let phone = CoveredPhone(refusals: 2)
        let h = BackgroundHarness("banner-goes-on", demoRunner: { _, _ in phone })
        defer { h.cleanUp() }
        #expect(OwnerNotice.inTheWay.text == "A notification is in the way. Swipe it away, then Jarvis goes on.")
        h.leave()
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        let outcome = try await value(of: task, "the run")
        #expect(outcome.outcome.status == .success, "\(outcome.outcome)")
        try await h.expectReleased("a run that met a notification", told: .done)
        #expect(posts(h) == 1, "\(h.notices.now.log)")
    }

    @Test("a run that it ends says so")
    func ends() async throws {
        let phone = CoveredPhone(refusals: .max)
        let h = BackgroundHarness("banner-ends", demoRunner: { _, _ in phone })
        defer { h.cleanUp() }
        h.leave()
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        let outcome = try await value(of: task, "the run").outcome
        #expect(outcome.status == .failed)
        #expect(OwnerText.outcome(outcome.summary) == "Jarvis gave up: a notification stayed on the screen and was in the way. "
            + "Swipe it away, then run the task again.", "\(outcome.summary)")
        try await h.expectReleased("a run that a notification ended", told: .failed)
        #expect(posts(h) == 1, "\(h.notices.now.log)")
    }
}

@Suite("Background running: the end of a run reaches the owner", .timeLimit(.minutes(1)))
@MainActor
struct EndNoticeTests {
    private func told(_ h: BackgroundHarness) -> [OwnerNotice] { h.notices.now.alerts.filter { OwnerNotice.ends.contains($0) } }

    @Test("the words are these, whatever the task was")
    func words() {
        #expect(OwnerNotice.ends.map(\.text) == ["Jarvis is done.", "Jarvis stopped.", "Jarvis could not finish."])
        #expect(RunActivityState.Phase.allCases.filter { OwnerNotice.end($0) == nil } == [.working, .resting, .cooling, .needsOK, .needsUnlock, .needsYou])
        #expect(OwnerNotice.allCases.filter { !$0.makesSound } == [.stopped])
    }

    @Test("told once, behind another app; gone when Jarvis is opened")
    func opened() async throws {
        let h = BackgroundHarness("end-background")
        defer { h.cleanUp() }
        h.leave()
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        #expect(try await value(of: task, "the run").outcome.status == .success)
        try await h.expectReleased("a run behind another app", told: .done)
        #expect(told(h) == [.done])
        // Notification Centre over the lock screen is not Jarvis yet.
        h.running.setScene(.covered)
        try await h.settle()
        #expect(h.notices.now.shown == [.done])
        h.open()
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        h.leave()
        try await h.beat(3)
        #expect(told(h) == [.done], "a run the owner knows of is not told again")
    }

    @Test("gone when the next run begins, which tells its own end")
    func nextRun() async throws {
        let h = BackgroundHarness("end-next", rules: .init(approve: []))
        defer { h.cleanUp() }
        h.leave()
        for ending in ["stopped", "failed"] {
            let task = try h.app.center.start("Turn off Wi-Fi").get()
            try await eventually("the question alone") {
                h.pumpQuestions()
                return h.notices.now.shown == [.needsYourOK]
            }
            if ending == "stopped" { h.app.center.cancelSession() } else { h.app.owner.broker.cancelAll() }
            _ = try await value(of: task, "the run")
            try await eventually("how it ended") { h.notices.now.shown == [ending == "stopped" ? .stopped : .failed] }
        }
        #expect(told(h) == [.stopped, .failed])
    }

    @Test("in front, or under Control Centre: the result is on the screen, no notification", arguments: [AppScene.front, .covered])
    func inFront(scene: AppScene) async throws {
        let h = BackgroundHarness("end-front-\(scene)")
        defer { h.cleanUp() }
        h.running.setScene(scene)
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        _ = try await value(of: task, "the run")
        h.leave()
        try await h.beat(3)
        try await h.expectReleased("a run in front")
        #expect(told(h).isEmpty)
    }

    /// A Notify step shows the owner's own words; what comes after them would cover them.
    @Test("a workflow is told once, at its end, and not after its own notification unless it failed",
          arguments: [(false, false), (true, false), (true, true), (false, true)])
    func workflow(notifies: Bool, fails: Bool) async throws {
        let h = BackgroundHarness("end-workflow", rules: fails ? .init(approve: [], decline: [.firstUse]) : .init())
        defer { h.cleanUp() }
        let task = StepDraft(kind: .runTask, text: "Turn off Wi-Fi")
        let steps = (notifies ? [StepDraft(kind: .notify, text: "Good night")] : []) + [task, task]
        let workflow = try h.app.library.save(WorkflowDraft(name: "Evening", steps: steps))
        h.leave()
        let run = try h.app.runner.start(id: workflow.id).get()
        let outcome = try await value(of: run, "the workflow")
        #expect((outcome.status == .succeeded) == !fails, "\(outcome)")
        try await h.expectReleased("a workflow", told: fails ? .failed : notifies ? nil : .done)
        #expect(told(h).count == (notifies && !fails ? 0 : 1), "\(h.notices.now.log)")
    }
}

@Suite("Background running: a run that iOS ended with Jarvis", .timeLimit(.minutes(1)))
@MainActor
struct EndedWithJarvisTests {
    /// An automation starts Jarvis again behind another app before the owner has looked.
    @Test("what it left to say is still there after the next run, beside that run's end")
    func nextRunBehind() async throws {
        let h = BackgroundHarness("ended-with-jarvis")
        defer { h.cleanUp() }
        h.leave()
        h.notices.leftBehind(.interrupted)
        h.notices.leftBehind(.done)
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        #expect(try await value(of: task, "the run").outcome.status == .success)
        try await eventually("the end's notification alone beside it") {
            h.clock.advance(by: .seconds(1))
            h.running.keepAlive.beat()
            return h.running.keepAlive.state == .off && h.notices.now.shown == [.interrupted, .done] && h.notices.now.waiting.isEmpty
        }
        #expect(h.notices.now.left == [.interrupted], "the end of an older run is no news any more")
        h.open()
        try await eventually("both to go") { h.notices.now.shown.isEmpty }
    }
}

@Suite("Background running: Stop on the Live Activity", .timeLimit(.minutes(1)))
@MainActor
struct StopFromActivityTests {
    @Test("stops its own run once; pressed again, or after the end, nothing happens")
    func stop() async throws {
        let h = BackgroundHarness("stop", rules: .init(approve: []))
        defer { h.cleanUp() }
        #expect(!h.running.stop(run: ""), "nothing runs")
        let first = try h.app.center.start("Turn off Wi-Fi").get()
        let run = try #require(h.running.currentRun)
        h.leave()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        #expect(!h.running.stop(run: "another run"))
        #expect(h.app.center.isBusy)
        #expect(h.running.stop(run: run))
        h.running.stop(run: run)
        #expect(try await value(of: first, "the run").outcome.status == .cancelled)
        try await eventually("the result on the activity") { h.screen.now.history.last?.hasPrefix("stopped") == true }
        #expect(!h.running.stop(run: run), "it is over")

        // An old activity's button does not stop the next run.
        let second = try h.app.center.start("Turn off Wi-Fi").get()
        #expect(!h.running.stop(run: run))
        #expect(h.app.center.isBusy)
        #expect(h.running.stop(run: try #require(h.running.currentRun)))
        _ = try await value(of: second, "the second run")
        try await h.expectReleased("stop", told: .stopped)
    }

    /// The first run on iOS 27 showed "working" once more between the question and "stopped".
    @Test("from the open question straight to the end", arguments: [false, true])
    func noWorkingInBetween(inWorkflow: Bool) async throws {
        let h = BackgroundHarness("stop-straight", rules: .init(approve: []))
        defer { h.cleanUp() }
        if inWorkflow {
            let workflow = try h.app.library.save(WorkflowDraft(name: "One", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
            _ = try h.app.runner.start(id: workflow.id).get()
        } else {
            _ = try h.app.center.start("Turn off Wi-Fi").get()
        }
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await h.beat(2)
        #expect(h.screen.now.up?.state.phase == .needsOK)
        // Old enough for iOS to be told the next change at once.
        h.clock.advance(by: .seconds(2))
        #expect(h.running.stop(run: try #require(h.running.currentRun)))
        #expect(h.app.center.isStopping)
        while h.app.center.isBusy {
            h.pumpQuestions()
            await Task.yield()
        }
        #expect(!h.app.center.isStopping)
        try await eventually("the end on the activity") { h.screen.now.up == nil }
        let after = h.screen.now.history.drop { !$0.hasPrefix("needsOK") }.filter { !$0.hasPrefix("needsOK") }
        #expect(after.count == 1 && after[0].hasPrefix("stopped"), "\(h.screen.now.history)")
    }

    @Test("the button's action returns only when the run has ended and iOS has been told")
    func settles() async throws {
        let h = BackgroundHarness("stop-settles", rules: .init(approve: []), delay: .milliseconds(20))
        defer { h.cleanUp() }
        // iOS started Jarvis for the button of a run that died with the Jarvis before.
        await h.running.stopAndSettle(run: "a run of a closed Jarvis", within: .seconds(60))
        #expect(h.screen.now.removals >= 1, "what was left behind is gone")

        let task = try h.app.center.start("Turn off Wi-Fi").get()
        let run = try #require(h.running.currentRun)
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        // Another run's button neither stops this one nor waits for its end.
        await h.running.stopAndSettle(run: "a run of a closed Jarvis")
        #expect(h.app.center.isBusy)
        h.leave()
        // A generous limit: other tests may hold the main actor for seconds, and it returns as
        // soon as the run has ended.
        await h.running.stopAndSettle(run: run, within: .seconds(60))
        #expect(!h.app.center.isBusy)
        #expect(h.screen.now.up == nil)
        #expect(h.screen.now.history.last?.hasPrefix("stopped") == true)
        #expect(try await value(of: task, "the run").outcome.status == .cancelled)
        try await h.expectReleased("a stop from the lock screen", told: .stopped)
    }

    /// iOS drops what an app says that runs behind others only by playing sound, the end too: the
    /// button is still there.
    @Test("pressed after an end that iOS dropped, it takes the activity away; the second half of a tap does not")
    func droppedEnd() async throws {
        let h = BackgroundHarness("stop-dropped", rules: .init(approve: []))
        defer { h.cleanUp() }
        let first = try h.app.center.start("Turn off Wi-Fi").get()
        let run = try #require(h.running.currentRun)
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await h.beat(2)
        h.leave()
        h.screen.set { $0.drops = true }
        h.app.owner.broker.approve(try #require(h.app.owner.broker.pending).id)
        #expect(try await value(of: first, "the run").outcome.status == .success)
        try await h.settle()
        #expect(h.screen.now.up?.run == run, "iOS dropped the end")
        h.screen.set { $0.drops = false }

        // One tap can arrive twice, a tenth of a second apart, and the run can end in between.
        let removals = h.screen.now.removals
        await h.running.stopAndSettle(run: run)
        #expect(h.screen.now.removals == removals, "the result of a stop stays to be read")
        try await h.beat(10)
        await h.running.stopAndSettle(run: run)
        #expect(h.screen.now.up == nil)
    }

    @Test("pressed on the activity of an older run, it puts the one of the run that goes on in its place")
    func olderRun() async throws {
        let h = BackgroundHarness("stop-older", rules: .init(approve: []))
        defer { h.cleanUp() }
        // Another run began behind another app, where iOS starts no activity; the old one's end
        // was dropped.
        try await h.screen.start(run: "before", since: Date(), RunActivityState(phase: .working, step: 4, maxSteps: 40), staleAfter: .seconds(1))
        h.screen.set { $0.refuses = true; $0.drops = true }
        h.leave()
        let task = try h.app.center.start("Turn off Wi-Fi").get()
        try await eventually("the question") { h.app.owner.broker.pending != nil }
        h.pumpQuestions()
        try await h.settle()
        // Its button wakes iOS's interest: from inside the action Jarvis may start one.
        h.screen.set { $0.refuses = false; $0.drops = false }
        await h.running.stopAndSettle(run: "before")
        #expect(h.app.center.isBusy, "it does not stop the other run")
        #expect(h.screen.now.up?.run == h.running.currentRun)
        await h.running.stopAndSettle(run: try #require(h.screen.now.up?.run), within: .seconds(60))
        #expect(try await value(of: task, "the run").outcome.status == .cancelled)
    }

    @Test("stops a workflow with the task in it")
    func stopWorkflow() async throws {
        let h = BackgroundHarness("stop-workflow", rules: .init(approve: []))
        defer { h.cleanUp() }
        let step = StepDraft(kind: .runTask, text: "Turn off Wi-Fi")
        let workflow = try h.app.library.save(WorkflowDraft(name: "Two", steps: [step, step]))
        let task = try h.app.runner.start(id: workflow.id).get()
        try await eventually("the first task") { h.app.owner.broker.pending != nil }
        #expect(h.running.stop(run: try #require(h.running.currentRun)))
        #expect(try await value(of: task, "the workflow").status == .cancelled)
        #expect(h.app.history.filter { $0.isWorkflow != true }.count == 1, "the second task never started")
        try await h.expectReleased("a stopped workflow")
    }
}
