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
        var askedByIOS = 0
        for (text, note) in lines {
            let words = text.lowercased()
            #expect(!words.contains("password") || words.hasPrefix("type a password"), "\(text)")
            guard words.contains("passcode"), !words.hasPrefix("type a password") else { continue }
            askedByIOS += 1
            #expect(words.hasPrefix("if this iphone asks"), "\(text)")
            #expect(note.contains("iOS asks, not Jarvis"), "\(text)")
            #expect(note.contains("never asks for your passcode"), "\(text)")
        }
        #expect(askedByIOS == 1)
        #expect(FirstRunCopy.never.contains { $0.text.hasPrefix("Type a password") }, "the list of what Jarvis never does lost its first line")
    }

    @Test("what lowers the phone's protection says so, and how to undo it")
    func protections() {
        let developer = lines.filter { $0.text.contains("Developer Mode") }
        #expect(!developer.isEmpty)
        for line in developer {
            #expect(line.note.contains("less protected") && line.note.contains("switch it off"), "\(line)")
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
        let screens: Set<SetupPage> = [.setup, .firstRun, .model, .away, .remoteControl]
        for state in SetupFixture.states.values.joined() {
            guard case .page(let page)? = state.action?.kind else { continue }
            #expect(SetupGuide.on(page) != nil || screens.contains(page), "the button \(state.action!.label) opens nothing")
        }
    }

    @Test("the fixture holds every state of every check in the app's order")
    func fixture() async {
        let ready = await ReadinessList(checks: SetupFixture.checks(SetupFixture.ready)).look()
        #expect(ready.rows.map(\.id) == [.runner, .room, .model, .installation, .notifications, .background, .voice, .localNetwork, .away])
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
        settings.setupProgress = SetupProgress(phase: .left, step: .tryIt)
        settings.localNetworkAsked = true
        let kept = try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(settings))
        #expect(kept == settings)
        for file in [#"{"policy_mode":"step_by_step"}"#, #"{"policy_mode":"step_by_step","setup_progress":{"phase":"on the moon","step":"model"},"local_network_asked":"yes"}"#] {
            let read = try JSONDecoder().decode(JarvisSettings.self, from: Data(file.utf8))
            #expect(read.setupProgress == SetupProgress())
            #expect(!read.localNetworkAsked)
            #expect(read.policyMode == .stepByStep, "the setup's value cost the owner a rule")
        }
    }
}
