import Foundation

// What each step of the phone test does and writes down. The names of the readings are what the
// reader of the report works with (Shell/scripts/phone-test-report.py).

extension PhoneTest {
    /// The runner's word for everything the steps do with another app.
    private var runner: PhoneTestRunner { ports.runner }
    private func now() -> UInt64 { ports.clock.nowMs() }
    private func seconds(since ms: UInt64) -> Double { Double(now() &- min(ms, now())) / 1_000 }

    /// Processor seconds in any 60 that are safe behind another app, whichever way iOS counts
    /// (it ends an app at 48; docs/research/iphone/cpu-speed.md).
    static let safeProcessorSeconds = 30.0

    func body(of id: PhoneTestStepID) async throws {
        switch id {
        case .phone: keep(await ports.facts.installation())
        case .memory: memory()
        case .chip: keep(ports.facts.chip())
        case .speedFront: try await speed(behind: false)
        case .appleFront: try await appleInFront()
        case .runnerStart: try await runnerStart()
        case .sound: try await sound()
        case .runnerLink: try await runnerLink()
        case .taps: try await taps()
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
        case .limitOne: try await limitOne()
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
        keep(
            PhoneTestReading("used_mb", PhoneTestMemory.megabytes(current.used)),
            ports.facts.hasMemoryEntitlement().map { PhoneTestReading("entitlement", $0) } ?? PhoneTestReading("entitlement", "unknown")
        )
    }

    /// The names of the speed's readings, per number of threads.
    private static let speeds: [(threads: Int, rate: PhoneTestWord, prompt: PhoneTestWord, reply: PhoneTestWord, busy: PhoneTestWord)] = [
        (1, "rate_1", "prompt_1", "reply_1", "busy_1"),
        (2, "rate_2", "prompt_2", "reply_2", "busy_2"),
        (4, "rate_4", "prompt_4", "reply_4", "busy_4"),
    ]

    private func speed(behind: Bool) async throws {
        if behind { try await goBehind() } else { try await bringJarvis() }
        keep(PhoneTestReading("works_with", ports.load.kind))
        for speed in Self.speeds {
            let cost = Double(speed.threads) * times.speedPiece.inSeconds
            if behind { try await calmDown(before: cost) }
            try await ports.load.prepare(threads: speed.threads)
            let before = ports.meters.processorSeconds()
            let done = try await ports.load.work(threads: speed.threads, for: times.speedPiece)
            let used = ports.meters.processorSeconds() - before
            var readings = [
                PhoneTestReading(speed.rate, done.rate),
                // Processor seconds per second of work: less than the number of threads means that
                // iOS did not let them all run.
                PhoneTestReading(speed.busy, done.seconds > 0 ? used / done.seconds : .nan),
            ]
            if let rate = done.promptRate { readings.append(PhoneTestReading(speed.prompt, rate)) }
            if let rate = done.replyRate { readings.append(PhoneTestReading(speed.reply, rate)) }
            keep(readings)
            try await pause(.milliseconds(500))
        }
    }

    private func appleInFront() async throws {
        let (state, context) = try await ports.appleModel.state()
        keep(PhoneTestReading("state", state))
        if let context { keep(PhoneTestReading("context", context)) }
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

    /// The owner starts the runner by its icon. When that works, this process does not live to see
    /// it: the runner opens Jarvis afresh, and `launched(byRunner:)` finishes the step.
    private func runnerStart() async throws {
        let answered = await runner.answers() != nil
        keep(PhoneTestReading("ran_before", answered))
        try await bringJarvis()
        var wasAway = false
        try await ask(.startRunner(isRunning: answered), limit: times.waitForRunner) {
            if !ports.screen.isInFront { wasAway = true }
            return wasAway && ports.screen.isInFront
        }
        // The owner is back, and Jarvis was not opened afresh. The runner's screen may have been
        // in front only just now, so it gets a moment more.
        try await pause(.seconds(8))
        runnerStarted(nil)
    }

    /// Writes down how the start went. Also called at the next start of Jarvis, for the step that
    /// was running when the last one ended.
    func runnerStarted(_ start: RunnerStart?) {
        let id = PhoneTestStepID.runnerStart
        let waited = record?[id]?.startedAt.map { ports.clock.date().timeIntervalSince($0) } ?? 0
        var readings = [PhoneTestReading("opened_by", start == nil ? "owner" : "runner"), PhoneTestReading("waited_s", waited)]
        if let start {
            if start.processMs > 0 { readings.append(PhoneTestReading("runner_ready_s", Double(start.readyMs - start.processMs) / 1_000)) }
            readings.append(PhoneTestReading("jarvis_open_s", Double(now() &- min(now(), start.openedMs)) / 1_000))
        }
        // All of it in one save: a start that was written down half would look like another one.
        change { record in
            record.change(id) { step in
                for reading in readings { step.readings.keep(reading) }
                step.state = .done
                step.seconds = PhoneTestValue.rounded(waited)
            }
        }
        save()
    }

    private func sound() async throws {
        try await bringJarvis()
        let answer = try await ports.sound.start()
        keep(PhoneTestReading("plays", answer.isPlaying), PhoneTestReading("code", answer.code))
    }

    private func runnerLink() async throws {
        try await bringJarvis()
        keep(PhoneTestReading("connect_ms", try await runner.connect()))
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
        let look = try await runner.look()
        keep(
            PhoneTestReading("question_up", look.place == .question),
            PhoneTestReading("lock", word(try await runner.lockState()))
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
                pad.show(.mark(x: x, y: y))
                try await pause(.milliseconds(300))
                let sent = now()
                guard case .done = try await runner.touchJarvis(x: x, y: y) else { continue }
                guard try await wait(.seconds(3), until: { !self.pad.touches.isEmpty }), let touch = pad.touches.first else { continue }
                landed += 1
                off.append(((touch.x - x) * (touch.x - x) + (touch.y - y) * (touch.y - y)).squareRoot())
                took.append(Double(touch.atMs &- min(touch.atMs, sent)))
            }
        }
        keep(
            PhoneTestReading("sent", 9), PhoneTestReading("landed", landed),
            PhoneTestReading("off_max", off.max() ?? .nan), PhoneTestReading("off", median(off) ?? .nan),
            PhoneTestReading("took_ms", median(took) ?? .nan), PhoneTestReading("took_max_ms", took.max() ?? .nan)
        )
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
        for _ in 0..<3 {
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
        let last = try await read(5) { $0.place == .settings }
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
        _ = try await read(5) { $0.place == .home }
        guard hasActivity else { return }
        var seen: [Double] = []
        let updates = 6
        for number in 1...updates {
            let sent = now()
            await ports.activity.update(number: number)
            if try await wait(.seconds(4), every: .milliseconds(300), until: { try await self.runner.look().activityNumber == number }) {
                seen.append(seconds(since: sent) * 1_000)
            }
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
        // that brought to the front.
        var named: PhoneTestRunner.NamedBy?
        let there = try await wait(.seconds(20), every: .milliseconds(500)) {
            let look = try await self.runner.look()
            if look.place == .page || look.place == .other, named == nil { named = look.namedBy }
            return look.place == .page
        }
        keep(PhoneTestReading("named_by", (named ?? .unknown).word), PhoneTestReading("page_seen", there))
        guard there else { throw PhoneTestProblem.notThere }
        _ = try await read(5) { $0.place == .page }
    }

    /// Reads the screen `times` times and writes down how long it took and how big it is.
    private func read(_ times: Int, where holds: (PhoneTestRunner.Look) -> Bool) async throws -> PhoneTestRunner.Look {
        var took: [Double] = []
        var last: PhoneTestRunner.Look?
        for _ in 0..<times {
            let look = try await runner.look()
            // The first look after opening an app may still show the one before.
            if holds(look) {
                took.append(look.milliseconds)
                last = look
            }
            try await pause(.milliseconds(500))
        }
        guard let last else { throw PhoneTestProblem.notThere }
        keep(
            PhoneTestReading("read_ms", took), PhoneTestReading("elements", last.elements), PhoneTestReading("depth", last.depth),
            PhoneTestReading("characters", last.characters), PhoneTestReading("cut", last.isCut)
        )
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
        _ = try await show(.settings)
        var there: [Double] = [], back: [Double] = []
        for _ in 0..<3 {
            var began = now()
            _ = try await runner.openJarvis()
            guard try await wait(.seconds(10), until: { self.ports.screen.isInFront }) else { throw PhoneTestProblem.tookTooLong }
            there.append(seconds(since: began) * 1_000)
            try await pause(.milliseconds(500))
            began = now()
            _ = try await show(.settings)
            back.append(seconds(since: began) * 1_000)
            try await pause(.milliseconds(500))
        }
        keep(PhoneTestReading("to_jarvis_ms", there), PhoneTestReading("back_ms", back))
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
        let (state, _) = try await ports.appleModel.state()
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

    private func soundAgain() async throws {
        guard ports.sound.isPlaying else { throw PhoneTestProblem.notThere }
        try await goBehind()
        await ports.sound.stop()
        try await pause(.seconds(1))
        var answer = try await ports.sound.start()
        keep(PhoneTestReading("after_1s", answer.isPlaying), PhoneTestReading("code_1s", answer.code))
        if !answer.isPlaying {
            try await pause(.seconds(4))
            answer = try await ports.sound.start()
            keep(PhoneTestReading("after_5s", answer.isPlaying), PhoneTestReading("code_5s", answer.code))
        }
        if !answer.isPlaying {
            // From the front it always works, and the test needs it for what follows.
            try await bringJarvis()
            _ = try await ports.sound.start()
        }
    }

    /// Two threads, a quarter of the time: 30 processor seconds in every 60.
    private func work() async throws {
        try await goBehind()
        let load = ports.load
        let threads = 2
        let turn = times.workTurn
        let piece = Duration.milliseconds(Int(turn.inSeconds * Self.safeProcessorSeconds / 60 / Double(threads) * 1_000))
        try await load.prepare(threads: threads)
        keep(PhoneTestReading("works_with", load.kind), PhoneTestReading("battery_before", ports.screen.battery ?? .nan),
             PhoneTestReading("charging", ports.screen.isCharging))
        let began = now()
        let part = max(1, times.work.wholeMilliseconds / 10)
        var speeds: [Double] = [], heats: [Double] = [], reads: [Double] = []
        var units = 0.0, busy = 0.0, serious: Double?, missedTouches = 0
        var cost = piece.inSeconds * Double(threads)
        while now() &- began < times.work.wholeMilliseconds {
            let turnBegan = now()
            try await calmDown(before: cost)
            let before = ports.meters.processorSeconds()
            let done = try await load.work(threads: threads, for: piece)
            cost = ports.meters.processorSeconds() - before
            units += done.units
            busy += done.seconds
            let heat = ports.meters.heat()
            if heat >= .serious, serious == nil { serious = seconds(since: began) }
            if now() &- began >= part * UInt64(speeds.count + 1) {
                speeds.append(busy > 0 ? units / busy : 0)
                heats.append(Double(heat.rawValue))
                (units, busy) = (0, 0)
                keep(PhoneTestReading("speed", speeds), PhoneTestReading("heat", heats))
            }
            switch await keepAwake() {
            case .touched(let look)?: reads.append(look.milliseconds)
            case .missed?: missedTouches += 1
            case nil: break
            }
            let spent = Duration.milliseconds(Int64(clamping: now() &- turnBegan))
            if spent < turn { try await stay(turn - spent) }
        }
        if busy > 0, speeds.count < 10 {
            speeds.append(units / busy)
            heats.append(Double(ports.meters.heat().rawValue))
            keep(PhoneTestReading("speed", speeds), PhoneTestReading("heat", heats))
        }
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

    private func limitOne() async throws {
        // Ended already with two threads: iOS counts all of them together, and there is nothing
        // left to find out.
        if record?[.limitTwo]?.ending?.cause == .processor { throw PhoneTestProblem.notNeeded }
        try await limit(threads: 1, share: 1, for: times.limitOne)
    }

    /// Computes until the time is over or iOS ends Jarvis.
    private func limit(threads: Int, share: Double, for duration: Duration) async throws {
        try await goBehind()
        // The minute before must not count.
        try await calmDown(before: Self.safeProcessorSeconds - 3)
        keep(
            PhoneTestReading("threads", threads), PhoneTestReading("share", share), PhoneTestReading("charging", ports.screen.isCharging),
            PhoneTestReading("sound", ports.sound.isPlaying)
        )
        let turn = Duration.seconds(1)
        let began = now()
        while now() &- began < duration.wholeMilliseconds {
            let turnBegan = now()
            // The touch that keeps the iPhone awake must not make a pause.
            async let touched: Awake? = keepAwake()
            _ = try await ports.fixedLoad.work(threads: threads, for: .milliseconds(Int(turn.inSeconds * share * 1_000)))
            _ = await touched
            let spent = Duration.milliseconds(Int64(clamping: now() &- turnBegan))
            if spent < turn { try await pause(turn - spent) }
        }
        keep(PhoneTestReading("survived", true), PhoneTestReading("highest_60", pulse.totals.highest60))
        try await calmDown(before: Self.safeProcessorSeconds - 3)
    }

    private func runnerBusy() async throws {
        try await goBehind()
        let began = now()
        var reads = 0, ended = false
        while now() &- began < times.runnerBusy.wholeMilliseconds, !ended {
            do {
                _ = try await runner.look()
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
        keep(PhoneTestReading("reads", reads), PhoneTestReading("lasted_s", lasted), PhoneTestReading("ended", ended))
    }

    private func night() async throws {
        // Nobody wants a notification at three in the morning; the pulse says when Jarvis ended.
        staysSilent = true
        if await runner.answers() != nil { _ = try? await show(.home) }
        let began = now()
        let gapsBefore = pulse.totals.gaps
        keep(PhoneTestReading("battery_before", ports.screen.battery ?? .nan), PhoneTestReading("charging", ports.screen.isCharging))
        var answers = 0, silences = 0, silentAfter: Double?
        while now() &- began < times.night.wholeMilliseconds {
            try await pause(times.nightEvery)
            if (try? await runner.lockState()) != nil {
                answers += 1
            } else {
                silences += 1
                if silentAfter == nil { silentAfter = seconds(since: began) / 3_600 }
            }
            keep(
                PhoneTestReading("hours", seconds(since: began) / 3_600), PhoneTestReading("answers", answers),
                PhoneTestReading("silences", silences), PhoneTestReading("silent_after_h", silentAfter ?? .nan),
                PhoneTestReading("gaps", pulse.totals.gaps - gapsBefore), PhoneTestReading("battery_after", ports.screen.battery ?? .nan)
            )
            // The owner has opened Jarvis: the night is over.
            if ports.screen.isInFront, ports.screen.isUnlocked { break }
        }
    }

    // MARK: - In front and behind

    /// Jarvis comes to the front: the runner brings it there, else the owner has to.
    func bringJarvis() async throws {
        behind = nil
        if ports.screen.isInFront { return }
        if (try? await runner.openJarvis()) != nil, try await wait(.seconds(10), until: { self.ports.screen.isInFront }) { return }
        await ports.notices.call(.openJarvis)
        // Nothing can go on without it, so this waits as long as it takes.
        try await ask(.openJarvis, limit: .seconds(24 * 60 * 60)) { self.ports.screen.isInFront }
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
        guard try await wait(.seconds(10), until: { !self.ports.screen.isInFront }) else { throw PhoneTestProblem.notThere }
        return seconds(since: began) * 1_000
    }

    /// For the steps that need another app in front, whichever it is: the test's own page, where
    /// a touch does nothing. Without a runner the owner goes to the Home Screen, once.
    private func goBehind() async throws {
        if behind == .page, !ports.screen.isInFront { return }
        if await runnerAnswers() {
            _ = try await show(.page)
            return
        }
        behind = nil
        if !ports.screen.isInFront { return }
        try await ask(.goHome, limit: times.waitForRunner) { !self.ports.screen.isInFront }
    }

    func needRunner() async throws {
        if await !runnerAnswers() { throw PhoneTestProblem.noRunner }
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
        if ports.screen.isInFront {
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
