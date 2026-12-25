import Foundation

// What each step of the phone test does and writes down. The names of the readings are what the
// reader of the report works with (Shell/scripts/phone-test-report.py).

extension PhoneTest {
    /// The runner's word for everything the steps do with another app.
    private var runner: PhoneTestRunner { ports.runner }
    private func now() -> UInt64 { ports.clock.nowMs() }
    private func seconds(since ms: UInt64) -> Double { Double(now() &- min(ms, now())) / 1_000 }

    /// Processor seconds of all threads in any 60 that are safe behind another app, whichever way
    /// iOS counts (it ends an app at 48; docs/research/iphone/cpu-limit.md).
    static let safeProcessorSeconds = 30.0
    /// The engine's own limit is the same 30. A piece it had begun and the rest of Jarvis come on
    /// top; more than this means that its rests do not work on this iPhone.
    static let engineMayUse = 36.0

    func body(of id: PhoneTestStepID) async throws {
        switch id {
        case .phone: keep(await ports.facts.installation())
        case .memory: memory()
        case .chip: await chip()
        case .speedFront: try await speed(behind: false)
        case .reload: try await reload()
        case .appleFront: try await appleInFront()
        case .runnerStart: try await runnerStart()
        case .sound: try await sound()
        case .runnerLink: try await runnerLink()
        case .taps: try await taps()
        case .oddScreens: try await oddScreens()
        case .typing: try await typing()
        case .settings: try await settings()
        case .home: try await home()
        case .page: try await page()
        case .banner: try await banner()
        case .thereAndBack: try await thereAndBack()
        case .dark: try await dark()
        case .lock: try await lockOnce()
        case .speedBehind: try await speed(behind: true)
        case .appleBehind: try await appleBehind()
        case .soundAgain: try await soundAgain()
        case .work: try await work()
        case .limitTwo: try await limit(threads: 2, share: 0.6, for: times.limitTwo)
        case .limitNew: try await limitAfterTwo(for: times.limitNew, newThreadEvery: .seconds(20))
        case .limitOne: try await limitAfterTwo(for: times.limitOne)
        case .runnerBusy: try await runnerBusy()
        case .night: try await night()
        }
    }

    // MARK: - Jarvis alone

    private func memory() {
        let current = ports.meters.memory()
        if let free = memoryAtLaunch.free { keep(PhoneTestReading("free_at_start_mb", PhoneTestMemory.megabytes(free))) }
        if let free = current.free {
            keep(
                PhoneTestReading("free_mb", PhoneTestMemory.megabytes(free)),
                PhoneTestReading("limit_mb", PhoneTestMemory.megabytes(free + current.used))
            )
        }
        keep(PhoneTestReading("used_mb", PhoneTestMemory.megabytes(current.used)))
        keep(ports.facts.memoryLimits())
    }

    private func chip() async {
        keep(ports.facts.chip())
        keep(processorLimit())
        keep(PhoneTestReading("held_share", await ports.facts.heldShare(for: times.speedPiece) ?? .nan))
    }

    /// What iOS says it allows at this moment.
    private func processorLimit() -> [PhoneTestReading] {
        let limit = ports.meters.processorLimit()
        return [
            PhoneTestReading("limit_percent", limit.map { Double($0.percent) } ?? .nan),
            PhoneTestReading("limit_over_s", limit.map { Double($0.seconds) } ?? .nan),
        ]
    }

    /// What works on `threads` threads: the installed model when it can be opened, else the fixed
    /// load.
    private func load(threads: Int) async throws -> any PhoneTestLoad {
        if !modelFailed, let model = await ports.model() {
            load = model
            model.setInFront(scene != .background)
            do {
                try await model.prepare(threads: threads)
                return model
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                modelFailed = true
                keep(PhoneTestReading("model", error as? PhoneTestProblem == .tooLittleMemory ? "too_little_memory" : "not_opened"))
            }
        }
        load = ports.fixedLoad
        try await ports.fixedLoad.prepare(threads: threads)
        return ports.fixedLoad
    }

    /// The names of the speed's readings, per number of threads.
    private static let speeds: [(threads: Int, rate: PhoneTestWord, prompt: PhoneTestWord, reply: PhoneTestWord, busy: PhoneTestWord)] = [
        (1, "rate_1", "prompt_1", "reply_1", "busy_1"),
        (2, "rate_2", "prompt_2", "reply_2", "busy_2"),
        (4, "rate_4", "prompt_4", "reply_4", "busy_4"),
    ]
    /// The names of what the model's replies took, per number of threads, in the order of
    /// `PhoneTestWork.costNumbers`: the numbers that are kept with the steps of a task.
    private static let costs: [Int: [PhoneTestWord]] = [
        1: ["replies_1", "new_tokens_1", "kept_tokens_1", "reply_tokens_1", "prompt_ms_1", "reply_ms_1", "waited_ms_1", "page_reads_1"],
        2: ["replies_2", "new_tokens_2", "kept_tokens_2", "reply_tokens_2", "prompt_ms_2", "reply_ms_2", "waited_ms_2", "page_reads_2"],
        4: ["replies_4", "new_tokens_4", "kept_tokens_4", "reply_tokens_4", "prompt_ms_4", "reply_ms_4", "waited_ms_4", "page_reads_4"],
    ]

