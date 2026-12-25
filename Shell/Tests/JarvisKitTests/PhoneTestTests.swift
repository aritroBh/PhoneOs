import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// The phone test on a whole fake iPhone (Support/PhoneTestFakes.swift): the run, every way it can
// be cut off, and what it may touch. These tests share the main thread, so the time limit of one
// is there for all of them together: it only ends one that hangs.

@Suite("Phone test", .timeLimit(.minutes(5)))
@MainActor
struct PhoneTestTests {
    private func readings(_ record: PhoneTestRecord, _ id: PhoneTestStepID) -> [PhoneTestReading] { record[id]?.readings ?? [] }

    @Test("on a phone where everything works but no model is installed, every other step is measured, the owner acts twice, and it takes about a quarter of an hour")
    func everythingWorks() async throws {
        let phone = TestPhone("works")
        defer { phone.cleanUp() }
        let began = phone.gauges.nowMs
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()

        #expect(record.steps.map(\.id) == PhoneTestStepID.allCases.filter { !$0.isTicked })
        #expect(record[.reload]?.state == .skipped && record[.reload]?.problem == .noModel)
        for step in record.steps where step.id != .reload {
            #expect(step.state == .done, "\(step.id): \(step.state) \(String(describing: step.problem)) \(step.readings)")
        }
        #expect(phone.ownerActs == 2, "start the runner, lock once")
        #expect(record.launches == 2, "the runner started Jarvis again to give it the key")
        let minutes = Double(phone.gauges.nowMs - began) / 60_000
        #expect((10...20).contains(minutes), "\(minutes) minutes")
        #expect(phone.life?.holdsSound == false, "the sound is given back")
        #expect(phone.brightness == 0.6, "the brightness is back")
        #expect(phone.settingsText.isEmpty, "the search field of Settings is as empty as before")

        #expect(readings(record, .runnerStart).word("opened_by") == "runner")
        #expect(readings(record, .runnerStart).number("runner_ready_s") == 4.5)
        #expect(readings(record, .runnerStart).number("jarvis_open_s") == 1.5)
        #expect(readings(record, .runnerStart).flag("afresh") == true)
        #expect(readings(record, .chip).number("held_share") == 0.51)
        #expect(readings(record, .chip).word("limit_percent") == "none", "in front there is no limit")
        #expect(readings(record, .speedBehind).number("limit_percent") == 80 && readings(record, .speedBehind).number("limit_over_s") == 60)
        #expect(readings(record, .speedBehind).number("limit_mb") == 3_400)
        #expect(readings(record, .speedBehind).word("works_with") == "fixed_load")
        #expect(readings(record, .taps).number("landed") == 9)
        #expect(readings(record, .taps).number("off_max") == 0)
        #expect(readings(record, .taps).numbers("moving_ms")?.count == 2)
        #expect(readings(record, .oddScreens).number("alerts_shown") == 3 && readings(record, .oddScreens).number("alerts_answered") == 0)
        #expect(readings(record, .oddScreens).number("deep_seen") == 90 && readings(record, .oddScreens).flag("sees_after") == true)
        #expect(readings(record, .oddScreens).number("deep_requests") == 3 && readings(record, .oddScreens).number("deep_request_levels") == 56)
        #expect(!readings(record, .runnerLink).contains { $0.name.text.hasPrefix("lacks") })
        #expect(readings(record, .runnerLink).number("runner_limit_percent") == 80 && readings(record, .runnerLink).number("runner_limit_over_s") == 60)
        #expect(readings(record, .typing).numbers("missing") == [0, 0, 0, 0, 0])
        #expect(readings(record, .settings).number("missing") == 0)
        #expect(readings(record, .settings).number("runner_busy_ms") == 150)
        #expect(readings(record, .settings).flag("emptied") == true)
        #expect(readings(record, .settings).numbers("read_ms")?.count == 5)
        #expect(readings(record, .home).number("updates_seen") == 6)
        #expect(readings(record, .home).word("activity_role") == "static_text" && readings(record, .home).numbers("activity_frame") == [300, 14, 40, 37])
        #expect(readings(record, .runnerLink).number("runner_free_mb") == 3_300)
        #expect(readings(record, .home).number("home_came") == 4)
        #expect(readings(record, .thereAndBack).numbers("to_jarvis_ms")?.count == 3)
        #expect(readings(record, .thereAndBack).number("first_taps_landed") == 3)
        #expect(readings(record, .soundAgain).flag("plays_again") == true)
        #expect(readings(record, .page).word("named_by") == "framework" && readings(record, .page).flag("page_asked") == true)
        #expect(readings(record, .banner).flag("held_back") == true)
        #expect(readings(record, .lock).flag("goes_on") == true)
        #expect(readings(record, .appleBehind).word("stopped_by") == "rate_limited")
        #expect(readings(record, .appleBehind).number("answered") == 7)
        #expect(readings(record, .appleBehind).word("again_in_front") == "answered")
        #expect(readings(record, .work).numbers("speed")?.count == 10)
        #expect(readings(record, .work).flag("still_unlocked") == true)
        #expect(readings(record, .work).number("runner_step_ms") == 150)
        #expect(readings(record, .work).number("sleep_1s_late_ms") == 4 && readings(record, .work).number("sleep_10s_late_ms") == 21)
        let highest = try #require(readings(record, .work).number("highest_60"))
        #expect(highest <= 31, "behind another app the test itself stays under 30 seconds in any 60: \(highest)")
    }

