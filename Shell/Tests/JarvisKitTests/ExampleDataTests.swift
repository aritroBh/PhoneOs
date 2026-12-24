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
        let run = try #require(history.first { $0.isWorkflow == true })
        #expect(run.sessionIds?.allSatisfy { id in history.contains { $0.id == id && $0.isWorkflowSession } } == true)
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
        #expect(owner.questions == ["Which network should be off tonight?"])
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
        frames.isShown = true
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
}
