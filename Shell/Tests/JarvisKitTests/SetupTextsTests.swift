import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What the setup tells the owner to do, read as a whole: it never asks for a secret, and what
/// lowers the phone's protection is said in plain words where it stands.
@Suite("Setup: what the pages say", .timeLimit(.minutes(1)))
struct SetupTextsTests {
    /// Every sentence of the setup with the note under it.
    private var lines: [(text: String, note: String)] {
        var lines: [(String, String)] = []
        for guide in SetupGuide.all {
            lines += [(guide.title.text, ""), (guide.intro.text, "")]
            for part in guide.parts {
                if let title = part.title { lines.append((title.text, "")) }
                lines += part.steps.map { ($0.text.text, $0.note?.text ?? "") }
            }
        }
        for step in SetupProgress.Step.allCases {
            let page = FirstRunCopy.page(step)
            lines += [(page.title.text, ""), (page.intro.text, "")]
        }
        lines += (FirstRunCopy.never + FirstRunCopy.asks + FirstRunCopy.tryIt).map { ($0.text, "") }
        lines += AwayModeCopy.costs.map { ($0.title, $0.detail) }
        for (id, states) in SetupFixture.states { lines += states.map { ($0.sentence.text, "\(id)") } }
        return lines
    }

    @Test("no line asks for a passcode or a password; where iOS asks, the line says that it is iOS")
    func secrets() {
        var askedByIOS: Set<String> = []
        for (text, note) in lines {
            let words = text.lowercased()
            #expect(!words.contains("password") || words.hasPrefix("type a password"), "\(text)")
            guard words.contains("passcode"), !words.hasPrefix("type a password") else { continue }
            askedByIOS.insert(text)
            #expect(words.hasPrefix("if this iphone asks"), "\(text)")
            #expect(note.contains("iOS asks, not Jarvis"), "\(text)")
            #expect(note.contains("never asks for your passcode"), "\(text)")
        }
        #expect(askedByIOS.count == 1, "the same words wherever the runner is started")
        #expect(FirstRunCopy.never.contains { $0.text.hasPrefix("Type a password") }, "the list of what Jarvis never does lost its first line")
    }

