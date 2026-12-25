import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The example data and the demo phone's extra abilities, which put the app in the states the
/// screen gallery (a simulator test) takes pictures of.
@Suite("Example data and demo states for the screen gallery", .timeLimit(.minutes(1)))
struct ExampleDataTests {
    private func tempDirectory() -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-examples-\(UUID().uuidString)")
    }

    @Test("the example backup opens with its passphrase and has something for every part of the restore sheet")
    @MainActor
    func exampleBackup() async throws {
        let phone = BackupPhone()
        defer { phone.cleanUp() }
        let restore = BackupRestore(service: phone.service) {}
        await restore.open(.success(try await ExampleBackup.make()))
        #expect(restore.step == .passphrase)
        await restore.unlock(ExampleBackup.passphrase)
        guard case .preview(let preview) = restore.step else { Issue.record("\(restore.step)"); return }
        #expect(preview.skills.count == 4 && preview.workflows.count == 4 && preview.routines.count == 2)
        #expect(preview.pastTasks == ExampleData.history(now: Date()).count && preview.notes.isEmpty)
        let settings = try #require(preview.settings)
        #expect(Set(settings.filter { !$0.loosens }.map(\.id)) == ["never.payment", "never.purchase", "max_minutes"])
        #expect(settings.filter(\.loosens).count == 3, "\(settings.map(\.id))")
        await restore.restore()
        #expect({ if case .done = restore.step { true } else { false } }(), "\(restore.step) \(restore.problem ?? "")")
    }

    @Test("the core accepts every example: skills of each kind, workflows of each trigger, every result in the history")
    func examplesLoad() throws {
        let paths = JarvisPaths(directory: tempDirectory())
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        try ExampleData.write(to: paths)

        let skills = SkillLibrary(fileURL: paths.skills)
        #expect(skills.loadIssues.isEmpty, "\(skills.loadIssues)")
        #expect(Set(skills.skills.map(\.kind)) == [.written, .learned, .builtIn])
        #expect(skills.skills.contains { !$0.enabled })
        #expect(skills.skills.contains { !$0.params.isEmpty }, "one skill asks for a value")

        let workflows = WorkflowLibrary(fileURL: paths.workflows, skills: skills)
        #expect(workflows.loadIssues.isEmpty, "\(workflows.loadIssues)")
        #expect(workflows.workflows.count == ExampleData.workflows.count)
        #expect(Set(workflows.workflows.map { TriggerDraft($0.trigger).kind }) == Set(TriggerDraft.Kind.allCases))
        let review = try #require(workflows.workflows.first { $0.name == "Weekly review" })
        #expect(!workflows.warnings(for: review).isEmpty, "the missing skill is warned about")

        let now = Date()
        let history = TaskHistoryStore(fileURL: paths.history).load()
        #expect(history.map(\.id) == ExampleData.history(now: now).map(\.id), "newest first, as written")
        #expect(Set(history.map(\.status)) == [.success, .failed, .cancelled, .blocked, .interrupted])
        // The steps told of a task are as many as its row says.
        let log = RunLogStore(paths: paths)
        for (id, lines) in ExampleData.logs {
            #expect(log.lines(for: id) == lines)
            let record = try #require(history.first { $0.id == id })
            #expect(record.stepsText == OwnerText.steps(lines.count { $0.kind == .step }), "\(id)")
        }
        let run = try #require(history.first { $0.isWorkflow == true })
        #expect(run.sessionIds?.allSatisfy { id in history.contains { $0.id == id && $0.isWorkflowSession } } == true)
    }

    @Test("the examples' schedule missed its last time only: one look puts a mark on its card and a line into Activity")
    @MainActor
    func exampleMissed() async throws {
        // At noon: at 7:35 the last time could still run.
        let noon = try #require(Calendar.current.date(bySettingHour: 12, minute: 0, second: 0, of: Date(timeIntervalSince1970: 1_797_000_000)))
        let app = AppHarness("examples-missed")
        defer { app.cleanUp() }
        try ExampleData.write(to: app.coordinator.paths, now: noon)
        let library = WorkflowLibrary(fileURL: app.coordinator.paths.workflows, skills: app.skills)
        let scheduler = WorkflowScheduler(library: library, stateURL: app.coordinator.paths.workflowSchedule)
        let time = LocalTime(date: noon)
        #expect(scheduler.tick(at: time, runner: WorkflowRunner(library: library, center: app.center)) == nil)
        #expect(scheduler.missedRuns(at: time).mapValues(\.count) == ["morning-note": 1])
        try await eventually("Activity has its line") { !scheduler.isTelling }
        #expect(app.history.filter { $0.didNotRun == true }.map(\.task) == ["Morning note"])
    }

    @Test("the longest texts are as long as the core allows")
    func longTexts() throws {
        let paths = JarvisPaths(directory: tempDirectory())
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        try ExampleData.writeLongTexts(to: paths)
        let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills))
        #expect(library.workflows.map(\.name) == [ExampleData.longTexts.name])
        // One character more in the question or the name and the core refuses it.
        var longer = ExampleData.longTexts
        longer.steps[0].text += "!"
        #expect(throws: WorkflowLibraryError.self) { try library.save(longer) }
        longer = ExampleData.longTexts
        longer.name += "!"
        #expect(throws: WorkflowLibraryError.self) { try library.save(longer) }
    }

    @Test("a demo task that starts with \"Ask me\" asks its question in words, then goes on")
    func askOwner() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let owner = FakeGate(answer: "The guest network")
        let outcome = await coordinator.run(task: "Ask me which network to turn off", settings: JarvisSettings(), human: owner) { _ in }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        // Before SEC-2 without the line that says where Jarvis is.
        #expect(owner.questions == ["Jarvis is in Demo Settings; what you answer may be entered there.\nWhich network should be off tonight?"])
        #expect(result.outcome.summary == "Wi-Fi is off")
    }

    @Test("a demo phone that can draw its screens gives the Live view pictures, never of a locked phone")
    func demoPictures() async throws {
        let picture = CapturedScreenshot(data: Data([1, 2, 3]), mimeType: "image/png", pixelWidth: 393, pixelHeight: 852)
        let drawn = Mutex<[Size]>([])
        let draw: DemoPhone.Picture = { _, size in
            drawn.withLock { $0.append(size) }
            return picture
        }
        #expect(try await DemoPhone().viewerScreenshot() == nil, "no picture without a way to draw one")
        #expect(try await DemoPhone(lockedPolls: 5, picture: draw).viewerScreenshot() == nil)
        #expect(drawn.withLock { $0.isEmpty })

        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let frames = ViewerFrameStore()
        frames.show(true, by: UUID())
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero,
                                            demoPicture: draw, viewerFrames: frames)
        var settings = JarvisSettings()
        settings.liveViewScreenshots = true
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: settings, human: FakeGate()) { _ in }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(frames.count > 0, "the Live view has pictures of the run")
        #expect(drawn.withLock { $0.allSatisfy { $0 == DemoPhone.screenSize } })
    }

    /// The gallery pictures the approval sheet with it.
    @Test("the long question is the longest one the core's tests know, word for word")
    func longQuestion() throws {
        let core = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("core/jarvis-safety/tests/fixtures/thirteenth_questions.txt")
        // Name, category, phone only, and the question as Rust prints a text.
        let questions = try String(contentsOf: core, encoding: .utf8).split(separator: "\n").compactMap { $0.split(separator: "\t").last }
            .map { $0.dropFirst().dropLast().replacingOccurrences(of: "\\\"", with: "\"") }
        let longest = try #require(questions.max { $0.count < $1.count })
        #expect(ExampleData.longQuestion.summary == longest)
        for row in ExampleData.longQuestion.rows { #expect(longest.contains(row.text), "\(row.text)") }
    }
}
