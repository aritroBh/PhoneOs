import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A past task.
private func record(_ id: String, at: Double = 0, task: String = "t") -> TaskRecord {
    TaskRecord(id: id, task: task, status: .success, summary: "s", steps: 1, modelCalls: 1, durationMs: 1,
               finishedAt: Date(timeIntervalSince1970: at))
}

@Suite("What the screens list is worked out when it changes, not when it is drawn", .timeLimit(.minutes(1)))
struct ListsForScreensTests {
    private static var calendar: Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return c
    }

    @Test("Activity: every task once, by day in the order of the history, the sessions with their workflow; 5,000 entries and the clock changes")
    func activity() {
        let calendar = Self.calendar
        let history = HeavyUse.history(5_000, now: Date(timeIntervalSince1970: 1_800_000_000))
        let list = ActivityList(history, calendar: calendar)
        let tasks = history.filter { !$0.isWorkflowSession }
        #expect(list.days.flatMap(\.rows).map(\.record) == tasks)
        #expect(list.days.count > 100)
        #expect(zip(list.days, list.days.dropFirst()).allSatisfy { $0.start > $1.start })
        for day in list.days {
            #expect(day.rows.allSatisfy { calendar.isDate($0.record.finishedAt, inSameDayAs: day.start) })
            #expect(day.start == calendar.startOfDay(for: day.start))
            // The slices are the day's rows, once each and in order.
            #expect(day.slices.flatMap(\.rows) == day.rows)
            #expect(day.slices.map(\.isFirst) == day.slices.indices.map { $0 == 0 })
            #expect(day.slices.map(\.isLast) == day.slices.indices.map { $0 == day.slices.count - 1 })
            #expect(day.slices.allSatisfy { !$0.rows.isEmpty && $0.rows.count <= ActivityList.sliceLength })
        }
        #expect(Set(list.days.flatMap(\.slices).map(\.id)).count == list.days.flatMap(\.slices).count)
        for row in list.days.flatMap(\.rows) {
            // In the order they ran.
            #expect(row.sessions.map(\.id) == (row.record.sessionIds ?? []))
            #expect(row.sessions.allSatisfy { $0.workflowRunId == row.record.workflowRunId })
        }
    }

    @Test("Activity: a day appears once when entries stand out of order; nothing for nothing")
    func activityOddities() {
        let calendar = Self.calendar
        let day = 86_400.0
        let history = [record("a", at: 10 * day), record("cut off", at: 8 * day), record("b", at: 10 * day - 60), record("c", at: 8 * day - 60)]
        let list = ActivityList(history, calendar: calendar)
        #expect(list.days.map { $0.rows.map(\.id) } == [["a", "b"], ["cut off", "c"]])
        #expect(Set(list.days.map(\.id)).count == 2)
        #expect(ActivityList([], calendar: calendar).isEmpty && ActivityList().isEmpty)
        let now = Date(timeIntervalSince1970: 10 * day)
        #expect(list.days[0].title(now: now, calendar: calendar) == "Today")
        #expect(list.days[0].title(now: now.addingTimeInterval(day), calendar: calendar) == "Yesterday")
        #expect(!["Today", "Yesterday"].contains(list.days[1].title(now: now, calendar: calendar)))
    }

    /// The badge was worked out by comparing words in lower case, and this test pinned that. It was
    /// wrong for most learned tasks, in both directions (APP-10 of the review of 2026-12-24).
    @Test("Ask: the newest three different tasks, and Learned for those the core would replay")
    @MainActor
    func suggestions() async throws {
        let h = AppHarness("suggestions")
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        let saved = await h.coordinator.memory()
        let (memory, json) = (saved.snapshot, saved.json)
        #expect(memory.flows.map(\.intentKey) == ["disable wifi"], "the core's key shares no word order with the task")
        func badges(_ tasks: [String]) -> [Bool] { AskSuggestion.make(tasks, routines: memory.flows, memoryJSON: json).map(\.isLearned) }
        #expect(badges(["Turn off Wi-Fi", "turn off wi-fi"]) == [true, true])
        #expect(badges(["Turn off Wi-Fi and delete my account", "Nothing known", "  "]) == [false, false, false])

        let history = ["a", "a", "b", "a", "c", "d"].enumerated().map { record("\($0.offset)", task: $0.element) }
        #expect(AskSuggestion.recent(history, routines: [], memoryJSON: "").map(\.task) == ["a", "b", "c"])
        #expect(AskSuggestion.recent([], routines: memory.flows, memoryJSON: json).isEmpty)

        // A new owner sees examples; each task of their own takes the place of one.
        func offered(_ tasks: [String]) -> [String] {
            AskSuggestion.offered(tasks.enumerated().map { record("\($0.offset)", task: $0.element) }, routines: [], memoryJSON: "").map(\.task)
        }
        let examples = AskSuggestion.examples
        #expect(offered([]) == examples && examples.count == 3)
        #expect(offered(["a"]) == ["a", examples[0], examples[1]])
        #expect(offered([examples[0], "a"]) == [examples[0], "a", examples[1]])
        #expect(offered(["a", "b", "c", "d"]) == ["a", "b", "c"])
    }

    @Test("Activity calls a learned task by the owner's words, not by the core's key")
    @MainActor
    func learnedNames() async throws {
        let h = AppHarness("learned-names")
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        let saved = await h.coordinator.memory()
        let routine = try #require(saved.snapshot.flows.first)
        #expect(routine.intentKey == "disable wifi")
        func name(_ history: [TaskRecord], skills: [Skill]) -> String? {
            let tasks = PromotableTasks().find(in: history, memoryJSON: saved.json, routines: saved.snapshot.flows, skills: skills)
            return LearnedTaskNames.make(saved.snapshot.flows, tasks: tasks, history: history, skills: skills)[routine.id]
        }
        let history = h.coordinator.ledger.records()
        #expect(name(history, skills: []) == "Turn off Wi-Fi")
        // It became a skill: by the skill's name. The history is gone: by the key.
        let skill = try h.skills.promote(flowId: routine.id, memoryJSON: saved.json, name: "Wi-Fi off")
        #expect(name(history, skills: [skill]) == "Wi-Fi off")
        #expect(name([], skills: []) == "disable wifi")
    }

    @Test("the news from the files say what the files say now: a new skill, a forgotten routine, another task; the days are listed again only for another history")
    @MainActor
    func news() async throws {
        let h = AppHarness("screen-news")
        defer { h.cleanUp() }
        try HeavyUse.write(to: h.coordinator.paths, size: HeavyUse.Size(history: 40, routines: 10, skills: 0, workflows: 0, audit: 0))
        let app = AppHarness("screen-news", relaunchOf: h)
        func news(shown: [TaskRecord]?) async -> ScreenNews {
            await ScreenNews(coordinator: app.coordinator, skills: app.skills, workflows: app.library, shown: shown)
        }
        let first = await news(shown: nil)
        #expect(first.history.count == 40 && first.activity == ActivityList(first.history) && first.memory.flows.count == 10)
        #expect(first.suggestions.map(\.task) == [HeavyUse.task(0), HeavyUse.task(1), HeavyUse.task(2)])
        #expect(await news(shown: first.history).activity == nil, "listed again although nothing changed")

        // The routines but the first are forgotten.
        try await FileMemoryStore(fileURL: app.coordinator.memoryURL).save(HeavyUse.memoryJSON(routines: 1))
        #expect(await news(shown: first.history).memory.flows.count == 1)
        // Another task ends.
        guard case .success(let task) = app.center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
        _ = try await value(of: task, "the task")
        let last = await news(shown: first.history)
        #expect(last.history.count == 41 && last.activity?.days.first?.rows.first?.record.task == "Turn off Wi-Fi")
        #expect(last.suggestions.first?.task == "Turn off Wi-Fi")
    }

    @Test("tasks that can become a skill: the core's answer, asked once for a task; again for all when a routine is new, gone or became a skill")
    func promotable() throws {
        let asked = Mutex<[Int]>([])
        let tasks = PromotableTasks { tasks, memory, open in
            asked.withLock { $0.append(tasks.count) }
            return SkillLibrary.learnedFlowIDs(forTasks: tasks, memoryJSON: memory, flowIDs: open)
        }
        /// What a new object says: nothing kept.
        func check(_ history: [TaskRecord], _ memory: String, _ skills: [Skill]) -> [String: String] {
            let routines = MemorySnapshot(json: memory).flows
            let found = tasks.find(in: history, memoryJSON: memory, routines: routines, skills: skills)
            #expect(found == PromotableTasks().find(in: history, memoryJSON: memory, routines: routines, skills: skills))
            return found
        }
        var history = HeavyUse.history(40, now: Date(timeIntervalSince1970: 1_800_000_000))
        let succeeded = Set(history.filter { $0.status == .success && $0.isWorkflow != true }.map(\.task))
        let memory = HeavyUse.memoryJSON(routines: 10)
        let first = check(history, memory, [])
        #expect(Set(first.keys) == succeeded.intersection((0..<10).map(HeavyUse.task)))
        #expect(check(history, memory, []) == first)
        #expect(asked.withLock { $0 } == [succeeded.count], "asked again although nothing changed")

        // A task ends; another is deleted; one that failed is not asked about.
        history.insert(record("new", task: HeavyUse.task(6)), at: 0)
        history.removeAll { $0.task == HeavyUse.task(0) }
        let second = check(history, memory, [])
        #expect(second[HeavyUse.task(6)] != nil && second[HeavyUse.task(0)] == nil, "a deleted task is still offered")
        #expect(asked.withLock { $0 } == [succeeded.count, 1])

        // One becomes a skill, then a routine is forgotten: asked about all of them again.
        let url = scratchDirectory("promotable").appendingPathComponent("skills.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let skills = SkillLibrary(fileURL: url)
        _ = try skills.promote(flowId: try #require(second[HeavyUse.task(3)]), memoryJSON: memory, name: "Parcels")
        #expect(check(history, memory, skills.skills)[HeavyUse.task(3)] == nil)
        #expect(check(history, HeavyUse.memoryJSON(routines: 2), skills.skills).keys.sorted() == [HeavyUse.task(1)])
        #expect(asked.withLock { $0.count } == 4)
        #expect(check([], memory, []).isEmpty && check(history, "", []).isEmpty)
    }

    @Test("a reading that began earlier and ended later is not shown over a newer one")
    func newestOnly() {
        var readings = Newest()
        let first = readings.begin(), second = readings.begin(), third = readings.begin()
        // They end in this order.
        let shown = [second, first, third, third, second].map { readings.shows($0) }
        #expect(shown == [true, false, true, false, false])
        #expect(readings.isShown(third) && !readings.isShown(second))
        let next = readings.begin()
        #expect(readings.isShown(third), "the next one has only begun")
        let isShown = readings.shows(next)
        #expect(isShown && readings.isShown(next) && !readings.isShown(third))
    }

    @Test("app names: the first entry of an id, as the list shows it; an unknown id is itself")
    func appNames() {
        var settings = JarvisSettings()
        settings.appTrust.append(AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .guarded))
        let apps = AppDirectory(settings: settings, knownApps: KnownApps.common, tools: [], coreDeniedApps: ["com.apple.Passwords"])
        #expect(apps.apps == AppAccessCatalog.make(settings: settings, knownApps: KnownApps.common, tools: [], coreDeniedApps: ["com.apple.Passwords"]))
        for app in apps.apps { #expect(apps.name(of: app.bundleId) == apps.apps.first { $0.bundleId == app.bundleId }?.name) }
        #expect(apps.name(of: "com.example.shop") == "Shop")
        #expect(apps.name(of: "com.example.unknown") == "com.example.unknown")
        #expect(AppDirectory().name(of: "x") == "x")
    }
}
