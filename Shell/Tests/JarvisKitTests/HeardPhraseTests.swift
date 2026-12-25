import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// "Hey Jarvis, goodnight" (GAP-9): a phrase that only the microphone heard starts its workflow or
/// its skill, as it does typed or confirmed with a touch. What runs is what the owner wrote down.
/// Who said the phrase nobody knows, so nothing they allowed in advance counts.
@Suite("A phrase after \"Hey Jarvis\" (GAP-9)", .timeLimit(.minutes(1)))
@MainActor
struct HeardPhraseTests {
    private static let approving = ScriptedOwner.Rules(approve: [.firstUse, .systemSetting], decline: [], yes: true)
    private static let goodnight = TriggerDraft(kind: .phrase, phrase: "goodnight")

    private func voice(_ name: String, rules: ScriptedOwner.Rules = Self.approving, gate: StartGate? = nil,
                       owners: JarvisSettings = JarvisSettings(), _ steps: [StepDraft],
                       _ body: (VoiceHarness) async throws -> Void) async throws {
        let h = VoiceHarness("heard-\(name)", rules: rules, settings: wakeOn(), gate: gate, asInTheApp: true, owners: owners)
        defer { h.cleanUp() }
        if !steps.isEmpty { try h.app.library.save(WorkflowDraft(name: "Night", trigger: Self.goodnight, steps: steps)) }
        await h.service.start()
        try await body(h)
    }

    /// Somebody says "Hey Jarvis, …".
    private func says(_ words: String, _ h: VoiceHarness) async throws {
        try await eventually("the wake word is armed") { h.wake.armed != nil && h.service.isSettled }
        h.pass(10_000)
        h.wake.hear("Hey Jarvis, \(words)")
    }

    private func isOver(_ h: VoiceHarness, _ last: String) async throws {
        try await eventually("the end is said") {
            h.app.center.workflow == nil && h.app.center.session == nil && h.synth.texts.last == last && h.service.isSettled
        }
    }

    /// "Good night." is how a recogniser writes it.
    @Test(arguments: ["goodnight", "Good night."]) func itStartsTheWorkflow(words: String) async throws {
        try await voice("workflow", [StepDraft(kind: .notify, text: "Sleep well")]) { h in
            try await says(words, h)
            try await isOver(h, "Done.")
            #expect(h.app.notifier.posted.withLock { $0 } == ["Sleep well"])
            #expect(h.synth.texts == ["On it.", "Done."])
            #expect(h.specs.isEmpty, "the phrase went to the model as a task: \(h.specs.map(\.text))")
            let entry = try #require(h.app.history.first)
            #expect(entry.isWorkflow == true && entry.heardByVoice == true && entry.requesterText == "by voice")
        }
    }

    /// The step's words are the owner's own and stay so. The questions they switched off, and the
    /// first-use question, are asked: a visitor can say "goodnight" too.
    @Test func itsStepsAskEverythingAnew() async throws {
        var owners = JarvisSettings(firstUseApproval: false)
        owners.setAsksBefore(.systemSetting, false)
        let step = StepDraft(kind: .runTask, text: "Turn off Wi-Fi")
        try await voice("asks", rules: .init(approve: [.firstUse, .systemSetting], decline: []), owners: owners, [step]) { h in
            // The owner starts it by hand: nothing is asked.
            let id = try #require(h.app.library.workflows.first?.id)
            _ = try await value(of: h.app.runner.start(id: id, unasked: nil).get(), "the owner's run")
            #expect(h.app.owner.confirmCategories.isEmpty && h.specs.last?.startedByVoice == false)
            // The microphone hears it.
            try await says("goodnight", h)
            try await isOver(h, "Done.")
            let asked = h.app.owner.confirmCategories
            #expect(asked.contains(.firstUse) || asked.contains(.systemSetting), "\(asked)")
            let spec = try #require(h.specs.last)
            #expect(spec.text == "Turn off Wi-Fi" && !spec.voice && spec.startedByVoice)
        }
    }

    /// Voice says that the owner is needed, hears "stop", and takes no "yes".
    @Test func aQuestionOfAStepAndAStop() async throws {
        try await voice("question", rules: .init(approve: [], decline: []), [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]) { h in
            try await says("goodnight", h)
            try await eventually("the question") { h.app.owner.broker.pending != nil }
            h.pass(200)
            try await eventually("voice says so") { h.synth.texts.last == "I need your approval on the phone." && h.service.isSettled }
            h.pass(10_000)
            h.recognizer.final("yes")
            try await eventually("heard") { h.service.heardWhileQuestionPending == 1 && h.service.isSettled }
            #expect(h.app.owner.broker.pending != nil && h.app.center.workflow != nil)
            try await eventually("the recogniser listens again") { h.recognizer.running != nil }
            h.recognizer.final("stop")
            try await isOver(h, "Stopped.")
            #expect(h.app.history.first?.status == .cancelled)
        }
    }