    @Test("what lowers the phone's protection says so, and how to undo it")
    func protections() {
        let developer = lines.filter { $0.text.contains("Developer Mode") }
        #expect(!developer.isEmpty)
        for line in developer {
            #expect(line.note.contains("less protected") && line.note.contains("switch it off"), "\(line)")
        }
        let automation = lines.filter { $0.text.contains("UI Automation") }
        #expect(!automation.isEmpty)
        for line in automation {
            #expect(line.note.contains("a computer you trust") && line.note.contains("switch it off"), "\(line)")
        }
        let autoLock = lines.filter { $0.text.contains("Auto-Lock") }
        #expect(!autoLock.isEmpty)
        for line in autoLock { #expect(line.note.contains("applies to all use of the phone"), "\(line)") }
        for (text, _) in lines {
            for protection in ["Face ID", "Lockdown", "Stolen Device", "Find My", "Screen Time"] where text.contains(protection) {
                #expect(!text.lowercased().contains("switch") && !text.lowercased().contains("turn off"), "\(text)")
            }
        }
    }

    @Test("one action per line, and every page the checks point to has its guide or its screen")
    func pages() {
        for guide in SetupGuide.all {
            for step in guide.parts.flatMap(\.steps) {
                #expect(step.text.text.hasSuffix("."), "\(step.text)")
                #expect(!step.text.text.dropLast().contains(". "), "two actions on one line: \(step.text)")
            }
        }
        let screens: Set<SetupPage> = [.setup, .firstRun, .model, .away, .connections, .backup, .remoteControl]
        let actions = SetupFixture.states.values.joined().compactMap(\.action) + SetupGuide.all.flatMap(\.parts).flatMap(\.steps).compactMap(\.action)
        for action in actions {
            guard case .page(let page) = action.kind else { continue }
            #expect(SetupGuide.on(page) != nil || screens.contains(page), "the button \(action.label) opens nothing")
        }
        // The reminder two days before the end leads there, while a backup can still be made.
        #expect(SetupGuide.installation.parts.first?.steps.first?.action?.kind == .page(.backup))
    }

    /// Opening an app that still runs only shows it: iOS starts it anew only after it was closed.
    @Test("a runner that is still open is closed first; one that is not there is opened; before the very first start its way is cleared")
    func runnerPages() {
        func firstStep(_ runner: RunnerReadiness, part: Int = 0) -> String {
            guard case .page(let page)? = RunnerCheck.state(runner).action?.kind, page.check == .runner else { return "no page about the runner" }
            return SetupGuide.on(page)?.parts[part].steps.first?.text.text ?? "no steps"
        }
        #expect(firstStep(.neverStarted).contains("Enable UI Automation"))
        for step in [firstStep(.neverStarted, part: 1), firstStep(.notRunning)] {
            #expect(step.hasPrefix("Open the app \(RunnerReadiness.appName)"))
        }
        for runner in [RunnerReadiness.silent, .stuck, .wrongKey, .notAllowed, .failing(""), .busy, .iOSUpdated] {
            #expect(firstStep(runner) == "Open the app switcher.", "\(runner)")
        }
    }

    /// An owner without a Mac installed with iloader, and what ends a start most easily is a
    /// passcode nobody entered.
    @Test("a runner that closes again, and a renewal: the passcode first, then the steps for both ways of installing")
    func bothWays() throws {
        for guide in [SetupGuide.runnerFirst, .runner] {
            let steps = try #require(guide.parts.first { $0.title == "If it opens and closes again" }).steps
            let commands = steps.compactMap { $0.command?.text }.joined(separator: "\n")
            let lines = guide.parts.flatMap(\.steps).map(\.text.text).joined(separator: "\n")
            #expect(steps[1].text.text.contains("passcode"))
            for command in ["install-on-iphone.sh --start", "pymobiledevice3 mounter auto-mount"] { #expect(commands.contains(command)) }
            for line in ["Enable UI Automation", "iPhone Mirroring"] { #expect(lines.contains(line)) }
        }
        #expect(SetupGuide.installation.parts.contains { $0.title == "If you installed it with iloader" })
    }

    /// The order of docs/INSTALL.md: what costs nothing first, and installing again last.
    @Test("after an update of iOS: open the runner, then the computer, Xcode before its command, then install both again")
    func updatedPage() throws {
        let steps = SetupGuide.runnerUpdated.parts.flatMap(\.steps)
        func place(_ words: String) throws -> Int {
            try #require(steps.firstIndex { ($0.text.text + ($0.command?.text ?? "")).contains(words) }, "\(words)")
        }
        let order = try ["Open it again", "Update Xcode", "install-on-iphone.sh --start", "pymobiledevice3 mounter auto-mount"].map(place)
        #expect(order == order.sorted())
        let again = try #require(steps.firstIndex { $0.action?.kind == .page(.installation) })
        #expect(again > order[3])
        #expect(SetupPage.runnerUpdated.check == .runner)
    }

    /// What iOS shows the owner when it asks for a permission, as project.yml has it.
    private func question(_ key: String) throws -> Substring {
        let project = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("project.yml")
        return try #require(String(contentsOf: project, encoding: .utf8).split(separator: "\n").first { $0.contains("\(key):") })
    }

    @Test("iOS's question about the camera names its one use and what is not kept")
    func cameraQuestion() throws {
        let line = try question("NSCameraUsageDescription")
        #expect(line.contains("pairing code") && line.contains("Control another phone") && line.contains("no picture"), "\(line)")
        #expect(!line.contains("Playground"), "the owner would read that Jarvis does not ask for this: \(line)")
    }

    /// iOS's question about the local network shows this text, and nothing else, whatever brought
    /// the question up.
    @Test("iOS's question about the local network names every use of it")
    func localNetworkQuestion() throws {
        let line = try question("NSLocalNetworkUsageDescription")
        #expect(line.contains("a model you connected there") && line.contains("Remote control"))
        #expect(!line.contains("only for"))
    }

    /// The guides and the document say the same, so the one is not changed without the other.
    @Test("every command of a guide stands in docs/INSTALL.md")
    func commands() throws {
        let repository = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let document = try String(contentsOf: repository.appendingPathComponent("docs/INSTALL.md"), encoding: .utf8)
        let commands = SetupGuide.all.flatMap(\.parts).flatMap(\.steps).compactMap { $0.command?.text }
        #expect(!commands.isEmpty)
        for command in commands { #expect(document.contains("`\(command)`"), "\(command)") }
    }

    @Test("the fixture holds every state of every check in the app's order")
    func fixture() async {
        let ready = await ReadinessList(checks: SetupFixture.checks(SetupFixture.ready)).look()
        #expect(ready.rows.map(\.id) == [.runner, .room, .model, .installation, .notifications, .background, .calls, .backup, .voice, .connections, .localNetwork, .away])
        #expect(ready.rows.allSatisfy { $0.state.isReady })
        #expect(SetupFixture.states[.runner]?.count == RunnerAndModelCheckTests.runners.count)
        #expect(SetupFixture.states[.model]?.count == RunnerAndModelCheckTests.models.count)
        var seen: [ReadinessCheckID: Set<String>] = [:]
        for column in 0..<SetupFixture.columns {
            for row in await ReadinessList(checks: SetupFixture.checks("\(SetupFixture.columnPrefix)\(column)")).look().rows {
                seen[row.id, default: []].insert("\(row.state)")
            }
        }
        for (id, states) in SetupFixture.states {
            #expect(seen[id] == Set(states.map { "\($0)" }), "not every state of \(id) is shown")
        }
        // The one for the UI test goes through the same states in one list.
        let column = SetupFixture.Column()
        let all = await ReadinessList(checks: SetupFixture.checks(SetupFixture.allColumns, column: column))
        for n in 0..<SetupFixture.columns {
            let name = "\(SetupFixture.columnPrefix)\(n)"
            #expect(column.name == name)
            let expected = await ReadinessList(checks: SetupFixture.checks(name)).look().rows
            #expect(await all.look().rows == expected, "\(name)")
            column.next()
        }
        let fresh = await ReadinessList(checks: SetupFixture.checks(SetupFixture.fresh)).look()
        #expect(fresh.block(for: .task)?.missing.map(\.id) == [.runner, .model])
    }

    @Test("a tap on a fixture's question answers it")
    @MainActor
    func fixtureAnswers() async {
        let list = ReadinessList(checks: SetupFixture.checks(SetupFixture.fresh))
        await list.look()
        #expect(list.report[.notifications]?.state.action?.kind == .systemQuestion)
        await list.act(on: .notifications)
        #expect(list.report[.notifications]?.state.isReady == true)
    }

    @Test("settings: the first run's place is kept; an older or a broken value shows it again")
    func settings() throws {
        var settings = JarvisSettings()
        #expect(settings.setupProgress.opensAtLaunch && !settings.localNetworkAsked)
        settings.setupProgress = SetupProgress(phase: .left, step: .tryIt, callsAreBanners: true, lastBackup: 1_798_000_000)
        settings.localNetworkAsked = true
        settings.runnerAnsweredOn = PhoneVersion([27, 0])
        let kept = try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(settings))
        #expect(kept == settings)
        #expect(kept.runnerAnsweredOn == PhoneVersion([27]))
        // A file from before the card about notifications could be put away.
        let older = try JSONDecoder().decode(JarvisSettings.self, from: Data(#"{"policy_mode":"step_by_step","setup_progress":{"phase":"left","step":"model"}}"#.utf8))
        #expect(older.setupProgress == SetupProgress(phase: .left, step: .model))
        for file in [#"{"policy_mode":"step_by_step"}"#, #"{"policy_mode":"step_by_step","setup_progress":{"phase":"on the moon","step":"model"},"local_network_asked":"yes"}"#] {
            let read = try JSONDecoder().decode(JarvisSettings.self, from: Data(file.utf8))
            #expect(read.setupProgress == SetupProgress())
            #expect(!read.localNetworkAsked)
            #expect(read.policyMode == .stepByStep, "the setup's value cost the owner a rule")
        }
        for (value, version) in [(#""27.1.2""#, PhoneVersion([27, 1, 2])), (#""the one after 27""#, nil), ("27", nil), (#""""#, nil), ("null", nil), (#""27.1; 28""#, nil)] {
            let read = try JSONDecoder().decode(JarvisSettings.self, from: Data(#"{"policy_mode":"step_by_step","runner_answered_on":\#(value)}"#.utf8))
            #expect(read.runnerAnsweredOn == version && read.policyMode == .stepByStep, "\(value)")
        }
    }
}
