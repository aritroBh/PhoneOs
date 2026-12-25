import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("At the limits of what Jarvis keeps", .timeLimit(.minutes(1)))
@MainActor
struct AtTheLimitTests {
    /// What a launch and a task did with the files, without the names of single runs.
    private struct Work: Equatable {
        var launch: [String]
        var task: [String]
    }

    private func kind(_ call: FaultyFiles.Call) -> String {
        "\(call)".replacingOccurrences(of: "[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}", with: "<id>", options: .regularExpression)
    }

    private func work(_ size: HeavyUse.Size) async throws -> (Work, AppHarness) {
        let before = AppHarness("limits")
        try HeavyUse.write(to: before.coordinator.paths, size: size)
        before.kill()
        let h = AppHarness("limits", rules: ScriptedOwner.Rules(approve: [.firstUse]), relaunchOf: before)
        _ = h.coordinator.ledger.records()
        let launch = h.files.calls.map(kind)
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { throw InjectedError(message: "refused") }
        #expect(try await value(of: task, "the task").outcome.status == .success)
        return (Work(launch: launch, task: Array(h.files.calls.map(kind).dropFirst(launch.count))), h)
    }

    @Test("10,000 past tasks, 500 skills, 200 workflows and 200 routines: a launch and a task use the files as often as with one of each, and nothing is lost")
    func everythingFull() async throws {
        let (few, small) = try await work(HeavyUse.Size(history: 1, routines: 1, skills: 1, workflows: 1, audit: 1))
        defer { small.cleanUp() }
        let (many, h) = try await work(HeavyUse.Size(history: 10_000, routines: 200, skills: 500, workflows: 200, audit: 300))
        defer { h.cleanUp() }
        #expect(few.launch == many.launch, "\(few.launch) and \(many.launch)")
        // (The memory and the run's own file are written side by side: in either order.)
        let fewer = Dictionary(few.task.map { ($0, 1) }, uniquingKeysWith: +), more = Dictionary(many.task.map { ($0, 1) }, uniquingKeysWith: +)
        #expect(fewer == more, "\(fewer.filter { more[$0.key] != $0.value }) and \(more.filter { fewer[$0.key] != $0.value })")

        #expect(h.skills.skills.count == 500 && h.skills.loadIssues.isEmpty)
        #expect(h.library.workflows.count == 200 && h.library.loadIssues.isEmpty)
        #expect(h.coordinator.ledger.records().first?.task == "Turn off Wi-Fi")
        #expect(await h.coordinator.memorySnapshot().flows.count == 200)
        #expect(h.coordinator.storageProblems.isEmpty && SetAsideNotices(paths: h.coordinator.paths).unseen().isEmpty)
        // One more than fits is refused with a reason and changes nothing.
        do {
            _ = try h.skills.save(SkillDraft(name: "One more", triggers: ["one more"]))
            Issue.record("the 501st skill was taken")
        } catch {
            let text = OwnerText.problem(error)
            #expect(text.contains("500") && !notForTheOwner.contains { text.contains($0) }, "\(text)")
        }
        #expect(h.skills.skills.count == 500)
    }
}