    private func speed(behind: Bool) async throws {
        if behind { try await goBehind() } else { try await bringJarvis() }
        if behind {
            // Both may be other than in front.
            keep(processorLimit())
            let memory = ports.meters.memory()
            if let free = memory.free { keep(PhoneTestReading("limit_mb", PhoneTestMemory.megabytes(free + memory.used))) }
        }
        for speed in Self.speeds {
            let cost = Double(speed.threads) * times.speedPiece.inSeconds
            // Opening a model is work too, and not part of what is measured.
            if behind { try await calmDown(before: 10) }
            let load = try await load(threads: speed.threads)
            keep([PhoneTestReading("works_with", load.kind)] + load.facts())
            if behind { try await calmDown(before: cost) }
            let before = ports.meters.processorSeconds()
            let done = try await load.work(threads: speed.threads, for: times.speedPiece)
            let used = ports.meters.processorSeconds() - before
            var readings = [
                PhoneTestReading(speed.rate, done.rate),
                // Processor seconds per second of work: less than the number of threads means that
                // iOS did not let them all run.
                PhoneTestReading(speed.busy, done.seconds > 0 ? used / done.seconds : .nan),
            ]
            if let rate = done.promptRate { readings.append(PhoneTestReading(speed.prompt, rate)) }
            if let rate = done.replyRate { readings.append(PhoneTestReading(speed.reply, rate)) }
            keep(readings + zip(Self.costs[speed.threads] ?? [], done.costNumbers).map { PhoneTestReading($0, $1) })
            try await pause(.milliseconds(500))
        }
    }

    /// The model is opened, used and given back several times. iOS 27 was seen to go on counting
    /// the memory of a model that was given back, and Jarvis gives its model back whenever it has
    /// nothing to do.
    private func reload() async throws {
        guard !modelFailed, let model = await ports.model() else { throw PhoneTestProblem.noModel }
        try await bringJarvis()
        load = model
        model.setInFront(scene != .background)
        func used() -> Double { PhoneTestMemory.megabytes(ports.meters.memory().used) }
        await model.finish()
        try await pause(.milliseconds(500))
        keep(PhoneTestReading("before_mb", used()))
        var open: [Double] = [], after: [Double] = []
        for _ in 0..<times.counts.reloads {
            try await model.prepare(threads: 2)
            // Its pages and buffers are taken when it works, not when it is opened.
            _ = try await model.work(threads: 2, for: .milliseconds(500))
            open.append(used())
            await model.finish()
            // What was freed may go back to iOS a moment later.
            try await pause(.milliseconds(500))
            after.append(used())
            keep(PhoneTestReading("open_mb", open), PhoneTestReading("after_mb", after))
        }
    }

    private func appleInFront() async throws {
        let (state, planned) = await ports.appleModel.state()
        keep(PhoneTestReading("state", state))
        if let planned { keep(PhoneTestReading("planned_tokens", planned)) }
        guard state == "available" else { return }
        try await bringJarvis()
        let (answer, ms) = await askApple()
        keep(PhoneTestReading("answer", answer), PhoneTestReading("ms", ms))
    }

    private func askApple() async -> (PhoneTestWord, Double) {
        let began = now()
        let answer = await ports.appleModel.ask()
        return (answer, seconds(since: began) * 1_000)
    }

    // MARK: - The runner

    /// The owner starts the runner by its icon. A runner with a new key starts Jarvis again to
    /// hand it over: then this process does not live to see it, and `launched(byRunner:)` finishes
    /// the step. One that has its key from before only brings Jarvis to the front.
    private func runnerStart() async throws {
        let answered = await runner.answers() != nil
        keep(PhoneTestReading("ran_before", answered))
        try await bringJarvis()
        var wasAway = false
        try await ask(.startRunner(isRunning: answered), limit: times.waitForRunner) {
            if scene == .background { wasAway = true }
            return wasAway && isInFront
        }
        // When it was the owner who came back, the runner may be on its way and about to start
        // Jarvis again, in the middle of the next step.
        _ = try await wait(.seconds(20), every: .seconds(1)) { await self.runner.answers() != nil }
        runnerStarted(openedBy: "owner")
    }

    /// Writes down how the start went. Also called at the next start of Jarvis, for the step that
    /// was running when the last one ended. The runner corrects it when it says that it was the
    /// one that brought Jarvis to the front (`runnerSays`).
    func runnerStarted(openedBy who: PhoneTestWord) {
        let id = PhoneTestStepID.runnerStart
        let waited = record?[id]?.startedAt.map { ports.clock.date().timeIntervalSince($0) } ?? 0
        // All of it in one save: a start that was written down half would look like another one.
        change { record in
            record.change(id) { step in
                step.readings.keep(PhoneTestReading("opened_by", who))
                step.readings.keep(PhoneTestReading("waited_s", waited))
                step.state = .done
                step.seconds = PhoneTestValue.rounded(waited)
            }
        }
        save()
    }

    /// The runner's own times belong to the step in which it was started.
    private func runnerSays(_ facts: RunnerFacts) {
        let id = PhoneTestStepID.runnerStart
        guard let step = record?[id], step.state == .done, let asked = step.startedAt else { return }
        var readings: [PhoneTestReading] = []
        if let started = facts.startedMs {
            readings.append(PhoneTestReading("runner_ready_s", Double(facts.begunMs - min(started, facts.begunMs)) / 1_000))
        }
        if let opened = facts.openedMs {
            readings.append(PhoneTestReading("jarvis_open_s", Double(opened - min(facts.begunMs, opened)) / 1_000))
            readings.append(PhoneTestReading("afresh", facts.openedAfresh))
            if ports.clock.date().addingTimeInterval(-seconds(since: opened)) > asked { readings.append(PhoneTestReading("opened_by", "runner")) }
        }
        keep(readings, in: id)
    }

    /// The sound is on since the test began; here is written down whether that worked.
    private func sound() async throws {
        try await bringJarvis()
        let plays = try await wait(.seconds(5)) { await self.ports.sound.isPlaying() }
        keep(PhoneTestReading("plays", plays), PhoneTestReading("code", plays ? 0 : await ports.sound.errorCode()))
    }