    /// "Ask you" is no question of a task.
    @Test func aQuestionOfTheWorkflowItself() async throws {
        let steps = [StepDraft(kind: .askOwner, text: "Lock the door?"), StepDraft(kind: .notify, text: "Locked")]
        try await voice("ask", rules: .init(yes: nil), steps) { h in
            try await says("goodnight", h)
            try await eventually("the question") { h.app.owner.broker.pending != nil }
            h.pass(200)
            try await eventually("voice says so") { h.synth.texts == ["On it.", "I need your approval on the phone."] && h.service.isSettled }
            guard case .yesNo(let id, _)? = h.app.owner.broker.pending else {
                Issue.record("no question")
                return
            }
            h.app.owner.broker.answerYesNo(id, yes: true)
            try await isOver(h, "Done.")
            #expect(h.app.notifier.posted.withLock { $0 } == ["Locked"])
        }
    }

    @Test func aStepThatFailsAndSomethingThatIsMissing() async throws {
        let declining = ScriptedOwner.Rules(approve: [], decline: [.firstUse, .systemSetting])
        var draft = WorkflowDraft(name: "Night", trigger: Self.goodnight, steps: [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "Sleep well"),
        ])
        draft.onFailure = .continue
        try await voice("part", rules: declining, []) { h in
            try h.app.library.save(draft)
            try await says("goodnight", h)
            try await isOver(h, "Done, but not every step worked.")
            #expect(h.app.notifier.posted.withLock { $0 } == ["Sleep well"])
        }
        let gate = StartGate()
        gate.block = StartGateTests.runnerMissing
        try await voice("missing", gate: gate, [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]) { h in
            try await says("goodnight", h)
            try await isOver(h, "I cannot start yet. The reason is on your phone.")
            #expect(gate.asked == [.voice] && h.app.history.isEmpty)
        }
    }

    /// Under the skill, and as strict as whatever else is heard.
    @Test func itRunsTheSkill() async throws {
        try await voice("skill", []) { h in
            // The demo phone's Settings is not one of its apps: under the skill nothing is touched there.
            try h.app.skills.save(SkillDraft(name: "Text Mom", triggers: ["network off"], instructions: "Turn off Wi-Fi.",
                                             apps: ["com.apple.MobileSMS"], confineToApps: true))
            try await says("network off", h)
            try await eventually("the task started") { h.specs.count == 1 }
            #expect(h.app.center.session?.skill?.name == "Text Mom" || h.app.history.first?.skillName == "Text Mom")
            #expect(h.specs.first?.voice == true)
            try await eventually("the end") { h.app.center.session == nil && h.synth.texts.count >= 2 && h.service.isSettled }
            #expect(h.app.history.first?.heardByVoice == true)
        }
    }

    /// Nobody is there to touch a sheet: what the owner would be asked first runs as plain words,
    /// and so does the phrase of a workflow that is off.
    @Test func whatNeedsAChoiceStaysPlainWords() async throws {
        try await voice("plain", [StepDraft(kind: .notify, text: "one")]) { h in
            try h.app.library.save(WorkflowDraft(name: "Night 2", trigger: Self.goodnight, steps: [StepDraft(kind: .notify, text: "two")]))
            try h.app.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello", "say hello"]))
            for (count, words) in ["goodnight", "say hello"].enumerated() {
                try await says(words, h)
                try await eventually("a plain task") { h.specs.count == count + 1 }
                #expect(h.specs.last?.text == words && h.specs.last?.voice == true && h.app.center.session?.skill == nil)
                h.app.center.cancelSession()
                try await eventually("it is over") { h.app.center.session == nil && h.service.isSettled }
            }
            #expect(h.app.notifier.posted.withLock { $0 }.isEmpty)
        }
    }

    /// Another run holds the phone.
    @Test func besideAnotherRunItIsRefused() async throws {
        try await voice("busy", rules: .init(approve: [], decline: []), [StepDraft(kind: .notify, text: "Sleep well")]) { h in
            let desk = AskDesk(workflows: h.app.library, center: h.app.center, runner: h.app.runner)
            guard case .success = h.app.center.start("Turn off Wi-Fi", unasked: nil) else {
                Issue.record("refused")
                return
            }
            #expect(desk.startSpoken("goodnight", origin: .voice, request: 1) == .busy)
            #expect(h.app.center.workflow == nil && h.app.notifier.posted.withLock { $0 }.isEmpty)
        }
    }
}