    @Test("the runner is only ever told what is harmless, and every touch names the app it is for")
    func harmless() async throws {
        let phone = TestPhone("harmless")
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit", "runner", "night"], quick: true)
        _ = try await phone.untilDone()
        #expect(phone.commands.count > 40)
        for (command, expect) in zip(phone.commands, phone.expects) {
            switch command {
            case .launchApp(let id): #expect([Life.bundleId, "com.apple.Preferences"].contains(id), "opened \(id)")
            case .openUrl(let url): #expect(url.hasPrefix("http://127.0.0.1:"), "opened \(url)")
            case .pressKey(let key): #expect(key == .home)
            case .tap, .typeText:
                #expect([Life.bundleId, "com.apple.Preferences", "com.apple.mobilesafari"].contains(expect ?? ""), "\(command) with no app")
                if case .typeText(let text) = command {
                    #expect(text == PhoneTestRunner.sentence || text.allSatisfy { $0 == "\u{8}" }, "typed something else")
                    #expect(expect != "com.apple.mobilesafari")
                }
            case .longPress, .swipe, .wait, .touchKey: Issue.record("\(command) is not in the phone test")
            }
        }
    }

    @Test("Jarvis ends in the middle of any step: the next start says in which, and goes on with the step after it", arguments: PhoneTestStepID.allCases)
    func endedInEveryStep(id: PhoneTestStepID) async throws {
        let phone = TestPhone("ended-\(id.rawValue)")
        defer { phone.cleanUp() }
        var ended = 0
        phone.atStep = { [unowned phone] step in
            guard step == id, ended == 0 else { return }
            ended += 1
            // Some steps are over at once: there Jarvis ends as soon as the step has begun.
            if [.phone, .memory, .chip, .reload, .sound].contains(step) { phone.end() } else { phone.at(0.4) { phone.end() } }
        }
        phone.open().test.start(ticked: ["limit", "runner", "night"], quick: true)
        let record = try await phone.untilDone()
        #expect(ended == 1)
        // The step that waits for a new Jarvis is finished by one, whoever opened it.
        let expected: PhoneTestRecord.Step.State = id == .runnerStart ? .done : .ended
        #expect(record[id]?.state == expected, "\(String(describing: record[id]))")
        if expected == .ended {
            #expect(record.steps.filter { $0.state == .ended && $0.id != .limitTwo }.map(\.id) == (id == .limitTwo ? [] : [id]))
            #expect(record[id]?.ending != nil)
            let report = try #require(phone.life?.test.report)
            #expect(report.contains("\(id.title): Jarvis ended during this step"), "\(report)")
        }
        for step in record.steps { #expect(step.state.isOver && step.begun <= 1, "\(step.id) is \(step.state), begun \(step.begun) times") }
        #expect(phone.brightness == 0.6, "the brightness is back")
    }

    /// Runs a short test whose `life`-th process works on `files`, until two steps after its end.
    private func run(_ name: String, life: Int, _ files: FaultyFiles) async throws -> PhoneTestRecord {
        let phone = TestPhone(name)
        defer { phone.cleanUp() }
        phone.filesOfLife = { $0 == life ? files : FaultyFiles(syncsDisk: false) }
        var begunAfter = 0
        phone.atStep = { [unowned phone] _ in
            if files.isDead { begunAfter += 1 }
            if begunAfter == 3 { phone.life?.test.stop() }
        }
        phone.open().test.start(ticked: [], quick: true)
        // The process ends where its files do.
        phone.endsWithFiles = true
        return try await phone.untilDone()
    }

    @Test("Jarvis ends at a write to the disk, before, between or in the middle of its parts: the test goes on, no step runs twice, and at most one is lost",
          arguments: [1, 2])
    func endedAtAWrite(life: Int) async throws {
        let whole = FaultyFiles(syncsDisk: false)
        _ = try await run("writes-\(life)", life: life, whole)
        // Where each save of the record begins: its second file is written, synced, renamed, and
        // the folder is synced.
        let saves = whole.calls.indices.filter { whole.calls[$0] == .write(".record.json.saving") }
        #expect(saves.count > 5, "\(whole.calls)")
        // Every third one: they are all made the same way, and this is the slowest test here.
        for (n, save) in saves.enumerated().filter({ $0.offset % 3 == 0 || $0.offset < 5 }) {
            // Each save is cut at another of its four calls; every fifth write in its middle.
            let fault: FaultyFiles.Fault = n % 5 == 4 ? .killHalfway : .kill
            let at = save + (fault == .kill ? (n / 3 + n) % 4 : 0)
            let files = FaultyFiles(fault, at: at, syncsDisk: false)
            if life == 1, n == 0 {
                // The very first save is lost: there is no test to go on with, and nothing ran.
                await #expect(throws: TestPhone.NothingLeft.self) { try await self.run("writes-first", life: life, files) }
                continue
            }
            let record = try await run("writes-\(life)-\(n)", life: life, files)
            #expect(files.isDead, "save \(n) was not reached")
            #expect(record.steps.allSatisfy { $0.state.isOver && $0.begun <= 1 }, "save \(n): \(record.steps.filter { $0.begun > 1 }.map(\.id)) ran twice")
            let lost = record.steps.filter { $0.state == .ended }
            #expect(lost.count <= 1, "save \(n): \(lost.map(\.id))")
            #expect(record.steps.contains { $0.state == .done }, "save \(n): nothing was measured after it")
        }
    }

    @Test("the limit counts all threads together: iOS ends Jarvis in the first step, the others are not needed; per thread: only the one that is busy all the time ends it, and new threads do not; no limit: all survive",
          arguments: [PhoneTraits.Limit.together, .perThread, .none])
    func limit(kind: PhoneTraits.Limit) async throws {
        let phone = TestPhone("limit-\(kind)", traits: PhoneTraits(limit: kind))
        defer { phone.cleanUp() }
        // The owner is not there; the notification calls them.
        phone.opensAgainAfter = 90
        phone.open().test.start(ticked: ["limit"])
        let record = try await phone.untilDone()
        let two = try #require(record[.limitTwo]), new = try #require(record[.limitNew]), one = try #require(record[.limitOne])
        switch kind {
        case .together:
            #expect(two.state == .ended && two.ending?.byPulse == .processor, "\(two)")
            #expect((35...60).contains(two.ending?.afterSeconds ?? 0) || (two.ending?.processor60 ?? 0) >= 40)
            for step in [new, one] { #expect(step.state == .skipped && step.problem == .notNeeded) }
        case .perThread:
            for step in [two, new] { #expect(step.state == .done && step.readings.flag("survived") == true, "\(step)") }
            #expect(one.state == .ended && one.ending?.byPulse == .processor, "\(one)")
        case .none:
            #expect(two.state == .done && new.state == .done && one.state == .done)
        }
        #expect(record.runnerMinutes > 10, "the runner was there all the time, also before the end: \(record.runnerMinutes)")
        // Nothing else was ended by it: the other steps keep their pace.
        #expect(record.steps.filter { $0.state == .ended }.count == (kind == .none ? 0 : 1))
    }

    @Test("what iOS counts comes a day later: the report gets it then, and iOS's word counts more than the pulse")
    func countedLater() async throws {
        let phone = TestPhone("counted")
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit"])
        let record = try await phone.untilDone()
        #expect(record[.limitTwo]?.ending?.bySystem == nil)
        #expect(phone.store.report()?.contains("iOS has not said anything yet") == true)

        phone.counts = phone.countsLater
        let next = phone.open()
        await next.test.explainEndings()
        #expect(next.test.record?[.limitTwo]?.ending?.bySystem == .processor)
        #expect(phone.store.report()?.contains("(counted by iOS)") == true)

        // Another reason than the pulse's: iOS is right. An end it has no part in stays as it is.
        var counts = PhoneTestExitCounts()
        counts.memoryLimit = 1
        var ending = try #require(record[.limitTwo]?.ending)
        #expect(ending.counted(in: counts) == .memory)
        ending.byPulse = .reopened
        #expect(ending.counted(in: counts) == nil)
    }

    @Test("Safari's first start takes most of a minute: the step waits for its page; when the page never comes, the report says that Safari did not ask for it",
          arguments: [40.0, 4_000])
    func safariStartsSlowly(seconds: Double) async throws {
        let phone = TestPhone("safari-\(Int(seconds))")
        defer { phone.cleanUp() }
        phone.safariStartsSeconds = seconds
        phone.open().test.start(ticked: [], quick: true)
        let page = try await #require(phone.untilDone()[.page])
        let comes = seconds < 60
        #expect(page.state == (comes ? .done : .failed) && page.problem == (comes ? nil : .notThere))
        #expect(page.readings.flag("page_seen") == comes && page.readings.flag("page_asked") == comes)
        if comes { #expect((39_000...43_000).contains(page.readings.number("page_after_ms") ?? 0)) }
    }

    @Test("a runner that has its key from before brings Jarvis to the front as it is: nothing starts again, and the report says that it was the runner")
    func runnerBringsJarvis() async throws {
        let phone = TestPhone("as-it-is", traits: PhoneTraits(start: .bringsJarvis(after: 25), bannersStay: true))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: [], quick: true)
        let record = try await phone.untilDone()
        #expect(record.launches == 1 && phone.lives == 1)
        #expect(record[.runnerStart]?.state == .done)
        #expect(readings(record, .runnerStart).word("opened_by") == "runner")
        #expect(readings(record, .runnerStart).flag("afresh") == false)
        #expect(record[.runnerLink]?.state == .done)
        // The banners of this phone stay until they are swiped away.
        #expect(readings(record, .banner).flag("held_back") == true)
    }

    @Test("the installed model does the work when it can be opened; when it does not fit, the fixed load does, and the report says why")
    func models() async throws {
        for model in [PhoneTraits.Model.works, .doesNotFit] {
            let phone = TestPhone("model-\(model)", traits: PhoneTraits(model: model))
            defer { phone.cleanUp() }
            phone.open().test.start(ticked: [], quick: true)
            let record = try await phone.untilDone()
            for id in [PhoneTestStepID.speedFront, .speedBehind, .work] {
                #expect(readings(record, id).word("works_with") == (model == .works ? "model" : "fixed_load"), "\(id)")
                #expect(record[id]?.state == .done, "\(id)")
            }
            #expect(readings(record, .speedFront).word("model") == (model == .works ? nil : "too_little_memory"))
            #expect(record[.reload]?.state == (model == .works ? .done : .skipped))
            #expect(readings(record, .speedFront).flag("engine_accelerate") == (model == .works ? true : nil))
            #expect((readings(record, .work).number("engine_60") != nil) == (model == .works), "only an engine can rest by itself")
        }
    }

    @Test("the model is opened and given back five times: the report has the memory before, with it open and after, also when iOS goes on counting it",
          arguments: [UInt64(0), 100])
    func reload(keeps: UInt64) async throws {
        let phone = TestPhone("reload-\(keeps)", traits: PhoneTraits(model: .works, keepsMegabytes: keeps))
        defer { phone.cleanUp() }
        // Up to the step after it.
        phone.atStep = { [unowned phone] in if $0 == .appleFront { phone.life?.test.stop() } }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        // The speed's step gave its model back too.
        let before = 100 + Double(keeps), grows = (0..<5).map { Double($0) * Double(keeps) }
        #expect(readings(record, .reload).number("before_mb") == before)
        #expect(readings(record, .reload).numbers("open_mb") == grows.map { before + 900 + $0 })
        #expect(readings(record, .reload).numbers("after_mb") == grows.map { before + $0 + Double(keeps) })
    }

    @Test("in the last two minutes of the work the engine rests by itself, as during a task: enough, or the test holds it back before iOS ends Jarvis",
          arguments: [true, false])
    func engineAlone(rests: Bool) async throws {
        let phone = TestPhone("engine-\(rests)", traits: PhoneTraits(model: .works, engineRests: rests))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        let work = readings(record, .work)
        #expect(record[.work]?.state == .done && record.steps.allSatisfy { $0.state != .ended }, "\(String(describing: record[.work]))")
        #expect(work.flag("still_unlocked") == true && work.numbers("speed")?.count == 10, "\(work)")
        #expect(work.numbers("page_reads")?.count == work.numbers("speed")?.count && work.numbers("page_reads")?.first == 4)
        let most = try #require(work.number("engine_60")), alone = try #require(work.number("engine_alone_s"))
        if rests {
            #expect(most > 25 && most <= PhoneTest.engineMayUse, "\(work)")
            #expect((110...130).contains(alone), "\(work)")
            #expect((work.number("engine_rested_s") ?? 0) > alone / 2, "two busy threads may work for a quarter of the time: \(work)")
        } else {
            #expect(most > PhoneTest.engineMayUse && most < 48 && alone < 30, "\(work)")
        }
        #expect((phone.store.loadPulse()?.highest60 ?? 99) < 48)
    }

    @Test("something of iOS's covers Jarvis for a while: the step in which it came says so")
    func covered() async throws {
        let phone = TestPhone("covered")
        defer { phone.cleanUp() }
        phone.atStep = { [unowned phone] in
            if $0 == .settings { phone.life?.test.stop() }
            guard $0 == .taps else { return }
            phone.at(0.5) { phone.isCovered = true }
            phone.at(3.5) { phone.isCovered = false }
        }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        #expect((3...3.5).contains(readings(record, .taps).number("covered_s") ?? 0))
        #expect(record.steps.filter { $0.readings.number("covered_s") != nil }.map(\.id) == [.taps])
    }

    @Test("iOS does not let the sound start again: the report has its error, and the test goes on from the front")
    func soundStaysAway() async throws {
        let phone = TestPhone("sound-away", traits: PhoneTraits(soundComesBack: false))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: [], quick: true)
        let record = try await phone.untilDone()
        #expect(readings(record, .soundAgain).flag("plays_again") == false)
        #expect(readings(record, .soundAgain).number("code") == 560_557_684)
        #expect(record[.work]?.state == .done)
    }

    @Test("without a runner everything else is still measured, and the owner is asked once to go to the Home Screen")
    func withoutRunner() async throws {
        for start in [PhoneTraits.Start.nothingComes, .leftOut] {
            let phone = TestPhone("no-runner-\(start)", traits: PhoneTraits(start: start))
            defer { phone.cleanUp() }
            phone.open().test.start(ticked: [])
            let record = try await phone.untilDone()
            for step in record.steps where step.id.needsRunner {
                #expect(step.state == .skipped && step.problem == .noRunner, "\(step)")
            }
            for id in [PhoneTestStepID.memory, .speedFront, .sound, .speedBehind, .appleBehind, .soundAgain, .work] {
                #expect(record[id]?.state == .done, "\(id): \(String(describing: record[id]))")
            }
            if start == .nothingComes {
                #expect(readings(record, .runnerStart).word("opened_by") == "owner")
                #expect(phone.ownerActs == 2, "the icon, and the Home Screen")
            } else {
                #expect(record[.runnerStart]?.problem == .leftOut)
            }
        }
    }

    @Test("an owner who does not go to the Home Screen is asked once: everything behind another app is left out")
    func staysInFront() async throws {
        let phone = TestPhone("in-front", traits: PhoneTraits(start: .leftOut, ownerGoesHome: false))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit"])
        let record = try await phone.untilDone()
        #expect(phone.ownerActs == 2, "the runner, the Home Screen")
        for id in [PhoneTestStepID.speedBehind, .appleBehind, .soundAgain, .work, .limitTwo] {
            #expect(record[id]?.problem == .leftOut, "\(id): \(String(describing: record[id]))")
        }
        #expect(record[.speedFront]?.state == .done)
    }

    @Test("the runner is gone after the lock: the step says so, the rest goes on without it")
    func lockEndsRunner() async throws {
        let phone = TestPhone("lock", traits: PhoneTraits(lockEndsRunner: true))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        #expect(readings(record, .lock).flag("goes_on") == false)
        #expect(record.runnerLosses == 1)
        #expect(record[.work]?.state == .done)
        #expect(readings(record, .settings).numbers("read_ms")?.isEmpty == false, "what was measured before stays")
    }

    @Test("after the lock the runner answers and iOS lets it see nothing: the step says so, and only this one")
    func lockBlindsRunner() async throws {
        let phone = TestPhone("blind", traits: PhoneTraits(blinds: .byLock))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["runner"])
        let record = try await phone.untilDone()
        #expect(readings(record, .lock).flag("goes_on") == false)
        #expect(record.steps.filter { $0.readings.flag("permission_gone") == true }.map(\.id) == [.lock])
        #expect(record.runnerLosses == 0, "the connection was there all the time")
        #expect(record[.runnerBusy]?.problem == .permissionGone, "\(String(describing: record[.runnerBusy]))")
        #expect(record[.work]?.state == .done, "what does not need the runner goes on")
        #expect(phone.store.report()?.contains("iOS no longer let the runner see the screen") == true)
    }

    @Test("a night: the runner is asked once a minute whether it sees the screen, and left alone for some hours in the middle",
          arguments: [nil, PhoneTraits.Blinding.byRest(hours: 0.125)])
    func night(blinds: PhoneTraits.Blinding?) async throws {
        let phone = TestPhone("night-\(blinds == nil)", traits: PhoneTraits(blinds: blinds))
        defer { phone.cleanUp() }
        // The night twelve times shorter: eight hours of it take a minute here.
        let long = PhoneTestTimes.standard
        phone.times.night = long.night / 12
        phone.times.nightRestFrom = long.nightRestFrom / 12
        phone.times.nightRest = long.nightRest / 12
        phone.open().test.start(ticked: ["night"])
        let record = try await phone.untilDone(minutes: 90)
        let night = readings(record, .night)
        #expect(record[.night]?.state == .done)
        #expect((0.65...0.7).contains(night.number("hours") ?? 0), "\(night)")
        #expect((0.2...0.25).contains(night.number("rested_h") ?? 0), "\(night)")
        #expect(night.number("silences") == 0 && night.number("gaps") == 0)
        #expect(night.flag("saw_after_rest") == (blinds == nil))
        #expect(night.flag("permission_gone") == (blinds == nil ? nil : true))
        if blinds == nil {
            #expect(night.number("blind") == 0 && (night.number("answers") ?? 0) > 20, "\(night)")
            #expect(night.number("gone_after_h") == nil)
        } else {
            #expect((0.45...0.5).contains(night.number("gone_after_h") ?? 0), "\(night)")
            #expect((night.number("blind") ?? 0) > 8, "it stays so until the runner is started again: \(night)")
        }
    }

    @Test("what goes wrong is measured, not hidden: lost characters, a touch beside its mark, a Live Activity that stands still, a banner nobody may show, alerts the test framework answers, a deep screen it cannot read")
    func badPhone() async throws {
        let phone = TestPhone("bad", traits: PhoneTraits(losesEvery: 10, touchIsOff: 7, activityArrives: false, losesFirstTouch: true, noticesAllowed: false,
                                                            answersAlerts: true, readsLevels: 62, lacks: [.alertSwitch, .directTree]))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        #expect(readings(record, .typing).numbers("missing") == [4, 4, 4, 4, 4])
        #expect(readings(record, .thereAndBack).number("first_taps_landed") == 0)
        #expect(readings(record, .settings).number("missing") == 4)
        #expect(readings(record, .taps).number("off_max") == 7)
        #expect(readings(record, .oddScreens).number("alerts_shown") == 3 && readings(record, .oddScreens).number("alerts_answered") == 3)
        #expect(readings(record, .oddScreens).number("deep_seen") == 0 && readings(record, .oddScreens).number("deep_levels") == 90)
        #expect(record[.oddScreens]?.state == .done && readings(record, .oddScreens).flag("sees_after") == true)
        #expect(readings(record, .runnerLink).filter { $0.name.text.hasPrefix("lacks") }.map(\.name.text) == ["lacks_alert_switch", "lacks_direct_tree"])
        #expect(readings(record, .home).word("activity") == "not_seen")
        #expect(record[.banner]?.problem == .notAllowed)
    }

    @Test("the runner that iOS ends while it reads without a pause")
    func runnerLimit() async throws {
        let phone = TestPhone("runner-limit", traits: PhoneTraits(runnerEndsAfterReads: 60))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["runner"])
        let record = try await phone.untilDone()
        #expect(readings(record, .runnerBusy).flag("ended") == true)
        #expect(readings(record, .runnerBusy).number("reads") == 60)
        let share = try #require(readings(record, .runnerBusy).number("share"))
        #expect(share > 0.3 && share < 0.8, "\(share)")
    }