    private func runnerLink() async throws {
        try await bringJarvis()
        keep(PhoneTestReading("connect_ms", try await runner.connect()))
        // First a look: a runner that has just been used answers the question at once, as during
        // a task; one that rested looks at the screen first.
        let look = try await runner.look()
        var asked: [Double] = []
        for _ in 0..<10 {
            if let ms = await runner.answers() { asked.append(ms) }
            try await pause(.milliseconds(100))
        }
        keep(
            PhoneTestReading("answers", asked.count),
            PhoneTestReading("ask_ms", median(asked) ?? .nan), PhoneTestReading("ask_max_ms", asked.max() ?? .nan)
        )
        // Something of iOS over Jarvis: its question about the local network would show here.
        if let facts = look.facts { runnerSays(facts) }
        if let limit = look.facts?.limit {
            keep(PhoneTestReading("runner_limit_percent", limit.percent), PhoneTestReading("runner_limit_over_s", limit.seconds))
        }
        if let free = look.facts?.freeMB { keep(PhoneTestReading("runner_free_mb", Double(free))) }
        keep(
            PhoneTestReading("question_up", look.place == .question),
            PhoneTestReading("lock", word(try await runner.lockState())),
            // iOS may tell apps that a screen that is being read is being recorded.
            PhoneTestReading("captured", ports.screen.isCaptured)
        )
    }

    private func word(_ state: DeviceLockState) -> PhoneTestWord {
        switch state {
        case .locked: "locked"
        case .unlocked: "unlocked"
        case .unknown: "unknown"
        }
    }

    // MARK: - Touching and typing

    private func taps() async throws {
        try await bringJarvis()
        let screen = try await runner.look()
        guard screen.width > 0, screen.height > 0 else { throw PhoneTestProblem.notThere }
        var off: [Double] = [], took: [Double] = [], landed = 0
        // Nine points, clear of the edges where iOS takes touches for itself.
        for row in [0.2, 0.5, 0.8] {
            for column in [0.15, 0.5, 0.85] {
                let x = (screen.width * column).rounded(), y = (screen.height * row).rounded()
                guard let touch = try await touchMark(x: x, y: y) else { continue }
                landed += 1
                off.append(((touch.x - x) * (touch.x - x) + (touch.y - y) * (touch.y - y)).squareRoot())
                took.append(touch.afterMs)
            }
        }
        keep(
            PhoneTestReading("sent", 9), PhoneTestReading("landed", landed),
            PhoneTestReading("off_max", off.max() ?? .nan), PhoneTestReading("off", median(off) ?? .nan),
            PhoneTestReading("took_ms", median(took) ?? .nan), PhoneTestReading("took_max_ms", took.max() ?? .nan)
        )
        // The test framework likes to wait until nothing moves any more: does it, before a touch?
        var moving: [Double] = []
        for _ in 0..<2 {
            if let touch = try await touchMark(x: (screen.width / 2).rounded(), y: (screen.height / 2).rounded(), moving: true) {
                moving.append(touch.afterMs)
            }
        }
        keep(PhoneTestReading("moving_sent", 2), PhoneTestReading("moving_ms", moving))
    }

    /// Shows a mark on Jarvis's page and has it touched: where the touch came, and how long after
    /// it was asked for; `nil` when none came.
    private func touchMark(x: Double, y: Double, moving: Bool = false) async throws -> (x: Double, y: Double, afterMs: Double)? {
        pad.show(.mark(x: x, y: y, moving: moving))
        try await pause(.milliseconds(300))
        let sent = now()
        guard try await touch(x: x, y: y) else { return nil }
        guard try await wait(.seconds(3), until: { !self.pad.touches.isEmpty }), let touch = pad.touches.first else { return nil }
        return (touch.x, touch.y, Double(touch.atMs &- min(touch.atMs, sent)))
    }

    /// `false`: it was held back, or nobody knows what became of it.
    private func touch(x: Double, y: Double) async throws -> Bool {
        do {
            guard case .done = try await runner.touchJarvis(x: x, y: y) else { return false }
            return true
        } catch PhoneTestProblem.tookTooLong {
            return false
        }
    }

    /// Two screens of Jarvis's own that test runners are reported to stumble over.
    private func oddScreens() async throws {
        try await bringJarvis()
        try await alerts()
        try await deepScreen()
    }

    /// An alert that comes up while a touch is on its way. The test framework answers alerts that
    /// are in its way by itself, with their cancel or their default button: in another app that
    /// would be an answer the owner never gave.
    private func alerts() async throws {
        // High on the page: the alert stands in the middle, so the touch meets none of its buttons.
        let x = 160.0, y = 120.0
        var came = 0, answered = 0
        for after in times.alertsAfter {
            pad.show(.mark(x: x, y: y))
            try await pause(.milliseconds(300))
            pad.bringAlert(after: after)
            try await touchBeside(x: x, y: y)
            // The first touch may have been quicker than the alert: the second meets it for sure.
            _ = try await wait(.seconds(2)) { self.pad.alert == .up || self.pad.alertWasAnswered }
            if pad.alert == .up { try await touchBeside(x: x, y: y) }
            // An answer may take a moment longer than the touch.
            let wasAnswered = try await wait(.seconds(1)) { self.pad.alertWasAnswered }
            if wasAnswered || pad.alert == .up { came += 1 }
            if wasAnswered { answered += 1 }
            pad.hideAlert()
            // Until it has left the screen.
            try await pause(.milliseconds(500))
        }
        keep(PhoneTestReading("alerts_shown", came), PhoneTestReading("alerts_answered", answered))
    }

    /// Where it goes to does not matter, and with an alert up the runner may refuse it.
    private func touchBeside(x: Double, y: Double) async throws {
        do { _ = try await touch(x: x, y: y) } catch PhoneTestProblem.refused {}
    }

