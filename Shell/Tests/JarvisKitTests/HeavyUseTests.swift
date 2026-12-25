import Foundation
import JarvisCore
import Observation
import Synchronization
import Testing
@testable import JarvisKit

// Jarvis stays quick with the files of a heavy user (`HeavyUse`). Counted here is work (reads,
// drawings, what is done on the main thread), never time: machines differ.

/// The file calls made on the main thread, while the app does something.
private final class MainThreadCalls: Sendable {
    private let seen = Mutex<[FaultyFiles.Call]>([])

    init(_ files: FaultyFiles) {
        files.before.withLock { hook in
            hook = { [weak self] call in if MainQueue.isCurrent { self?.seen.withLock { $0.append(call) } } }
        }
    }

    var calls: [FaultyFiles.Call] { seen.withLock { $0 } }
    func reset() { seen.withLock { $0 = [] } }
}

private func record(_ id: String, at: Double = 0, task: String = "t") -> TaskRecord {
    TaskRecord(id: id, task: task, status: .success, summary: "s", steps: 1, modelCalls: 1, durationMs: 1,
               finishedAt: Date(timeIntervalSince1970: at))
}

/// The entries as the file says them: its dates have no fractions of a second.
private func asSaved(_ records: [TaskRecord]) -> [TaskRecord] {
    records.map { entry in
        var saved = entry
        saved.finishedAt = Date(timeIntervalSince1970: entry.finishedAt.timeIntervalSince1970.rounded(.down))
        return saved
    }
}

@Suite("A heavy user's files: read once, away from the main thread", .timeLimit(.minutes(1)))
struct HeavyUseTests {
    @Test("the core accepts all of it: 200 skills, 100 workflows, 200 routines, 5,000 tasks, a full audit log")
    func dataLoads() async throws {
        let paths = JarvisPaths(directory: scratchDirectory("heavy"))
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        try HeavyUse.write(to: paths)
        let skills = SkillLibrary(fileURL: paths.skills)
        let workflows = WorkflowLibrary(fileURL: paths.workflows, skills: skills)
        #expect(skills.loadIssues.isEmpty && skills.skills.count == 200, "\(skills.loadIssues.prefix(3))")
        #expect(skills.skills.allSatisfy { $0.instructions.count > 1_500 })
        #expect(workflows.loadIssues.isEmpty && workflows.workflows.count == 100, "\(workflows.loadIssues.prefix(3))")
        #expect(RemoteAuditLog(fileURL: paths.remoteAudit).entries.count == 300)
        let coordinator = JarvisCoordinator(paths: paths, selection: .demo)
        #expect(coordinator.ledger.records().count == 5_000)
        let memory = await coordinator.memorySnapshot()
        #expect(memory.flows.count == 200 && memory.log.count == 100 && memory.approvedApps.count == 8)
        #expect(Set(memory.flows.map(\.id)).count == 200)
        // They are routines as this version keeps them: there is nothing to clean, and all of them
        // are on the owner's list with the owner's words.
        #expect(await coordinator.cleanMemory() == false)
        let listed = try await coordinator.routines()
        #expect(listed.count == 200 && listed[0].words.hasPrefix("Order number 199:") && listed[0].steps.count == 8, "\(listed[0])")
        // A routine of the file is one the core replays: the words of its task find it.
        let id = try #require(memory.flows.first { $0.intentKey == HeavyUse.routineKey(3) }?.id)
        #expect(SkillLibrary.learnedFlowIDs(forTasks: [HeavyUse.task(3)], memoryJSON: await coordinator.memoryJSON(), flowIDs: [id]) == [HeavyUse.task(3): id])
    }

