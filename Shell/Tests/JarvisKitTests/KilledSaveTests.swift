import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Every file Jarvis writes, ended at every step of a save: by a kill before the step, a kill
// in the middle of a write, a power cut, a full disk and an I/O error.

private func directory(_ name: String) throws -> URL {
    let dir = scratchDirectory(name)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private func names(in dir: URL) -> [String] {
    ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).sorted()
}

/// One of Jarvis's files: how it is saved through a file layer, and what a fresh launch reads
/// from it (over the real disk).
struct SavedFile: Sendable, CustomTestStringConvertible {
    var name: String
    /// Saves content number `n` (0, 1, 2) the way the app does. Throws what the owner or the
    /// log would be told; `reports` is false for a store that says it by a property instead.
    var save: @Sendable (URL, Int, any FileLayer) async throws -> Void
    var reports = true
    /// What a fresh launch finds, as text.
    var content: @Sendable (URL) async -> String

    var testDescription: String { name }

    private static func record(_ n: Int) -> TaskRecord {
        TaskRecord(id: "r\(n)", task: "task \(n)", status: .success, summary: String(repeating: "s", count: 200), steps: n,
                   modelCalls: 0, durationMs: n, finishedAt: Date(timeIntervalSince1970: Double(1_000 + n)))
    }

    private static func skill(_ n: Int) -> SkillDraft {
        SkillDraft(id: "one", name: "Skill \(n)", summary: "s", triggers: ["do \(n)"], instructions: "Do it \(n).")
    }

    private static func workflow(_ n: Int) -> WorkflowDraft {
        WorkflowDraft(id: "one", name: "Flow \(n)", trigger: TriggerDraft(kind: .schedule, days: [.mon], hour: 7, minute: 30),
                      steps: [StepDraft(kind: .notify, text: "n\(n)")], onFailure: .stop)
    }

    private static let epoch: @Sendable () -> Date = { Date(timeIntervalSince1970: 0) }

    static let all: [SavedFile] = [
        SavedFile(name: "settings") { dir, n, files in
            try SettingsStore(fileURL: JarvisPaths(directory: dir).settings, files: files)
                .save(JarvisSettings(denyCategories: [.payment], maxSteps: 10 + n))
        } content: { dir in
            "\(SettingsStore(fileURL: JarvisPaths(directory: dir).settings).read())"
        },
        SavedFile(name: "memory") { dir, n, files in
            try await FileMemoryStore(fileURL: JarvisPaths(directory: dir).memory, files: files)
                .save(#"{"schema_version":1,"approved_apps":["com.example.\#(n)"]}"#)
        } content: { dir in
            "\(await FileMemoryStore(fileURL: JarvisPaths(directory: dir).memory).read())"
        },
        SavedFile(name: "history") { dir, n, files in
            _ = try TaskHistoryStore(fileURL: JarvisPaths(directory: dir).history, files: files).append(record(n))
        } content: { dir in
            "\(TaskHistoryStore(fileURL: JarvisPaths(directory: dir).history).read().value(or: []).map(\.id))"
        },
        SavedFile(name: "skills") { dir, n, files in
            try SkillLibrary(fileURL: JarvisPaths(directory: dir).skills, files: files, now: epoch).save(skill(n))
        } content: { dir in
            let library = SkillLibrary(fileURL: JarvisPaths(directory: dir).skills)
            return "\(library.skills.map(\.name)) \(library.loadIssues)"
        },
        SavedFile(name: "workflows") { dir, n, files in
            let paths = JarvisPaths(directory: dir)
            try WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills), files: files, now: epoch)
                .save(workflow(n))
        } content: { dir in
            let paths = JarvisPaths(directory: dir)
            let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills))
            return "\(library.workflows.map(\.name)) \(library.loadIssues)"
        },
        SavedFile(name: "schedule record", save: { dir, n, files in
            let scheduler = scheduler(dir, files)
            let workflow = Workflow(id: "one", name: "Flow", enabled: true, trigger: .manual, steps: [], onFailure: .stop,
                                    createdMs: 0, updatedMs: 0, runs: 0, lastRunMs: nil, lastOutcome: nil)
            scheduler.markFired(ScheduledFire(workflow: workflow, scheduledMinute: Int64(100 + n), localSlot: Int64(n)))
        }, reports: false, content: { dir in
            // Written again with sorted keys: the encoder is free to order them as it likes, and
            // newer Foundations do, differently each time.
            let file = try? JSONValue(parsing: Data(contentsOf: JarvisPaths(directory: dir).workflowSchedule)).encoded()
            return String(decoding: file ?? Data("none".utf8), as: UTF8.self)
                + " \(scheduler(dir, DiskFiles()).loadIssue ?? "no issue")"
        }),
        SavedFile(name: "audit log", save: { dir, n, files in
            RemoteAuditLog(fileURL: JarvisPaths(directory: dir).remoteAudit, files: files)
                .append(RemoteAuditRecord(at: Date(timeIntervalSince1970: Double(n)), device: nil, text: "entry \(n)", isWarning: false))
        }, reports: false, content: { dir in
            let log = RemoteAuditLog(fileURL: JarvisPaths(directory: dir).remoteAudit)
            return "\(log.entries.map(\.text)) \(log.loadIssue ?? "no issue")"
        }),
    ]

    private static func scheduler(_ dir: URL, _ files: any FileLayer) -> WorkflowScheduler {
        let paths = JarvisPaths(directory: dir)
        // The library is empty and never saved: its file is not part of this case.
        let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills))
        return WorkflowScheduler(library: library, stateURL: paths.workflowSchedule, files: files)
    }
}