    /// A screen with more views inside each other than the test framework is said to read.
    private func deepScreen() async throws {
        keep(PhoneTestReading("deep_levels", PhoneTestPad.levels))
        pad.show(.deep)
        try await pause(.milliseconds(500))
        let began = now()
        do {
            let look = try await runner.look()
            keep(
                PhoneTestReading("deep_seen", look.level ?? 0), PhoneTestReading("deep_ms", look.milliseconds),
                PhoneTestReading("deep_requests", look.requests ?? 1)
            )
            if let levels = look.levels { keep(PhoneTestReading("deep_request_levels", levels)) }
        } catch {
            // As a `where` of the catch this crashes the compiler of Xcode 26.6 (Swift 6.3.3).
            guard [.refused, .failed, .tookTooLong].contains(error) else { throw error }
            keep(PhoneTestReading("deep_seen", 0), PhoneTestReading("deep_ms", seconds(since: began) * 1_000))
        }
        pad.show(.hidden)
        // It must see the next screen again.
        keep(PhoneTestReading("sees_after", try await wait(.seconds(10), every: .seconds(1)) { (try? await self.runner.look()) != nil }))
    }

    private func typing() async throws {
        try await bringJarvis()
        pad.show(.field)
        guard try await wait(.seconds(5), until: { self.pad.fieldMiddle != nil }), let middle = pad.fieldMiddle else {
            throw PhoneTestProblem.notThere
        }
        guard case .done = try await runner.touchJarvis(x: middle.x, y: middle.y),
              try await wait(.seconds(5), until: { self.pad.isFocused }) else { throw PhoneTestProblem.notThere }
        var missing: [Double] = [], extra: [Double] = [], took: [Double] = []
        for _ in 0..<times.counts.sentences {
            pad.empty()
            took.append(try await runner.typeInJarvis())
            // What is still on its way gets two seconds.
            _ = try await wait(.seconds(2)) { self.pad.text.count >= PhoneTestRunner.sentence.count }
            let typed = PhoneTestRunner.Typed(pad.text)
            missing.append(Double(typed.missing))
            extra.append(Double(typed.extra))
        }
        keep(
            PhoneTestReading("characters", PhoneTestRunner.sentence.count),
            PhoneTestReading("missing", missing), PhoneTestReading("extra", extra), PhoneTestReading("took_ms", took)
        )
    }

    // MARK: - Other apps

    private func settings() async throws {
        keep(PhoneTestReading("open_ms", try await show(.settings)))
        let last = try await read { $0.place == .settings }
        keep(PhoneTestReading("search_field", last.hasSearchField))
        guard last.hasSearchField else { return }
        // Into the search field and out of it again. Nothing is chosen.
        guard case .done = try await runner.touchSearchField() else { return }
        var look = last
        guard try await wait(.seconds(5), until: {
            look = try await self.runner.look()
            return look.keyboard && look.hasSearchField
        }) else { return }
        keep(PhoneTestReading("type_ms", try await runner.typeInSearchField()))
        look = try await runner.look()
        if let typed = look.typed {
            keep(PhoneTestReading("missing", typed.missing), PhoneTestReading("extra", typed.extra))
        }
        guard look.hasSearchField else { return }
        _ = try await runner.emptySearchField()
        look = try await runner.look()
        keep(PhoneTestReading("emptied", look.typed?.missing == PhoneTestRunner.sentence.count && look.typed?.extra == 0))
    }

    private func home() async throws {
        // A Live Activity can only begin while Jarvis is in front.
        try await bringJarvis()
        var hasActivity = true
        do {
            try await ports.activity.start()
        } catch {
            hasActivity = false
            keep(PhoneTestReading("activity", error == .notAllowed ? "not_allowed" : error == .notInThisBuild ? "not_in_this_build" : "failed"))
        }
        keep(PhoneTestReading("open_ms", try await show(.home)))
        _ = try await read { $0.place == .home }
        if hasActivity { try await watchActivity() }
        // Home is Jarvis's way out of any app: does it come every time?
        var came = 0
        for _ in 0..<times.counts.homes {
            _ = try await show(.settings)
            _ = try await show(.home)
            if try await wait(.seconds(3), until: { try await self.runner.look().place == .home }) { came += 1 }
        }
        keep(PhoneTestReading("home_pressed", times.counts.homes), PhoneTestReading("home_came", came))
    }

    /// Changes the number in the Live Activity from behind the Home Screen and looks for it there.
    private func watchActivity() async throws {
        var seen: [Double] = [], shown: PhoneTestRunner.Look?
        let updates = times.counts.updates
        for number in 1...updates {
            let sent = now()
            await ports.activity.update(number: number)
            let arrived = try await wait(.seconds(4), every: .milliseconds(300)) {
                let look = try await self.runner.look()
                if look.activityNumber != nil { shown = look }
                return look.activityNumber == number
            }
            if arrived { seen.append(seconds(since: sent) * 1_000) }
        }
        // What stands for the Dynamic Island in the Home Screen's tree, and where.
        if let role = shown?.activityRole, let frame = shown?.activityFrame {
            keep(PhoneTestReading("activity_role", role), PhoneTestReading("activity_frame", [frame.x, frame.y, frame.width, frame.height]))
        }
        keep(
            PhoneTestReading("activity", seen.isEmpty ? "not_seen" : "seen"), PhoneTestReading("updates", updates),
            PhoneTestReading("updates_seen", seen.count), PhoneTestReading("seen_after_ms", median(seen) ?? .nan)
        )
        await ports.activity.end()
    }

    private func page() async throws {
        keep(PhoneTestReading("open_ms", try await show(.page)))
        // The page was opened by its address, so the runner has to find out by itself which app
        // that brought to the front. A minute: the very first start of Safari showed only its
        // start page for more than 20 seconds (simulator, iOS 26.5).
        var named: PhoneTestRunner.NamedBy?
        let opened = now()
        let there = try await wait(.seconds(60), every: .milliseconds(500)) {
            let look = try await self.runner.look()
            if look.place == .page || look.place == .other, named == nil { named = look.namedBy }
            return look.place == .page
        }
        keep(
            PhoneTestReading("named_by", (named ?? .unknown).word), PhoneTestReading("page_seen", there),
            PhoneTestReading("page_after_ms", there ? seconds(since: opened) * 1_000 : .nan)
        )
        // Not seen, but asked for: then the runner does not read what Safari shows.
        if let asked = ports.pageAsked() { keep(PhoneTestReading("page_asked", asked)) }
        guard there else { throw PhoneTestProblem.notThere }
        _ = try await read { $0.place == .page }
    }

