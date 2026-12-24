import Dispatch
import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

private func directory(_ name: String) throws -> URL {
    let dir = scratchDirectory(name)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private func names(in dir: URL) -> [String] {
    ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).sorted()
}

@Suite("Damaged rules wait for the owner's review, also after a relaunch", .timeLimit(.minutes(1)))
@MainActor
struct RulesReviewTests {
    private func rules() -> JarvisSettings {
        JarvisSettings(denyCategories: [.payment], maxSteps: 7)
    }

    @Test("closed before the review: the next launch refuses tasks too; a changed rule is no review; the review ends it for good")
    func reviewSurvivesRelaunch() throws {
        let dir = try directory("review-relaunch")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).settings
        try Data("{broken".utf8).write(to: url)
        #expect(SettingsGate(store: SettingsStore(fileURL: url)).refusal != nil)
        // Jarvis is closed here, before the owner looked at the rules.
        let second = SettingsGate(store: SettingsStore(fileURL: url))
        let refusal = try #require(second.refusal, "the second launch runs tasks under the default rules, and nobody was asked")
        #expect(refusal.contains("settings.json.corrupt-"), "\(refusal)")
        // The owner changes one rule and closes Jarvis: the rest was not reviewed.
        try second.save(rules())
        #expect(second.refusal != nil)
        let third = SettingsGate(store: SettingsStore(fileURL: url))
        #expect(third.settings == rules(), "the changed rule was not kept")
        #expect(third.refusal != nil, "saving one rule counted as the review")
        third.acknowledgeReview()
        #expect(third.refusal == nil)
        let fourth = SettingsGate(store: SettingsStore(fileURL: url))
        #expect(fourth.refusal == nil, "asked again after the review")
        #expect(fourth.settings == rules())
    }

    @Test("a second damage after a review asks for a new review")
    func secondDamage() throws {
        let dir = try directory("review-second")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).settings
        for round in 1...2 {
            try Data("{broken \(round)".utf8).write(to: url)
            let gate = SettingsGate(store: SettingsStore(fileURL: url))
            #expect(gate.refusal != nil, "round \(round)")
            #expect(SettingsGate(store: SettingsStore(fileURL: url)).refusal != nil, "round \(round), after a relaunch")
            gate.acknowledgeReview()
            #expect(SettingsGate(store: SettingsStore(fileURL: url)).refusal == nil, "round \(round), reviewed")
        }
        #expect(names(in: dir).filter { $0.contains("corrupt") }.count == 2, "a damaged file is gone")
    }

    @Test("a review that cannot be written holds for this launch and is asked for again at the next")
    func reviewNotWritten() throws {
        let dir = try directory("review-full")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).settings
        try Data("{broken".utf8).write(to: url)
        let gate = SettingsGate(store: SettingsStore(fileURL: url, files: FaultyFiles { _, call in
            if case .write = call { .full } else { nil }
        }))
        #expect(gate.refusal != nil)
        gate.acknowledgeReview()
        #expect(gate.refusal == nil, "the owner reviewed the rules and is still refused")
        #expect(SettingsGate(store: SettingsStore(fileURL: url)).refusal != nil, "a review that was not saved was taken as done")
    }
}

@Suite("A failed save changes nothing in the skills and workflows", .timeLimit(.minutes(1)))
struct FailedLibrarySaveTests {
    private static func skill(_ name: String, id: String? = nil) -> SkillDraft {
        SkillDraft(id: id, name: name, summary: "s", triggers: [name.lowercased()], instructions: "x")
    }

    private static func flow(_ name: String) -> WorkflowDraft {
        WorkflowDraft(name: name, trigger: TriggerDraft(), steps: [StepDraft(kind: .notify, text: "hi")], onFailure: .stop)
    }

    @Test("skills: add, change, switch off and remove with a full disk: refused, and the list is what the file says")
    func skills() throws {
        let dir = try directory("skills-full")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).skills
        let files = FaultyFiles()
        let library = SkillLibrary(fileURL: url, files: files)
        let one = try library.save(Self.skill("Lights off"))
        files.setFault { _, call in if case .write = call { .full } else { nil } }

