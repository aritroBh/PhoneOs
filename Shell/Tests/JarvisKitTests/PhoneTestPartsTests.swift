import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// The parts of the phone test one by one: what may be written down, the pulse, the reasons for an
// end, the runner that can only do what is harmless, the fixed load, the report and its reader's
// example.

@Suite("Phone test: the parts", .timeLimit(.minutes(1)))
struct PhoneTestPartsTests {
    // MARK: - What may be written down

    @Test("only small words and version numbers are read back as text; everything else in a record is refused")
    func wordsAndVersions() throws {
        for word in ["ok", "rate_limited", "a1_b2"] { #expect(PhoneTestWord(stored: word) != nil) }
        for text in ["", "Mum", "hello world", "1a", "_a", "ä", "a-b", String(repeating: "a", count: 41)] {
            #expect(PhoneTestWord(stored: text) == nil, "\(text)")
        }
        for version in ["27.1", "iPhone18,2", "24B5055e", "0.1.0"] { #expect(PhoneTestVersion(version) != nil) }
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
        #expect(Array(PhoneTestStepID.allCases.suffix(4)) == PhoneTestStepID.allCases.filter(\.isTicked), "the risky ones come last")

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

    @Test("what the runner says about its start: three numbers in their order, and nothing else")
    func runnerStart() {
        let start = RunnerStart(processMs: 10, readyMs: 20, openedMs: 30)
        #expect(RunnerStart(environment: start.environment) == start)
        for text in ["", "1 2", "1 2 3 4", "3 2 1", "1 2 x", "-1 2 3", "1  3", String(repeating: "1", count: 70)] {
            #expect(RunnerStart(environment: [RunnerStart.environmentVariable: text]) == nil, "\(text)")
        }
        #expect(RunnerStart(environment: [:]) == nil)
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
        #expect(PhoneTestProcessor.secondsUsed() > 0)
    }

    @Test("a build without the engine cannot open a model, and says so instead of ending")
    func modelLoad() async {
        guard !localModelsBuiltIn() else { return }
        let load = PhoneTestModelLoad(path: "/nonexistent.gguf")
        await #expect(throws: LocalModelError.self) { try await load.prepare(threads: 2) }
        await load.finish()
    }

    // MARK: - The report

    static let repository = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    /// The reader's tests (Shell/scripts/tests/test_phone_test_report.py) read this file, and this
    /// test makes it, so the two halves cannot drift apart. To write it again after a change:
    /// JARVIS_WRITE_EXAMPLES=1 swift test --filter PhoneTestPartsTests/example
    @Test("the example the reader is tested with is what the test writes today")
    @MainActor
    func example() async throws {
        let phone = TestPhone("example")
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
