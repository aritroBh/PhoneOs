import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("What the libraries and the memory keep is never stale", .timeLimit(.minutes(1)))
struct KeptListTests {
    @Test("skills: after every add, change, switch, run and removal, also ones that failed, the list is the store's")
    func skillList() throws {
        let url = scratchDirectory("kept-skills").appendingPathComponent("skills.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let files = FaultyFiles()
        let library = SkillLibrary(fileURL: url, files: files)
        func check(_ what: String) {
            let shown = library.skills
            #expect(shown == SkillLibrary(fileURL: url).skills, "\(what)")
            #expect(shown == library.skills)
            for skill in shown { #expect(library.skill(id: skill.id) == skill, "\(what)") }
        }
        let one = try library.save(SkillDraft(name: "One", triggers: ["one"]))
        check("added")
        _ = try library.save(SkillDraft(name: "Two", triggers: ["two"]))
        check("added a second")
        try library.setEnabled(false, id: one.id)
        #expect(library.skills.first { $0.id == one.id }?.enabled == false)
        check("switched off")
        try library.recordRun(id: "two")
        #expect(library.skills.first { $0.id == "two" }?.runs == 1)
        check("ran")
        files.setFault { _, _ in .full }
        #expect(throws: SkillLibraryError.self) { try library.remove(id: one.id) }
        check("a removal that could not be saved")
        files.setFault { _, _ in nil }
        #expect(try library.remove(id: one.id))
        #expect(!library.skills.contains { $0.id == one.id }, "a deleted skill is still shown")
        #expect(!library.catalog.contains { $0.id == one.id })
        check("removed")
        #expect(throws: SkillLibraryError.self) { try library.save(SkillDraft(name: "")) }
        check("refused")
    }

    @Test("workflows: the same")
    func workflowList() throws {
        let dir = scratchDirectory("kept-workflows")
        defer { try? FileManager.default.removeItem(at: dir) }
        let paths = JarvisPaths(directory: dir)
        let skills = SkillLibrary(fileURL: paths.skills)
        let library = WorkflowLibrary(fileURL: paths.workflows, skills: skills)
        func check() { #expect(library.workflows == WorkflowLibrary(fileURL: paths.workflows, skills: skills).workflows) }
        let one = try library.save(WorkflowDraft(name: "One", steps: [StepDraft(kind: .notify, text: "x")]))
        check()
        try library.setEnabled(false, id: one.id)
        #expect(library.workflows.map(\.enabled) == [false])
        check()
        #expect(try library.remove(id: one.id))
        #expect(library.workflows.isEmpty, "a deleted workflow is still shown")
        check()
    }

    @Test("the memory is parsed again when the file has another text, and only then")
    func memory() async throws {
        let dir = scratchDirectory("kept-memory")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo)
        #expect(await coordinator.memorySnapshot() == .empty)
        let store = FileMemoryStore(fileURL: coordinator.memoryURL)
        try await store.save(HeavyUse.memoryJSON(routines: 5))
        #expect(await coordinator.memorySnapshot().flows.count == 5)
        #expect(await coordinator.memorySnapshot().flows.count == 5)
        // The owner had Jarvis forget one.
        try await store.save(HeavyUse.memoryJSON(routines: 4))
        #expect(await coordinator.memorySnapshot().flows.count == 4, "a forgotten routine is still shown")
        try FileManager.default.removeItem(at: coordinator.memoryURL)
        #expect(await coordinator.memorySnapshot() == .empty)
    }

    /// What the parser did before, over a tree of `JSONValue`s.
    private func reference(_ json: String) -> MemorySnapshot {
        guard !json.isEmpty, let root = try? JSONValue(parsing: json), root.objectValue != nil else { return .empty }
        let int = { (v: JSONValue?) -> Int in (v?.numberValue ?? 0).clampedInt }
        return MemorySnapshot(
            log: Array((root["log"]?["entries"]?.arrayValue ?? []).map { e in
                var apps: [String] = []
                for step in e["steps"]?.arrayValue ?? [] {
                    if let app = step["app"]?.stringValue, !app.isEmpty, !apps.contains(app) { apps.append(app) }
                }
                return MemorySnapshot.LogEntry(
                    task: e["task"]?.stringValue ?? "", outcome: e["outcome"]?.stringValue ?? "", summary: e["summary"]?.stringValue ?? "",
                    steps: e["steps"]?.arrayValue?.count ?? 0, apps: apps,
                    durationMs: max(0, int(e["finished_ms"]).subtractingReportingOverflow(int(e["started_ms"])).partialValue))
            }.reversed()),
            flows: (root["flows"]?["flows"]?.arrayValue ?? []).map { f in
                MemorySnapshot.LearnedFlow(id: f["id"]?.stringValue ?? "", intentKey: f["intent_key"]?.stringValue ?? "",
                                           app: f["app_bundle_id"]?.stringValue ?? "", steps: f["steps"]?.arrayValue?.count ?? 0,
                                           successes: int(f["successes"]), failures: int(f["failures"]),
                                           retired: f["retired"]?.boolValue ?? false)
            },
            approvedApps: (root["approved_apps"]?.arrayValue ?? []).compactMap(\.stringValue)
        )
    }

    @Test("the memory reads as it did before the parser changed, also with values of another kind", arguments: [
        HeavyUse.memoryJSON(routines: 6), "", "[]", "3", "{", "null", "{}",
        #"{"flows":[],"log":{"entries":{}},"approved_apps":"x"}"#,
        #"{"flows":{"flows":[1,"x",null,{},{"id":4,"intent_key":null,"steps":"s","successes":"3","failures":2.9,"retired":true}]},"approved_apps":["a",1,null,"b"]}"#,
        #"{"log":{"entries":[{"task":"é \u0041 \ud83d\ude00","steps":[{"app":"x"},{"app":"x"},{"app":""},7,{"app":"y"}],"started_ms":5,"finished_ms":3},{"finished_ms":1e300},{"started_ms":-1e300,"finished_ms":1e300}]}}"#,
    ])
    func memoryParser(json: String) {
        #expect(MemorySnapshot(json: json) == reference(json))
    }
}