    @Test("a sound that does not hold: iOS stops Jarvis behind the other app, the pulse shows how long, and after the second time the owner is not called again")
    func soundDoesNotHold() async throws {
        let phone = TestPhone("gap", traits: PhoneTraits(soundHolds: false))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit"])
        let record = try await phone.untilDone()
        let pulse = try #require(phone.store.loadPulse())
        // One more when it was locked: there it is measured, and no reason to stop.
        #expect((PhoneTest.fallsAsleepAtMost...PhoneTest.fallsAsleepAtMost + 1).contains(pulse.gaps), "\(pulse)")
        #expect(pulse.longestGapSeconds > 60)
        let asleep = record.steps.filter { $0.problem == .fellAsleep }.map(\.id)
        #expect(asleep.count > 5 && asleep.allSatisfy { $0.runsBehind }, "\(asleep)")
        #expect(phone.ownerActs <= 2 + PhoneTest.fallsAsleepAtMost, "\(phone.ownerActs)")
        #expect(record[.typing]?.state == .done, "what runs in front is measured")
    }

    @Test("the owner looks into Jarvis during the long part: after a quarter of a minute the other app is in front again, and the report says that it was disturbed")
    func disturbed() async throws {
        let phone = TestPhone("disturbed")
        defer { phone.cleanUp() }
        phone.atStep = { [unowned phone] in if $0 == .work { phone.at(100) { phone.ownerLooks() } } }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        #expect(record[.work]?.state == .done)
        #expect(readings(record, .work).number("disturbed") == 1)
    }

