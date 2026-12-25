import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Random runs of a phone that is used while Jarvis works: tasks and workflows from everywhere, over
// a phone with a few apps, with everything that keeps Jarvis awake, tells the owner and brings
// Jarvis to the front. (`ShellRandomTests` has the stores, voice and the paired device.) A failure
// prints the seed and the steps.
//
//   JARVIS_BACKGROUND_RUNS=20000 JARVIS_BACKGROUND_SEED=1 swift test --filter BackgroundRandom

private enum PhoneStep: Equatable, Sendable {
    enum Start: Equatable, Sendable, CaseIterable { case touch, voice, siri, device, schedule, shortcut, runNow }

    case start(Start, String)
    /// Typed under "Do this next".
    case next(String)
    /// "Go on with the next one".
    case goOn
    /// The owner opens an app: Jarvis or another one.
    case open(Int)
    case lock(Bool)
    case answer(Bool)
    case stop
    /// Stop on the last notification or Live Activity there was.
    case stopThere
    case call(Bool, reported: Bool)
    case beat(Int)
    /// iOS had suspended Jarvis for so many seconds.
    case asleep(Int)
    case away(Bool)
    /// What comes of opening Jarvis's own app.
    case ownLaunch(works: Bool)
    case breathe(Int)
}

/// The phone, as seen by the runner, that notes what a command met.
@MainActor
private final class UsedPhone {
    nonisolated static let words = ["Check the weather", "Play my playlist", "Turn on the rain alert", "Ask me which"]

    let phone: PhoneWithApps
    let h: BackgroundHarness
    let away: AwayModeController
    let display = DarkDisplay()
    let sound = SimulatedAudioSession()
    private let scenes: Task<Void, Never>
    private let watch: Watch
    private let workflow: String
    private(set) var problems: [String] = []
    private var step = "the start"
    private var seenRun: String?
    private var inCall = false
    private var list: WaitingRequests!
    /// What was typed to be done next and has not begun, by the rules of `WaitingRequests`.
    private var waits: [String] = []
    private var typed = 0
    /// All went well since then, or the owner touched "Go on with the next one".
    private var mayGoOn = true
    private var saidNo = false
    /// The run that waited began behind another app, and its countdown has not begun.
    private var waitsForCountdown = false

    /// What happens at the moment an app is opened.
    private final class Watch: Sendable {
        struct Opening: Sendable {
            let id: String
            let atMs: UInt64
        }

        private let all = Mutex<[Opening]>([])
        private let sound: SimulatedAudioSession
        private let clock: ManualClock
        /// An app opens behind which Jarvis plays no silence.
        @MainActor var opensQuietly: ((String) -> Void)?
        init(_ sound: SimulatedAudioSession, _ clock: ManualClock) { (self.sound, self.clock) = (sound, clock) }

        func opens(_ id: String) {
            all.withLock { $0.append(Opening(id: id, atMs: clock.nowMs())) }
            let now = sound.now
            if now.inBackground, !now.keepsRunning { Task { @MainActor in opensQuietly?(id) } }
        }

        func take() -> [Opening] { all.withLock { all in defer { all = [] }; return all } }
    }

    /// The owner was not told of the run before this moment and for as long as they are promised.
    private var mayOpenFromMs: UInt64 = 0
    /// Something ran since the last check.
    private var hasRun = false

