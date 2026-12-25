import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// The parts of the phone test one by one: what may be written down, the pulse, the reasons for an
// end, the runner that can only do what is harmless, the fixed load, the report and its reader's
// example.

@Suite("Phone test: the parts", .timeLimit(.minutes(5)))
struct PhoneTestPartsTests {
    /// Reading an app that was just opened took the 20 s a step waits for a page.
    @Test("a wait whose first look took all of its time looks once more, and only once")
    @MainActor
    func slowFirstLook() async throws {
        let phone = TestPhone("slow-look")
        defer { phone.cleanUp() }
        let life = phone.open()
        let test = try #require(life.test)
        var looks = 0
        /// The page is there from the second look on, or never; every look takes `took`.
        func wait(_ took: UInt64, comes: Bool) async throws -> Bool {
            looks = 0
            return try await test.wait(.seconds(20)) {
                looks += 1
                phone.gauges.state.withLock { $0.nowMs += took }
                return comes && looks == 2
            }
        }
        #expect(try await wait(25_000, comes: true))
        #expect(try await !wait(25_000, comes: false))
        #expect(looks == 2)
        #expect(try await !wait(9_000, comes: false))
        #expect(looks == 3, "9, 18 and 27 s: the time was over after the third")
    }

    // MARK: - What may be written down