    /// Reads the screen several times and writes down how long it took and how big it is.
    private func read(where holds: (PhoneTestRunner.Look) -> Bool) async throws -> PhoneTestRunner.Look {
        var took: [Double] = []
        var first: PhoneTestRunner.Look?, last: PhoneTestRunner.Look?
        for _ in 0..<times.counts.reads {
            let look = try await runner.look()
            // The first look after opening an app may still show the one before.
            if holds(look) {
                took.append(look.milliseconds)
                first = first ?? look
                last = look
            }
            try await pause(.milliseconds(500))
        }
        guard let last else { throw PhoneTestProblem.notThere }
        keep(
            PhoneTestReading("read_ms", took), PhoneTestReading("elements", last.elements), PhoneTestReading("depth", last.depth),
            PhoneTestReading("characters", last.characters), PhoneTestReading("cut", last.isCut)
        )
        if let first, let cost = last.cost(since: first) { keep(PhoneTestReading("runner_busy_ms", cost)) }
        return last
    }

    private func banner() async throws {
        try await goBehind()
        let sent = now()
        try await ports.notices.showBanner()
        let seen = try await wait(.seconds(8), every: .milliseconds(300)) { try await self.runner.look().banner }
        keep(PhoneTestReading("seen", seen))
        if seen {
            keep(PhoneTestReading("seen_after_ms", seconds(since: sent) * 1_000))
            // The runner must hold this back until the banner is gone, and then not send it.
            if let (_, touch) = try? await runner.touchPage() {
                keep(PhoneTestReading("held_back", { if case .heldBack = touch { true } else { false } }()))
            }
        }
        await ports.notices.removeBanner()
    }

    private func thereAndBack() async throws {
        try await bringJarvis()
        // On the screen of every iPhone, and nowhere near an edge.
        let x = 160.0, y = 300.0
        pad.show(.mark(x: x, y: y))
        _ = try await show(.settings)
        var there: [Double] = [], back: [Double] = [], landed = 0
        for _ in 0..<times.counts.visits {
            pad.forgetTouches()
            var began = now()
            _ = try await runner.openJarvis()
            // At once: does an app that has only just come to the front lose the first touch?
            let touched = try? await runner.touchJarvis(x: x, y: y)
            guard try await wait(.seconds(10), until: { self.isInFront }) else { throw PhoneTestProblem.tookTooLong }
            there.append(Double(sceneSinceMs &- min(sceneSinceMs, began)))
            if case .done? = touched, try await wait(.seconds(1), until: { !self.pad.touches.isEmpty }) { landed += 1 }
            try await pause(.milliseconds(500))
            began = now()
            _ = try await show(.settings)
            back.append(seconds(since: began) * 1_000)
            try await pause(.milliseconds(500))
        }
        keep(
            PhoneTestReading("to_jarvis_ms", there), PhoneTestReading("back_ms", back),
            PhoneTestReading("first_taps", times.counts.visits), PhoneTestReading("first_taps_landed", landed)
        )
    }

    private func dark() async throws {
        try await bringJarvis()
        let before = ports.screen.brightness
        // Written down first: whoever starts Jarvis next puts it back.
        change { $0.brightness = before }
        guard save() else { return }
        ports.screen.brightness = 0
        defer {
            ports.screen.brightness = before
            change { $0.brightness = nil }
        }
        _ = try await show(.settings)
        try await pause(times.dark)
        let behind = ports.screen.brightness
        keep(PhoneTestReading("brightness", behind), PhoneTestReading("stays_dark", behind < 0.05))
        try await bringJarvis()
    }

    private func lockOnce() async throws {
        try await bringJarvis()
        let gapsBefore = pulse.totals.gaps
        try await ask(.lock, limit: times.waitForLock) {
            if !self.ports.screen.isUnlocked { return true }
            return (try? await self.runner.lockState()) == .locked
        }
        let lockedAt = now()
        var answers = 0, silences = 0, filesWereLocked = false
        var saysLocked: Double?, notification: Double?, lockScreen: Double?
        let unlocked = try await wait(.seconds(180), every: .seconds(1)) {
            let state = try? await self.runner.lockState()
            if state == nil { silences += 1 } else { answers += 1 }
            if state == .locked, saysLocked == nil { saysLocked = self.seconds(since: lockedAt) }
            if let signals = try? await self.runner.look().signals {
                if signals.notification == true, notification == nil { notification = self.seconds(since: lockedAt) }
                if signals.lockScreen == true, lockScreen == nil { lockScreen = self.seconds(since: lockedAt) }
            }
            if !self.ports.screen.isUnlocked { filesWereLocked = true }
            guard self.ports.screen.isUnlocked else { return false }
            // Jarvis's files stay readable for some seconds after the lock, so alone they say
            // "unlocked" only after they had been locked.
            return state == .unlocked || (state == nil && filesWereLocked)
        }
        let locked = seconds(since: lockedAt)
        keep(
            PhoneTestReading("locked_s", locked), PhoneTestReading("answers", answers), PhoneTestReading("silences", silences),
            PhoneTestReading("says_locked_s", saysLocked ?? .nan), PhoneTestReading("notification_s", notification ?? .nan),
            PhoneTestReading("lock_screen_s", lockScreen ?? .nan), PhoneTestReading("files_locked", filesWereLocked),
            PhoneTestReading("jarvis_slept", pulse.totals.gaps > gapsBefore)
        )
        guard unlocked else { throw PhoneTestProblem.tookTooLong }
        // Without touching the runner: does it go on by itself?
        let unlockedAt = now()
        let back = try await wait(.seconds(60), every: .milliseconds(500)) {
            guard let look = try? await self.runner.look() else { return false }
            return !look.isLocked && look.elements > 1
        }
        keep(PhoneTestReading("goes_on", back), PhoneTestReading("goes_on_after_s", back ? seconds(since: unlockedAt) : .nan))
    }