    init(_ name: String, asks: Bool) throws {
        let clock = ManualClock()
        let sound = sound, watch = Watch(sound, clock)
        self.watch = watch
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis, onLaunch: { watch.opens($0) })
        self.phone = phone
        away = AwayModeController(display: display, acknowledged: true, proximity: true, clock: clock)
        h = BackgroundHarness(
            name, rules: asks ? .init(approve: [], decline: [], yes: nil) : .init(approve: [.firstUse, .none, .unverified]), phone: sound,
            demoRunner: { _, _ in phone },
            demoModel: { text in
                switch UsedPhone.words.first(where: text.hasPrefix) {
                case UsedPhone.words[1]: OpeningModel(opens: PhoneWithApps.music)
                case UsedPhone.words[3]: ScriptedModel(steps: [.ask(question: "Which one?"), .openApp(PhoneWithApps.weather.id), .done("That one")])
                default: OpeningModel(opens: PhoneWithApps.weather, says: "12 degrees and rain")
                }
            },
            away: away, clock: clock,
            configuration: DriverConfiguration(observeRetryDelay: .milliseconds(1), unlockPollInterval: .milliseconds(2), lockWatchInterval: .milliseconds(3))
        )
        let steps = [StepDraft(kind: .runTask, text: Self.words[0]), StepDraft(kind: .runTask, text: Self.words[3])]
        workflow = try h.app.library.save(WorkflowDraft(name: "Morning", steps: steps)).id
        scenes = h.follow(phone)
        h.open()
        h.app.center.observe { [weak self] in self?.heard($0) }
        h.running.onStartsAt = { [weak self] in
            if $0 != nil { self?.waitsForCountdown = false }
            self?.note($0 == nil ? "the countdown is over" : "a countdown")
        }
        let desk = AskDesk(workflows: h.app.library, center: h.app.center, runner: h.app.runner)
        list = WaitingRequests(center: h.app.center) { words, unasked in
            switch desk.ask(words, unasked: unasked) {
            case .startedTask, .startedWorkflow: true
            case .choose, .askArguments, .refused, .missing: false
            }
        }
        watch.opensQuietly = { [weak self] id in
            // Without the silence there are the seconds that iOS grants.
            guard let self, h.app.center.isBusy, h.running.keepAlive.scene != .front, h.time.running.isEmpty else { return }
            problem("opened \(id) while iOS could suspend Jarvis")
        }
    }

    /// How often things happened over all runs: runs that never do anything find nothing.
    private func heard(_ event: TaskCenter.Event) {
        let tally = PhoneTally.shared
        hasRun = true
        followNext(event)
        if case .session(_, .update(.effect(.act, _))) = event { note("acts") } else if case .session = event {} else { note("\(event)".prefix(160).description) }
        switch event {
        case .sessionStarted(let session):
            seeWhatOpened()
            // Ten seconds behind another app, five on Jarvis's own page. In Away mode nobody looks.
            let looksAtJarvis = away.phase == .working || session.unasked == .next && h.running.keepAlive.scene != .background
            let isTold = session.unasked.map { ![.voice, .siri].contains($0) } ?? false && !looksAtJarvis
            mayOpenFromMs = isTold ? h.clock.nowMs() + BeforeRun.onPage.wholeMilliseconds : 0
            tally.add("tasks" + (session.unasked.map { " by \($0)" } ?? "") + (away.phase == .working ? " in Away mode" : ""))
        case .sessionFinished(_, .finished(_, let result)): tally.add("ends: \(result.outcome.status)")
        case .sessionFinished: tally.add("ends: not started")
        case .workflowFinished(_, let outcome): tally.add("workflows: \(outcome.status)")
        case .session, .sessionRefused, .workflowStarted, .workflowRefused: break
        }
    }

    /// "Do this next", told from the events: each once, in order, and by itself only after a run that
    /// went well and in which the owner said No to nothing.
    private func followNext(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session) where session.origin.workflow == nil:
            saidNo = false
            let isBehind = h.running.keepAlive.scene == .background
            waitsForCountdown = session.unasked == .next && isBehind
            guard waits.contains(session.text) else { return }
            PhoneTally.shared.add("waited tasks" + (isBehind ? " behind another app" : ""))
            if waits.first != session.text { problem("\(session.text) before its turn: \(waits)") }
            if !mayGoOn { problem("\(session.text) began by itself after a run that did not go well") }
            if session.unasked == nil, isBehind { problem("\(session.text) began behind another app as if it was touched") }
            waits.removeAll { $0 == session.text }
        case .workflowStarted: saidNo = false
        case .session(_, .update(.effectCompleted(.confirm, event: .userDecision(approved: false, _)))): saidNo = true
        case .sessionFinished(let session, let outcome) where session.origin.workflow == nil:
            if outcome.outcome.status != .success || saidNo { mayGoOn = false }
        case .workflowFinished(_, let outcome): if outcome.status != .succeeded || saidNo { mayGoOn = false }
        case .sessionRefused, .workflowRefused: mayGoOn = false
        case .session, .sessionStarted, .sessionFinished: break
        }
    }

    private func problem(_ text: String) { problems.append("after \(step): \(text)") }
    /// What happened, with the seconds of the run's clock, for the message of a failure.
    private(set) var diary: [String] = []
    private func note(_ text: String) { diary.append("\(Double(h.clock.nowMs()) / 1_000): \(text)") }
    private func breathe(_ ms: Int) async { for _ in 0..<ms { try? await Task.sleep(for: .milliseconds(1)) } }

    private func beat(_ seconds: Int) async {
        for _ in 0..<seconds {
            h.clock.advance(by: .seconds(1))
            h.running.keepAlive.beat()
            await breathe(1)
        }
    }

    func play(_ steps: [PhoneStep]) async -> [String] {
        for next in steps {
            step = "\(next)"
            note(step)
            await play(next)
            await breathe(2)
            await check()
        }
        step = "the end"
        note(step)
        await comeToAnEnd()
        scenes.cancel()
        h.cleanUp()
        return problems
    }

    private func play(_ next: PhoneStep) async {
        let (center, running) = (h.app.center, h.running)
        switch next {
        case .start(let how, let text):
            let busy = center.isBusy
            let started: Bool
            switch how {
            case .touch: started = isIn(center.start(text))
            case .voice: started = isIn(center.start(text, origin: .voice, unasked: .voice))
            case .siri: started = isIn(center.start(text, unasked: .siri))
            case .device: started = isIn(center.start(text, origin: .remote(taskId: 1, deviceId: "d", deviceName: "Mac"), unasked: .device))
            case .schedule: started = isIn(h.app.runner.start(id: workflow, unasked: .schedule))
            case .shortcut: started = isIn(h.app.runner.start(id: workflow, unasked: .shortcut))
            case .runNow: started = isIn(h.app.runner.start(id: workflow, unasked: nil))
            }
            if started, busy { problem("a second run was let in") }
        case .next(let words):
            guard center.isBusy, !list.state.isFull else { return }
            typed += 1
            let text = "\(words) \(typed)"
            if waits.isEmpty { mayGoOn = true }
            waits.append(text)
            do { try list.add(text) } catch { problem("not in the list: \(error)") }
        case .goOn:
            guard list.state.needsTouch, !center.isBusy, running.keepAlive.scene == .front, let words = list.takeByTouch() else { return }
            (mayGoOn, saidNo) = (true, false)
            isIn(center.start(words)) ? list.hasStarted() : list.putBack()
        case .open(let n):
            phone.open(PhoneWithApps.all[n % PhoneWithApps.all.count])
            await arrive()
            // The owner looks at Jarvis's page before the one that waited has asked to tell them.
            if waitsForCountdown, running.keepAlive.scene != .background { mayOpenFromMs = 0 }
        case .lock(let locked):
            phone.setLocked(locked)
            await arrive()
        case .answer(let yes): answer(yes)
        case .stop:
            if h.app.runner.isRunning { h.app.runner.cancel() } else { center.cancelSession() }
            await expectStopped()
        case .stopThere:
            guard let run = h.notices.now.stops[.startsSoon] ?? seenRun else { return }
            let goesOn = running.currentRun == run
            await running.stopAndSettle(run: run, within: .milliseconds(200))
            if goesOn { await expectStopped() }
        case .call(true, _):
            inCall = true
            sound.interrupt()
        case .call(false, let reported):
            inCall = false
            sound.endInterruption(reported: reported)
        case .beat(let seconds): await beat(seconds)
        case .asleep(let seconds):
            guard running.keepAlive.scene == .background else { return }
            sound.dropSilently()
            h.clock.advance(by: .seconds(seconds))
            await beat(1)
        case .away(let on):
            // Its button is on Jarvis's page, and the run's page lies over that.
            guard running.keepAlive.scene == .front, !center.isBusy || !on else { return }
            on ? _ = away.request() : away.exit()
        case .ownLaunch(let works): phone.setOwnLaunch(works ? .works : .fails)
        case .breathe(let ms): await breathe(ms)
        }
        if let run = running.currentRun { seenRun = run }
    }

    private func isIn<Success, Failure>(_ result: Result<Success, Failure>) -> Bool { if case .success = result { true } else { false } }

    /// No owner changes apps faster than Jarvis hears of it.
    private func arrive() async {
        for _ in 0..<500 where phone.isInFront(PhoneWithApps.jarvis) != (h.running.keepAlive.scene == .front) { await breathe(1) }
        await breathe(3)
    }

    private func answer(_ yes: Bool) {
        let broker = h.app.center.broker
        switch broker.pending {
        case .confirm(let id, _)?: _ = yes ? broker.approve(id) : broker.decline(id)
        case .yesNo(let id, _)?: broker.answerYesNo(id, yes: yes)
        case .question(let id, _)?: broker.reply(id, "the first one")
        case nil: break
        }
        h.pumpQuestions()
    }

    // MARK: - Checks

    /// What holds at any moment, or a moment later: iOS and the notifications are told aside.
    private func check() async {
        let (center, running) = (h.app.center, h.running)
        if running.startsAt != nil { PhoneTally.shared.add("countdowns seen") }
        if center.broker.pending != nil { PhoneTally.shared.add("questions seen") }
        seeWhatOpened()
        hasRun = false
        var wrong: [String] = []
        for _ in 0..<400 {
            h.pumpQuestions()
            wrong = whatIsWrong()
            if wrong.isEmpty { return }
            await breathe(1)
        }
        wrong.forEach(problem)
    }

    /// Asked after every step, and before the next run changes what is allowed.
    private func seeWhatOpened() {
        for opening in watch.take() {
            note("opened \(opening.id) at \(Double(opening.atMs) / 1_000)")
            if opening.atMs < mayOpenFromMs { problem("opened \(opening.id) before the owner had the time to stop the run") }
            if !hasRun, !h.app.center.isBusy { problem("opened \(opening.id) with nothing running") }
        }
    }

    private func whatIsWrong() -> [String] {
        let (center, running) = (h.app.center, h.running)
        let (isBehind, shown) = (running.keepAlive.scene == .background, h.notices.now.shown)
        var wrong: [String] = []
        if !center.isBusy, running.startsAt != nil { wrong.append("a countdown to a run that is over") }
        if !center.isBusy, away.phase == .working { wrong.append("Away mode waits for a run that is over") }
        if list.state.requests.map(\.text) != waits, !list.startsByItself { wrong.append("the list has \(list.state.requests.map(\.text)), not \(waits)") }
        if !center.isBusy, !list.startsByItself, !waits.isEmpty, !list.state.needsTouch { wrong.append("nothing starts the next one of \(waits)") }
        if !away.dimmed, display.brightness != 0.7 { wrong.append("the display was left at \(display.brightness)") }
        if !away.dimmed, display.isIdleTimerDisabled { wrong.append("the display never goes off") }
        if shown.contains(.needsYourOK) != (isBehind && center.broker.pending != nil) {
            wrong.append("asked \(center.broker.pending.map { "\($0)" } ?? "nothing") \(isBehind ? "behind" : "in front"), notifications \(shown)")
        }
        if running.startsAt == nil, !shown.isDisjoint(with: [.startsSoon, .goesOnSoon]) { wrong.append("\(shown) without a countdown") }
        if running.startsAt != nil, isBehind, shown.isDisjoint(with: [.startsSoon, .goesOnSoon]) { wrong.append("a countdown nobody is told of") }
        if let run = running.currentRun, h.screen.now.up?.run != run { wrong.append("the run is not on the lock screen") }
        if running.currentRun == nil, h.screen.now.up != nil { wrong.append("a run that is over is on the lock screen") }
        return wrong
    }

    /// Stop was pressed: whatever ran ends without a second passing.
    private func expectStopped() async {
        for _ in 0..<2_000 where h.app.center.isBusy { await breathe(1) }
        if h.app.center.isBusy { problem("it was stopped and goes on: \(h.app.center.session?.text ?? "no task")") }
    }

    /// The phone is unlocked, calls are over and nobody answers with a yes: what runs comes to its
    /// end within some minutes, and nothing is left of it.
    private func comeToAnEnd() async {
        phone.setLocked(false)
        phone.setOwnLaunch(.works)
        if inCall { sound.endInterruption(reported: false) }
        let deadline = ContinuousClock.now + .seconds(20)
        // What waits goes on by itself while all goes well.
        func isIdle() -> Bool { !h.app.center.isBusy && !list.startsByItself && (waits.isEmpty || list.state.needsTouch) }
        while !isIdle(), ContinuousClock.now < deadline {
            answer(false)
            await beat(1)
        }
        if !isIdle() {
            return problem("no end: \(h.app.center.session?.text ?? "no task"), \(h.app.center.workflow?.name ?? "no workflow"), "
                + "question \(h.app.center.broker.pending.map { "\($0)" } ?? "none"), starts at \(h.running.startsAt.map { "\($0)" } ?? "none"), "
                + "scene \(h.running.keepAlive.scene), awake \(h.running.keepAlive.state)")
        }
        func isOver() -> Bool {
            h.running.keepAlive.state == .off && !sound.now.isActive && h.time.running.isEmpty && h.screen.now.up == nil && h.running.activity.isSettled
                && h.notices.now.waiting.isEmpty && h.notices.now.shown.isSubset(of: OwnerNotice.ends)
        }
        let limit = ContinuousClock.now + .seconds(10)
        while !isOver(), ContinuousClock.now < limit { await beat(1) }
        await check()
        if !isOver() {
            problem("left after the end: awake \(h.running.keepAlive.state) for \(h.running.keepAlive.reasons), sound \(sound.now.isActive), "
                + "granted seconds \(h.time.running.count), activity \(h.screen.now.up.map { "\($0)" } ?? "none"), "
                + "notifications \(h.notices.now.shown) and \(h.notices.now.waiting)")
        }
        phone.open(PhoneWithApps.jarvis)
        let front = ContinuousClock.now + .seconds(10)
        while h.running.keepAlive.scene != .front || !h.notices.now.shown.isEmpty, ContinuousClock.now < front { await breathe(1) }
        if !h.notices.now.shown.isEmpty { problem("Jarvis is in front, and the notifications stay: \(h.notices.now.shown)") }
        if (away.phase == .on) != away.dimmed { problem("Away mode is \(away.phase), and the display is \(away.dimmed ? "dark" : "not dark")") }
        away.exit()
        await check()
    }
}

