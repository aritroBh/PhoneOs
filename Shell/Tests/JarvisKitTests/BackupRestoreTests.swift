import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@MainActor
@Suite("Backup: the restore sheet, step by step", .timeLimit(.minutes(1)), .serialized)
struct BackupRestoreTests {
    @MainActor
    private final class Phones {
        let old = BackupPhone(), new = BackupPhone()
        var changed = 0
        private(set) lazy var restore = BackupRestore(service: new.service) { [unowned self] in changed += 1 }
        func cleanUp() { old.cleanUp(); new.cleanUp() }
    }

    private func preview(_ restore: BackupRestore) throws -> BackupPreview {
        guard case .preview(let preview) = restore.step else { throw WrongStep(step: "\(restore.step)") }
        return preview
    }
    private struct WrongStep: Error { var step: String }

    @Test("passphrase, preview, restore, done; nothing on the phone changes before the last touch")
    func allTheWay() async throws {
        let phones = Phones()
        defer { phones.cleanUp() }
        let (new, restore) = (phones.new, phones.restore)
        try phones.old.fill(21)
        let empty = new.everything
        #expect(restore.step == .opening)
        await restore.open(.success(try await phones.old.backup(protection: .passphrase(BackupPhone.passphrase))))
        #expect(restore.step == .passphrase && restore.problem == nil)
        await restore.unlock("not the passphrase")
        #expect(restore.step == .passphrase && restore.problem == BackupProblem.file(.WrongPassphrase).message && !restore.isUnlocking)
        await restore.unlock(BackupPhone.passphrase + "\n")
        #expect(restore.problem == nil)
        let preview = try preview(restore)
        #expect(preview.skills.count == phones.old.skills.skills.count)
        #expect(new.everything == empty && phones.changed == 0)

        await restore.restore()
        guard case .done(let result) = restore.step else { throw WrongStep(step: "\(restore.step)") }
        #expect(result.skills.map(\.id) == new.skills.skills.map(\.id) && !result.skills.isEmpty && result.routines == 0)
        #expect(phones.changed == 1)
        // Another touch does nothing more.
        let once = new.everything
        await restore.restore()
        await restore.unlock(BackupPhone.passphrase)
        await restore.open(.success(Data()))
        #expect(restore.step == .done(result) && new.everything == once && phones.changed == 1)
    }

    @Test("a file without a passphrase goes straight to the preview; a file that cannot be used ends it")
    func otherFiles() async throws {
        let phones = Phones()
        defer { phones.cleanUp() }
        try phones.old.fill(22)
        await phones.restore.open(.success(try await phones.old.backup()))
        _ = try preview(phones.restore)

        let good = try await phones.old.backup()
        let bad: [(Result<Data, BackupProblem>, BackupProblem)] = [
            (.success(Data("hello".utf8)), .file(.NotABackup)), (.success(good.prefix(good.count - 40)), .file(.CutShort)),
            (.failure(.file(.TooLarge)), .file(.TooLarge)), (.failure(.storage("No such file.")), .storage("No such file.")),
        ]
        for (file, problem) in bad {
            let restore = BackupRestore(service: phones.new.service) { Issue.record("nothing changed") }
            await restore.open(file)
            #expect(restore.step == .ended(problem.message))
            await restore.restore()
            await restore.unlock(BackupPhone.passphrase)
            #expect(restore.step == .ended(problem.message))
        }
    }

    @Test("a phone that changed gets a new preview, and what loosens has to be switched on again")
    func outdated() async throws {
        let phones = Phones()
        defer { phones.cleanUp() }
        let (old, new, restore) = (phones.old, phones.new, phones.restore)
        try old.fill(23)
        var bold = old.gate.settings
        bold.relaxedCategories = [.delete]
        try old.gate.save(bold)
        await restore.open(.success(try await old.backup()))
        restore.choice.loosened = ["asks.delete"]
        restore.choice.routines = true
        restore.choice.pastTasks = false
        // The owner writes a skill of the same name meanwhile: the file's no longer arrives.
        let name = try #require(old.skills.skills.first).name
        try new.skills.save(SkillDraft(name: name, triggers: ["meanwhile"], instructions: "The phone's."))
        let before = new.everything
        await restore.restore()
        #expect(new.everything == before && phones.changed == 0)
        #expect(restore.problem == BackupProblem.outdated(try preview(restore)).message && restore.previews == 2)
        #expect(restore.choice.loosened.isEmpty && !restore.choice.routines && !restore.choice.pastTasks && restore.choice.skills)
        await restore.restore()
        guard case .done = restore.step else { throw WrongStep(step: "\(restore.step)") }
        #expect(!new.gate.settings.relaxedCategories.contains(.delete) && new.skills.skills.count == old.skills.skills.count)
        #expect(new.skills.skills.first { $0.name == name }?.instructions == "The phone's.")
    }