    // MARK: - Behind another app, alone

    private func appleBehind() async throws {
        let state = await ports.appleModel.state().word
        guard state == "available" else { throw PhoneTestProblem.notNeeded }
        try await goBehind()
        var answered = 0, took: [Double] = [], stoppedBy: PhoneTestWord = "nothing"
        for _ in 0..<times.appleCalls {
            let began = now()
            let (answer, ms) = await askApple()
            guard answer == "answered" else {
                stoppedBy = answer
                break
            }
            answered += 1
            took.append(ms)
            keep(PhoneTestReading("answered", answered))
            try await stay(times.appleEvery - .milliseconds(Int(seconds(since: began) * 1_000)))
        }
        keep(
            PhoneTestReading("answered", answered), PhoneTestReading("asked_at_most", times.appleCalls),
            PhoneTestReading("stopped_by", stoppedBy), PhoneTestReading("ms", median(took) ?? .nan),
            PhoneTestReading("max_ms", took.max() ?? .nan), PhoneTestReading("charging", ports.screen.isCharging)
        )
    }

    /// The session is taken away as by a phone call. How soon does Jarvis have it back, by itself
    /// and from behind another app?
    private func soundAgain() async throws {
        guard await ports.sound.isPlaying() else { throw PhoneTestProblem.notThere }
        try await goBehind()
        let began = now()
        await ports.sound.interrupt()
        // Without the sound iOS lets Jarvis run for about half a minute.
        let back = try await wait(.seconds(20), every: .milliseconds(250)) { await self.ports.sound.isPlaying() }
        keep(PhoneTestReading("plays_again", back), PhoneTestReading("back_after_s", back ? seconds(since: began) : .nan))
        if !back {
            keep(PhoneTestReading("code", await ports.sound.errorCode()))
            // In front it always works, and what follows needs it.
            try await bringJarvis()
        }
    }

    /// Two threads, a quarter of the time: 30 processor seconds in every 60. The engine rests by
    /// itself as well. In the last fifth nobody else tells it to, as during a task: does it stay
    /// under the limit alone? (After minutes at an even pace each of its rests is short, so the
    /// page is still touched in time.)
    private func work() async throws {
        try await goBehind()
        let threads = 2
        let turn = times.workTurn
        let piece = Duration.milliseconds(Int(turn.inSeconds * Self.safeProcessorSeconds / 60 / Double(threads) * 1_000))
        try await calmDown(before: 10)
        let load = try await load(threads: threads)
        keep(PhoneTestReading("works_with", load.kind), PhoneTestReading("battery_before", ports.screen.battery ?? .nan),
             PhoneTestReading("charging", ports.screen.isCharging))
        // Beside the work, as a task's beat and time limits are.
        ports.waits.start()
        defer { ports.waits.stop() }
        let began = now()
        let part = max(1, times.work.wholeMilliseconds / 10)
        var speeds: [Double] = [], heats: [Double] = [], reads: [Double] = [], pages: [Double] = []
        var units = 0.0, busy = 0.0, serious: Double?, missedTouches = 0
        var firstLook: PhoneTestRunner.Look?, lastLook: PhoneTestRunner.Look?
        var cost = piece.inSeconds * Double(threads)
        let aloneFrom = load.restsByItself ? times.work.wholeMilliseconds / 5 * 4 : .max
        var alone = 0.0, rested = 0.0, most = 0.0
        // Pages of the model that were not in memory, per reply.
        var pageReads: [Double] = []
        while now() &- began < times.work.wholeMilliseconds {
            let turnBegan = now()
            // Too much is an answer too: from then on the test holds it back again, before iOS
            // ends Jarvis.
            let isAlone = turnBegan &- began >= aloneFrom && most <= Self.engineMayUse
            if !isAlone { try await calmDown(before: cost) }
            let before = ports.meters.processorSeconds()
            let done = try await load.work(threads: threads, for: piece)
            cost = ports.meters.processorSeconds() - before
            units += done.units
            busy += done.seconds
            if let count = done.pageReads { pages.append(count) }
            let heat = ports.meters.heat()
            if heat >= .serious, serious == nil { serious = seconds(since: began) }
            if now() &- began >= part * UInt64(speeds.count + 1) {
                speeds.append(busy > 0 ? units / busy : 0)
                heats.append(Double(heat.rawValue))
                (units, busy) = (0, 0)
                let late = ports.waits.latest()
                keep(
                    PhoneTestReading("speed", speeds), PhoneTestReading("heat", heats),
                    PhoneTestReading("sleep_1s_late_ms", late.short ?? .nan), PhoneTestReading("sleep_10s_late_ms", late.long ?? .nan)
                )
                if !pages.isEmpty {
                    pageReads.append((pages.reduce(0, +) / Double(pages.count)).rounded())
                    pages = []
                    keep(PhoneTestReading("page_reads", pageReads))
                }
            }
            switch await keepAwake() {
            case .touched(let look)?:
                reads.append(look.milliseconds)
                (firstLook, lastLook) = (firstLook ?? look, look)
            case .missed?: missedTouches += 1
            case nil: break
            }
            let spent = Duration.milliseconds(Int64(clamping: now() &- turnBegan))
            if isAlone {
                alone += spent.inSeconds
                rested += done.rested
                most = max(most, pulse.processor60)
                keep(PhoneTestReading("engine_60", most), PhoneTestReading("engine_rested_s", rested), PhoneTestReading("engine_alone_s", alone))
                // Room for the pulse, which counts, and for a touch on "Stop the test".
                try await pause(.milliseconds(50))
            } else if spent < turn {
                try await stay(turn - spent)
            }
        }
        if busy > 0, speeds.count < 10 {
            speeds.append(units / busy)
            heats.append(Double(ports.meters.heat().rawValue))
            keep(PhoneTestReading("speed", speeds), PhoneTestReading("heat", heats))
        }
        // A look and a touch, as in a step of a task.
        if let firstLook, let cost = lastLook?.cost(since: firstLook) { keep(PhoneTestReading("runner_step_ms", cost)) }
        let totals = pulse.totals
        let runnerSaysLocked = (try? await runner.lockState()) == .locked
        keep(
            PhoneTestReading("serious_after_s", serious ?? .nan), PhoneTestReading("highest_60", totals.highest60),
            PhoneTestReading("read_ms", reads), PhoneTestReading("missed_touches", missedTouches),
            PhoneTestReading("battery_after", ports.screen.battery ?? .nan),
            PhoneTestReading("still_unlocked", ports.screen.isUnlocked && !runnerSaysLocked)
        )
        // Apple's model once more in front, when iOS had cut it off behind the page. Not worth
        // calling the owner for.
        if let stoppedBy = record?[.appleBehind]?.readings.word("stopped_by"), stoppedBy != "nothing", await runnerAnswers() {
            try await bringJarvis()
            keep(PhoneTestReading("again_in_front", await askApple().0), in: .appleBehind)
        }
    }