private final class PhoneTally: Sendable {
    static let shared = PhoneTally()
    private let counts = Mutex<[String: Int]>([:])
    func add(_ what: String) { counts.withLock { $0[what, default: 0] += 1 } }
    var all: [String: Int] { counts.withLock { $0 } }
}

/// The same numbers for the same seed.
private func phoneSteps(_ seed: UInt64) -> (steps: [PhoneStep], asks: Bool) {
    var r = ShellDice(seed)
    func start() -> PhoneStep { .start(r.pick(PhoneStep.Start.allCases), r.pick(UsedPhone.words)) }
    var steps: [PhoneStep] = r.chance(40) ? [.away(true)] : []
    if r.chance(50) { steps.append(.open(1 + r.below(4))) }
    steps.append(start())
    let plansAhead = r.chance(50)
    for _ in 0..<(3 + r.below(14)) {
        if plansAhead, r.chance(25) { steps.append(r.chance(75) ? .next(r.pick(UsedPhone.words)) : .goOn) }
        let next: PhoneStep = switch r.below(100) {
        case 0..<12: start()
        case 12..<30: .open(r.below(5))
        case 30..<38: .lock(r.chance(45))
        case 38..<50: .answer(r.chance(75))
        case 50..<56: r.chance(60) ? .stop : .stopThere
        case 56..<62: .call(r.chance(50), reported: r.chance(60))
        case 62..<78: .beat(r.pick([1, 2, 4, 5, 9, 10, 11, 30]))
        case 78..<81: .asleep(r.pick([5, 30, 90]))
        case 81..<86: .away(r.chance(50))
        case 86..<88: .ownLaunch(works: r.chance(50))
        default: .breathe(1 + r.below(12))
        }
        steps.append(next)
    }
    return (steps, r.chance(50))
}