        let attempts: [(String, () throws -> Void)] = [
            ("add", { _ = try library.save(Self.skill("Door open")) }),
            ("change", { _ = try library.save(Self.skill("Lights on", id: one.id)) }),
            ("switch off", { try library.setEnabled(false, id: one.id) }),
            ("record a run", { try library.recordRun(id: one.id) }),
            ("remove", { _ = try library.remove(id: one.id) }),
        ]
        for (what, attempt) in attempts {
            #expect(throws: SkillLibraryError.self, "\(what) with a full disk was reported as saved") { try attempt() }
            #expect(library.skills == SkillLibrary(fileURL: url).skills, "\(what) was refused, but the list shows it as done")
        }
        // Room again: only what the owner does now is saved.
        files.setFault { _, _ in nil }
        try library.setEnabled(false, id: one.id)
        #expect(SkillLibrary(fileURL: url).skills.map { "\($0.name) \($0.enabled)" } == ["Lights off false"])
    }

    @Test("workflows: add, switch off and remove with a full disk: refused, and the list is what the file says")
    func workflows() throws {
        let dir = try directory("workflows-full")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        let skills = SkillLibrary(fileURL: paths.skills)
        let files = FaultyFiles()
        let library = WorkflowLibrary(fileURL: paths.workflows, skills: skills, files: files)
        let one = try library.save(Self.flow("Morning"))
        files.setFault { _, call in if case .write = call { .full } else { nil } }
        let attempts: [(String, () throws -> Void)] = [
            ("add", { _ = try library.save(Self.flow("Evening")) }),
            ("switch off", { try library.setEnabled(false, id: one.id) }),
            ("remove", { _ = try library.remove(id: one.id) }),
        ]
        for (what, attempt) in attempts {
            #expect(throws: WorkflowLibraryError.self, "\(what) with a full disk was reported as saved") { try attempt() }
            #expect(library.workflows == WorkflowLibrary(fileURL: paths.workflows, skills: skills).workflows,
                    "\(what) was refused, but the list shows it as done")
        }
        files.setFault { _, _ in nil }
        try library.setEnabled(false, id: one.id)
        #expect(WorkflowLibrary(fileURL: paths.workflows, skills: skills).workflows.map(\.enabled) == [false])
    }

    @Test("an entry the core could not load is still reported and kept after a failed save")
    func damagedEntryKept() throws {
        let dir = try directory("skills-full-damaged")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).skills
        try Data(SkillSeeds.damaged.utf8).write(to: url)
        let files = FaultyFiles { _, call in if case .write = call { .full } else { nil } }
        let library = SkillLibrary(fileURL: url, files: files)
        let issues = library.loadIssues
        #expect(!issues.isEmpty)
        #expect(throws: SkillLibraryError.self) { try library.save(Self.skill("Lights off")) }
        #expect(library.loadIssues == issues, "what loading reported is gone after a failed save")
        files.setFault { _, _ in nil }
        try library.save(Self.skill("Lights off"))
        #expect(try String(contentsOf: url, encoding: .utf8).contains("broken-entry"), "the damaged entry was dropped")
    }

    @Test("an empty skills or workflows file is damage, not \"no skills\": set aside and said", arguments: ["", "  \n"])
    func emptyFile(text: String) throws {
        let dir = try directory("empty-library")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        try Data(text.utf8).write(to: paths.skills)
        try Data(text.utf8).write(to: paths.workflows)
        let skills = SkillLibrary(fileURL: paths.skills)
        #expect(skills.loadIssues.contains { $0.contains("skills.json.corrupt-") }, "an emptied skills file reads as \"no skills\": \(skills.loadIssues)")
        let workflows = WorkflowLibrary(fileURL: paths.workflows, skills: skills)
        #expect(workflows.loadIssues.contains { $0.contains("workflows.json.corrupt-") }, "\(workflows.loadIssues)")
        #expect(names(in: dir).filter { $0.contains("corrupt") }.count == 2)
    }
}

@Suite("Two savers, and a save during a load", .timeLimit(.minutes(1)))
struct TwoSaversTests {
    private static func record(_ id: String) -> TaskRecord {
        TaskRecord(id: id, task: "t", status: .success, summary: "", steps: 1, modelCalls: 0, durationMs: 0,
                   finishedAt: Date(timeIntervalSince1970: 1))
    }

    @Test("two threads add to the history at once: every record is there")
    func historyAppends() async throws {
        let dir = try directory("two-savers")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).history
        let each = 40
        await withTaskGroup(of: Void.self) { group in
            for saver in 0..<4 {
                group.addTask {
                    let store = TaskHistoryStore(fileURL: url)
                    for n in 0..<each { _ = try? store.append(Self.record("\(saver)-\(n)")) }
                }
            }
        }
        #expect(TaskHistoryStore(fileURL: url).load().count == 4 * each)
    }

    @Test("a load that finds a damaged file never sets aside what a save writes meanwhile")
    func saveDuringLoad() async throws {
        let dir = try directory("save-during-load")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = JarvisPaths(directory: dir).history
        try Data("damaged".utf8).write(to: url)
        // The loader has read the damaged bytes and is about to rename the file: the saver
        // starts now, and the loader goes on once the save is done or cannot get in.
        let loaderHasRead = Latch()
        let saverIsDone = DispatchSemaphore(value: 0)
        let files = FaultyFiles()
        files.before.withLock {
            $0 = { call in
                guard case .rename = call else { return }
                loaderHasRead.release()
                _ = saverIsDone.wait(timeout: .now() + .milliseconds(200))
            }
        }
        let saver = Thread {
            _ = try? TaskHistoryStore(fileURL: url).append(Self.record("new"))
            saverIsDone.signal()
        }
        async let loaded: Void = { _ = TaskHistoryStore(fileURL: url, files: files).read() }()
        await loaderHasRead.hang()
        saver.start()
        await loaded
        try await waitUntil { TaskHistoryStore(fileURL: url).load().map(\.id) == ["new"] }
        #expect(names(in: dir).filter { $0.contains("corrupt") }.count == 1)
        #expect(try Data(contentsOf: dir.appendingPathComponent(#require(names(in: dir).first { $0.contains("corrupt") }))) == Data("damaged".utf8),
                "the new history was set aside as damaged")
    }
}