    /// The count of the drawings at a launch (`tools/app-on-linux`) failed on Fridays between 01:01
    /// and 01:16: a workflow of these files was due and started.
    @Test("no workflow of these files is due while they are used, at whatever time that is")
    func nothingIsDue() throws {
        let friday = Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 25))!
        for hour in 0..<24 {
            let paths = JarvisPaths(directory: scratchDirectory("heavy-due"))
            defer { try? FileManager.default.removeItem(at: paths.directory) }
            let now = friday.addingTimeInterval(TimeInterval(hour * 3_600 + 300))
            try HeavyUse.write(to: paths, size: HeavyUse.Size(history: 1, routines: 1, audit: 1), now: now)
            let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills))
            let scheduler = WorkflowScheduler(library: library, catchUpMinutes: 15)
            for minutes in stride(from: 0, through: 30, by: 5) {
                let due = scheduler.due(at: LocalTime(date: now.addingTimeInterval(TimeInterval(minutes * 60))))
                #expect(due.isEmpty, "\(due.count) at \(hour):\(5 + minutes)")
            }
        }
    }

    @Test("a launch reads the history once, and not before the first screen; a finished task does not read it again to show it")
    @MainActor
    func historyIsReadOnce() async throws {
        let h = AppHarness("heavy-launch")
        defer { h.cleanUp() }
        try HeavyUse.write(to: h.coordinator.paths, size: HeavyUse.Size(history: 150, routines: 3, skills: 3, workflows: 1, audit: 3))
        // Another launch over these files: everything the app makes before it draws.
        let again = AppHarness("heavy-launch", relaunchOf: h)
        let reads = { again.files.calls.count { $0 == .read("history.json") } }
        #expect(reads() == 0, "the launch waits for the whole history")
        let first = again.coordinator.ledger.records()
        #expect(first.count == 150)
        #expect(again.coordinator.ledger.records() == first && again.coordinator.ledger.records() == first)
        #expect(reads() == 1)

        guard case .success(let task) = again.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        let afterRun = reads()
        #expect(afterRun <= 2, "the save itself reads once")
        let shown = again.coordinator.ledger.records()
        #expect(shown.count == 151 && shown.first?.task == "Turn off Wi-Fi")
        #expect(reads() == afterRun)
        #expect(asSaved(shown) == again.history, "what is shown is what the file says")
    }

    @Test("the kept history never shows an entry the file has lost, and none twice: many tasks, a full disk now and then, more than fit")
    func keptHistoryIsTheFile() throws {
        let paths = JarvisPaths(directory: scratchDirectory("ledger"))
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        let files = FaultyFiles()
        let ledger = TaskLedger(paths: paths, files: files)
        var closed: [String] = []
        for n in 0..<260 {
            // Every 7th and 8th save finds a full disk.
            let full = n % 20 == 7 || n % 20 == 8
            files.setFault { _, call in full && call == .write(".history.json.saving") ? .full : nil }
            let entry = record("r\(n)", at: Double(n))
            ledger.open(entry)
            ledger.close(entry)
            closed.append(entry.id)
            #expect((ledger.problem != nil) == full, "\(n)")
            guard n % 5 == 0 || full else { continue }
            let file = TaskHistoryStore(fileURL: paths.history).load().map(\.id)
            let shown = ledger.records().map(\.id)
            #expect(shown.first == entry.id)
            #expect(Set(shown).count == shown.count, "an entry twice at \(n)")
            // The entries that could not be saved yet, then exactly the file.
            let waiting = shown.prefix { !file.contains($0) }
            #expect(Array(shown.dropFirst(waiting.count)) == file, "\(n)")
            #expect(waiting.allSatisfy(closed.contains))
        }
        files.setFault { _, _ in nil }
        let last = ledger.records().map(\.id)
        #expect(last == Array(closed.reversed().prefix(200)), "the 200 newest, as the file keeps them")
        #expect(last == TaskHistoryStore(fileURL: paths.history).load().map(\.id))
    }

    @Test("a history file that somebody else replaced (a restored backup) or removed is read again at once")
    func replacedHistory() throws {
        let paths = JarvisPaths(directory: scratchDirectory("ledger-replaced"))
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        let ledger = TaskLedger(paths: paths, files: DiskFiles())
        for id in ["a", "b"] {
            ledger.open(record(id))
            ledger.close(record(id))
        }
        #expect(ledger.records().map(\.id) == ["b", "a"])
        // As many entries, so that not even the length of the file tells.
        try FileSwap.replace([paths.history.lastPathComponent: TaskHistoryStore.encoded([record("c"), record("a")])], in: paths)
        #expect(ledger.records().map(\.id) == ["c", "a"], "a task the file has lost is still shown")
        ledger.open(record("d"))
        ledger.close(record("d"))
        #expect(ledger.records().map(\.id) == ["d", "c", "a"])
        try FileManager.default.removeItem(at: paths.history)
        #expect(ledger.records().isEmpty)
        #expect(ledger.problem == nil)
    }

    @Test("a history that cannot be read yet is not taken for an empty one")
    func unreadableHistoryIsReadAgain() throws {
        let paths = JarvisPaths(directory: scratchDirectory("ledger-locked"))
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        _ = try TaskHistoryStore(fileURL: paths.history).append(record("old"))
        let files = FaultyFiles { _, call in call == .read("history.json") ? .ioError : nil }
        let ledger = TaskLedger(paths: paths, files: files)
        #expect(ledger.records().isEmpty)
        files.setFault { _, _ in nil }
        #expect(ledger.records().map(\.id) == ["old"])
    }

    @Test("the end of a task and of a workflow writes nothing on the main thread, and is saved when it is told")
    @MainActor
    func endsAreSavedOffMain() async throws {
        let h = AppHarness("heavy-end")
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "done"),
        ]))
        let main = MainThreadCalls(h.files)
        try h.skills.save(SkillDraft(name: "One", triggers: ["one"]))
        #expect(!main.calls.isEmpty, "this check sees the main thread: a save the owner waits for is made on it")

        main.reset()
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        #expect(main.calls.isEmpty, "\(main.calls)")

        // What is on the disk at the moment the end is told.
        let atTheEnd = Mutex<[TaskRecord]>([])
        let paths = h.coordinator.paths
        h.center.observe { event in
            if case .workflowFinished = event { atTheEnd.withLock { $0 = TaskHistoryStore(fileURL: paths.history).load() } }
        }
        guard case .success(let run) = h.runner.start(id: w.id) else { Issue.record("refused"); return }
        main.reset()
        _ = try await value(of: run, "the workflow")
        #expect(main.calls.isEmpty, "\(main.calls)")
        #expect(atTheEnd.withLock { $0.first?.isWorkflow } == true, "the end was told before it was saved")
        #expect(h.library.workflow(id: w.id)?.runs == 1)
        #expect(WorkflowLibrary(fileURL: paths.workflows, skills: h.skills).workflow(id: w.id)?.runs == 1)
    }

    @Test("a lock for a file lives as long as somebody uses the file: 50 runs leave none")
    @MainActor
    func locksGo() async throws {
        let h = AppHarness("heavy-locks")
        defer { h.cleanUp() }
        let paths = h.coordinator.paths
        for n in 0..<50 {
            let entry = record("r\(n)")
            h.coordinator.ledger.open(entry)
            h.coordinator.ledger.close(entry)
        }
        #expect(!StoredFile.isInUse(paths.running.appendingPathComponent("r1.json")))
        #expect(!StoredFile.isInUse(paths.history))
        let inside = StoredFile.exclusively(paths.history) {
            StoredFile.exclusively(paths.history) { StoredFile.isInUse(paths.history) }
        }
        #expect(inside)
        #expect(!StoredFile.isInUse(paths.history))
    }

    @Test("a value loaded beside the caller: making it does not hold the caller up, and whoever needs it waits for it")
    func loaded() async throws {
        let gate = DispatchSemaphore(value: 0)
        let made = Mutex(0)
        // Returns although `make` has not: it hangs until the gate opens.
        let loaded = Loaded { () -> Int in
            gate.wait()
            return made.withLock { $0 += 1; return $0 }
        }
        let waiting = (0..<4).map { _ in Task.detached { loaded.value } }
        #expect(made.withLock { $0 } == 0)
        gate.signal()
        for task in waiting { #expect(await task.value == 1) }
        #expect(loaded.value == 1 && made.withLock { $0 } == 1, "made once")
    }
}
