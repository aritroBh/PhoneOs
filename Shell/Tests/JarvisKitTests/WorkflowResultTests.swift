import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("What a workflow's task answers: read by a condition, passed on by a notification (GAP-1, FLOW-1)", .timeLimit(.minutes(1)))
@MainActor
struct WorkflowResultTests {
    private nonisolated static let answer = "Two new messages from Ana, the last one: see you at eight"

    private func save(_ app: AppHarness, _ steps: [StepDraft], onFailure: OnFailure = .stop) throws -> Workflow {
        try app.library.save(WorkflowDraft(name: "Evening", steps: steps, onFailure: onFailure))
    }

    private func run(_ app: AppHarness, _ workflow: Workflow) async throws -> WorkflowOutcome {
        try await value(of: try app.runner.start(id: workflow.id, unasked: .schedule).get(), "the workflow")
    }

    /// From the second run on the task is replayed without the model, and its last words were
    /// "Done (saved routine).": a condition on them stopped the workflow, a notification had
    /// nothing to pass on.
    @Test("a task that Jarvis has learned is asked for its answer anew when a later step reads it")
    func learned() async throws {
        let runs = Shared(0)
        let app = AppHarness("result-learned", demoModel: { _ in
            // The first run does it step by step and is learned. In the second only the answer is
            // left to say.
            runs.change { $0 += 1; return $0 } == 1
                ? ScriptedModel(steps: DemoPhone.wifiOffScript) : ScriptedModel(steps: [.done("Wi-Fi is off again")])
        })
        defer { app.cleanUp() }
        let workflow = try save(app, [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
            StepDraft(kind: .stopUnless, condition: .lastSummaryContains, conditionText: "wi-fi is off"),
            StepDraft(kind: .notify, text: "Tonight", withResult: true),
        ])
        for _ in 1...2 { #expect(try await run(app, workflow).status == .succeeded) }
        #expect(app.notifier.posted.withLock { $0 } == ["Tonight: Wi-Fi is off", "Tonight: Wi-Fi is off again"])
        let second = try #require(app.history.first { $0.isWorkflow != true })
        #expect(second.modelCalls == 1 && second.steps >= 2, "learned, and asked once: \(second)")
    }

    @Test("a task whose answer nobody reads stays free when it is learned")
    func learnedAndNotRead() async throws {
        let app = AppHarness("result-unread")
        defer { app.cleanUp() }
        let workflow = try save(app, [StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "Wi-Fi is off")])
        for _ in 1...2 { #expect(try await run(app, workflow).status == .succeeded) }
        #expect(app.history.first { $0.isWorkflow != true }?.modelCalls == 0)
        #expect(app.notifier.notes.withLock { $0 } == [WorkflowNote("Wi-Fi is off"), WorkflowNote("Wi-Fi is off")])
    }

    @Test("the notification has the answer, a second text without it, and Jarvis itself shows all of it")
    func note() async throws {
        let app = AppHarness("result-note", demoModel: { _ in ScriptedModel(steps: [.done(Self.answer)]) })
        defer { app.cleanUp() }
        let workflow = try save(app, [StepDraft(kind: .runTask, text: "Look for new messages"),
                                      StepDraft(kind: .notify, text: "Messages", withResult: true)])
        #expect(try await run(app, workflow).status == .succeeded)
        let whole = "Messages: \(Self.answer)", open = "Messages: Open Jarvis to read it."
        #expect(app.notifier.notes.withLock { $0 } == [WorkflowNote(whole, openText: open)])
        #expect(app.runner.progress?.notes == [whole])
    }

    /// Messages is on "Step by step" from the start; the demo phone stands in for any app here.
    @Test("from an app that the owner is strict about, the answer stays in Jarvis", arguments: TrustLevelOption.allCases)
    func strict(level: TrustLevelOption) async throws {
        guard level != .denied else { return } // Nothing is read there at all.
        var settings = JarvisSettings()
        settings.appTrust = [AppTrust(bundleIdPrefix: DemoPhone.bundleId, name: "Demo", level: level)]
        let rules = ScriptedOwner.Rules(approve: Set([RiskCategory.none, .systemSetting, .unverified, .firstUse]))
        let app = AppHarness("result-strict-\(level)", rules: rules, settings: settings)
        defer { app.cleanUp() }
        let workflow = try save(app, [StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "Tonight", withResult: true)])
        #expect(try await run(app, workflow).status == .succeeded)
        let note = try #require(app.notifier.notes.withLock { $0 }.first)
        let open = "Tonight: Open Jarvis to read it."
        #expect(note == (level == .stepByStep ? WorkflowNote(open) : WorkflowNote("Tonight: Wi-Fi is off", openText: open)))
        #expect(app.runner.progress?.notes == ["Tonight: Wi-Fi is off"])
    }

