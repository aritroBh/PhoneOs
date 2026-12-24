import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What the skill and workflow forms say when the core refuses them. Every message comes from
/// the core itself, so a message that changes there is noticed here.
@Suite("Refused forms, in the owner's words", .timeLimit(.minutes(1)))
struct FormProblemTests {
    private static func skillProblem(_ draft: SkillDraft) throws -> String {
        let dir = scratchDirectory("form-problem")
        defer { try? FileManager.default.removeItem(at: dir) }
        do {
            _ = try SkillLibrary(fileURL: dir.appendingPathComponent("skills.json")).save(draft)
            return "saved"
        } catch let error as SkillLibraryError {
            return error.ownerText
        }
    }

    private static func workflowProblem(_ draft: WorkflowDraft) throws -> String {
        let dir = scratchDirectory("form-problem")
        defer { try? FileManager.default.removeItem(at: dir) }
        let skills = SkillLibrary(fileURL: dir.appendingPathComponent("skills.json"))
        do {
            _ = try WorkflowLibrary(fileURL: dir.appendingPathComponent("workflows.json"), skills: skills).save(draft)
            return "saved"
        } catch let error as WorkflowLibraryError {
            return error.ownerText
        }
    }

    private static func long(_ count: Int) -> String { String(repeating: "a", count: count) }

    @Test("a refused skill says which part of the form and what to do", arguments: [
        (SkillDraft(name: "", triggers: ["hello"]), "The name is still empty."),
        (SkillDraft(name: long(61), triggers: ["hello"]), "The name is too long: at most 60 characters."),
        (SkillDraft(name: "a\u{200B}b", triggers: ["hello"]), "The name must be one line, without invisible characters."),
        (SkillDraft(name: "A", summary: long(201), triggers: ["hello"]), "“What it is for” is too long: at most 200 characters."),
        (SkillDraft(name: "A", triggers: ["hello"], instructions: long(2_001)), "“How to do it” is too long: at most 2000 characters."),
        (SkillDraft(name: "A", triggers: ["hello", long(121)]), "Phrase 2 is too long: at most 120 characters."),
        (SkillDraft(name: "A", triggers: (0..<13).map { "hello \($0)" }), "There can be at most 12 phrases."),
        (SkillDraft(name: "A", triggers: ["text {who"]), "“text {who”: a { has no } after it."),
        (SkillDraft(name: "A", triggers: ["text who}"]), "“text who}”: a } has no { before it."),
        // The name of the value is refused before the braces are looked at.
        (SkillDraft(name: "A", triggers: ["text {a{b}}"]),
         "The name in {a{b} can have small letters, digits and _, starts with a letter, and has at most 24 of them."),
        (SkillDraft(name: "A", triggers: ["say \"hi\" {who"]), "“say \"hi\" {who”: a { has no } after it."),
        (SkillDraft(name: "A", triggers: ["text {who} {who}"]), "“text {who} {who}”: {who} is there twice. Give each value its own name."),
        (SkillDraft(name: "A", triggers: ["text {Who Is}"]),
         "The name in {Who Is} can have small letters, digits and _, starts with a letter, and has at most 24 of them."),
        (SkillDraft(name: "A", triggers: ["please {who}"]),
         "“please {who}” needs a word of its own besides the values in braces and words like “please”."),
        (SkillDraft(name: "A", triggers: ["hello"], confineToApps: true),
         "To stay inside these apps, Jarvis needs at least one: choose an app, or switch that off."),
    ])
    func skill(draft: SkillDraft, text: String) throws {
        let said = try Self.skillProblem(draft)
        #expect(said == text)
    }