    @Test("settings from a file that let Jarvis do more take the owner, the rest does not (SEC-16)")
    func owner() async throws {
        for isThere in [false, true] {
            let phones = Phones()
            defer { phones.cleanUp() }
            let (old, new, restore) = (phones.old, phones.new, phones.restore)
            try old.fill(25)
            var bold = old.gate.settings
            bold.relaxedCategories = [.delete]
            try old.gate.save(bold)
            let file = try await old.backup()
            await restore.open(.success(file))
            let shown = try preview(restore)
            restore.choice.loosened = ["asks.delete"]
            new.owner.locks(isThere: isThere)
            // There is no way past the question.
            let opened = try await new.service.open(file, passphrase: nil)
            #expect(throws: BackupProblem.notOwner) { try new.service.restore(opened, shown: shown, choice: restore.choice) }
            #expect(new.owner.asked.isEmpty)

            let before = new.everything
            await restore.restore()
            #expect(new.owner.asked == [OwnerCheck.Reason.restore.text])
            if !isThere {
                #expect(new.everything == before && phones.changed == 0)
                #expect(restore.step == .preview(shown) && restore.problem == OwnerCheck.refusedText)
                restore.choice.loosened = []
                await restore.restore()
            }
            guard case .done = restore.step else { throw WrongStep(step: "\(restore.step) \(restore.problem ?? "")") }
            #expect(new.gate.settings.relaxedCategories == (isThere ? [.delete] : []) && new.owner.asked.count == 1)
            #expect(new.skills.skills.count == old.skills.skills.count)
        }
    }

    @Test("while a task runs, or when a save fails, nothing happens and it can be tried again")
    func again() async throws {
        let phones = Phones()
        defer { phones.cleanUp() }
        let (new, restore) = (phones.new, phones.restore)
        try phones.old.fill(24)
        await restore.open(.success(try await phones.old.backup()))
        let shown = try preview(restore)
        new.busy = true
        await restore.restore()
        #expect(restore.problem == BackupProblem.busy.message && restore.step == .preview(shown))
        new.busy = false
        new.files.setFault { _, _ in .full }
        await restore.restore()
        #expect(restore.problem?.hasSuffix("Nothing was changed.") == true && restore.step == .preview(shown))
        #expect(phones.changed == 0 && new.everything.values.allSatisfy(\.isEmpty))
        new.files.setFault { _, _ in nil }
        await restore.restore()
        guard case .done = restore.step else { throw WrongStep(step: "\(restore.step)") }
        #expect(restore.problem == nil && phones.changed == 1)
    }

    @Test("whether the choice changes anything")
    func choice() async throws {
        let phones = Phones()
        defer { phones.cleanUp() }
        try phones.old.write(BackupPhone.memory(routines: 2, seed: 1), to: phones.old.paths.memory)
        await phones.restore.open(.success(try await phones.old.backup()))
        let preview = try preview(phones.restore)
        #expect(preview.changesSomething && !preview.changesSomething(phones.restore.choice), "only routines, and they are off")
        phones.restore.choice.routines = true
        #expect(preview.changesSomething(phones.restore.choice))
    }
}