    @Test("stopped by the owner: what was measured stays, the rest is left out, and there is a report")
    func stopped() async throws {
        let phone = TestPhone("stopped")
        defer { phone.cleanUp() }
        phone.atStep = { [unowned phone] in if $0 == .home { phone.at(1) { phone.life?.test.stop() } } }
        phone.open().test.start(ticked: [])
        let record = try await phone.untilDone()
        #expect(record[.settings]?.state == .done)
        #expect(record[.home]?.problem == .stopped)
        #expect(record[.work]?.problem == .stopped)
        #expect(phone.store.report()?.contains("left out, the test was stopped before") == true)
        #expect(phone.life?.holdsSound == false, "the sound is given back")
        #expect(phone.life?.test.refusal == nil)
    }

    @Test("away for long, or the iPhone was restarted: the test waits for the owner instead of going on by itself")
    func cutOff() async throws {
        let phone = TestPhone("cut-off")
        defer { phone.cleanUp() }
        phone.opensAgainAfter = 45 * 60
        phone.atStep = { [unowned phone] in if $0 == .work, phone.lives < 3 { phone.at(30) { phone.end() } } }
        phone.open().test.start(ticked: [])
        while phone.lives < 3 {
            if phone.life?.isDead == true { phone.pass(1_000) }
            await Task.yield()
        }
        let test = try #require(phone.life?.test)
        #expect(test.phase == .cutOff)
        #expect(test.record?[.work]?.state == .ended)
        #expect(!test.isRunning && test.refusal == nil, "tasks may run meanwhile")
        let commands = phone.commands.count
        for _ in 0..<50 { phone.pass(1_000); await Task.yield() }
        #expect(phone.commands.count == commands, "nothing happens by itself")
        test.goOn()
        let record = try await phone.untilDone()
        #expect(record.steps.allSatisfy { $0.state.isOver })

        // A clock that counts from the start again is a restarted iPhone.
        let beat = try #require(phone.store.loadPulse())
        let ending = PhoneTestEnding(beat: beat, stepStartedAt: nil, now: beat.date, uptimeMs: 1_000, byRunner: false, counted: nil)
        #expect(ending.byPulse == .restarted)
    }