@Suite("A phone in use while Jarvis works, at random", .timeLimit(.minutes(30)))
@MainActor
struct BackgroundRandomTests {
    private nonisolated static func number(_ name: String, _ standard: Int) -> Int {
        ProcessInfo.processInfo.environment[name].flatMap(Int.init) ?? standard
    }

    @Test("every run ends, one at a time; Jarvis is awake for as long and gives everything back, and the display is the owner's again")
    func randomRuns() async throws {
        let (runs, first) = (Self.number("JARVIS_BACKGROUND_RUNS", 200), UInt64(Self.number("JARVIS_BACKGROUND_SEED", 1)))
        let next = Shared(first)
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<12 {
                group.addTask {
                    while case let seed = next.change({ n in defer { n += 1 }; return n }), seed < first + UInt64(runs) { await Self.run(seed) }
                }
            }
        }
        print("BackgroundRandom: \(runs) runs, " + PhoneTally.shared.all.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))
    }

    private static func run(_ seed: UInt64) async {
        let (steps, asks) = phoneSteps(seed)
        guard let phone = try? UsedPhone("background-random", asks: asks) else { return _ = Issue.record("seed \(seed) could not be set up") }
        let problems = await phone.play(steps)
        guard !problems.isEmpty else { return }
        Issue.record("seed \(seed), the owner \(asks ? "is asked" : "says yes"):\n  \(problems.joined(separator: "\n  "))\n  steps: \(steps)\n  \(phone.diary.joined(separator: "\n  "))")
    }
}