    // MARK: - Ticked by the owner

    private func limitAfterTwo(for duration: Duration, newThreadEvery: Duration? = nil) async throws {
        // Ended already with two threads: iOS counts all of them together, and there is nothing
        // left to find out.
        if record?[.limitTwo]?.ending?.cause == .processor { throw PhoneTestProblem.notNeeded }
        try await limit(threads: 1, share: 1, for: duration, newThreadEvery: newThreadEvery)
    }

    /// Computes until the time is over or iOS ends Jarvis, on the same threads from beginning to
    /// end, or on a new one every so often: iOS seems to count each thread by itself.
    private func limit(threads: Int, share: Double, for duration: Duration, newThreadEvery: Duration? = nil) async throws {
        try await goBehind()
        // The minute before must not count.
        try await calmDown(before: Self.safeProcessorSeconds - 3)
        await ports.fixedLoad.finish()
        keep(
            PhoneTestReading("threads", threads), PhoneTestReading("share", share), PhoneTestReading("charging", ports.screen.isCharging),
            PhoneTestReading("sound", await ports.sound.isPlaying()),
            // When iOS ends Jarvis, the record says how long the step ran: this much of it was the
            // waiting before.
            PhoneTestReading("began_after_s", record?.running?.startedAt.map { ports.clock.date().timeIntervalSince($0) } ?? .nan)
        )
        let turn = Duration.seconds(1)
        let began = now()
        var threadBegan = began
        while now() &- began < duration.wholeMilliseconds {
            let turnBegan = now()
            if let newThreadEvery, turnBegan &- threadBegan >= newThreadEvery.wholeMilliseconds {
                await ports.fixedLoad.finish()
                threadBegan = turnBegan
            }
            _ = try await ports.fixedLoad.work(threads: threads, for: .milliseconds(Int(turn.inSeconds * share * 1_000)))
            // About a second in every twenty: too short a pause to matter for the limit.
            await keepAwake()
            let spent = Duration.milliseconds(Int64(clamping: now() &- turnBegan))
            if spent < turn { try await pause(turn - spent) }
        }
        keep(PhoneTestReading("survived", true), PhoneTestReading("highest_60", pulse.totals.highest60))
        await ports.fixedLoad.finish()
        try await calmDown(before: Self.safeProcessorSeconds - 3)
    }

    private func runnerBusy() async throws {
        try await goBehind()
        let began = now()
        var reads = 0, ended = false, first: RunnerFacts?, last: RunnerFacts?
        while now() &- began < times.runnerBusy.wholeMilliseconds, !ended {
            do {
                last = try await runner.look().facts ?? last
                first = first ?? last
                reads += 1
            } catch PhoneTestProblem.noRunner {
                ended = true
            }
            await Task.yield()
            try Task.checkCancellation()
        }
        let lasted = seconds(since: began)
        // It may only have lost the connection.
        if ended { ended = try await !wait(.seconds(15), every: .seconds(3)) { await self.runner.answers() != nil } }
        // Seconds of a processor per second: 0.8 is where iOS's limit lies.
        let share = lasted > 0 ? Double((last?.processorMs ?? 0) - min(first?.processorMs ?? 0, last?.processorMs ?? 0)) / 1_000 / lasted : .nan
        keep(
            PhoneTestReading("reads", reads), PhoneTestReading("lasted_s", lasted), PhoneTestReading("share", first == nil ? .nan : share),
            PhoneTestReading("ended", ended)
        )
    }

