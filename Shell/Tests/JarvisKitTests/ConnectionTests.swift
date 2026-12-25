import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

@Suite("Connections: what is on, and what iOS allows", .timeLimit(.minutes(1)))
struct ConnectionTests {
    // MARK: - Settings

    @Test("nothing is on at first, and the settings file keeps what the owner chose")
    func settings() throws {
        #expect(JarvisSettings().connections.on.isEmpty && JarvisSettings().connections.shortcuts.isEmpty)
        var settings = JarvisSettings()
        settings.connections.set(.calendar, on: true)
        settings.connections.set(.shortcuts, on: true)
        try settings.connections.save(ListedShortcut(name: " Log water ", purpose: "Water", takesText: true, asksEveryTime: false))
        #expect(settings.connections.shortcuts.first?.name == "Log water")
        let back = try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(settings))
        #expect(back == settings)
        // A file from before the feature: nothing is on.
        #expect(try JSONDecoder().decode(JarvisSettings.self, from: Data("{}".utf8)).connections == ConnectionSettings())
    }

    @Test("what cannot be read is off, and a Shortcut without a readable switch asks every time")
    func lenient() throws {
        func read(_ json: String) throws -> ConnectionSettings {
            try JSONDecoder().decode(JarvisSettings.self, from: Data(#"{"connections":\#(json)}"#.utf8)).connections
        }
        for broken in ["null", "7", #""calendar""#, "[]", #"{"on":"calendar"}"#, #"{"on":[1,2]}"#] {
            #expect(try read(broken).on.isEmpty, "\(broken)")
        }
        let mixed = try read(#"""
        {"on":["calendar","telepathy","contacts"],
         "shortcuts":[{"name":"A"},{"purpose":"no name"},{"name":"B","asks_every_time":"no"},{"name":"A","purpose":"twice"},{"name":"","purpose":"x"},
                      {"name":"C","asks_every_time":false,"takes_text":true}]}
        """#)
        #expect(mixed.on == [.calendar, .contacts])
        #expect(mixed.shortcuts.map(\.name) == ["A", "B", "C"])
        #expect(mixed.shortcuts.map(\.asksEveryTime) == [true, true, false])
        #expect(mixed.shortcuts.map(\.takesText) == [false, false, true])
    }

    @Test("an entry that cannot be told apart in a question is not listed", arguments: [
        ("", ListedShortcut.Problem.noName), ("  \n", .noName), (String(repeating: "x", count: 61), .nameTooLong),
        // Ten pictures, 70 scalars: the core's question would show only the first 60.
        (String(repeating: "👩‍👩‍👧‍👦", count: 10), .nameTooLong),
        ("Log\nwater", .nameUnusable), ("Log\u{202E}water", .nameUnusable), ("Log\u{00A0}water", .nameUnusable), ("Log water", .listedAlready),
        // What reads the same to the model could not be told apart in a call.
        ("log water", .listedAlready), ("[Log] water", .listedAlready), ("Log “water”", .listedAlready),
    ])
    func problems(_ name: String, _ problem: ListedShortcut.Problem) {
        var settings = ConnectionSettings(shortcuts: [ListedShortcut(name: "Log water")])
        let entry = ListedShortcut(name: name)
        #expect(throws: problem) { try settings.save(entry) }
        // What the form says while the owner puts it right, without saving anything.
        #expect(settings.problem(with: entry) == problem)
        #expect(settings.problem(with: ListedShortcut(name: "Log tea")) == nil)
        #expect(settings.shortcuts.map(\.name) == ["Log water"])
    }

    @Test("editing keeps the place in the list; removing removes one")
    func edit() throws {
        var settings = ConnectionSettings()
        let (a, b) = (ListedShortcut(name: "A 👍"), ListedShortcut(name: "B"))
        try settings.save(a)
        try settings.save(b)
        var changed = a
        changed.name = "A2"
        changed.asksEveryTime = false
        try settings.save(changed)
        #expect(settings.shortcuts == [changed, b])
        settings.removeShortcut(id: a.id)
        #expect(settings.shortcuts == [b])
        #expect(throws: ListedShortcut.Problem.purposeTooLong) { try settings.save(ListedShortcut(name: "D", purpose: String(repeating: "x", count: 141))) }
        for n in 1..<ConnectionSettings.maxShortcuts { try settings.save(ListedShortcut(name: "N\(n)")) }
        #expect(throws: ListedShortcut.Problem.tooMany) { try settings.save(ListedShortcut(name: "One more")) }
    }

    // MARK: - Permissions

    @Test("iOS asks when a group is switched on, once, and never before")
    func asking() async {
        let phone = InMemoryNativePhone()
        phone.change { $0.answers = [.contacts: .denied, .location: .restricted] }
        let toolkit = NativeToolkit(ports: phone.ports, alarms: URL(fileURLWithPath: "/dev/null"))
        var settings = ConnectionSettings()
        // Reading, listing and calling never ask.
        for group in ConnectionGroup.allCases { _ = await toolkit.isOffered(group, in: ConnectionSettings(on: Set(ConnectionGroup.allCases))) }
        let host = toolkit.host(base: ToolRegistry(), settings: ConnectionSettings(on: Set(ConnectionGroup.allCases)), runner: nil)
        #expect(await host.toolSpecs().map(\.name) == ["device_status"], "nothing iOS has not allowed is offered")
        _ = await host.execute(ToolCall(name: "calendar_find", argsJson: #"{"from":"2026-12-24"}"#))
        #expect(phone.now.asked.isEmpty)

        let change = ConnectionSwitch(permissions: phone)
        #expect(await change.set(.calendar, on: true, in: &settings) == .done)
        #expect(phone.now.asked == [.calendar] && settings.on == [.calendar])
        // Off and on again: iOS has answered, so it is not asked a second time.
        #expect(await change.set(.calendar, on: false, in: &settings) == .done)
        #expect(settings.on.isEmpty)
        #expect(await change.set(.calendar, on: true, in: &settings) == .done)
        #expect(phone.now.asked == [.calendar])
        // The owner said no: the switch stays off.
        #expect(await change.set(.contacts, on: true, in: &settings) == .notAllowed(.denied))
        #expect(await change.set(.location, on: true, in: &settings) == .notAllowed(.restricted))
        #expect(settings.on == [.calendar])
        // No permission exists for these two.
        #expect(await change.set(.device, on: true, in: &settings) == .done)
        #expect(await change.set(.shortcuts, on: true, in: &settings) == .done)
        #expect(phone.now.asked == [.calendar, .contacts, .location])
    }

    @Test("only what is on and allowed is offered; a permission taken away ends it at once")
    func offered() async {
        let kit = NativeKit(settings: ConnectionSettings(on: [.calendar, .music]))
        let host = kit.host()
        #expect(await host.toolSpecs().map(\.name) == ["calendar_find", "calendar_add", "calendar_delete", "music_play", "music_control"])
        // A group that is off cannot be called by its tool's name either.
        #expect(await host.execute(ToolCall(name: "contacts_find", argsJson: #"{"name":"Sam"}"#)).error == "Contacts is switched off in Jarvis's Connections.")
        #expect(await host.execute(ToolCall(name: "calendar_find", argsJson: #"{"from":"2026-12-24"}"#)).ok)
        // Taken away in Settings while the run goes on.
        for (state, why) in [(ConnectionPermission.denied, "iOS does not let Jarvis use Calendar. The owner can allow it in Settings."),
                             (.restricted, "Calendar is restricted on this iPhone (Screen Time or a profile)."),
                             (.notAsked, "iOS has not been asked to let Jarvis use Calendar. The owner can do that in Jarvis's Connections.")] {
            kit.phone.change { $0.permissions[.calendar] = state }
            #expect(await host.execute(ToolCall(name: "calendar_find", argsJson: #"{"from":"2026-12-24"}"#)) == ToolResult(ok: false, output: "", error: why))
            #expect(await host.toolSpecs().map(\.name) == ["music_play", "music_control"])
        }
        #expect(kit.phone.now.asked.isEmpty)
    }

    /// Before, a task kept until its end what was on at its start, whatever the switches said.
    @Test("what the owner takes away ends at once, also for a task that is running; what is added waits for the next task")
    func takenAway() async {
        let water = ListedShortcut(name: "Log water", asksEveryTime: false), lights = ListedShortcut(name: "Lights off")
        let kit = NativeKit(settings: ConnectionSettings(on: [.calendar, .device, .shortcuts], shortcuts: [water, lights]), shortcutLimit: .milliseconds(5))
        let host = kit.host()
        func error(_ name: String, _ arguments: String = "{}") async -> String? { await host.execute(ToolCall(name: name, argsJson: arguments)).error }
        let look = #"{"from":"2026-12-24"}"#
        #expect(await error("calendar_find", look) == nil)

        var now = kit.settings
        now.set(.calendar, on: false)
        now.set(.music, on: true)
        kit.toolkit.ownerChanged(now)
        #expect(await error("calendar_find", look) == "Calendar is switched off in Jarvis's Connections.")
        #expect(await error("device_status") == nil)
        #expect(await error("music_control", #"{"action":"pause"}"#) == "Music is switched off in Jarvis's Connections.")

        // A Shortcut is the one the task was given, or it does not run: here the owner wants to
        // be asked from now on, which this task's question rules do not know.
        var stricter = water
        stricter.asksEveryTime = true
        try? now.save(stricter)
        now.removeShortcut(id: lights.id)
        kit.toolkit.ownerChanged(now)
        for name in ["Log water", "Lights off"] {
            #expect(await error("shortcut_run:\(name)") == "The owner changed the list of Shortcuts while this task ran; “\(name)” is not for it any more.")
        }
        #expect(kit.phone.now.opened.isEmpty)
        // The next task gets what is on now.
        #expect(await kit.toolkit.host(base: ToolRegistry(), settings: now, runner: nil).execute(ToolCall(name: "shortcut_run:Log water", argsJson: "{}")).unanswered)
        now.set(.shortcuts, on: false)
        kit.toolkit.ownerChanged(now)
        #expect(await error("shortcut_run:Log water") == "Shortcuts is switched off in Jarvis's Connections.")
    }

    @Test("every group says what it does; the two that send or show something say so")
    func words() {
        for group in ConnectionGroup.allCases {
            #expect(!group.title.isEmpty && !group.abilities.isEmpty)
        }
        for permission in ConnectionPermission.allCases {
            #expect(permission.words.contains("does not allow") == !(permission.allows || permission == .notAsked), "\(permission)")
        }
        #expect(ConnectionGroup.location.note?.contains("Apple") == true)
        #expect(ConnectionGroup.alarms.note?.contains("lock screen") == true)
    }

    @Test("the owner is told when iOS does not allow what the switch says, and what helps")
    func notices() {
        typealias N = ConnectionNotice
        // Nothing to say: off, not read yet, or as the switch says.
        #expect(N(.calendar, isOn: false, permission: .denied) == nil)
        #expect(N(.calendar, isOn: true, permission: nil) == nil)
        #expect(N(.calendar, isOn: true, permission: .allowed) == nil && N(.device, isOn: true, permission: .notNeeded) == nil)
        // Allowed in Settings after a refusal: the switch can be turned on.
        #expect(N(.calendar, isOn: false, permission: .allowed, wasRefused: true) == nil)
        let said: [(Bool, ConnectionPermission, Bool, N.Help?, String)] = [
            (true, .partly, false, .settings, "only the contacts you chose"),
            (true, .denied, true, .settings, "Switched off for Jarvis in Settings"),
            (false, .denied, true, .settings, "Allow it in Settings, then turn it on here"),
            (true, .notAsked, true, .askAgain, "ask you again"),
            (true, .restricted, true, nil, "Screen Time"),
        ]
        for (isOn, permission, stops, help, words) in said {
            let notice = N(.contacts, isOn: isOn, permission: permission, wasRefused: !isOn)
            #expect(notice?.stops == stops && notice?.help == help && notice?.words.contains(words) == true, "\(permission): \(String(describing: notice))")
        }
    }

    @Test("Run once to test: outside a task, and its end in the owner's words")
    func runOnce() async {
        let toolkit = NativeToolsDemo.toolkit(alarms: URL(fileURLWithPath: "/dev/null"))
        #expect(ShortcutTest(await toolkit.runOnce(NativeToolsDemo.listed, text: "not taken")) == ShortcutTest(.answered(.ran(text: "250 ml"))))
        let said: [(ShortcutRunner.Ending, Bool, String)] = [
            (.answered(.ran(text: "250 ml")), true, "It ran. Its answer: 250 ml"),
            (.answered(.ran(text: " \n")), true, "It ran and gave no answer."),
            (.answered(.cancelled), false, "It was cancelled before it ended."),
            (.answered(.failed(reason: "no such file")), false, "It stopped with an error: no such file"),
            (.answered(.failed(reason: "")), false, "It stopped with an error."),
            (.notOpened(reason: "iOS found no app for it"), false, "It did not run: iOS found no app for it."),
            (.noAnswer, false, "It was started and has not answered. It may be running still."),
        ]
        for (ending, worked, words) in said {
            let test = ShortcutTest(ending)
            #expect(test.worked == worked && test.words == words, "\(ending)")
        }
    }

    @Test("the owner sees every alarm of Jarvis's that iOS still has, and can cancel each")
    func alarms() async throws {
        let kit = NativeKit(settings: ConnectionSettings(on: [.alarms]))
        #expect(await kit.toolkit.alarmsSet().isEmpty)
        _ = await kit.said("alarm_set", ["time": "2026-12-25T07:00", "title": "Gym", "repeats": "weekdays"])
        _ = await kit.said("timer_set", ["length": "00:10:00", "title": "Tea"])
        // One the list does not know, as after a damaged file.
        let stray = UUID()
        try await kit.phone.schedule(id: stray, title: "?", when: .weekly(hour: 6, minute: 0, weekdays: [1]))
        let set = await kit.toolkit.alarmsSet()
        #expect(set.map(\.title) == ["Tea", "Gym", nil])
        #expect(set.map(\.isTimer) == [true, false, false])
        #expect(set.map(\.days) == [nil, "Monday to Friday", nil])
        #expect(set.map(\.next) == [kit.date("2026-12-24T20:23"), kit.date("2026-12-25T07:00"), nil])
        for alarm in set { #expect(await kit.toolkit.cancelAlarm(alarm.id) == nil) }
        #expect(kit.phone.now.alarms.isEmpty)
        #expect(await kit.toolkit.alarmsSet().isEmpty)
        // Without the permission nothing is read, and nothing is said to be there.
        kit.phone.change { $0.permissions[.alarms] = .denied }
        #expect(await kit.toolkit.alarmsSet().isEmpty)
        kit.phone.change { $0.failure = "the alarm service is gone" }
        #expect(await kit.toolkit.cancelAlarm(stray) == "It could not be cancelled: the alarm service is gone")
    }

    @Test("a demo task can call any tool with any arguments")
    func demoCall() async throws {
        let (phone, result, _, _) = try await run("Call timer_set: length=00:10:00; title=Tea", on: [.alarms])
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(phone.now.alarmTitles.values.map { $0 } == ["Tea"])
        let (_, place, _, _) = try await run("Call location_now: coordinates=true", on: [.location])
        #expect(place.outcome.summary.contains("37.33182, -122.03118"), "\(place.outcome.summary)")
        let (_, none, asked, _) = try await run("Call nothing", on: [])
        #expect(none.outcome.status == .failed && asked.isEmpty)
    }

    @Test("the demo after some use shows a permission that was taken away and one that has run out")
    func demo() async {
        let book = FileManager.default.temporaryDirectory.appendingPathComponent("demo-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: book) }
        let toolkit = NativeToolsDemo.toolkit(alarms: book, used: true)
        let settings = NativeToolsDemo.connections
        #expect(settings.shortcuts.count == 2 && settings.shortcuts.allSatisfy { $0.problem == nil })
        var offered: Set<ConnectionGroup> = []
        for group in ConnectionGroup.allCases where await toolkit.isOffered(group, in: settings) { offered.insert(group) }
        #expect(offered == [.calendar, .contacts, .alarms, .shortcuts])
        #expect(await toolkit.alarmsSet().map(\.title) == ["Gym"])
        // The fresh one has asked for nothing.
        let fresh = NativeToolsDemo.toolkit(alarms: URL(fileURLWithPath: "/dev/null"))
        #expect(await fresh.ports.permissions.state(of: .calendar) == .notAsked)
    }

    // MARK: - A whole run

    private func run(_ task: String, on: Set<ConnectionGroup>, shortcuts: [ListedShortcut] = [NativeToolsDemo.listed],
                     decide: @escaping @Sendable (ConfirmRequest) -> Bool = { _ in true }) async throws -> (InMemoryNativePhone, RunResult, [ConfirmRequest], [LiveRun.Step]) {
        let clock = clock("2026-12-24T20:13")
        let returns = ShortcutReturns()
        let phone = InMemoryNativePhone(NativeToolsDemo.phone(time: clock).now, onOpen: { NativeToolsDemo.answer($0, as: "250 ml", to: returns) })
        for group in on where group != .device && group != .shortcuts { phone.change { $0.permissions[group] = .allowed } }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("run-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let paths = JarvisPaths(directory: directory)
        let toolkit = NativeToolkit(ports: phone.ports, alarms: paths.alarms, returns: returns)
        let coordinator = JarvisCoordinator(paths: paths, selection: .demo, native: toolkit, demoDelay: .zero)
        var settings = JarvisSettings()
        settings.connections = ConnectionSettings(on: on, shortcuts: shortcuts)
        let gate = RecordingGate(decide)
        let live = Mutex(LiveRun(maxSteps: 40))
        let outcome = await coordinator.run(task: task, settings: settings, human: gate) { e in live.withLock { $0.apply(e) } }
        guard case .finished(_, let result) = outcome else { throw InjectedError(message: "\(outcome)") }
        return (phone, result, gate.asked.withLock { $0 }, live.withLock { $0.steps })
    }

    @Test("a task adds the event with one call, after the owner's yes")
    func calendarRun() async throws {
        let (phone, result, asked, steps) = try await run("Add dinner with Sam on Friday at 7", on: [.calendar])
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(result.outcome.summary.contains("Added to the calendar “Home”") && result.outcome.summary.contains("“Dinner with Sam”"))
        #expect(phone.now.events.last?.title == "Dinner with Sam")
        #expect(steps.map(\.label) == ["Clock now", "Add to your calendar"])
        #expect(result.apps.last == "com.apple.mobilecal", "the answer is about an app it was never in: \(result.apps)")
        // The demo phone shows an app from the start, so there is something Jarvis has read:
        // the call itself is asked about, and then the first use of Calendar.
        #expect(asked.map(\.app) == ["com.apple.mobilecal", "com.apple.mobilecal"])
        #expect(asked.first?.summary.hasPrefix("Run calendar_add (") == true, "\(asked.map(\.summary))")
        #expect(asked.last?.category == .firstUse)
    }

    @Test("a declined call changes nothing")
    func declined() async throws {
        let (phone, result, _, _) = try await run("Add dinner with Sam on Friday at 7", on: [.calendar]) { $0.category == .firstUse }
        #expect(result.outcome.status != .success)
        #expect(phone.now.events.map(\.title) == ["Dentist"])
    }

    @Test("with the group off the task cannot reach the calendar")
    func off() async throws {
        let (phone, result, asked, _) = try await run("Add dinner with Sam on Friday at 7", on: [])
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("there is no tool"), "\(result.outcome.summary)")
        #expect(phone.now.events.count == 1 && asked.isEmpty)
    }

    @Test("a listed Shortcut runs after one question; one that is not listed is refused unasked")
    func shortcutRun() async throws {
        let (phone, result, asked, _) = try await run("Run my Log water shortcut", on: [.shortcuts])
        #expect(result.outcome.summary == "The Shortcut “Log water” ran. Its answer: 250 ml")
        #expect(phone.now.opened.count == 1)
        #expect(asked.map(\.summary).allSatisfy { $0.contains("Shortcut \"Log water\"") } && asked.count == 1, "\(asked.map(\.summary))")
        let (other, refused, unasked, _) = try await run("Run my Movie night shortcut", on: [.shortcuts])
        #expect(refused.outcome.status == .failed)
        #expect(refused.outcome.summary.contains("there is no tool"), "\(refused.outcome.summary)")
        #expect(other.now.opened.isEmpty && unasked.isEmpty)
    }
}

/// The owner at the phone: answers every question with `rule` and keeps what was asked.
private final class RecordingGate: HumanGate {
    let asked = Mutex<[ConfirmRequest]>([])
    private let rule: @Sendable (ConfirmRequest) -> Bool

    init(_ rule: @escaping @Sendable (ConfirmRequest) -> Bool) { self.rule = rule }

    func confirm(_ request: ConfirmRequest) async throws -> Bool { try await decide(request).approved }

    func decide(_ request: ConfirmRequest) async throws -> OwnerDecision {
        asked.withLock { $0.append(request) }
        return OwnerDecision(approved: rule(request), byPhone: true)
    }

    func answer(_ question: String) async throws -> String { "" }
}
