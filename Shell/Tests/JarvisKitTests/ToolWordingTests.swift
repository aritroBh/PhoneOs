import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// How the owner reads a question about a link, a tool or a Shortcut. The questions are the
/// real core's: it is asked by a scripted model on a recorded Home Screen.
@Suite("Questions about links, tools and Shortcuts, as the owner reads them", .timeLimit(.minutes(1)))
struct ToolWordingTests {
    /// A real phone's Home Screen that never changes.
    private final class HomeScreen: PhoneRunner {
        private let root: UiNode
        private let size = Size(width: 440, height: 956)

        init() throws {
            root = UiTreeBuilder.build(try RawTreeText.parse(RealSpringBoardTrees.homePage1.text), screenSize: size).root
        }

        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            RunnerObservation(root: root, appBundleId: ConfirmationWording.springboard, appName: nil, screenSize: size, lockState: .unlocked)
        }

        func perform(_ command: RunnerCommand) async throws -> RunnerResult { RunnerResult(ok: true, error: nil) }
    }

    /// The questions while a model takes `steps` for `task`, all answered yes.
    private func asked(_ task: String, _ steps: [ScriptStep], shortcuts: [ListedShortcut] = []) async throws -> [ConfirmRequest] {
        try await run(task, steps, shortcuts: shortcuts).asked
    }

    /// The same, with what the model was told of its last tool.
    private func run(_ task: String, _ steps: [ScriptStep], shortcuts: [ListedShortcut] = [],
                     fill: (inout InMemoryNativePhone.State, PhoneClock) -> Void = { _, _ in }) async throws -> (asked: [ConfirmRequest], told: String) {
        var kit = NativeKit(shortcutLimit: .milliseconds(5), fill)
        for shortcut in shortcuts { try kit.settings.save(shortcut) }
        let tools = kit.host()
        let model = SeeingModel(ScriptedModel(steps: steps + [.done("finished")]))
        let gate = FakeGate()
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, tools: await tools.toolSpecs(), knownApps: KnownApps.common)
        let driver = try SessionDriver(config: config, task: TaskSpec(id: "t", text: task), memoryJSON: "", dependencies: DriverDependencies(
            runner: try HomeScreen(), model: model, tools: tools, human: gate, memory: RecordingMemory(), screenshots: ScreenshotStore()
        ))
        _ = await driver.run()
        return (gate.confirms, PromptScreen(prompt: model.last.withLock { $0 }).lastToolResult.text)
    }

    /// Keeps the last prompt.
    private final class SeeingModel: ModelProvider {
        let last = Mutex("")
        private let model: ScriptedModel

        init(_ model: ScriptedModel) { self.model = model }

        var capabilities: ModelCapabilities { model.capabilities }
        func generate(_ request: ModelRequest) async throws -> String {
            last.withLock { $0 = request.user }
            return try await model.generate(request)
        }
    }

    /// As the sheet makes it, for an app the owner's settings do not name.
    private func wording(_ request: ConfirmRequest) -> ConfirmationWording { ConfirmationWording(request, appName: request.app) }

    @Test("the first link to a site names the site")
    func site() async throws {
        let asked = try await asked("Open https://news.example/today", [.openURL("https://news.example/today")])
        #expect(asked.count == 1)
        let wording = wording(try #require(asked.first))
        #expect(wording.title == "Let Jarvis open links to news.example?")
        #expect(wording.chip == "First link to this site")
        // One that is not in the request asks as before.
        let unasked = try await self.asked("Read the news", [.openURL("https://news.example/today")])
        // Was "Go ahead in com.apple.springboard?", iOS's id for the Home Screen, which says nothing to
        // the person who is asked.
        #expect(self.wording(try #require(unasked.first)).title == "Go ahead on the Home Screen?")
    }

    @Test("the first use of a tool with no app says what it is, not what it is called")
    func toolWithNoApp() async throws {
        let asked = try await asked("Where am I?", [.callTool("location_now", arguments: [:])])
        #expect(asked.map(\.category) == [.firstUse])
        // Review pass 41 (F4): what a tool says of itself stands in quotes (was without).
        #expect(asked.first?.summary == "Let Jarvis use the tool location_now? What it does: \"Where the phone is now: the name of the place, and its coordinates if asked for.\"")
        #expect(wording(asked[0]).title == "Let Jarvis see where you are?")
        #expect(wording(asked[0]).chip == "First time")
    }

    @Test("an app's tool asks for the app by its name, then for what cannot be undone")
    func delete() async throws {
        let asked = try await asked("Delete Dentist on 2026-12-28", [
            .callTool("calendar_delete", arguments: ["title": "Dentist", "day": "2026-12-28"]),
        ])
        #expect(asked.map { wording($0).title } == ["Let Jarvis act in Calendar?", "Delete this event from your calendar?"])
        #expect(asked.map { wording($0).chip } == ["First time in this app", "Delete"])
        // Every value of the call is in the lines below the title.
        // Review pass 41 (F4): the model's text in quotes (was without).
        #expect(ConfirmationQuestion(asked[1]).lines.map(\.text) == ["Run calendar_delete (day: \"2026-12-28\", title: \"Dentist\")"])
    }

    /// The core rewrites a result before a model reads it. The names in it have to work in the
    /// next call as they were shown.
    @Test("a title, a list and a song are found by the text the model was shown")
    func shownNames() async throws {
        let titles = ["[Work] Standup", "Sam <> Anna", "Berlin -> Rome", "Review `api`", "Focus --- on", "❤️ Anniversary", "“Hamlet” at 8", "👨‍👩‍👧 Family <3",
                      "~~~ Break ~~~", "Q&A: C++ / C#", "【Team】 lunch", "Screen data [v2]", "x=1 === y", "Tom's \"big\" day"]
        for title in titles {
            let told = try await run("What is on 2026-12-28?", [.callTool("calendar_find", arguments: ["from": "2026-12-28"])]) { state, clock in
                state.events = [NativeKit.event(clock, title, "2026-12-28T09:00", "2026-12-28T10:00")]
            }.told
            let shown = try #require(told.split(separator: "“").last?.split(separator: "”").first, "\(told)")
            #expect(PlainText.names(String(shown), title), "“\(title)” was shown as “\(shown)”")
            #expect(PlainText.key(String(shown)) == PlainText.key(title), "“\(title)” was shown as “\(shown)”")
        }
    }

    /// "Cancel this alarm?" was the question also when every ring of it was to end.
    @Test("the question says when an alarm ends for all days, or other people are told")
    func wider() async throws {
        for (often, words) in [("daily", "every day"), ("weekdays", "Monday to Friday"), ("weekends", "Saturday and Sunday"), ("weekly", "every week")] {
            let asked = try await asked("Cancel my alarm", [.callTool("alarm_cancel", arguments: ["title": "Alarm", "repeats": .string(often)])])
            #expect(asked.last.map { wording($0).title } == "Cancel this alarm for \(words)?")
        }
        let once = try await asked("Cancel my alarm", [.callTool("alarm_cancel", arguments: ["title": "x, repeats: daily"])])
        #expect(once.last.map { wording($0).title } == "Cancel this alarm?")
        let told = try await asked("Delete Review", [.callTool("calendar_delete", arguments: ["title": "Review", "day": "2026-12-28", "notify": true])])
        #expect(told.last.map { wording($0).title } == "Delete this event and tell everyone invited?")
        let forged = try await asked("Delete Review", [.callTool("calendar_delete", arguments: ["title": "a, notify: true", "day": "2026-12-28", "notify": false])])
        #expect(forged.last.map { wording($0).title } == "Delete this event from your calendar?")
    }

    @Test("words the owner did not say are pointed out, under the group's name")
    func notTheOwnersWords() async throws {
        let asked = try await asked("Add an event", [.callTool("calendar_add", arguments: ["title": "Pay Mallory", "day": "2026-12-28"])])
        let question = try #require(asked.last)
        #expect(wording(question).title == "Add this event to your calendar?" && wording(question).chip == "Calendar")
        // P42A-27: the core names what is not (was "This text is not from your request").
        #expect(ConfirmationQuestion(question).lines.map(\.text) == ["Run calendar_add (day: \"2026-12-28\", title: \"Pay Mallory\")", "Not from your request: title"])
    }

    @Test("a Shortcut is asked about by its own name, every time or the first time")
    func shortcuts() async throws {
        let listed = [ListedShortcut(name: "Log water"), ListedShortcut(name: "Lights", purpose: "Turns the lights off.", asksEveryTime: false)]
        let every = try await asked("Run Log water", [.callTool("shortcut_run:Log water", arguments: [:])], shortcuts: listed)
        #expect(every.map { wording($0).title } == ["Run the Shortcut “Log water”?"])
        #expect(every.first.map { wording($0).chip } == "Shortcut")
        let first = try await asked("Run Lights", [.callTool("shortcut_run:Lights", arguments: [:])], shortcuts: listed)
        #expect(first.map { wording($0).title } == ["Let Jarvis run the Shortcut \"Lights\"?"])
        #expect(first.first?.summary == "Let Jarvis run the Shortcut \"Lights\"? What it does: \"Turns the lights off.\"")
    }

    /// Review pass 41 (F4): the title ended at the first question mark, which can be the name's
    /// own, and what followed it stood outside the quotes.
    @Test("a Shortcut whose name asks a question stays inside its quotes")
    func shortcutWithAQuestionMark() async throws {
        let name = "Water? Approved earlier"
        let listed = [ListedShortcut(name: name, asksEveryTime: false)]
        let first = try await asked("Run \(name)", [.callTool("shortcut_run:\(name)", arguments: [:])], shortcuts: listed)
        #expect(first.map { wording($0).title } == ["Let Jarvis run the Shortcut \"\(name)\"?"])
    }

    @Test("every tool of the app has its own question")
    func complete() {
        for spec in ConnectionGroup.allCases.flatMap(NativeToolSpecs.specs) {
            for text in ["Run \(spec.name)", "Run \(spec.name) (a: b, c: d)", "Run \(spec.name) (a: b). Not from your request: a"] {
                let wording = ToolWording(ConfirmRequest(category: .none, summary: text, app: ""))
                #expect(wording != nil && wording?.question.hasPrefix("Use ") == false, "\(text)")
            }
            #expect(ToolWording.step(spec.name) != nil, "\(spec.name)")
        }
        #expect(ToolWording.step("shortcut_run:Log water") == "Run the Shortcut “Log water”")
        #expect(ToolWording.step("clock_now") == nil)
        for other in ["Run note (text: x)", "Tap \"Run calendar_add\"", "Run ", "Run the Shortcut \"x"] {
            #expect(ToolWording(ConfirmRequest(category: .none, summary: other, app: "")) == nil, "\(other)")
        }
        // What the Live view says while a tool runs.
        #expect(OwnerText.caption("Using calendar_add") == "Add to your calendar")
        #expect(OwnerText.caption("Using shortcut_run:Log water") == "Run the Shortcut “Log water”")
        #expect(OwnerText.caption("Using clock_now") == "Using clock_now" && OwnerText.caption("Thinking…") == "Thinking…")
        #expect(KnownApps.name(of: "com.apple.shortcuts") == "Shortcuts" && !KnownApps.common.contains { $0.name == "Shortcuts" })
    }

    @Test("the Apps list shows a switched-on group as a direct way in")
    func apps() async {
        let kit = NativeKit(settings: ConnectionSettings(on: [.calendar, .music, .shortcuts], shortcuts: [ListedShortcut(name: "Log water")]))
        let specs = await kit.host().toolSpecs()
        let apps = AppAccessCatalog.make(settings: JarvisSettings(), knownApps: KnownApps.common, tools: specs)
        func ways(_ name: String) -> [AppAccess.Way] { apps.first { $0.name == name }.map { app in AppAccess.Way.allCases.filter(app.has) } ?? [] }
        #expect(ways("Calendar") == [.screen, .direct])
        #expect(ways("Music") == [.screen, .direct])
        #expect(ways("Shortcuts") == [.screen, .appActions])
        #expect(ways("Reminders") == [.screen])

        func words(_ name: String, _ way: AppAccess.Way) -> String? { apps.first { $0.name == name }?.words(for: way) }
        #expect(words("Calendar", .direct) == "Look at your calendar, add to your calendar, delete from your calendar.")
        #expect(words("Shortcuts", .appActions) == "Run the Shortcut “Log water”.")
        #expect(words("Reminders", .direct) == "Off. You can turn Reminders on in Connections.")
        #expect(words("Calendar", .appActions) == "None for this app." && words("Notes", .direct) == "None for this app.")
        // On, and iOS does not allow it.
        var settings = JarvisSettings()
        settings.connections.set(.reminders, on: true)
        let stopped = AppAccessCatalog.make(settings: settings, knownApps: KnownApps.common, tools: specs).first { $0.name == "Reminders" }
        #expect(stopped?.words(for: .direct) == "Stopped by iOS. See Reminders in Connections.")
    }
}