@MainActor
@Suite("Backup: what the preview lists, in words", .timeLimit(.minutes(1)))
struct BackupItemTests {
    @Test("skills, workflows and routines with how they start and what they do")
    func items() async throws {
        let old = BackupPhone(), new = BackupPhone()
        defer { old.cleanUp(); new.cleanUp() }
        try old.skills.save(SkillDraft(name: "Garden", summary: "Both beds", triggers: ["water the garden", "it is dry"],
                                       instructions: "Open Garden.\n\nWater it.", apps: ["com.example.garden"], confineToApps: true))
        try old.workflows.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(kind: .manual),
                                             steps: [StepDraft(kind: .runSkill, skillId: "garden"), StepDraft(kind: .notify, text: "Done")]))
        try old.write(BackupPhone.memory(routines: 1, seed: 1), to: old.paths.memory)
        let opened = try await new.service.open(try await old.backup(), passphrase: BackupPhone.passphrase)
        let preview = try new.service.preview(opened)
        func app(_ id: String) -> String { id == "com.apple.Preferences" ? "Settings" : id }
        func step(_ step: Step) -> String {
            switch step {
            case .runSkill(let id, _, _): preview.skillName(id) { _ in nil } ?? "?"
            case .notify(let text, _): text
            default: "?"
            }
        }
        let skill = try #require(preview.skillItems(appName: app).first)
        #expect(skill.name == "Garden" && skill.fate == .added)
        #expect(skill.lines == [
            "When you say \u{201C}water the garden\u{201D}, \u{201C}it is dry\u{201D}", "Only in com.example.garden", "Both beds", "Open Garden.\nWater it.",
        ])
        let workflow = try #require(preview.workflowItems(trigger: { _ in "Run by hand" }, step: step).first)
        #expect(workflow.name == "Evening" && workflow.lines == ["Run by hand", "1. Garden", "2. Done"])
        #expect(preview.routineItems(appName: app).map(\.name) == ["\u{201C}open page 1 0\u{201D}"])
        #expect(preview.routineItems(appName: app).first?.lines
            == ["In Settings", "1. Tap \u{201C}Page\u{201D} (in com.apple.Preferences)", "2. Let the model look whether it is done"])
        #expect(preview.skillName("garden") { _ in "The phone's" } == "The phone's")
    }

    /// "Only in Weather" must not stand alone when the skill may also read where the owner is (SEC-6).
    @Test("what a skill may use beside its apps is named, in the words of its own page")
    func tools() async throws {
        let old = BackupPhone(), new = BackupPhone()
        defer { old.cleanUp(); new.cleanUp() }
        let weather = ["com.apple.weather"]
        try old.skills.save(SkillDraft(name: "A", instructions: "x", apps: weather, confineToApps: true, tools: ["location_now", "clock_now"]))
        try old.skills.save(SkillDraft(name: "B", instructions: "x", apps: weather, tools: ["location_now"]))
        try old.skills.save(SkillDraft(name: "C", instructions: "x", apps: weather, confineToApps: true))
        try old.skills.save(SkillDraft(name: "D", instructions: "x", tools: ["location_now"]))
        let preview = try new.service.preview(try await new.service.open(try await old.backup(), passphrase: nil))
        let lines = preview.skillItems(appName: { _ in "Weather" }).map { $0.lines[1] }
        #expect(lines == ["Only in Weather, and may use: location_now, clock_now", "In Weather, and may use: location_now",
                          "Only in Weather", "May use: location_now"])
        #expect(preview.skills.map(\.skill.toolsLine) == ["location_now, clock_now", "location_now", "Only those of these apps", "location_now"])
    }

    @Test("a file's texts are cleaned, a line stays a line, and nothing is endless")
    func cleaned() {
        let item = BackupItem(id: 0, name: "Pay\u{202E}\nnow " + String(repeating: "x", count: 500), lines: ["a\u{200B}b\r\n\n\u{2066}c\u{2069}", "", String(repeating: "y ", count: 9_000)], fate: .here)
        #expect(item.name.hasPrefix("Pay now xxx") && item.name.count == 120)
        #expect(item.lines.count == 2 && item.lines[0] == "ab\nc" && item.lines[1].count <= 8_001 && item.lines[1].hasSuffix("…"))
    }

    @Test("counts and results read like sentences")
    func counts() {
        #expect(BackupText.holds(BackupContents(skills: 1, workflows: 0, routines: 7, pastTasks: 3, leftOut: []))
            == "Your settings, 1 skill, no workflows and 7 learned tasks.")
        #expect(BackupText.summary([.added, .here, .added, .phoneKept, .noRoom])
            == "2 new, 1 already here, 1 with another version here, which stays, 1 without room here")
        #expect(BackupText.summary([]) == "")
        #expect(BackupText.lines(BackupResult(settings: 1, skills: ["a", "b"].map { .init(id: $0, wasOn: true) }, workflows: [], routines: 3, pastTasks: 1))
            == ["1 setting was changed.", "2 skills were added, switched off.", "3 learned tasks were added.", "1 past task was added to Activity."])
        #expect(BackupText.lines(BackupResult()).isEmpty)
        for fate in [BackupFate.added, .here, .phoneKept, .noRoom] { #expect(!BackupText.words(fate).isEmpty) }
    }
}