    @Test("a refused workflow says which step or part and what to do", arguments: [
        (WorkflowDraft(name: " ", steps: [StepDraft(kind: .notify, text: "x")]), "The name is still empty."),
        (WorkflowDraft(name: "W", steps: []), "Add at least one step."),
        (WorkflowDraft(name: "W", steps: (0..<25).map { StepDraft(kind: .notify, text: "\($0)") }), "There can be at most 24 steps."),
        (WorkflowDraft(name: "W", steps: [StepDraft(kind: .notify, text: "x"), StepDraft(kind: .askOwner, text: "")]), "Step 2 is still empty."),
        (WorkflowDraft(name: "W", steps: [StepDraft(kind: .runTask, text: long(501))]), "Step 1 is too long: at most 500 characters."),
        (WorkflowDraft(name: "W", steps: [StepDraft(kind: .runSkill)]), "Choose a skill for each step that runs one."),
        (WorkflowDraft(name: "W", steps: [StepDraft(kind: .stopUnless, condition: .lastSummaryContains, conditionText: "")]), "Step 1 is still empty."),
        (WorkflowDraft(name: "W", trigger: TriggerDraft(kind: .phrase, phrase: ""), steps: [StepDraft(kind: .notify, text: "x")]), "The phrase is still empty."),
        (WorkflowDraft(name: "W", trigger: TriggerDraft(kind: .phrase, phrase: "please"), steps: [StepDraft(kind: .notify, text: "x")]),
         "The phrase needs a word of its own, not only words like “please” and “the”."),
        (WorkflowDraft(name: "W", trigger: TriggerDraft(kind: .schedule, days: []), steps: [StepDraft(kind: .notify, text: "x")]), "Choose at least one day."),
        (WorkflowDraft(name: "W", trigger: TriggerDraft(kind: .external, key: "Arrive Home"), steps: [StepDraft(kind: .notify, text: "x")]),
         "The word for Shortcuts can have small letters, digits, dots, - and _, and at most 64 of them."),
    ])
    func workflow(draft: WorkflowDraft, text: String) throws {
        let said = try Self.workflowProblem(draft)
        #expect(said == text)
    }