    @Test("a task that did not work is said to have failed, without its reason")
    func failed() async throws {
        let app = AppHarness("result-failed", demoModel: { _ in ScriptedModel(steps: [.fail(reason: "The page said: \(Self.answer)")]) })
        defer { app.cleanUp() }
        let workflow = try save(app, [StepDraft(kind: .runTask, text: "Look for new messages"),
                                      StepDraft(kind: .notify, text: "Messages", withResult: true)], onFailure: .continue)
        #expect(try await run(app, workflow).status == .completedWithFailures)
        #expect(app.notifier.notes.withLock { $0 } == [WorkflowNote("Messages: That did not work.")])
    }

    @Test("a paired device that may not see the screen's words hears nothing of the answer")
    func pairedDevice() async throws {
        let r = RemoteHarness("result-remote", demoModel: { _ in ScriptedModel(steps: [.done(Self.answer)]) })
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        #expect(r.service.devices.first { $0.id == id }?.permissions.seeScreenText == false, "the scenario")
        let workflow = try save(r.base, [StepDraft(kind: .runTask, text: "Look for new messages"),
                                         StepDraft(kind: .notify, text: "Messages", withResult: true)])
        r.service.refreshCatalog()
        try c.sendUnchecked(.runWorkflow(id: workflow.id))
        try await eventually("the notification") { !r.base.notifier.notes.withLock { $0 }.isEmpty }
        try await eventually("the end") { r.base.center.workflow == nil }
        try await eventually("the device hears of the end") { c.received.contains { "\($0)".contains("completed") || "\($0)".contains("success") } }
        #expect(!"\(c.received)".contains("Ana"), "\(c.received)")
    }

    @Test("the body of a notification: the answer only where iOS hides it on a locked phone; a percent sign arrives")
    func body() {
        let note = WorkflowNote("Weather: 12 degrees, 70% rain", openText: "Weather: Open Jarvis to read it.")
        #expect(note.body(isHiddenWhileLocked: true) == "Weather: 12 degrees, 70%% rain")
        #expect(note.body(isHiddenWhileLocked: false) == "Weather: Open Jarvis to read it.")
        #expect(WorkflowNote("Drink 100%").body(isHiddenWhileLocked: false) == "Drink 100%%")
    }

    /// Only a Mac compiles the adapter. It must ask iOS for the setting and take nothing but
    /// "When Unlocked" for hidden.
    @Test("the app's adapter takes only \u{201C}When Unlocked\u{201D} for hidden")
    func adapter() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis/Platform/WorkflowNotifications.swift")
        let source = try String(contentsOf: app, encoding: .utf8)
        #expect(source.contains("content.body = note.body(isHiddenWhileLocked: settings.showPreviewsSetting == .whenAuthenticated)"))
        #expect(!source.contains("note.text"), "the whole text goes past the rule")
    }

    @Test("the form keeps the switch through saving, and warns when no task runs before it")
    func form() throws {
        let app = AppHarness("result-form")
        defer { app.cleanUp() }
        let draft = StepDraft(kind: .notify, text: "Weather", withResult: true)
        #expect(StepDraft(draft.core) == draft && draft != StepDraft(kind: .notify, text: "Weather"))
        let saved = try save(app, [draft])
        #expect(saved.steps == [.notify(text: "Weather", withResult: true)])
        #expect(app.library.warnings(for: saved).map { FormProblem.warning($0) { _ in nil } }
            == ["Step 1: No task runs before it, so there is no result to say."])
        // The other kinds keep it only while the form is open.
        var task = draft
        task.kind = .runTask
        #expect(task.core == .runTask(text: "Weather", onScreen: false))
    }
}