    @Test("a full disk: no step runs that is not written down, and the owner is told")
    func fullDisk() async throws {
        let phone = TestPhone("full")
        defer { phone.cleanUp() }
        let files = FaultyFiles(syncsDisk: false)
        phone.filesOfLife = { _ in files }
        let test = phone.open().test!
        phone.atStep = { if $0 == .speedFront { files.setFault { _, call in if case .write = call { .full } else { nil } } } }
        test.start(ticked: [])
        while test.isRunning { await Task.yield() }
        #expect(test.problem?.contains("room") == true)
        #expect(test.record?.steps.filter { $0.state == .done }.count ?? 99 <= 4)
        #expect(test.report != nil, "the report is still on the screen")
    }

    @Test("no task runs beside the test")
    func refusesTasks() async throws {
        let phone = TestPhone("refusal")
        defer { phone.cleanUp() }
        let test = phone.open().test!
        #expect(test.refusal == nil)
        test.start(ticked: [])
        #expect(test.refusal?.contains("phone test is running") == true)
        test.start(ticked: ["night"])
        #expect(test.record?.ticked == [], "a second start does nothing")
        test.stop()
        while test.isRunning { await Task.yield() }
    }

    @Test("nothing that was on a screen gets into the record or the report")
    func nothingPrivate() async throws {
        let phone = TestPhone("private")
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit", "runner"])
        _ = try await phone.untilDone()
        let report = try #require(phone.store.report())
        let record = String(decoding: try Data(contentsOf: phone.folder.appendingPathComponent("record.json")), as: UTF8.self)
        let pulse = String(decoding: try Data(contentsOf: phone.folder.appendingPathComponent("pulse.json")), as: UTF8.self)
        for text in [report, record, pulse] {
            for secret in TestPhone.secrets + ["App 1", "Row 1", Life.bundleId, "com.apple", "127.0.0.1", "50123"] {
                #expect(!text.contains(secret), "\(secret) is in it")
            }
        }
    }
}