@Suite("Killed at any step of a save", .timeLimit(.minutes(1)))
struct KilledSaveTests {
    /// The calls one save makes, on the second save (the file is there already).
    private func calls(of file: SavedFile) async throws -> [FaultyFiles.Call] {
        let dir = try directory("save-calls")
        defer { try? FileManager.default.removeItem(at: dir) }
        try await file.save(dir, 0, DiskFiles())
        let files = FaultyFiles()
        try await file.save(dir, 1, files)
        return files.calls
    }

    @Test("the old or the new content, never a mixture, an empty file or a reset; and saving goes on afterwards",
          arguments: SavedFile.all)
    func everyStep(file: SavedFile) async throws {
        let calls = try await calls(of: file)
        #expect(calls.contains { if case .sync = $0 { true } else { false } }, "nothing is synced: \(calls)")
        #expect(calls.filter(\.changes).count >= 4, "write, sync, rename and the directory's sync: \(calls)")

        for fault in FaultyFiles.Fault.allCases {
            for step in 0...calls.count {
                let at = "\(file.name): \(fault) at \(step < calls.count ? "\(calls[step])" : "the end")"
                let dir = try directory("save-\(fault)-\(step)")
                defer { try? FileManager.default.removeItem(at: dir) }
                try await file.save(dir, 0, DiskFiles())
                let old = await file.content(dir)

                let files = FaultyFiles(fault, at: step)
                var failed = false
                do { try await file.save(dir, 1, files) } catch { failed = true }
                let after = await file.content(dir)

                let clean = try directory("save-new")
                defer { try? FileManager.default.removeItem(at: clean) }
                try await file.save(clean, 0, DiskFiles())
                try await file.save(clean, 1, DiskFiles())
                let new = await file.content(clean)
                #expect(old != new, "the case cannot tell old from new")
                #expect(after == old || after == new, "\(at): neither old nor new: \(after)")
                if file.reports, !failed, !files.isDead {
                    #expect(after == new, "\(at): reported as saved, but the old content is there")
                }
                #expect(!names(in: dir).contains { $0.contains("corrupt") }, "\(at): a good file was set aside")

                // The next launch saves as usual, and nothing of the broken save stays.
                try await file.save(dir, 2, DiskFiles())
                let next = await file.content(dir)
                #expect(next != after, "\(at): the next save changed nothing")
                StoredFile.removeLeftovers(in: dir)
                #expect(!names(in: dir).contains { $0.hasPrefix(".") }, "\(at): left behind \(names(in: dir))")
            }
        }
    }

    @Test("a save that fails leaves no second file behind (full disk, I/O error at every step)", arguments: SavedFile.all)
    func failedSaveCleansUp(file: SavedFile) async throws {
        let count = try await calls(of: file).count
        for fault in [FaultyFiles.Fault.full, .ioError] {
            for step in 0..<count {
                let dir = try directory("save-clean-\(step)")
                defer { try? FileManager.default.removeItem(at: dir) }
                try await file.save(dir, 0, DiskFiles())
                try? await file.save(dir, 1, FaultyFiles(fault, at: step))
                #expect(!names(in: dir).contains { $0.hasPrefix(".") }, "\(file.name), \(fault) at \(step): \(names(in: dir))")
            }
        }
    }

    @Test("a launch removes what killed saves left: this version's second files and the earlier versions' .dat.nosync files")
    func leftovers() throws {
        let dir = try directory("save-leftovers")
        defer { try? FileManager.default.removeItem(at: dir) }
        let kept = ["history.json", "history.json.corrupt-1", ".owner-file"]
        for name in kept + [".history.json.saving", ".dat.nosync2610.HlPz0n"] {
            try Data("the owner's words".utf8).write(to: dir.appendingPathComponent(name))
        }
        StoredFile.removeLeftovers(in: dir)
        #expect(names(in: dir) == kept.sorted())
    }
}
