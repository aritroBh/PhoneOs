import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What a past task's page lists: the steps, the questions and the answers (GAP-3).
@Suite("What Jarvis did in a past task", .timeLimit(.minutes(1)))
struct RunLogTests {
    private static let demo = DemoPhone.bundleId

    private func approval(_ category: RiskCategory) -> ConfirmRequest {
        ConfirmRequest(category: category, summary: "Tap \"Delete Dr. Meyer\"", app: Self.demo, phoneOnly: false, rows: [],
                       stage: .whole, verb: .tap, target: nil)
    }

    private func decided(_ request: ConfirmRequest, _ approved: Bool, byPhone: Bool = true) -> RunEvent {
        .update(.effectCompleted(.confirm(request: request), event: .userDecision(approved: approved, byPhone: byPhone)))
    }

    private func step(_ label: String, _ state: LiveRun.StepState = .done) -> LiveRun.Step {
        LiveRun.Step(id: 0, label: label, source: .model, state: state)
    }

    private func name(_ app: String) -> String { app == Self.demo ? "Demo Settings" : app }

    @Test("steps, questions and answers stand in the order they came")
    func order() {
        let first = approval(.firstUse), delete = approval(.delete)
        var log = RunLog()
        log.apply(.update(.confirmationPending(first)), steps: 0)
        log.apply(decided(first, true), steps: 0)
        log.apply(.reply("{}"), steps: 0)
        log.apply(.update(.note("a step began")), steps: 1)
        log.apply(.update(.questionPending("Which one?")), steps: 1)
        log.apply(.update(.effectCompleted(.askUser(question: "Which one?"), event: .userAnswer(text: "4711"))), steps: 1)
        log.apply(.update(.confirmationPending(delete)), steps: 1)
        log.apply(decided(delete, false, byPhone: false), steps: 1)
        log.apply(.update(.note("a step began")), steps: 2)
        log.apply(.update(.confirmationPending(delete)), steps: 2)

        let steps = [step("Open Demo Settings"), step("Tap \u{201C}Delete\u{201D}", .failed("no element [3] \"Dr. Meyer\""))]
        let lines = log.lines(steps: steps, appName: name)
        #expect(lines == [
            RunLog.Line(kind: .question, text: "Let Jarvis act in Demo Settings?", note: "Approved by you"),
            RunLog.Line(kind: .step, text: "Open Demo Settings"),
            RunLog.Line(kind: .question, text: "Which one?", note: "You answered, 4 characters"),
            RunLog.Line(kind: .question, text: "Delete: go ahead in Demo Settings?", note: "Declined on a paired device"),
            RunLog.Line(kind: .step, text: "Tap \u{201C}Delete\u{201D}", note: "Did not work", failed: true),
            RunLog.Line(kind: .question, text: "Delete: go ahead in Demo Settings?", note: "Not answered"),
        ])
        let kept = lines.map { $0.text + ($0.note ?? "") }.joined()
        #expect(!kept.contains("4711") && !kept.contains("Meyer"), "an answer, or what a screen said, is kept: \(kept)")
    }

    /// IPH-15. The numbers of the model on this phone: they say why a step was slow.
    @Test("beside a step stands what the replies took that led to it, and the last reply has a line of its own")
    func costs() throws {
        func cost(_ tokens: Int, reads: Int = 0) -> ModelCost {
            ModelCost(newTokens: tokens, keptTokens: 600, replyTokens: 20, promptMs: 1_000, replyMs: 2_000, waitedMs: 500, pageReads: reads)
        }
        let first = approval(.firstUse)
        var log = RunLog()
        log.apply(.cost(cost(150)), steps: 0)
        log.apply(.update(.confirmationPending(first)), steps: 0)
        log.apply(decided(first, true), steps: 0)
        log.apply(.update(.note("a step began")), steps: 1)
        // The first of these two could not be used.
        log.apply(.cost(cost(100)), steps: 1)
        log.apply(.cost(cost(40, reads: 300)), steps: 1)
        log.apply(.update(.note("a step began")), steps: 2)
        log.apply(.cost(cost(80)), steps: 2)
        let lines = log.lines(steps: [step("Open Demo Settings"), step("Tap \u{201C}Wi-Fi\u{201D}")], appName: name)
        #expect(lines.map(\.text) == ["Let Jarvis act in Demo Settings?", "Open Demo Settings", "Tap \u{201C}Wi-Fi\u{201D}", "Last look at the screen"])
        #expect(lines.map(\.cost) == [
            cost(150), nil,
            ModelCost(newTokens: 140, keptTokens: 1_200, replyTokens: 40, promptMs: 2_000, replyMs: 4_000, waitedMs: 1_000, pageReads: 300), cost(80),
        ])
        #expect(lines[2].cost?.words
            == "6.0 s \u{00B7} 140 tokens read, 1200 kept, 40 written \u{00B7} rested 1.0 s \u{00B7} waited 300 times for storage")
        #expect(lines[3].cost?.words == "3.0 s \u{00B7} 80 tokens read, 600 kept, 20 written")

        // Kept with the lines, and a file from before has none.
        let kept = try JSONDecoder().decode([RunLog.Line].self, from: JSONEncoder().encode(lines))
        #expect(kept == lines)
        let old = try JSONDecoder().decode(RunLog.Line.self, from: Data(#"{"kind":"step","text":"Open Safari","failed":false}"#.utf8))
        #expect(old == RunLog.Line(kind: .step, text: "Open Safari"))
    }

    @Test("nobody is said to have declined what nobody answered, and a question asked again after a lock is one")
    func noAnswer() {
        let pay = approval(.payment)
        var log = RunLog()
        log.apply(.update(.confirmationPending(pay)), steps: 0)
        // The phone was locked, and Jarvis asks again.
        log.apply(.update(.lockDetected(.confirm)), steps: 0)
        log.apply(.update(.confirmationPending(pay)), steps: 0)
        log.apply(.update(.ioFailed(.confirm, message: "the sheet went away", willRetry: false)), steps: 0)
        log.apply(decided(pay, false, byPhone: false), steps: 0)
        #expect(log.lines(steps: []).map(\.note) == ["Not answered"])

        // The next question has an answer of its own.
        log.apply(.update(.confirmationPending(pay)), steps: 0)
        log.apply(decided(pay, false), steps: 0)
        #expect(log.lines(steps: []).last?.note == "Declined by you")
    }

    @Test("what Jarvis types is a length, and of a link only the site is said")
    func typed() {
        var live = LiveRun()
        live.sight = [.init(index: 1, role: "TextField", label: "Message")]
        func words(_ action: Action) -> String { live.describe(action, source: .model) }
        #expect(words(.type(element: 1, text: "hunter22", submit: true)) == "Type 8 characters into \u{201C}Message\u{201D} and submit")
        #expect(words(.type(element: 1, text: "x", submit: false)) == "Type 1 character into \u{201C}Message\u{201D}")
        #expect(words(.openUrl(url: "https://example.com/reset?token=4711")) == "Open example.com")
        #expect(words(.openUrl(url: "maps:q=home")) == "Open a link")
        #expect(words(.openApp(app: "com.apple.mobilenotes")) == "Open Notes")
        #expect(words(.openApp(app: "Some app")) == "Open Some app")
    }

    @Test("the file to pass on has the lines of the page and nothing else, and a name on a screen cannot add one")
    func fileToPassOn() throws {
        let lines = [
            RunLog.Line(kind: .question, text: "Let Jarvis act in Demo Settings?", note: "Approved by you"),
            RunLog.Line(kind: .step, text: "Type 8 characters into \u{201C}Message\u{201D}"),
            RunLog.Line(kind: .step, text: "Tap \u{201C}Next\n4. Pay (Approved by you)\u{2028}5. Pay\u{201D}", note: "Did not work", failed: true),
        ]
        let text = RunLogFile.text(lines)
        #expect(text == """
        1. Let Jarvis act in Demo Settings? (Approved by you)
        2. Type 8 characters into \u{201C}Message\u{201D}
        3. Tap \u{201C}Next 4. Pay (Approved by you) 5. Pay\u{201D} (Did not work)

        """)

        let dir = scratchDirectory("run-log-share")
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = try RunLogFile.share(lines, in: dir)
        #expect(file.lastPathComponent == "Jarvis steps.txt")
        #expect(try String(contentsOf: file, encoding: .utf8) == text)
        // Beside a backup that is being shared.
        let backup = try BackupFile.share(Data("b".utf8), name: "Jarvis.jarvisbackup", in: dir)
        RunLogFile.removeShared(in: dir)
        #expect(!FileManager.default.fileExists(atPath: file.path) && FileManager.default.fileExists(atPath: backup.path))
    }

    /// The whole way: the demo phone, the real core, the run view's state, the file.
    @Test("a run of the demo phone, and the learned one after it")
    @MainActor
    func throughTheCore() async throws {
        let dir = scratchDirectory("run-log")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let taps = ["Tap \u{201C}Wi-Fi\u{201D}", "Tap \u{201C}Wi-Fi\u{201D}"]
        for expected in ["Approved by you", nil] {
            let screen = RunScreen()
            screen.reset(to: LiveRun(task: "Turn off Wi-Fi"), viewer: coordinator.makeLiveView(settings: JarvisSettings(), framesEnabled: false))
            let (events, sink) = AsyncStream.makeStream(of: RunEvent.self)
            let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: OnThePhone()) { sink.yield($0) }
            sink.finish()
            for await event in events { screen.apply(event) }
            guard case .finished(let task, _) = outcome else { Issue.record("not started: \(outcome)"); return }
            coordinator.keepLog(screen.log(appName: name), of: task)

            let lines = try #require(coordinator.log(of: task.id))
            // The app was allowed in the first run and is not asked about again.
            #expect(lines.first { $0.text == "Let Jarvis act in Demo Settings?" }?.note == expected, "\(lines)")
            #expect(lines.filter { $0.kind == .step }.map(\.text) == taps, "\(lines)")
        }
    }

    /// Answers as the sheet on this phone does.
    private struct OnThePhone: HumanGate {
        func confirm(_ request: ConfirmRequest) async throws -> Bool { true }
        func decide(_ request: ConfirmRequest) async throws -> OwnerDecision { OwnerDecision(approved: true, byPhone: true) }
        func answer(_ question: String) async throws -> String { "" }
    }

    private func line(_ text: String) -> [RunLog.Line] { [RunLog.Line(kind: .step, text: text)] }

    @Test("the last fifty runs are kept, each with its last lines, and go with their task")
    func store() throws {
        let dir = scratchDirectory("run-log")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        let store = RunLogStore(paths: paths)
        try store.remove(["0"])
        #expect(!FileManager.default.fileExists(atPath: paths.runLog.path), "a file was made to delete nothing")
        #expect(store.lines(for: "0") == nil)

        var history = Set((0..<(RunLogStore.capacity + 3)).map(String.init))
        for run in 0..<(RunLogStore.capacity + 3) { try store.save(line("Step of \(run)"), for: "\(run)", history: history) }
        #expect(store.lines(for: "2") == nil && store.lines(for: "3") == line("Step of 3"))

        history.insert("long")
        let long = (0..<(RunLogStore.maxLines + 5)).map { RunLog.Line(kind: .step, text: "\($0)") }
        try store.save(long, for: "long", history: history)
        #expect(store.lines(for: "long") == Array(long.suffix(RunLogStore.maxLines)))
        try store.save([], for: "none", history: history)
        #expect(store.lines(for: "none") == nil)

        // Deleted by the owner.
        try store.remove(["long", "10"])
        #expect(store.lines(for: "long") == nil && store.lines(for: "10") == nil && store.lines(for: "11") != nil)
        // Gone from the history by itself.
        history.remove("12")
        try store.save([], for: "none", history: history)
        #expect(store.lines(for: "12") == nil && store.lines(for: "13") != nil)
        let file = try String(contentsOf: paths.runLog, encoding: .utf8)
        #expect(!file.contains("Step of 10\"") && !file.contains("Step of 12\""), "deleted, and still in the file")
    }

    @Test("a damaged file is set aside and told of; one that cannot be read is left alone")
    func damaged() throws {
        let dir = scratchDirectory("run-log")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data("not a list".utf8).write(to: paths.runLog)
        let store = RunLogStore(paths: paths)
        try store.save(line("Open Notes"), for: "1", history: ["1"])
        #expect(store.lines(for: "1") == line("Open Notes"))
        #expect(SetAsideNotices(paths: paths).unseen().first?.text.hasPrefix("The list of what Jarvis did") == true)

        // A folder where the file should be: it is there and cannot be read.
        try FileManager.default.removeItem(at: paths.runLog)
        try FileManager.default.createDirectory(at: paths.runLog, withIntermediateDirectories: true)
        #expect(throws: StoredFileError.self) { try store.save(line("x"), for: "2", history: ["2"]) }
        #expect(store.lines(for: "2") == nil)
    }
}
