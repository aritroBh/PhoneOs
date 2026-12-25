import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What becomes of a request typed on Ask, through the real core, task center and libraries.
@Suite("A request on Ask", .timeLimit(.minutes(1)))
@MainActor
struct AskDeskTests {
    private func desk(_ h: AppHarness) -> AskDesk { AskDesk(workflows: h.library, center: h.center, runner: h.runner) }

    /// APP-9 (review of 2026-12-24): the field was emptied before anybody asked whether the
    /// task could start, so a refused request had to be typed again.
    @Test("a refused request keeps its words and says why")
    func refusedKeepsWords() {
        let why = "Your rules file was damaged."
        let h = AppHarness("ask-refused", settingsProblem: { why })
        defer { h.cleanUp() }
        let answer = desk(h).ask("  Turn off Wi-Fi ")
        #expect(answer == .refused(StandingProblem(why, .rules)))
        #expect(answer.keepsWords)
        #expect(h.center.session == nil)
    }

    @Test("a request that starts leaves the field; a second one is refused and stays")
    func startedLeaves() {
        let h = AppHarness("ask-started")
        defer { h.cleanUp() }
        let first = desk(h).ask("Turn off Wi-Fi")
        #expect(first == .startedTask(note: nil))
        #expect(!first.keepsWords)
        #expect(h.center.session?.text == "Turn off Wi-Fi")
        // Was dropped without a word: a request while something runs was ignored.
        let second = desk(h).ask("Turn off Bluetooth")
        #expect(second == .refused(StandingProblem(TaskCenter.Refusal.busy)))
        #expect(second.keepsWords)
    }

    @Test("a phrase starts its workflow, a trigger its skill, and missing values are asked for")
    func routes() throws {
        let h = AppHarness("ask-routes")
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello", "say hello"]))
        try h.skills.save(SkillDraft(name: "Network off", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"),
                                         steps: [StepDraft(kind: .askOwner, text: "Ready?")]))
        let asked = desk(h).ask("say hello")
        guard case .askArguments(let candidate) = asked else {
            Issue.record("not asked for the value: \(asked)")
            return
        }
        #expect(!asked.keepsWords)
        #expect(candidate.skill.name == "Text someone")
        #expect(h.center.session == nil, "nothing starts before the values are there")

        #expect(desk(h).ask("goodnight") == .startedWorkflow)
        #expect(h.center.workflow?.name == "Night")
        #expect(desk(h).ask("network off") == .refused(StandingProblem("The workflow “Night” is running.", .busy)))
    }

    @Test("a skill's trigger runs the task under the skill")
    func skill() throws {
        let h = AppHarness("ask-skill")
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Network off", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        #expect(desk(h).ask("network off") == .startedTask(note: nil))
        #expect(h.center.session?.skill?.name == "Network off")
    }

    @Test("two skills with the same words: the owner chooses, and the words are taken")
    func choose() throws {
        let h = AppHarness("ask-choose")
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Network off at home", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.skills.save(SkillDraft(name: "Network off at work", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        let answer = desk(h).ask("network off")
        guard case .choose(let workflows, let skills) = answer else {
            Issue.record("not a choice: \(answer)")
            return
        }
        #expect(workflows.isEmpty && skills.count == 2)
        #expect(!answer.keepsWords, "the sheet has them")
        #expect(h.center.session == nil)
    }

    /// Skills and plain words run as tasks. Without a model the sheet for their values, or for
    /// the choice between them, would only lead to the refusal.
    @Test("without a model no sheet is put in the way of the refusal, but a workflow that needs none still can be chosen")
    func withoutModel() throws {
        let why = "No model is installed yet. Choose one in Control, On-device model."
        let h = AppHarness("ask-no-model", modelProblem: { why })
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello", "say hello"]))
        try h.skills.save(SkillDraft(name: "Network off at home", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.skills.save(SkillDraft(name: "Network off at work", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"),
                                         steps: [StepDraft(kind: .askOwner, text: "Ready?")]))
        try h.skills.save(SkillDraft(name: "Lights", triggers: ["goodnight"], instructions: "Turn the lights off."))
        for words in ["Turn off Wi-Fi", "say hello", "network off"] {
            #expect(desk(h).ask(words) == .refused(StandingProblem(why, .model)), "\(words)")
        }
        guard case .choose(let workflows, let skills) = desk(h).ask("goodnight") else {
            Issue.record("the workflow could run")
            return
        }
        #expect(workflows.map(\.name) == ["Night"] && skills.count == 1)
        #expect(h.center.session == nil && h.center.workflow == nil)
    }

    /// The same for whatever else a task needs; the setup's card says what it is.
    @Test("with the runner known to be missing no sheet opens; the words stay, and a start still looks for itself")
    func somethingMissing() async throws {
        let h = AppHarness("ask-missing", gate: StartGate(StartGateTests.runnerMissing))
        defer { h.cleanUp() }
        try h.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello", "say hello"]))
        try h.skills.save(SkillDraft(name: "Network off at home", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.skills.save(SkillDraft(name: "Network off at work", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        try h.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"),
                                         steps: [StepDraft(kind: .askOwner, text: "Ready?")]))
        try h.skills.save(SkillDraft(name: "Lights", triggers: ["goodnight"], instructions: "Turn the lights off."))
        let desk = AskDesk(workflows: h.library, center: h.center, runner: h.runner, isMissing: { true })
        for words in ["say hello", "network off"] { #expect(desk.ask(words) == .missing, "\(words)") }
        #expect(AskDesk.Answer.missing.keepsWords)
        guard case .choose = desk.ask("goodnight") else {
            Issue.record("the workflow could run")
            return
        }
        // Plain words go to the start, which looks now: the runner may be there by then.
        #expect(desk.ask("Turn off Wi-Fi") == .startedTask(note: nil))
        try await eventually("the start is refused") { h.center.session == nil }
        #expect(h.history.isEmpty)
    }

    @Test("nothing typed is nothing to refuse aloud")
    func empty() {
        let h = AppHarness("ask-empty")
        defer { h.cleanUp() }
        #expect(desk(h).ask(" \n ") == .refused(nil))
    }
}