    @Test("only small words and version numbers are read back as text; everything else in a record is refused")
    func wordsAndVersions() throws {
        for word in ["ok", "rate_limited", "a1_b2"] { #expect(PhoneTestWord(stored: word) != nil) }
        for text in ["", "Mum", "hello world", "1a", "_a", "ä", "a-b", String(repeating: "a", count: 41)] {
            #expect(PhoneTestWord(stored: text) == nil, "\(text)")
        }
        for version in ["27.1", "iPhone18,2", "24B5055e", "0.1.0", "e7bf508+"] { #expect(PhoneTestVersion(version) != nil) }
        for text in ["", "iPhone", "27.1 beta", "Alex's 2", "1234567890.123456"] { #expect(PhoneTestVersion(text) == nil, "\(text)") }

        let values: [PhoneTestValue] = [.number(1.5), .numbers([1, 2.25]), .numbers([]), .flag(true), .word("ok"), .version(PhoneTestVersion("27.1")!)]
        for value in values {
            let data = try JSONEncoder().encode([value])
            #expect(try JSONDecoder().decode([PhoneTestValue].self, from: data) == [value])
        }
        for json in [#"["Call me at 5"]"#, #"["Mum"]"#, #"[null]"#, #"[{"a":1}]"#, #"[["x"]]"#] {
            #expect(throws: DecodingError.self, "\(json)") { try JSONDecoder().decode([PhoneTestValue].self, from: Data(json.utf8)) }
        }
    }

    @Test("a number that was not measured is the word none, never a zero, and the middle of a series is its median")
    func numbers() {
        #expect(PhoneTestReading("a", Double.nan).value == .word("none"))
        #expect(PhoneTestReading("a", Double.infinity).value == .word("none"))
        #expect(PhoneTestReading("a", 1.23456).value == .number(1.235))
        #expect(PhoneTestReading("a", version: "Alex's iPhone").value == .word("none"))
        #expect(median([]) == nil && median([3]) == 3 && median([1, 9, 2]) == 2 && median([1, 2, 3, 10]) == 2.5)
    }

    @Test("every word a step or a choice uses is one that can be read back, and every question of the table has a step")
    func stepList() throws {
        for id in PhoneTestStepID.allCases {
            #expect(PhoneTestWord.fits(id.rawValue))
            #expect(!id.questions.isEmpty)
        }
        for choice in PhoneTestStepID.choices {
            #expect(choice.steps.allSatisfy { $0.isTicked })
            #expect(!choice.warning.isEmpty)
        }
        #expect(Set(PhoneTestStepID.choices.flatMap(\.steps)) == Set(PhoneTestStepID.allCases.filter(\.isTicked)), "every risky step can be ticked")
        #expect(PhoneTestStepID.plan(ticked: []).allSatisfy { !$0.isTicked }, "nothing risky runs unasked")
        let ticked = PhoneTestStepID.allCases.filter(\.isTicked)
        #expect(Array(PhoneTestStepID.allCases.suffix(ticked.count)) == ticked, "the risky ones come last")

        // docs/PHONE-TEST.md numbers the questions Q1, Q2, ...
        let table = try String(contentsOf: Self.repository.appendingPathComponent("docs/PHONE-TEST.md"), encoding: .utf8)
        let asked = Set(table.split(separator: "\n").compactMap { line -> Int? in
            line.hasPrefix("| Q") ? Int(line.dropFirst(3).prefix { $0.isNumber }) : nil
        })
        #expect(asked.count > 20)
        #expect(Set(PhoneTestStepID.allCases.flatMap(\.questions)) == asked)
    }

    // MARK: - The pulse

    /// A process whose time and processor time the test sets.
    private final class Hand: Sendable {
        let ms = Mutex<UInt64>(1_000_000)
        let processor = Mutex(0.0)
        let free = Mutex<UInt64?>(3_000 * 1_048_576)
        var meters: PhoneTestMeters {
            PhoneTestMeters(uptimeMs: { self.ms.withLock { $0 } }, date: { Date(timeIntervalSince1970: Double(self.ms.withLock { $0 }) / 1_000) },
                            processorSeconds: { self.processor.withLock { $0 } },
                            memory: { PhoneTestMemory(free: self.free.withLock { $0 }, used: 1_048_576) }, heat: { .fair })
        }
        func go(_ seconds: Double, busy: Double = 0) {
            ms.withLock { $0 += UInt64(seconds * 1_000) }
            processor.withLock { $0 += busy }
        }
    }

    private func folder(_ name: String) throws -> URL {
        let url = scratchDirectory("phone-parts-\(name)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    @Test("the pulse knows the processor seconds of the last minute, the time behind another app, and every gap there")
    func pulse() throws {
        let dir = try folder("pulse")
        defer { try? FileManager.default.removeItem(at: dir) }
        let hand = Hand()
        let store = PhoneTestStore(folder: dir, reports: dir)
        let pulse = PhoneTestPulse(store: store, meters: hand.meters)
        pulse.beat()
        for _ in 0..<90 { hand.go(1, busy: 0.5); pulse.beat() }
        #expect(abs(pulse.processor60 - 30) < 0.001)
        for _ in 0..<60 { hand.go(1); pulse.beat() }
        #expect(pulse.processor60 < 0.001, "what is older than a minute does not count")
        #expect(pulse.totals.behindSeconds == 0 && pulse.totals.highest60 == 0, "in front nothing is counted")

        // Stopped by iOS in front, or shorter than five seconds: no gap.
        hand.go(20); pulse.beat()
        pulse.set(behind: true)
        hand.go(4); pulse.beat()
        #expect(pulse.totals.gaps == 0)
        hand.go(42); pulse.beat()
        #expect(pulse.totals.gaps == 1 && pulse.totals.longestGapSeconds == 42 && pulse.totals.behindSeconds == 46)
        // Without a pulse in between the last minute is still right.
        hand.go(120, busy: 60)
        #expect(abs(pulse.processor60 - 30) < 0.001)
        pulse.beat()

        // The next process counts on, and the time it was not there is no gap.
        let last = try #require(store.loadPulse())
        hand.go(500)
        let next = PhoneTestPulse(store: store, meters: hand.meters)
        next.goOn(from: last)
        next.set(behind: true)
        next.beat()
        #expect(next.totals.gaps == last.gaps && next.totals.behindSeconds == last.behindSeconds)

        try Data("{".utf8).write(to: dir.appendingPathComponent("pulse.json"))
        #expect(store.loadPulse() == nil, "a damaged pulse is no pulse")
    }

    @Test("the pulse's own thread beats by itself and stops")
    func pulseThread() async throws {
        let dir = try folder("thread")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = PhoneTestStore(folder: dir, reports: dir)
        let pulse = PhoneTestPulse(store: store, meters: Hand().meters)
        pulse.start()
        try await waitUntil { store.loadPulse() != nil }
        pulse.stop()
    }

    // MARK: - Why Jarvis ended

    @Test("the reason for an end, read off the last pulse")
    func endings() {
        let date = Date(timeIntervalSince1970: 1_000)
        func beat(_ change: (inout PhoneTestBeat) -> Void = { _ in }) -> PhoneTestBeat {
            var beat = PhoneTestBeat(uptimeMs: 50_000, date: date, step: .work, behind: true, processor60: 5, freeMB: 2_000, usedMB: 100, heat: .nominal,
                                     memoryWarning: false, closing: false, behindSeconds: 0, longestGapSeconds: 0, gaps: 0, highest60: 0)
            change(&beat)
            return beat
        }
        func cause(_ beat: PhoneTestBeat?, after: Double = 60, uptimeMs: UInt64 = 90_000, byRunner: Bool = false) -> PhoneTestEnding.Cause {
            PhoneTestEnding(beat: beat, stepStartedAt: date.addingTimeInterval(-44), now: date.addingTimeInterval(after), uptimeMs: uptimeMs,
                            byRunner: byRunner, counted: nil).cause
        }
        #expect(cause(nil) == .unknown)
        #expect(cause(beat()) == .unknown)
        #expect(cause(beat { $0.processor60 = 46 }) == .processor)
        #expect(cause(beat { $0.processor60 = 46; $0.behind = false }) == .unknown, "in front there is no limit")
        #expect(cause(beat { $0.freeMB = 40 }) == .memory)
        #expect(cause(beat { $0.freeMB = nil; $0.memoryWarning = true }) == .memory)
        #expect(cause(beat { $0.closing = true; $0.processor60 = 46 }) == .closed)
        #expect(cause(beat(), after: 2, byRunner: true) == .reopened)
        #expect(cause(beat { $0.processor60 = 46 }, after: 40, byRunner: true) == .processor, "the runner opened it long after it ended")
        #expect(cause(beat { $0.processor60 = 46 }, uptimeMs: 10_000) == .restarted)
        let ending = PhoneTestEnding(beat: beat(), stepStartedAt: date.addingTimeInterval(-44), now: date, uptimeMs: 90_000, byRunner: false, counted: nil)
        #expect(ending.afterSeconds == 44 && ending.processor60 == 5 && ending.freeMB == 2_000)

        var counts = PhoneTestExitCounts()
        #expect(PhoneTestEnding.cause(in: counts) == nil)
        counts.processorReports = 1
        #expect(PhoneTestEnding.cause(in: counts) == .processor)
        counts.memoryPressure = 1
        #expect(PhoneTestEnding.cause(in: counts) == nil, "two reasons: which one is not known")
        #expect(counts - counts == PhoneTestExitCounts())
    }

    @Test("what the runner says about itself: numbers in their order, and nothing else")
    func runnerFacts() {
        for facts in [
            RunnerFacts(startedMs: 10, begunMs: 20, openedMs: 30, openedAfresh: true, processorMs: 4_500), RunnerFacts(startedMs: nil, begunMs: 20),
            RunnerFacts(startedMs: 10, begunMs: 20, openedMs: 20),
            RunnerFacts(startedMs: 10, begunMs: 20, openedMs: 30, openedAfresh: true, processorMs: 4_500, limit: .init(percent: 80, seconds: 60),
                        freeMB: 3_300),
        ] { #expect(RunnerFacts(note: facts.note) == facts, "\(facts.note)") }
        for note in [
            "", "runner:", "runner: begun=20", "runner: processor=1", "runner: begun=x processor=1", "runner: begun=20 begun=21 processor=1",
            "runner: started=30 begun=20 processor=1", "runner: begun=20 opened=10 processor=1", "runner: begun=-1 processor=1",
            "front app: begun=20 processor=1", "runner: begun=20 processor=1 said=Mum=1", "runners: begun=20 processor=1",
            "runner: begun=20 processor=1 limit=80", "runner: begun=20 processor=1 limit=80/60/1", "runner: begun=20 processor=1 limit=Mum/60",
            "runner: begun=20 processor=1 free=Mum",
        ] { #expect(RunnerFacts(note: note) == nil, "\(note)") }
    }

    /// The runner's sentences are not shared constants: a changed one would be missed in silence.
    @Test("every sentence of the runner that the phone test understands stands in the runner's source")
    func runnerSentences() throws {
        let folders = ["Shell/App/RunnerXCUITest", "Shell/Sources/JarvisKit/Runner"].map { Self.repository.appendingPathComponent($0) }
        var source = ""
        for folder in folders {
            for case let file as URL in try #require(FileManager.default.enumerator(at: folder, includingPropertiesForKeys: nil)) where file.pathExtension == "swift" {
                source += try String(contentsOf: file, encoding: .utf8)
            }
        }
        let (start, middle, end) = PhoneTestRunner.requestsNote
        let sentences = PhoneTestRunner.Lack.allCases.map(\.rawValue) + [
            "\"\(start)\\(", ")\(middle)\\(", ")\(end)\"", PhoneTestRunner.bannerNote, "\"front app: \\(", "the last launched app", "the known apps", "private path (",
            "lock signals: ", "lockstate)=", "lock screen=",
        ]
        for sentence in sentences { #expect(source.contains(sentence), "\(sentence)") }
        #expect(PhoneTestRunner.requests("the tree came in 3 requests of 56 levels").map { [$0.requests, $0.levels] } == [3, 56])
        for note in ["the tree came in 3 requests of levels", "the tree came in  requests of 56 levels", "the tree came in 3 requests of 56 levels of Mum",
                     "the tree came in Mum requests of 56 levels", "the tree came in 3 requests of 99999999 levels"] {
            #expect(PhoneTestRunner.requests(note) == nil, "\(note)")
        }
    }

    // MARK: - The runner that can only do what is harmless

    /// Shows one tree and notes every command.
    private final class Screen: PhoneRunner {
        let seen = Mutex<RunnerObservation?>(nil)
        let commands = Mutex<[RunnerCommand]>([])
        let failure = Mutex<JarvisRunnerError?>(nil)

        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            if let failure = failure.withLock({ $0 }) { throw failure }
            return seen.withLock { $0! }
        }
        func perform(_ command: RunnerCommand) async throws -> RunnerResult {
            if let failure = failure.withLock({ $0 }) { throw failure }
            commands.withLock { $0.append(command) }
            return RunnerResult(ok: true, error: nil)
        }
        func frontBundleId() async throws -> String? {
            if let failure = failure.withLock({ $0 }) { throw failure }
            return nil
        }

        func show(_ app: String, _ children: [UiNode], notes: [String] = []) {
            let root = Self.node(.application, nil, Rect(x: 0, y: 0, width: 440, height: 956), children)
            seen.withLock { $0 = RunnerObservation(root: root, appBundleId: app, screenSize: Size(width: 440, height: 956), notes: notes) }
        }

        static func node(_ role: Role, _ label: String?, _ frame: Rect = Rect(x: 20, y: 100, width: 300, height: 40), _ children: [UiNode] = [],
                         value: String? = nil) -> UiNode {
            UiNode(role: role, label: label, value: value, identifier: nil, placeholder: nil, frame: frame, enabled: true, visible: true,
                   hittable: true, focused: false, selected: false, secure: false, children: children)
        }
    }

    private func runner(_ screen: Screen) -> PhoneTestRunner { PhoneTestRunner(screen, own: "org.example.helper", hangUp: {}) }

    @Test("Safari is only touched while the test's own page is in it, whatever else the page is called or says")
    func onlyItsOwnPage() async throws {
        let screen = Screen()
        let runner = runner(screen)
        let page = Rect(x: 0, y: 60, width: 440, height: 800)
        func refusesToTouch(_ app: String, _ children: [UiNode], _ why: String) async {
            screen.show(app, children)
            await #expect(throws: PhoneTestProblem.notThere, "\(why)") { _ = try await runner.touchPage() }
        }
        await refusesToTouch("com.apple.mobilesafari", [Screen.node(.webView, nil, page, [Screen.node(.staticText, "Your orders")])], "another page")
        await refusesToTouch("com.apple.mobilesafari", [Screen.node(.webView, nil, page, []), Screen.node(.button, PhoneTestPage.title)], "only a tab has the name")
        await refusesToTouch("com.apple.MobileSMS", [Screen.node(.webView, nil, page, [Screen.node(.staticText, PhoneTestPage.title)])], "another app")
        await refusesToTouch("com.apple.mobilesafari", [Screen.node(.webView, nil, Rect(x: 0, y: 900, width: 440, height: 800), [Screen.node(.staticText, PhoneTestPage.title)])], "its middle is off the screen")
        #expect(screen.commands.withLock { $0.isEmpty })

        screen.show("com.apple.mobilesafari", [Screen.node(.webView, nil, page, [Screen.node(.staticText, PhoneTestPage.title)])])
        let (look, touch) = try await runner.touchPage()
        #expect(look.place == .page)
        guard case .done = touch else { Issue.record("\(touch)"); return }
        #expect(screen.commands.withLock { $0 } == [.tap(x: 220, y: 460)])

        for address in ["https://127.0.0.1/", "http://example.com/", "http://127.0.0.1.example.com/", "file:///etc/hosts"] {
            await #expect(throws: PhoneTestProblem.refused, "\(address)") { _ = try await runner.openPage(URL(string: address)!) }
        }
        #expect(screen.commands.withLock { $0.count } == 1)
    }

    @Test("in Settings only the one search field of the last look is touched and typed into")
    func onlyTheSearchField() async throws {
        let screen = Screen()
        let runner = runner(screen)
        let field = Screen.node(.searchField, "Search", Rect(x: 33, y: 885, width: 374, height: 38), value: "Search")
        await #expect(throws: PhoneTestProblem.notThere, "nothing was looked at") { _ = try await runner.touchSearchField() }
        screen.show("com.apple.Preferences", [field, field])
        #expect(try await runner.look().hasSearchField == false, "two of them: not the first page")
        screen.show("com.apple.mobilenotes", [field])
        #expect(try await runner.look().hasSearchField == false, "another app's")
        await #expect(throws: PhoneTestProblem.notThere) { _ = try await runner.typeInSearchField() }
        #expect(screen.commands.withLock { $0.isEmpty })

        screen.show("com.apple.Preferences", [field, Screen.node(.button, "Search")])
        let look = try await runner.look()
        #expect(look.hasSearchField && look.typed?.missing == PhoneTestRunner.sentence.count && look.typed?.extra == 0, "its placeholder is no text")
        _ = try await runner.touchSearchField()
        _ = try await runner.typeInSearchField()
        #expect(screen.commands.withLock { $0 } == [.tap(x: 220, y: 904), .typeText(text: PhoneTestRunner.sentence)])
        // A failed call forgets what was seen.
        screen.failure.withLock { $0 = .unreachable("gone") }
        await #expect(throws: PhoneTestProblem.noRunner) { _ = try await runner.look() }
        screen.failure.withLock { $0 = nil }
        await #expect(throws: PhoneTestProblem.notThere) { _ = try await runner.typeInSearchField() }
    }

    @Test("a look counts and names, and holds no text")
    func look() async throws {
        let screen = Screen()
        let runner = runner(screen)
        let signals = LockSignals(notify: true, lockScreen: false, front: .app("com.example.dating"))
        screen.show("com.apple.springboard", [Screen.node(.icon2, "Mum"), Screen.node(.staticText, "Jarvis, \(PhoneTestRunner.activityText(4))")], notes: [
            "\(signals) \(LockVerdict(state: .locked))",
            "front app: private path (accessibilityInterface): active applications: com.example.dating -> com.example.dating",
            "a notification banner (SpringBoard's) is up: 1 covering node(s) with no text added at its frame",
        ])
        let look = try await runner.look()
        #expect(look.place == .home && look.elements == 3 && look.depth == 2 && look.characters == 3 + 14)
        #expect(look.activityNumber == 4 && look.banner && look.namedBy == .framework)
        #expect(look.signals == PhoneTestRunner.Signals(notification: true, lockScreen: false), "read from the runner's own wording")
        #expect(!"\(look)".contains("Mum") && !"\(look)".contains("dating"))

        #expect(PhoneTestRunner.signals("\(LockSignals(notify: nil, lockScreen: nil, front: .springBoard))") == PhoneTestRunner.Signals(notification: nil, lockScreen: nil))
        #expect(PhoneTestRunner.namedBy("front app: private path unavailable (no client); the public readings decide; then the known apps (x is in front)") == .knownApps)
        #expect(PhoneTestRunner.namedBy("front app: the last launched app (x) is in front (its application state)") == .opened)
        #expect(PhoneTestRunner.namedBy("the keyboard is up") == nil)
        for (text, number) in [("Test 7", 7), ("Jarvis, Test 12, Stop", 12), ("Test", nil), ("Tests 3", nil), ("Test 12345", nil)] as [(String, Int?)] {
            #expect(PhoneTestRunner.activityNumber(in: text) == number, "\(text)")
        }
        screen.show("com.apple.springboard", [Screen.node(.alert, "Allow?")])
        #expect(try await runner.look().place == .question)
    }

    @Test("what became of the typed sentence, character by character")
    func typed() {
        let sentence = PhoneTestRunner.sentence
        #expect(sentence.count == 40)
        func check(_ text: String, missing: Int, extra: Int) {
            let typed = PhoneTestRunner.Typed(text)
            #expect(typed.missing == missing && typed.extra == extra, "\(text): \(typed)")
        }
        check(sentence, missing: 0, extra: 0)
        check("", missing: 40, extra: 0)
        check(String(sentence.dropFirst(3)), missing: 3, extra: 0)
        check(sentence.replacingOccurrences(of: "40", with: "4"), missing: 1, extra: 0)
        check(sentence.replacingOccurrences(of: "types", with: "typpes"), missing: 0, extra: 1)
        check(sentence.replacingOccurrences(of: "40", with: "50"), missing: 1, extra: 1)
        check(sentence + String(repeating: "x", count: 5_000), missing: 0, extra: 360)
    }

    @Test("a lost connection is counted once, and again only after the runner had answered in between")
    func losses() async throws {
        let screen = Screen()
        let runner = runner(screen)
        screen.failure.withLock { $0 = .unreachable("refused") }
        #expect(await runner.answers() == nil)
        #expect(runner.contact.losses == 0, "it was never there")
        screen.failure.withLock { $0 = nil }
        #expect(await runner.answers() != nil)
        for _ in 0..<3 {
            screen.failure.withLock { $0 = .timedOut(operation: "x", after: .seconds(1)) }
            #expect(await runner.answers() == nil)
        }
        #expect(runner.contact.losses == 1)
        screen.failure.withLock { $0 = nil }
        _ = await runner.answers()
        screen.failure.withLock { $0 = .unreachable("x") }
        _ = await runner.answers()
        #expect(runner.contact.losses == 2)
        // The runner's words are not kept: they can quote the screen.
        screen.failure.withLock { $0 = .runnerFailed("Mum is calling") }
        await #expect(throws: PhoneTestProblem.refused) { _ = try await runner.look() }
    }

    // MARK: - The load

    @Test("the fixed load works on as many threads as it is told, and does more on two than on one")
    func fixedLoad() async throws {
        let load = PhoneTestFixedLoad()
        let one = try await load.work(threads: 1, for: .milliseconds(20))
        #expect(one.units > 0 && one.seconds > 0 && one.promptRate == nil)
        let many = try await load.work(threads: 4, for: .milliseconds(20))
        // Each thread does at least one round, whatever the machine is busy with.
        #expect(many.units >= 4 * 64 * 32_768 / 1_000_000)
        #expect(ProcessorTime.used() > 0)
    }

    /// iOS seems to count the processor time of every thread by itself. A limit step on threads
    /// that are new every second would find no limit where there is one.
    @Test("the fixed load's threads stay from one piece of work to the next, and only finish makes the next ones new")
    func threadsStay() async throws {
        let load = PhoneTestFixedLoad()
        for _ in 0..<3 { _ = try await load.work(threads: 2, for: .milliseconds(1)) }
        #expect(load.threadsMade == 2)
        _ = try await load.work(threads: 1, for: .milliseconds(1))
        #expect(load.threadsMade == 2)
        await load.finish()
        _ = try await load.work(threads: 1, for: .milliseconds(1))
        #expect(load.threadsMade == 3)
    }

    @Test("waits beside the work: how late the latest of each length was, and every start begins anew")
    func waits() async throws {
        let waits = PhoneTestSystemWaits(short: .milliseconds(5), long: .milliseconds(20))
        #expect(waits.latest() == PhoneTestLateness())
        waits.start()
        try await waitUntil { waits.latest().short != nil && waits.latest().long != nil }
        let late = waits.latest()
        #expect((late.short ?? -1) >= 0 && (late.long ?? -1) >= 0, "a wait ended too early: \(late)")
        waits.stop()
        #expect(waits.latest().short != nil, "what was measured stays")
        // Too long to end here.
        let slow = PhoneTestSystemWaits(short: .seconds(600), long: .seconds(600))
        slow.start()
        slow.start()
        #expect(slow.latest() == PhoneTestLateness())
        slow.stop()
    }

    @Test("a processor's limits that the system does not tell are unknown, not zero")
    func processorUnknown() async {
        #if !canImport(Darwin)
        #expect(ProcessorTime.limit() == nil && ProcessorTime.processStartedMs() == nil && ProcessorTime.system("hw.ncpu") == nil)
        #expect(await PhoneTestFixedLoad.heldShare(for: .milliseconds(1)) == nil)
        #endif
    }

    private func usable(_ dir: URL, _ content: Data) throws -> UsableModel {
        let file = dir.appendingPathComponent("small.gguf")
        try content.write(to: file)
        let stamp = try #require(ModelFile.stamp(file))
        return UsableModel(entry: modelEntry(content: content), isOwnFile: false, file: file, modifiedNs: stamp.modifiedNs)
    }

    @Test("the model is opened with the number of threads asked for, once for each, never two at a time, and on a thread of its own")
    func modelLoad() async throws {
        let dir = try folder("model")
        defer { try? FileManager.default.removeItem(at: dir) }
        let engine = FakeEngine()
        let load = PhoneTestModelLoad(try usable(dir, modelBytes(2_000)), engine: engine, memory: FakeMemory(available: 1 << 40))
        for threads in [1, 1, 2, 4] {
            // 100 new tokens in 1 s and 20 written in 2 s, for every call of the fake engine.
            let done = try await load.work(threads: threads, for: .seconds(4))
            #expect(done.units == 120 && done.seconds == 3 && done.promptRate == 100 && done.replyRate == 10)
            #expect(engine.alive == 1)
        }
        #expect(engine.state.withLock { $0.opens.map(\.options.threads) } == [1, 2, 4])
        let requests = engine.requests
        #expect(requests[0].user != requests[1].user, "the prompt before would not be read again")
        #expect(engine.threads == [PhoneTestModelLoad.threadName], "\(engine.threads)")
        await load.finish()
        #expect(engine.alive == 0)
    }

    /// An engine that rests, and says what it was built with.
    private final class PacedEngine: LocalModelEngine, PhoneTestPacedModel {
        let isBuiltIn = true
        /// What it was told, in order: true for "in front".
        let told = Mutex<[Bool]>([])
        let words: String
        init(words: String) { self.words = words }

        func open(path: String, options: LocalModelOptions) throws -> any LoadedModel { self }
        func warmUp(system: String) throws -> UInt32 { 0 }
        func generate(request: LocalRequest) throws -> LocalReply {
            LocalReply(text: "", promptTokens: 100, reusedTokens: 0, replyTokens: 20, promptMs: 1_000, replyMs: 2_000, stop: .endOfReply, waitedMs: 4_500,
                       pageReads: 12)
        }
        func cancel() {}
        func setInFront(inFront: Bool) { told.withLock { $0.append(inFront) } }
        func info() -> LocalModelInfo {
            LocalModelInfo(name: "Mum's model", architecture: "x", parameters: 1, trainedContextTokens: 1, template: .chatMl, prefixReuse: .truncate,
                           threads: 2, systemInfo: words)
        }
    }

    @Test("the engine hears where Jarvis is before it works; its own rests are counted apart, and of its words only three names are taken")
    func pacedModel() async throws {
        let dir = try folder("model-paced")
        defer { try? FileManager.default.removeItem(at: dir) }
        let engine = PacedEngine(words: "CPU : NEON = 1 | DOTPROD = 1 | MATMUL_INT8 = 0 | devices: BLAS, CPU")
        let load = PhoneTestModelLoad(try usable(dir, modelBytes(2_000)), engine: engine, memory: FakeMemory())
        #expect(!load.restsByItself && load.facts().isEmpty, "nothing is known before it is open")
        load.setInFront(true)
        try await load.prepare(threads: 2)
        load.setInFront(false)
        #expect(engine.told.withLock { $0 } == [true, false])
        let done = try await load.work(threads: 2, for: .seconds(4))
        #expect(done.seconds == 3 && done.rested == 4.5 && done.pageReads == 12)
        // The numbers of a task's steps: 1 reply, 100 tokens read, none kept, 20 written.
        #expect(done.costNumbers == [1, 100, 0, 20, 1_000, 2_000, 4_500, 12])
        #expect(load.restsByItself)
        #expect(load.facts().flag("engine_dotprod") == true && load.facts().flag("engine_i8mm") == false && load.facts().flag("engine_accelerate") == true)
        #expect(load.facts().flag("engine_gpu") == false)
        await load.finish()
        #expect(!load.restsByItself)
    }

    @Test("a file that is not the recorded one is never opened, a model without room for it is not loaded, and a build without the engine says so")
    func modelRefused() async throws {
        let dir = try folder("model-refused")
        defer { try? FileManager.default.removeItem(at: dir) }
        let engine = FakeEngine()
        let model = try usable(dir, modelBytes(2_000))
        let small = PhoneTestModelLoad(model, engine: engine, memory: FakeMemory(available: 1))
        await #expect(throws: PhoneTestProblem.tooLittleMemory) { try await small.prepare(threads: 2) }

        // Swapped between two openings: the hash is not computed again, but the file is another.
        let load = PhoneTestModelLoad(model, engine: engine, memory: FakeMemory())
        try await load.prepare(threads: 1)
        try modelBytes(2_000, seed: 9).write(to: dir.appendingPathComponent("small.gguf"))
        await #expect(throws: WrongModelFile.self) { try await load.prepare(threads: 2) }
        await #expect(throws: WrongModelFile.self) { try await PhoneTestModelLoad(model, engine: engine, memory: FakeMemory()).prepare(threads: 1) }
        #expect(engine.opens == 1)

        if !localModelsBuiltIn() {
            let real = PhoneTestModelLoad(try usable(dir, modelBytes(2_000)), memory: FakeMemory())
            await #expect(throws: LocalModelError.self) { try await real.prepare(threads: 2) }
        }
    }

    @Test("a test that is stopped ends the reply the model is writing")
    func modelStopped() async throws {
        let dir = try folder("model-stopped")
        defer { try? FileManager.default.removeItem(at: dir) }
        let engine = FakeEngine()
        let load = PhoneTestModelLoad(try usable(dir, modelBytes(2_000)), engine: engine, memory: FakeMemory())
        try await load.prepare(threads: 1)
        engine.gate.close()
        let work = Task { try await load.work(threads: 1, for: .seconds(1)) }
        try await waitUntil { engine.requests.count == 1 && engine.state.withLock { $0.began == 2 } }
        work.cancel()
        await #expect(throws: CancellationError.self) { try await work.value }
        try await waitUntil { engine.state.withLock { $0.stops == 1 && $0.ended == 2 } }
    }

    // MARK: - The sound

    @Test("the sound is the one tasks use: taken away as by a call, it comes back by itself, and it ends with the test")
    @MainActor
    func sound() async throws {
        let h = await AwakeHarness()
        let sound = PhoneTestKeepAlive(h.awake, audio: h.audio)
        #expect(await !sound.isPlaying())
        sound.hold()
        try await h.until(.on)
        #expect(await sound.isPlaying())
        try await h.leave()
        try await h.run(10)
        await sound.interrupt()
        #expect(await !sound.isPlaying())
        #expect(!h.phone.now.isActive, "the session is closed as well")
        try await h.run(3)
        #expect(await sound.isPlaying(), "\(h.phone.now.log)")
        #expect(await sound.errorCode() == 0)

        h.phone.set { $0.failingActivations = 100 }
        await sound.interrupt()
        try await h.run(3)
        #expect(await !sound.isPlaying())
        #expect(await sound.errorCode() != 0)
        h.phone.set { $0.failingActivations = 0 }

        sound.letGo()
        try await h.run(5)
        #expect(!h.phone.now.keepsRunning && h.awake.reasons.isEmpty)
    }

    // MARK: - What stands on the product's own parts

    @Test("Apple's model is asked through the provider tasks use, and its errors become words of the report, never their text")
    @MainActor
    func apple() async {
        #expect(await PhoneTestApple(FakeApple(.available)).ask() == "answered")
        let state = await PhoneTestApple(FakeApple(.available)).state()
        #expect(state.word == "available" && state.plannedTokens == 4_096)
        for (availability, word) in [(.notSupported, "not_supported"), (.switchedOff, "switched_off"), (.notReady, "not_ready"), (.other, "other")]
            as [(AppleModelAvailability, PhoneTestWord)] {
            let state = await PhoneTestApple(FakeApple(availability)).state()
            #expect(state.word == word && state.plannedTokens == nil)
        }
        let words = AppleModelProblem.allCases.map { PhoneTestApple.word(for: ModelError.onDevice($0.words)) }
        #expect(Set(words).count == AppleModelProblem.allCases.count && !words.contains("failed"))
        #expect(PhoneTestApple.word(for: ModelError.onDevice(AppleModelProblem.tooOften.words)) == "rate_limited")
        #expect(PhoneTestApple.word(for: ModelError.onDevice("Mum is calling")) == "failed")
    }

    @Test("the Live Activity is a run's, with the number as its step; the owner's switch and iOS can both refuse it")
    @MainActor
    func liveActivity() async throws {
        let shown = SimulatedRunActivity()
        let activity = PhoneTestLiveActivity(shown) { true }
        try await activity.start()
        #expect(shown.now.up?.run == PhoneTestRunner.activityRun)
        await activity.update(number: 3)
        #expect(shown.now.up?.state == RunActivityState(phase: .working, step: 3, maxSteps: 6))
        await activity.end()
        #expect(shown.now.up == nil)

        shown.set { $0.refuses = true }
        await #expect(throws: PhoneTestProblem.notAllowed) { try await activity.start() }
        await #expect(throws: PhoneTestProblem.notAllowed) { try await PhoneTestLiveActivity(SimulatedRunActivity()) { false }.start() }
        #expect(PhoneTestRunner.activityNumber(in: PhoneTestRunner.activityText(3)) == 3)
    }

    @Test("how the app was signed: the form of its id, the days left, whether the profile raises the memory limit")
    func installation() throws {
        let now = Date(timeIntervalSince1970: 1_797_000_000)
        func profile(_ entitlements: String) -> Data {
            Data("""
            0\u{82}<?xml version="1.0" encoding="UTF-8"?>
            <plist version="1.0"><dict>
            <key>ExpirationDate</key><date>\(now.addingTimeInterval(6.5 * 86_400).ISO8601Format())</date>
            <key>Entitlements</key><dict>\(entitlements)</dict>
            <key>TeamIdentifier</key><array><string>A1B2C3D4E5</string></array>
            </dict></plist>\u{0}\u{31}
            """.utf8)
        }
        func signing(_ running: String, team: String? = "A1B2C3D4E5") -> [PhoneTestReading] {
            PhoneTestInstallation.signing(JarvisBundleFacts(running: running, built: "org.example.helper", team: team), profile: profile(""), now: now)
        }
        #expect(signing("org.example.helper").word("id_form") == "as_built")
        #expect(signing("org.example.helper").number("days_left") == 6.5)
        #expect(signing("org.example.helper.A1B2C3D4E5").word("id_form") == "with_team")
        #expect(signing("com.somebody.renamed").word("id_form") == "other")
        #expect(PhoneTestInstallation.signing(JarvisBundleFacts(running: "a", built: "", team: nil), profile: nil, now: now).word("days_left") == "none")

        let system = { (name: String) in ["kern.max_task_pmem": 3_376, "kern.entitled_max_task_pmem": 6_144][name] }
        let key = "<key>com.apple.developer.kernel.increased-memory-limit</key>"
        let raised = PhoneTestInstallation.memoryLimits(profile: profile(key + "<true/>"), system: system)
        #expect(raised.flag("entitlement") == true && raised.number("normal_limit_mb") == 3_376 && raised.number("raised_limit_mb") == 6_144)
        #expect(PhoneTestInstallation.memoryLimits(profile: profile(""), system: system).flag("entitlement") == false)
        let unknown = PhoneTestInstallation.memoryLimits(profile: Data("x".utf8)) { _ in nil }
        #expect(unknown.word("entitlement") == "unknown" && unknown.word("normal_limit_mb") == "none" && unknown.word("app_swap") == "unknown")
        #expect(PhoneTestInstallation.memoryLimits(profile: nil) { _ in 1 }.flag("app_swap") == true)

        let chip = PhoneTestInstallation.chip(engine: true) { name in
            ["hw.optional.arm.FEAT_DotProd": 1, "hw.optional.arm.FEAT_I8MM": 1, "hw.optional.arm.FEAT_SME": 0, "hw.optional.arm.sme_max_svl_b": 64][name]
        }
        #expect(chip.flag("dotprod") == true && chip.flag("i8mm") == true && chip.flag("sme") == false && chip.flag("sme2") == false)
        #expect(chip.number("sme_bits") == 512 && chip.word("fast_cores") == "none")
    }

    // MARK: - The report

    static let repository = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    /// The reader's tests (Shell/scripts/tests/test_phone_test_report.py) read this file, and this
    /// test makes it, so the two halves cannot drift apart. To write it again after a change:
    /// JARVIS_WRITE_EXAMPLES=1 swift test --filter PhoneTestPartsTests/example
    @Test("the example the reader is tested with is what the test writes today")
    @MainActor
    func example() async throws {
        // What is expected of iOS (docs/research/iphone/cpu-limit.md).
        let phone = TestPhone("example", traits: PhoneTraits(limit: .perThread))
        defer { phone.cleanUp() }
        phone.open().test.start(ticked: ["limit"])
        _ = try await phone.untilDone()
        phone.counts = phone.countsLater
        await phone.life?.test.explainEndings()
        let report = try #require(phone.store.report())
        let file = Self.repository.appendingPathComponent("Shell/scripts/tests/phone-test-example.txt")
        if ProcessInfo.processInfo.environment["JARVIS_WRITE_EXAMPLES"] == "1" { try report.write(to: file, atomically: true, encoding: .utf8) }
        #expect(try String(contentsOf: file, encoding: .utf8) == report)
    }

    @Test("a report that is not finished, was the short run, or has steps of every kind says so in words")
    func words() throws {
        var record = PhoneTestRecord(startedAt: Date(timeIntervalSince1970: 1_797_000_000), quick: true, ticked: ["limit"],
                                     steps: [.phone, .memory, .banner, .work, .limitTwo])
        record.change(.phone) { $0.state = .done; $0.seconds = 0.2; $0.readings = [PhoneTestReading("model", version: "iPhone18,2")] }
        record.change(.memory) { $0.state = .done; $0.readings = [PhoneTestReading("free_mb", 3312.4), PhoneTestReading("read_ms", [12.25, 100.4])] }
        record.change(.banner) { $0.state = .skipped; $0.problem = .notAllowed }
        record.change(.work) { $0.state = .failed; $0.problem = .refused }
        let text = PhoneTestReport.text(record, pulse: nil)
        for part in ["iPhone18,2, 2026-12-", "UTC, 0 minutes", "short run: its numbers mean nothing", "The test is not finished", "free: 3312 MB", "read: 12.25, 100 ms",
                     "left out, it is not allowed on this iPhone", "not measured, the runner could not do it", "Processor limit, two threads: not reached",
                     #""step":"memory""#, #""free_mb":3312.4"#, #"{"end":5}"#] {
            #expect(text.contains(part), "\(part) is not in:\n\(text)")
        }
        #expect(text.split(separator: "\n").allSatisfy { $0.utf8.count < 2_000 })
    }
}

private extension Role {
    /// A role without a name of its own here, as icons have.
    static var icon2: Role { .other(name: "Icon") }
}
