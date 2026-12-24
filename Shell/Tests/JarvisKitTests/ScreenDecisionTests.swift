import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What the screens show, decided here so that it can be tested without a phone. The numbers
/// are those of docs/reviews/2026-12-24/views.md.
@Suite("What the screens decide", .timeLimit(.minutes(1)))
struct ScreenDecisionTests {
    // MARK: UI-7, UI-11: which records Ask and Activity show

    private func record(_ task: String, id: String? = nil, workflow: Bool? = nil, run: String? = nil, sessions: [String]? = nil,
                        device: String? = nil, voice: Bool? = nil) -> TaskRecord {
        TaskRecord(id: id ?? task, task: task, status: .success, summary: "", steps: 1, modelCalls: 1, durationMs: 1, finishedAt: Date(),
                   isWorkflow: workflow, workflowRunId: run, workflowName: nil, sessionIds: sessions, requestedBy: device, heardByVoice: voice)
    }

    @Test("Ask offers the owner's own tasks again, each once; no workflow, no device's words, nothing heard")
    func suggestions() {
        let history = [
            record("Evening commute", workflow: true, run: "r1"), record("Turn off Wi-Fi", id: "s1", run: "r1"),
            record("Send the code 4711 to Tom", device: "iPad"), record("Play music", voice: true),
            record("Water the plants"), record("Water the plants", id: "again"), record("Call Anna"), record("Open Notes"), record("One more"),
        ]
        #expect(AskSuggestion.recent(history, routines: [], memoryJSON: "").map(\.task) == ["Water the plants", "Call Anna", "Open Notes"])
    }

    @Test("what a workflow's steps did stands under its entry, first to last")
    func workflowEntry() {
        let entry = record("Evening", id: "r1", workflow: true, run: "r1", sessions: ["a", "b"])
        let history = [entry, record("second", id: "b", run: "r1"), record("a task"), record("first", id: "a", run: "r1")]
        let rows = ActivityList(history).days.flatMap(\.rows)
        #expect(rows.map(\.record.task) == ["Evening", "a task"])
        #expect(rows.map { $0.sessions.map(\.task) } == [["first", "second"], []])
    }

    @Test("a workflow that was cut off still shows what its steps did")
    func cutOffWorkflow() {
        // The entry the next launch writes for such a run names no sessions.
        let entry = TaskRecord.unfinished(workflowRun: "r1", name: "Evening", origin: .owner, at: Date())
        let sent = record("Send 'On my way' to Anna", id: "a", run: "r1")
        let rows = ActivityList([entry, sent]).days.flatMap(\.rows)
        #expect(rows.map(\.record) == [entry] && rows.first?.sessions == [sent])
        // Without any entry the step stands on its own.
        #expect(ActivityList([sent]).days.flatMap(\.rows).map(\.record) == [sent])
    }

    // MARK: UI-5, UI-10: a heard request before Start

    private func heard(_ text: String) -> VoiceService.Transcript {
        VoiceService.Transcript(text: text, isFinal: true, needsConfirm: true, endpointed: false)
    }

    @Test("the owner's correction stays when the row comes back to the screen")
    func correctionStays() {
        var draft = TranscriptDraft()
        draft.show(heard("Tell Anna I land at five"))
        #expect(draft.text == "Tell Anna I land at five")
        draft.text = "Tell Anna I land at nine"
        draft.show(heard("Tell Anna I land at five"))
        #expect(draft.text == "Tell Anna I land at nine")
        draft.show(heard("Turn off Wi-Fi"))
        #expect(draft.text == "Turn off Wi-Fi", "a new request takes the row")
    }

    @Test("Start works up to the core's limit, counted as the core counts")
    @MainActor
    func limit() async throws {
        var draft = TranscriptDraft()
        #expect(draft.maxLength == Int(voiceTimings().maxRequestChars))
        #expect(!draft.canStart, "nothing to start")
        draft.text = String(repeating: "a", count: draft.maxLength)
        #expect(draft.canStart)
        // One character to a reader, seven to the core.
        let family = "👨‍👩‍👧‍👦"
        draft.text = String(repeating: "a", count: draft.maxLength - 1) + family
        #expect(draft.text.count == draft.maxLength && draft.isTooLong && !draft.canStart)
    }

    // MARK: UI-8: another skill for a workflow's step

    @Test("a step keeps only the values its skill asks for")
    func stepValues() throws {
        let dir = scratchDirectory("step-values")
        defer { try? FileManager.default.removeItem(at: dir) }
        let skills = SkillLibrary(fileURL: dir.appendingPathComponent("skills.json"))
        let text = try skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello"]))
        let leaving = try skills.save(SkillDraft(name: "Leaving work", triggers: ["leaving work"]))
        let library = WorkflowLibrary(fileURL: dir.appendingPathComponent("workflows.json"), skills: skills)

        var step = StepDraft(kind: .runSkill)
        step.choose(text)
        step.args["who"] = "Sam"
        step.choose(text)
        #expect(step.args == ["who": "Sam"], "the same skill again keeps them")
        step.choose(leaving)
        #expect(step.core == .runSkill(skillId: leaving.id, args: [:]))
        #expect(library.warnings(for: WorkflowDraft(name: "W", steps: [step])).isEmpty)

        // A value that the skill no longer asks for, in a workflow saved before.
        let saved = try library.save(WorkflowDraft(name: "Old", steps: [StepDraft(kind: .runSkill, skillId: leaving.id, args: ["who": "Sam"])]))
        #expect(!library.warnings(for: saved).isEmpty)
        #expect(library.warnings(for: WorkflowDraft(workflow: saved, skills: skills.skills)).isEmpty)
    }

    // MARK: UI-12: whose words "Run again" starts

    @Test("a run says when its words are not the owner's")
    func runAgain() {
        var live = LiveRun(requestedBy: "Anna's iPad")
        live.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom", remote: true))))
        #expect(live.requestedBy == "Anna's iPad")
        #expect(live.runAgainMark == "Asked for by Anna's iPad. If you tap Run again, Jarvis takes the words as yours.")
        var unnamed = LiveRun()
        unnamed.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom", remote: true))))
        #expect(unnamed.runAgainMark?.contains("a paired device") == true)
        var own = LiveRun(requestedBy: "an earlier device")
        own.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom"))))
        #expect(own.requestedBy == nil && own.runAgainMark == nil)
    }

    // MARK: UI-18: the end of a pairing

    @Test("a code that ran out is not called done because another device is paired")
    func pairingEnd() {
        #expect(PairingEnd.text(before: ["mac"], now: ["mac"]).hasPrefix("No device was added"))
        #expect(PairingEnd.text(before: [], now: []).hasPrefix("No device was added"))
        #expect(PairingEnd.text(before: ["mac"], now: []).hasPrefix("No device was added"))
        #expect(PairingEnd.text(before: ["mac"], now: ["mac", "ipad"]).hasPrefix("Done."))
    }
}