    @Test("a workflow's warnings use the skills' names")
    func warnings() throws {
        let dir = scratchDirectory("form-problem")
        defer { try? FileManager.default.removeItem(at: dir) }
        let skills = SkillLibrary(fileURL: dir.appendingPathComponent("skills.json"))
        let text = try skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} {message}"]))
        let off = try skills.save(SkillDraft(name: "Lights out", triggers: ["lights out"]))
        try skills.setEnabled(false, id: off.id)
        let library = WorkflowLibrary(fileURL: dir.appendingPathComponent("workflows.json"), skills: skills)
        let draft = WorkflowDraft(name: "W", steps: [
            StepDraft(kind: .runSkill),
            StepDraft(kind: .runSkill, skillId: "gone"),
            StepDraft(kind: .runSkill, skillId: off.id),
            StepDraft(kind: .runSkill, skillId: text.id),
            StepDraft(kind: .runSkill, skillId: text.id, args: ["who": "Sam", "message": Self.long(501)]),
        ])
        let names = Dictionary(uniqueKeysWithValues: skills.skills.map { ($0.id, $0.name) })
        #expect(library.warnings(for: draft).map { FormProblem.warning($0) { names[$0] } } == [
            "Step 1: choose a skill.",
            "Step 2: this skill is not there any more. Choose another one.",
            "Step 3: the skill “Lights out” is switched off.",
            "Step 4: fill in “who” and “message” for the skill “Text someone”.",
            "Step 5: “message” is too long: at most 500 characters.",
        ])

        // A value that the skill does not take was the sixth step of the draft above. A form
        // now leaves such a value out when it is saved, so only a saved workflow has one, when
        // its skill was changed since; and saving it again is the way out.
        let greet = try skills.save(SkillDraft(name: "Greet", triggers: ["greet {who} {extra}"]))
        let saved = try library.save(WorkflowDraft(name: "Old", steps: [
            StepDraft(kind: .runSkill, skillId: greet.id, args: ["who": "Sam", "extra": "x"]),
        ]))
        var edited = SkillDraft(skill: greet)
        edited.triggers = ["greet {who}"]
        try skills.save(edited)
        #expect(library.warnings(for: saved).map { FormProblem.warning($0) { _ in "Greet" } } == [
            "Step 1: the skill “Greet” no longer asks for “extra”. Edit this workflow and save it: that leaves it out.",
        ])
    }

    @Test("waits and conditions that end every run are named with their step")
    func warningsOfTheRunItself() {
        let library = WorkflowLibrary(fileURL: scratchDirectory("form-warnings").appendingPathComponent("workflows.json"),
                                      skills: SkillLibrary(fileURL: scratchDirectory("form-warnings").appendingPathComponent("skills.json")))
        let draft = WorkflowDraft(name: "W", steps: [
            StepDraft(kind: .stopUnless, condition: .ownerSaidYes),
            StepDraft(kind: .wait, waitSeconds: 1_800), StepDraft(kind: .wait, waitSeconds: 1_800),
            StepDraft(kind: .stopUnless, condition: .lastSucceeded),
        ])
        #expect(library.warnings(for: draft).map { FormProblem.warning($0) { _ in nil } } == [
            "Step 1: No question is asked before it, so the workflow always stops here.",
            "Step 3: With this wait the waits take 60 minutes or more, and a workflow ends after 60 minutes.",
            "Step 4: No task runs before it, so the workflow always stops here.",
        ])
    }

    @Test("a question that decides nothing, and waits that leave no time: the line says what to do about it")
    func warningsOfAnAnswer() {
        let library = WorkflowLibrary(fileURL: scratchDirectory("form-answers").appendingPathComponent("workflows.json"),
                                      skills: SkillLibrary(fileURL: scratchDirectory("form-answers").appendingPathComponent("skills.json")))
        func lines(_ steps: [StepDraft]) -> [String] {
            library.warnings(for: WorkflowDraft(name: "W", steps: steps)).map { FormProblem.warning($0) { _ in nil } }
        }
        let ask = StepDraft(kind: .askOwner, text: "Text Sam that I walk?"), task = StepDraft(kind: .runTask, text: "Text Sam")
        #expect(lines([ask, task]) == [
            "Step 1: the next task runs also when you answer No. Add “Only continue if” with “You said yes” below this question.",
        ])
        #expect(lines([ask, ask, StepDraft(kind: .stopUnless, condition: .ownerSaidYes), task]) == [
            "Step 1: Jarvis asks the next question also when you answer No. Add “Only continue if” with “You said yes” below this question.",
        ])
        #expect(lines([ask, StepDraft(kind: .stopUnless, condition: .ownerSaidYes), task]).isEmpty)
        #expect(lines([StepDraft(kind: .wait, waitSeconds: 1_740), task, StepDraft(kind: .wait, waitSeconds: 1_740)]) == [
            "Step 3: The waits take 58 of the 60 minutes a workflow has, too much for its other steps.",
        ])
    }

    @Test("other refusals: a sentence, and nothing is left out of a message that is not known")
    func others() {
        #expect(FormProblem.text("no item with id \"x\"") == "It is not there any more.")
        #expect(FormProblem.text("the store is full (500 items)") == "There is no room for another one: 500 is the most.")
        #expect(FormProblem.text("skill \"x\" already replays this flow") == "There is already a skill for this task.")
        #expect(FormProblem.text("trigger \"text {a{b}}\": nested {") == "“text {a{b}}”: there is a { inside another one.")
        #expect(FormProblem.text("something new: 12") == "Something new: 12.")
        #expect(FormProblem.text("steps[1].ms: 1 to 5 milliseconds") == "Step 2: 1 to 5 milliseconds.")
        #expect(FormProblem.text("flow_keys: at most 16 entries") == "At most 16 entries.")
        #expect(FormProblem.text("") == "")
        #expect(FormProblem.text("trigger \"never closed") == "Trigger \"never closed.")
        #expect(FormProblem.warning("something else") { _ in nil } == "Something else.")
        #expect(SkillLibraryError.io("cannot write skills.json: no space").ownerText == "This was not saved. Cannot write skills.json: no space.")
        #expect(OwnerText.problem(WorkflowLibraryError.invalidWorkflow("name: must not be empty")) == "The name is still empty.")
        // The library's own error keeps the core's words.
        #expect(WorkflowLibraryError.invalidWorkflow("name: must not be empty").description == "name: must not be empty")
    }
}