    private func night() async throws {
        if await runner.answers() != nil { _ = try? await show(.home) }
        let began = now()
        let gapsBefore = pulse.totals.gaps
        keep(PhoneTestReading("battery_before", ports.screen.battery ?? .nan), PhoneTestReading("charging", ports.screen.isCharging))
        // Without an answer, and with the answer that iOS lets it see nothing: other things.
        var answers = 0, silences = 0, blind = 0, silentAfter: Double?, goneAfter: Double?
        var lastAskedMs = began, rested: Double?, sawAfterRest: Bool?
        let rest = times.nightRestFrom.wholeMilliseconds..<(times.nightRestFrom + times.nightRest).wholeMilliseconds
        while now() &- began < times.night.wholeMilliseconds {
            try await pause(times.nightEvery)
            let hours = seconds(since: began) / 3_600
            // Nobody uses the runner for some hours in the middle: other projects report that iOS
            // takes the permission away then.
            if !rest.contains(now() &- began) {
                let trouble = await runner.trouble()
                try Task.checkCancellation()
                if now() &- began >= rest.upperBound, rested == nil, silences + blind == 0 {
                    rested = seconds(since: lastAskedMs) / 3_600
                    sawAfterRest = trouble == nil
                }
                lastAskedMs = now()
                switch trouble {
                case nil: answers += 1
                case .noRunner?, .tookTooLong?:
                    silences += 1
                    silentAfter = silentAfter ?? hours
                case let other?:
                    blind += 1
                    if other == .permissionGone { goneAfter = goneAfter ?? hours }
                }
            }
            keep(
                PhoneTestReading("hours", hours), PhoneTestReading("answers", answers),
                PhoneTestReading("silences", silences), PhoneTestReading("silent_after_h", silentAfter ?? .nan),
                PhoneTestReading("blind", blind), PhoneTestReading("gone_after_h", goneAfter ?? .nan),
                PhoneTestReading("rested_h", rested ?? .nan),
                PhoneTestReading("gaps", pulse.totals.gaps - gapsBefore), PhoneTestReading("battery_after", ports.screen.battery ?? .nan)
            )
            if let sawAfterRest { keep(PhoneTestReading("saw_after_rest", sawAfterRest)) }
            // The owner has opened Jarvis: the night is over.
            if isInFront, ports.screen.isUnlocked { break }
        }
    }

    // MARK: - In front and behind

    /// Jarvis comes to the front: the runner brings it there, else the owner has to.
    func bringJarvis() async throws {
        behind = nil
        // On its way: it has just been opened, or iOS has something over it for a moment.
        if scene == .covered { _ = try await wait(.seconds(5)) { self.isInFront } }
        if isInFront { return }
        if (try? await runner.openJarvis()) != nil, try await wait(.seconds(10), until: { self.isInFront }) { return }
        await ports.notices.call(.openJarvis)
        // Nothing can go on without it, so this waits as long as it takes.
        try await ask(.openJarvis, limit: .seconds(24 * 60 * 60)) { self.isInFront }
    }

    /// Another app comes to the front; returns how long that took, in milliseconds.
    @discardableResult
    private func show(_ app: Behind) async throws -> Double {
        let began = now()
        switch app {
        case .settings: _ = try await runner.openSettings()
        case .home: _ = try await runner.goHome()
        case .page: _ = try await runner.openPage(try ports.page())
        }
        behind = app
        lastTouchMs = now()
        guard try await wait(.seconds(10), until: { self.scene == .background }) else { throw PhoneTestProblem.notThere }
        return seconds(since: began) * 1_000
    }

    /// For the steps that need another app in front, whichever it is: the test's own page, where
    /// a touch does nothing. Without a runner the owner goes to the Home Screen, once.
    private func goBehind() async throws {
        if behind == .page, scene == .background { return }
        if await runnerAnswers() {
            _ = try await show(.page)
            return
        }
        behind = nil
        if scene == .background { return }
        // Asked once: an owner who left it out is not asked again at the next step.
        if staysInFront { throw PhoneTestProblem.leftOut }
        do {
            try await ask(.goHome, limit: times.waitForRunner) { self.scene == .background }
        } catch {
            staysInFront = true
            throw error
        }
    }

    func needRunner() async throws {
        if await !runnerAnswers() { throw runner.contact.permissionGone ? PhoneTestProblem.permissionGone : .noRunner }
    }

    /// A runner that iOS has just let go on needs a moment. One that was missing before gets one
    /// question only.
    private func runnerAnswers() async -> Bool {
        let limit: Duration = missedRunner ? .zero : .seconds(10)
        let answers = (try? await wait(limit, every: .seconds(2)) { await self.runner.answers() != nil }) ?? false
        missedRunner = !answers
        return answers
    }

    /// Waits behind the other app and keeps the iPhone awake there.
    private func stay(_ duration: Duration) async throws {
        guard duration > .zero else { return }
        let began = now()
        while now() &- began < duration.wholeMilliseconds {
            let left = duration - .milliseconds(Int64(clamping: now() &- began))
            try await pause(min(left, .seconds(1)))
            await keepAwake()
        }
    }

    /// Waits until `cost` more processor seconds fit into the 60 that iOS looks at.
    private func calmDown(before cost: Double) async throws {
        // A piece that alone is more than may be spent has to wait for an empty minute.
        let room = max(1, Self.safeProcessorSeconds - cost)
        while pulse.processor60 > room { try await stay(.seconds(1)) }
    }

    enum Awake {
        case touched(PhoneTestRunner.Look)
        /// The page was not in front, or the runner did not answer.
        case missed
    }

    /// Every 20 seconds a touch on the empty page: the shortest time after which an iPhone locks
    /// itself is 30. `nil`: it was not time yet, or there is nothing to touch.
    ///
    /// When the owner looks into Jarvis meanwhile, they have a quarter of a minute (to stop the
    /// test, say); then the other app comes to the front again.
    @discardableResult
    private func keepAwake() async -> Awake? {
        guard let behind else { return nil }
        if isInFront {
            let since = inFrontSinceMs ?? now()
            inFrontSinceMs = since
            if now() &- since >= 15_000 {
                inFrontSinceMs = nil
                disturbances += 1
                keep(PhoneTestReading("disturbed", disturbances))
                _ = try? await show(behind)
            }
            return nil
        }
        inFrontSinceMs = nil
        guard now() &- lastTouchMs >= 20_000 else { return nil }
        lastTouchMs = now()
        switch behind {
        case .page:
            guard let (look, touch) = try? await runner.touchPage(), case .done = touch else { return .missed }
            return .touched(look)
        case .home:
            _ = try? await runner.goHome()
            return nil
        case .settings:
            return nil
        }
    }
}
