import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// What Jarvis keeps of past tasks, and that the owner can delete them (PRIV-1, GAP-12).
@Suite("Past tasks: nothing private is kept, and each can be deleted", .timeLimit(.minutes(2)))
@MainActor
struct PastTasksTests {
    private nonisolated static let secrets = ["hunter22", "swordfish", "4111 1111 1111 1111", "4111111111111111"]
    private nonisolated static let words = [
        "Connect to CafeNet, the password is hunter22",
        "Connect to CafeNet with the password swordfish",
        "Add the card 4111 1111 1111 1111 to the shop",
    ]

    /// Every file below `dir`, by its name, that has one of `words` in it.
    private func files(in dir: URL, with words: [String]) -> [String] {
        let all = FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        return all.filter { url in
            guard let data = try? Data(contentsOf: url) else { return false }
            let text = String(decoding: data, as: UTF8.self)
            return words.contains { text.localizedCaseInsensitiveContains($0) }
        }.map(\.lastPathComponent).sorted()
    }

    private func names(in dir: URL) -> [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).sorted()
    }

    private func record(_ id: String, _ task: String, at seconds: Double = 0, _ change: (inout TaskRecord) -> Void = { _ in }) -> TaskRecord {
        var record = TaskRecord(id: id, task: task, status: .success, summary: "Done: \(id)", steps: 2, modelCalls: 1, durationMs: 1_000,
                                finishedAt: Date(timeIntervalSince1970: 1_800_000_000 + seconds))
        change(&record)
        return record
    }

    /// The core's own log in the memory's file: its tasks.
    private func logged(_ h: AppHarness) async -> [String] { await h.coordinator.memory().snapshot.log.map(\.task) }

    // MARK: - Nothing private

    @Test("a password or a card number in a task is in no file, while the task runs and afterwards", arguments: words)
    func secretsNotKept(_ words: String) async throws {
        // The question about deleting stays open: the task runs until it is stopped.
        let h = AppHarness("past-secret", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start("Delete my account. \(words)") else { Issue.record("refused"); return }
        try await eventually("the question") { h.owner.confirmCategories.contains(.delete) }
        // While it is written a second file is beside it.
        try await eventually("the file of the run") { names(in: h.coordinator.paths.running).count == 1 }
        #expect(files(in: h.dir, with: Self.secrets) == [], "while the task runs")
        h.center.cancelSession()
        _ = try await value(of: task, "the task")

        let kept = try #require(h.coordinator.ledger.records().first)
        #expect(kept.hidesWords == true)
        #expect(!Self.secrets.contains { kept.task.contains($0) || kept.summary.contains($0) }, "\(kept)")
        #expect(files(in: h.dir, with: Self.secrets) == [])
        // Nor does the list for the screen say it, or offer it as a task to start again.
        #expect(!kept.title.contains("redacted") && !Self.secrets.contains { kept.title.contains($0) }, "\(kept.title)")
        #expect(kept.titleNote != nil)
        #expect(!AskSuggestion.offered([kept], routines: [], memoryJSON: "").contains { $0.task == kept.task })
    }

    @Test("an answer does not say again what the words hide, nor does a step on the task's page")
    func answers() {
        let summary = "Connected to CafeNet with hunter22."
        let kept = record("a", Self.words[0]) { $0.summary = summary }.safeToKeep()
        #expect(kept.summary == "Connected to CafeNet with [redacted secret].")
        #expect(OwnerText.outcome(kept.summary) == "Connected to CafeNet with (hidden).")
        let lines = [RunLog.Line(kind: .question, text: "Is swordfish right?", note: "Approved by you"), RunLog.Line(kind: .step, text: "Tap “Wi-Fi”")]
        let safe = RunLog.safeToKeep(lines, of: Self.words[1])
        #expect(safe.map(\.text) == ["Is (hidden) right?", "Tap “Wi-Fi”"])
        #expect(safe.map(\.note) == ["Approved by you", nil])

        // An ordinary task is kept to the letter, a workflow has its name.
        let plain = record("b", "Turn off Wi-Fi") { $0.summary = "Your passcode is needed in Acme." }
        #expect(plain.safeToKeep() == plain)
        #expect(plain.title == "Turn off Wi-Fi" && plain.titleNote == nil)
        let run = record("c", "New password every month") { $0.isWorkflow = true }
        #expect(run.safeToKeep() == run)
        let hidden = record("d", "Use the password swordfish") { $0.summary = "I took it as the password." }.safeToKeep()
        #expect(hidden.title == "A private task")
        #expect(OwnerText.outcome(hidden.summary).contains("did not keep it"))
        #expect(hidden.safeToKeep() == hidden, "what is kept changes when it is looked at again")
    }

    @Test("what an earlier Jarvis kept as it was typed is masked at the next launch, also in the files")
    func olderFiles() throws {
        let dir = scratchDirectory("past-older")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        try FileManager.default.createDirectory(at: paths.running, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let old = Self.words.enumerated().map { record("old-\($0)", $1, at: Double(-$0)) } + [record("old-9", "Turn off Wi-Fi", at: -9)]
        try encoder.encode(old).write(to: paths.history)
        try encoder.encode(record("cut", Self.words[1], at: 9)).write(to: paths.running.appendingPathComponent("cut.json"))
        #expect(files(in: dir, with: Self.secrets) == ["cut.json", "history.json"])

        let ledger = TaskLedger(paths: paths, files: DiskFiles())
        let records = ledger.records()
        #expect(records.map(\.id) == ["cut", "old-0", "old-1", "old-2", "old-9"])
        #expect(records.map { $0.hidesWords == true } == [true, true, true, true, false])
        #expect(records.last?.task == "Turn off Wi-Fi")
        #expect(files(in: dir, with: Self.secrets) == [])
        #expect(TaskLedger(paths: paths, files: DiskFiles()).records() == records)
    }

    @Test("a file that cannot be written now still gives nothing private to the screens")
    func olderFileOnAFullDisk() throws {
        let dir = scratchDirectory("past-full")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode([record("old", Self.words[0])]).write(to: paths.history)
        let ledger = TaskLedger(paths: paths, files: FaultyFiles { _, call in if case .write = call { .full } else { nil } })
        #expect(ledger.records().map(\.hidesWords) == [true])
    }

    @Test("words with something hidden are neither offered again nor made a skill")
    func notOffered() {
        let kept = record("a", Self.words[2]).safeToKeep()
        let plain = record("b", "Turn off Wi-Fi", at: -1)
        #expect(AskSuggestion.recent([kept, plain], routines: [], memoryJSON: "").map(\.task) == ["Turn off Wi-Fi"])
        let asked = Mutex<[String]>([])
        let tasks = PromotableTasks { tasks, _, _ in
            asked.withLock { $0 = tasks }
            return Dictionary(uniqueKeysWithValues: tasks.map { ($0, "flow") })
        }
        #expect(tasks.find(in: [kept, plain], memoryJSON: "{}", routines: [], skills: []) == ["Turn off Wi-Fi": "flow"])
        #expect(asked.withLock { $0 } == ["Turn off Wi-Fi"])
    }

    // MARK: - Deleting

    @Test("a deleted task is gone from every file, what Jarvis learned from it stays, and no launch brings it back")
    func deleteOne() async throws {
        let h = AppHarness("past-delete", rules: ScriptedOwner.Rules(approve: [.firstUse, .delete]))
        defer { h.cleanUp() }
        for task in ["Turn off Wi-Fi", "Delete my account"] {
            guard case .success(let run) = h.center.start(task) else { Issue.record("refused"); return }
            guard case .finished(let spec, _) = try await value(of: run, "the task") else { Issue.record("not started"); return }
            h.coordinator.keepLog([RunLog.Line(kind: .step, text: "A step of \(task)")], of: spec)
        }
        let records = h.coordinator.ledger.records()
        #expect(records.map(\.task) == ["Delete my account", "Turn off Wi-Fi"])
        #expect(await logged(h).sorted() == ["Delete my account", "Turn off Wi-Fi"])
        let flows = await h.coordinator.memorySnapshot().flows
        #expect(flows.map(\.intentKey).contains("disable wifi"))

        try await h.coordinator.delete(records[1])
        #expect(h.coordinator.ledger.records().map(\.task) == ["Delete my account"])
        #expect(h.coordinator.log(of: records[1].id) == nil)
        #expect(h.coordinator.log(of: records[0].id) != nil)
        #expect(await logged(h) == ["Delete my account"])
        #expect(await h.coordinator.memorySnapshot().flows == flows, "deleting the task made Jarvis forget how to do it")
        #expect(files(in: h.dir, with: ["Turn off Wi-Fi"]).filter { $0 != "demo-memory.json" } == [])

        h.kill()
        let next = AppHarness("past-delete", relaunchOf: h)
        #expect(next.coordinator.ledger.records().map(\.task) == ["Delete my account"])
        // Once more is no matter, and somebody else's entry stays.
        try await next.coordinator.delete(records[1])
        #expect(next.coordinator.ledger.records().count == 1)
    }

    @Test("a workflow's run goes with its tasks, one of its tasks alone")
    func deleteWorkflow() async throws {
        let dir = scratchDirectory("past-workflow")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo)
        let run = record("run", "Goodnight") {
            $0.isWorkflow = true
            $0.workflowRunId = "run"
            $0.sessionIds = ["s1", "s2"]
        }
        let sessions = ["s1", "s2"].map { id in record(id, "Task \(id)") { $0.workflowRunId = "run" } }
        for record in sessions + [run, record("other", "Turn off Wi-Fi")] {
            coordinator.ledger.open(record)
            coordinator.ledger.close(record)
        }
        try await coordinator.delete(sessions[0])
        #expect(coordinator.ledger.records().map(\.id) == ["other", "run", "s2"])
        try await coordinator.delete(run)
        #expect(coordinator.ledger.records().map(\.id) == ["other"])
    }

    @Test("deleting all of them leaves no past task in any file; the one that runs stays")
    func deleteAll() async throws {
        let h = AppHarness("past-all", rules: ScriptedOwner.Rules(approve: [.firstUse]))
        defer { h.cleanUp() }
        guard case .success(let first) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        guard case .finished(let spec, _) = try await value(of: first, "the task") else { Issue.record("not started"); return }
        h.coordinator.keepLog([RunLog.Line(kind: .step, text: "Tap “Wi-Fi”")], of: spec)
        let paths = h.coordinator.paths
        // Damaged once, and set aside; cut off by an earlier launch.
        try Data("Turn off Wi-Fi [".utf8).write(to: paths.directory.appendingPathComponent("history.json.corrupt-1"))
        try Data("Turn off Wi-Fi [".utf8).write(to: paths.running.appendingPathComponent("x.json.corrupt-2"))

        guard case .success(let task) = h.center.start("Delete my account") else { Issue.record("refused"); return }
        try await eventually("the question") { h.owner.confirmCategories.contains(.delete) }
        try await h.coordinator.deleteAllTasks()
        #expect(h.coordinator.ledger.records() == [])
        #expect(files(in: h.dir, with: ["Turn off Wi-Fi"]).filter { $0 != "demo-memory.json" } == [])
        #expect(names(in: paths.running).count == 1, "the file of the task that runs is gone: \(names(in: paths.running))")

        h.center.cancelSession()
        _ = try await value(of: task, "the running task")
        #expect(h.coordinator.ledger.records().map(\.task) == ["Delete my account"])
        // The run saved the memory it had read before; what was deleted meanwhile is not in it.
        #expect(await logged(h) == [], "the core's log has what was deleted while a task ran")
        #expect(await h.coordinator.memorySnapshot().flows.count == 1, "a learned task is gone")
    }

    @Test("when it cannot be deleted the owner is told, and it is all still there")
    func notDeleted() async throws {
        let h = AppHarness("past-not-deleted")
        defer { h.cleanUp() }
        guard case .success(let run) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: run, "the task")
        let records = h.coordinator.ledger.records()
        h.files.setFault { _, call in if case .write = call { .full } else { nil } }
        await #expect(throws: (any Error).self) { try await h.coordinator.delete(records[0]) }
        h.files.setFault { _, _ in nil }
        #expect(h.coordinator.ledger.records() == records)
        #expect(TaskRecord.notDeleted(CocoaError(.fileWriteOutOfSpace)) == "This could not be deleted: No space left on this phone")
    }

    @Test("an entry that is not in the history file yet can be deleted too, and is not written later")
    func deleteUnsaved() async throws {
        let h = AppHarness("past-unsaved")
        defer { h.cleanUp() }
        h.files.setFault { _, call in if case .write(let name) = call, name.contains("history") { .full } else { nil } }
        guard case .success(let run) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: run, "the task")
        #expect(h.coordinator.ledger.problem != nil)
        let record = try #require(h.coordinator.ledger.records().first)
        try await h.coordinator.delete(record)
        #expect(h.coordinator.ledger.records() == [] && h.coordinator.ledger.problem == nil)
        h.files.setFault { _, _ in nil }
        h.coordinator.ledger.saveAgain()
        h.kill()
        #expect(AppHarness("past-unsaved", relaunchOf: h).coordinator.ledger.records() == [])
    }

    // MARK: - Allowed once

    @Test("what the owner allowed once is listed, and asked about again when they take it back")
    func askAgain() async throws {
        let h = AppHarness("past-allowed")
        defer { h.cleanUp() }
        guard case .success(let run) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: run, "the task")
        let app = OnceAllowed(kind: .app, name: DemoPhone.bundleId)
        var memory = await h.coordinator.memorySnapshot()
        #expect(OnceAllowed.all(in: memory) == [app])
        #expect(app.title { _ in "Demo Settings" } == "Demo Settings")

        try await h.coordinator.askAgain(about: app)
        memory = await h.coordinator.memorySnapshot()
        #expect(OnceAllowed.all(in: memory) == [] && memory.flows.count == 1)
        // The question is there again; the routine Jarvis has learned does not go round it.
        let before = h.owner.confirmCategories.filter { $0 == .firstUse }.count
        guard case .success(let again) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: again, "the task again")
        #expect(h.owner.confirmCategories.filter { $0 == .firstUse }.count == before + 1, "\(h.owner.confirmCategories)")
    }

    @Test("sites and tools are listed as well, in the owner's words")
    func allowedSitesAndTools() {
        let json = #"{"approved_apps":["com.apple.mobilenotes"],"approved_sites":["example.com"],"approved_tools":["clock_now"]}"#
        let all = OnceAllowed.all(in: MemorySnapshot(json: json))
        #expect(all.map(\.kind) == [.app, .site, .tool])
        #expect(all.map { $0.title { _ in "Notes" } }.prefix(2) == ["Notes", "example.com"])
        #expect(Set(all.map(\.id)).count == 3 && Set(all.map(\.detail)).count == 3)
    }

    @Test("the question before it says what goes and what stays")
    func texts() {
        #expect(record("a", "Turn off Wi-Fi").deletionText.hasSuffix("What Jarvis learned from it stays."))
        #expect(record("a", "Goodnight") { $0.isWorkflow = true }.deletionText.contains("with its tasks"))
        #expect(record("a", "Turn off Wi-Fi") { $0.requestedBy = "iPad" }.deletionText.contains("What devices did"))
        #expect(TaskRecord.deleteAllText.contains("your workflows stay"))
        #expect(OwnerText.masks.allSatisfy { OwnerText.masked("x \($0) y") == "x (hidden) y" })
    }
}
