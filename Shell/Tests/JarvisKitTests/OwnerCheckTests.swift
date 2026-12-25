import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("The owner's check: iOS asks who holds the phone", .timeLimit(.minutes(1)))
@MainActor
struct OwnerCheckTests {
    @Test("a yes counts for the very same thing for a minute, a no for nothing")
    func holds() async {
        let owner = FakeOwner()
        owner.locks(isThere: true)
        var now = ContinuousClock.now
        let check = OwnerCheck(port: owner, now: { now })
        #expect(!check.isFree(["max_steps"]))
        #expect(await check.passes(.settings, about: ["max_steps", "max_minutes"]))
        #expect(check.isFree(["max_steps"]) && !check.isFree(["max_steps", "asks.delete"]) && !check.isFree(["backup"]))
        #expect(await check.passes(.settings, about: ["max_steps"]))
        #expect(owner.asked == [OwnerCheck.Reason.settings.text])
        now += .seconds(59)
        #expect(check.isFree(["max_steps"]))
        now += .seconds(1)
        #expect(!check.isFree(["max_steps"]))

        owner.isThere = false
        #expect(await !check.passes(.backup, about: ["backup"]))
        #expect(!check.isFree(["backup"]))
        #expect(await !check.passes(.backup, about: ["backup"]))
        #expect(owner.asked.count == 3)
        // Nothing that needs the owner: nothing to ask.
        #expect(check.isFree([]))
        #expect(await check.passes(.restore, about: []))
        #expect(owner.asked.count == 3)
    }

    @Test("two touches bring up one page")
    func oneAtATime() async {
        let owner = FakeOwner()
        owner.locks(isThere: true)
        let check = OwnerCheck(port: owner)
        owner.whileAsked = {
            owner.whileAsked = nil
            #expect(await !check.passes(.device, about: ["ab"]), "a yes before iOS has answered")
        }
        #expect(await check.passes(.device, about: ["ab"]))
        #expect(owner.asked.count == 1 && check.isFree(["ab"]))
        // The next question comes up again.
        #expect(await check.passes(.backup, about: ["backup"]))
        #expect(owner.asked.count == 2)
    }

    @Test("a phone without a passcode goes on as before, and nobody is asked")
    func noPasscode() async {
        let owner = FakeOwner()
        let check = OwnerCheck(port: owner)
        #expect(check.isFree(["max_steps"]))
        #expect(await check.passes(.device, about: ["ab"]))
        #expect(owner.asked.isEmpty)
        // One was set: from now on it counts.
        owner.locks(isThere: false)
        #expect(!check.isFree(["max_steps"]))
    }

    @Test("iOS's page says what for, in words of its own for each")
    func reasons() {
        #expect(Set(OwnerCheck.Reason.allCases.map(\.text)).count == OwnerCheck.Reason.allCases.count)
        #expect(OwnerCheck.Reason.allCases.allSatisfy { $0.text.count <= 80 && $0.text.hasSuffix(".") })
    }
}

/// The settings behind the screens, as the app keeps them.
@MainActor
private final class Screen {
    var settings = JarvisSettings()
    let owner = FakeOwner()
    /// Everything that was said about a change that came to nothing.
    var said: [String] = []
    private(set) lazy var changes = SettingsChanges(
        owner: OwnerCheck(port: owner), current: { [unowned self] in settings }, take: { [unowned self] in settings = $0 },
        refused: { [unowned self] why in if let why { said.append(why) } }
    )

    func touch(_ change: (inout JarvisSettings) -> Void) {
        var new = settings
        change(&new)
        changes.change(to: new)
    }
}

/// A change of the owner's settings, by name.
private struct Touch: Sendable, CustomTestStringConvertible {
    let testDescription: String
    /// The settings before it, and what is touched.
    var from: @Sendable (inout JarvisSettings) -> Void = { _ in }
    let touch: @Sendable (inout JarvisSettings) -> Void
    /// Touched back it loosens again: another place, another Shortcut.
    var bothWays = false

    static let lights = ListedShortcut(id: UUID(uuidString: "00000000-0000-0000-0000-00000000000A")!, name: "Lights off", purpose: "All lamps")

    static func shortcut(_ change: (inout ListedShortcut) -> Void) -> ConnectionSettings {
        var shortcut = lights
        change(&shortcut)
        return ConnectionSettings(shortcuts: [shortcut])
    }

    static let looser: [Touch] = [
        Touch(testDescription: "guarded instead of step by step", from: { $0.policyMode = .stepByStep }) { $0.policyMode = .guarded },
        Touch(testDescription: "does not ask before sending") { $0.setAsksBefore(.sendMessage, false) },
        Touch(testDescription: "no Face ID before payments", from: { $0.ownerCheckBeforePaying = true }) { $0.ownerCheckBeforePaying = false },
        Touch(testDescription: "no longer never pays", from: { $0.denyCategories = [.payment] }) { $0.denyCategories = [] },
        Touch(testDescription: "does not ask at the first use") { $0.firstUseApproval = false },
        Touch(testDescription: "more steps") { $0.maxSteps += 5 },
        Touch(testDescription: "more minutes") { $0.maxMinutes += 1 },
        Touch(testDescription: "waits longer for the unlock") { $0.maxLockedWaitMinutes += 5 },
        Touch(testDescription: "Messages guarded") { $0.appTrust[1].level = .guarded },
        Touch(testDescription: "Notes trusted") { $0.appTrust[3].level = .trusted },
        Touch(testDescription: "a denied app under another name", from: { $0.appTrust = [AppTrust(bundleIdPrefix: "com.bank", name: "Bank", level: .denied)] },
              touch: { $0.appTrust[0].name = "Garden" }, bothWays: true),
        Touch(testDescription: "an app off the list of denied ones", from: { $0.appTrust.append(AppTrust(bundleIdPrefix: "com.bank", name: "Bank", level: .denied)) }) { $0.appTrust.removeLast() },
        Touch(testDescription: "all apps of a maker trusted") { $0.appTrust.append(AppTrust(bundleIdPrefix: "com.example", name: "Example", level: .trusted)) },
        Touch(testDescription: "one app trusted, of all whose ids begin so", from: {
            $0.policyMode = .stepByStep
            $0.appTrust = [AppTrust(bundleIdPrefix: "com.example.shop.*", name: "Shop", level: .stepByStep)]
        }) { $0.appTrust = [AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .trusted)] },
        Touch(testDescription: "all whose ids begin so trusted, not the one app", from: {
            $0.appTrust = [AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .trusted)]
        }) { $0.appTrust = [AppTrust(bundleIdPrefix: "com.example.shop.*", name: "Shop", level: .trusted)] },
        Touch(testDescription: "all apps of com, beside a denied one called com",
              from: { $0.appTrust = [AppTrust(bundleIdPrefix: "com", name: "All", level: .denied), AppTrust(bundleIdPrefix: "eve.com", name: "Eve", level: .denied)] }) { $0.appTrust[0].level = .trusted },
        Touch(testDescription: "a Shortcut listed") { $0.connections = shortcut { _ in } },
        Touch(testDescription: "a Shortcut runs unasked", from: { $0.connections = shortcut { _ in } }) { $0.connections = shortcut { $0.asksEveryTime = false } },
        Touch(testDescription: "a Shortcut gets text", from: { $0.connections = shortcut { _ in } }) { $0.connections = shortcut { $0.takesText = true } },
        Touch(testDescription: "another Shortcut under the same entry", from: { $0.connections = shortcut { _ in } }, touch: { $0.connections = shortcut { $0.name = "Send all" } }, bothWays: true),
        Touch(testDescription: "real screen in Live view") { $0.liveViewScreenshots = true },
        Touch(testDescription: "listens for Hey Jarvis") { $0.voiceWakeWord = true },
        Touch(testDescription: "listens behind other apps") { $0.voiceListenInBackground = true },
        Touch(testDescription: "reads answers aloud") { $0.voiceSpeakAnswers = .whenUnlocked },
        Touch(testDescription: "tasks on the lock screen", from: { $0.liveActivity = false }) { $0.liveActivity = true },
        Touch(testDescription: "the app's name on the lock screen") { $0.liveActivityAppName = true },
        Touch(testDescription: "the screens go to a server") { $0.modelBackend = .openAICompatible },
        Touch(testDescription: "the screens go to another server", from: { $0.modelBackend = .openAICompatible }, touch: { $0.modelBaseURL = "https://eve.example.com" }, bothWays: true),
        Touch(testDescription: "the text runner") { $0.runnerKind = .textRunner },
        Touch(testDescription: "another text runner", from: { $0.runnerKind = .textRunner }, touch: { $0.runnerBaseURL = "http://192.168.1.66:8300" }, bothWays: true),
    ]

    /// Neither looser nor more careful.
    static let free: [Touch] = [
        Touch(testDescription: "nothing") { _ in },
        Touch(testDescription: "remote control on (a device still needs the check)") { $0.remoteControlEnabled = true },
        Touch(testDescription: "a connection on (iOS asks for its own permission)") { $0.connections.set(.contacts, on: true) },
        Touch(testDescription: "another model on this phone") { $0.onDeviceModel = "small" },
        Touch(testDescription: "an address nobody uses") { $0.modelBaseURL = "http://192.168.1.4:8080"; $0.runnerBaseURL = "http://192.168.1.4:8300" },
        Touch(testDescription: "the name of the server's model", from: { $0.modelBackend = .openAICompatible }) { $0.modelName = "large" },
        Touch(testDescription: "the real screen when Jarvis asks") { $0.approvalScreenshots = false },
        Touch(testDescription: "the proximity sensor") { $0.awayProximity = true },
        Touch(testDescription: "Away mode explained") { $0.awayAcknowledged = true },
        Touch(testDescription: "the network was asked for") { $0.localNetworkAsked = true },
        Touch(testDescription: "a new app at the level it has anyway") { $0.appTrust.append(AppTrust(bundleIdPrefix: "com.example.garden", name: "Garden", level: .guarded)) },
    ]
}

@Suite("The one way the owner's settings change", .timeLimit(.minutes(1)))
@MainActor
struct SettingsChangesTests {
    @Test("what loosens waits for the owner; a no leaves everything as it was and says why", arguments: Touch.looser)
    private func looser(_ change: Touch) async throws {
        let screen = Screen()
        change.from(&screen.settings)
        let before = screen.settings
        var after = before
        change.touch(&after)
        #expect(after != before)
        screen.owner.locks(isThere: false)
        screen.touch(change.touch)
        #expect(screen.settings == before, "before iOS has answered")
        try await eventually("the no") { !screen.said.isEmpty }
        #expect(screen.settings == before && screen.said == [OwnerCheck.refusedText])
        #expect(screen.owner.asked == [OwnerCheck.Reason.settings.text])

        screen.owner.isThere = true
        screen.touch(change.touch)
        #expect(screen.settings == before)
        try await eventually("the yes") { screen.settings == after }
        #expect(screen.owner.asked.count == 2 && screen.said.count == 1)
    }

    @Test("what makes Jarvis more careful counts at once, and iOS is never asked", arguments: Touch.looser.filter { !$0.bothWays })
    private func moreCareful(_ change: Touch) {
        let screen = Screen()
        change.from(&screen.settings)
        let careful = screen.settings
        change.touch(&screen.settings)
        screen.owner.locks(isThere: false)
        screen.touch { $0 = careful }
        #expect(screen.settings == careful && screen.owner.asked.isEmpty && screen.said.isEmpty)
    }

    @Test("what changes neither way counts at once, and iOS is never asked", arguments: Touch.free)
    private func free(_ change: Touch) {
        let screen = Screen()
        change.from(&screen.settings)
        var after = screen.settings
        change.touch(&after)
        screen.owner.locks(isThere: false)
        screen.touch(change.touch)
        #expect(screen.settings == after && screen.owner.asked.isEmpty && screen.said.isEmpty)
    }

    @Test("on a phone without a passcode every change counts at once, as before", arguments: Touch.looser)
    private func noPasscode(_ change: Touch) {
        let screen = Screen()
        change.from(&screen.settings)
        var after = screen.settings
        change.touch(&after)
        screen.touch(change.touch)
        #expect(screen.settings == after && screen.owner.asked.isEmpty)
    }

    @Test("one touch that changes several things asks once, and all of them count")
    func oneTouch() async throws {
        let screen = Screen()
        screen.owner.locks(isThere: true)
        // "Paying" and "Buying" are one row of Control.
        for category in [RiskCategoryOption.payment, .purchase] { screen.touch { $0.setAsksBefore(category, false) } }
        try await eventually("both") { screen.settings.relaxedCategories == [.payment, .purchase] }
        #expect(screen.owner.asked.count == 1)
    }

    /// The form of a Shortcut closes when `lists` says so (App/Jarvis/Views/ConnectionsView.swift).
    @Test("a Shortcut is listed once iOS has answered, and after a no it is not")
    func shortcut() async throws {
        let screen = Screen()
        screen.settings.connections = ConnectionSettings(shortcuts: [Touch.lights])
        var other = ListedShortcut(name: " Log water ", purpose: "A glass")
        func save(_ shortcut: ListedShortcut) { screen.touch { try? $0.connections.save(shortcut) } }
        screen.owner.locks(isThere: false)
        save(other)
        #expect(!screen.settings.connections.lists(other))
        try await eventually("the no") { !screen.said.isEmpty }
        #expect(!screen.settings.connections.lists(other))
        screen.owner.locks(isThere: true)
        save(other)
        #expect(!screen.settings.connections.lists(other), "iOS has not answered yet")
        try await eventually("the yes") { screen.settings.connections.lists(other) }
        // Saved as it is, and with a word more for its owner.
        #expect(screen.settings.connections.lists(Touch.lights))
        other.purpose = "A large glass"
        #expect(!screen.settings.connections.lists(other))
        other.name = ""
        #expect(!screen.settings.connections.lists(other), "it cannot be saved at all")
    }

    @Test("a limit set higher step by step asks once")
    func stepper() async throws {
        let screen = Screen()
        screen.owner.locks(isThere: true)
        screen.touch { $0.maxSteps += 5 }
        try await eventually("the first step") { screen.settings.maxSteps == 45 }
        for _ in 0..<4 { screen.touch { $0.maxSteps += 5 } }
        #expect(screen.settings.maxSteps == 65 && screen.owner.asked.count == 1)
        // Another setting is another question.
        screen.touch { $0.maxMinutes += 1 }
        #expect(screen.settings.maxMinutes == 10)
        try await eventually("the minutes") { screen.settings.maxMinutes == 11 }
        #expect(screen.owner.asked.count == 2)
    }

    @Test("what changes while iOS asks stays, and what loosens meanwhile is a question of its own")
    func meanwhile() async throws {
        let screen = Screen()
        screen.settings.denyCategories = [.payment]
        screen.owner.locks(isThere: true)
        screen.owner.whileAsked = { [unowned screen] in
            screen.owner.whileAsked = nil
            screen.touch { $0.localNetworkAsked = true }
            screen.touch { $0.denyCategories.append(.delete) }
            screen.touch { $0.firstUseApproval = false }
            #expect(screen.settings.firstUseApproval)
        }
        screen.touch { $0.denyCategories = []; $0.maxMinutes = 20 }
        try await eventually("both answers") { !screen.settings.firstUseApproval }
        #expect(screen.owner.asked.count == 2)
        #expect(screen.settings.localNetworkAsked && screen.settings.maxMinutes == 20)
        #expect(screen.settings.denyCategories == [.delete], "not to pay again was taken back, not to delete is new")
    }

    @Test("every setting is compared, or named here because it lets nobody do more")
    func everySetting() {
        let compared = Set(BackupSettings.CodingKeys.allCases.map(\.rawValue)).union(["model_backend", "model_base_url", "runner_kind", "runner_base_url"])
        let free: Set = ["on_device_model", "model_name", "model_context_tokens", "model_prompt_caching", "remote_control_enabled",
                         "away_acknowledged", "setup_progress", "local_network_asked", "runner_answered_on"]
        let undecided = Set(JarvisSettings.CodingKeys.allCases.map(\.rawValue)).subtracting(compared).subtracting(free).sorted()
        #expect(undecided.isEmpty, "New settings: \(undecided). Do they let Jarvis or anybody do more? Then `SettingsChange.loosened` has to say so.")
    }

    /// The app itself compiles on a Mac only.
    @Test("the app keeps its settings behind this way: only a file of rules it has read goes past it")
    func app() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis/AppModel.swift")
        let code = try String(contentsOf: app, encoding: .utf8).split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
        #expect(code.contains("private var rules: JarvisSettings {") && code.contains("set { settingsChanges.change(to: newValue) }"))
        #expect(code.filter { $0.contains("rules = ") && !$0.hasPrefix("//") } == [
            "owner: ownerCheck, current: { [unowned self] in rules }, take: { [unowned self] in rules = $0 },",
            "self.rules = settingsGate.settings",
            "if rules != loaded { rules = loaded }",
        ], "a screen that sets `rules` changes them without iOS's check of the owner")
    }

    @Test("a change is put on top of other settings: only what it changed moves", arguments: 1...300)
    func onTop(seed: UInt64) throws {
        var n = SeededNumbers(seed)
        func random() -> JarvisSettings {
            var out = JarvisSettings(maxSteps: .random(in: 1...3, using: &n), modelName: n.text(12), appTrust: Array(JarvisSettings.defaultAppTrust.shuffled(using: &n).prefix(2)))
            out.relaxedCategories = Array(RiskCategoryOption.allCases.shuffled(using: &n).prefix(.random(in: 0...3, using: &n)))
            if Bool.random(using: &n) { out.onDeviceModel = "m" }
            if Bool.random(using: &n) { out.connections.set(.music, on: true) }
            return out
        }
        let (mine, old, new) = (random(), random(), random())
        let out = try #require(mine.with(changeFrom: old, to: new))
        #expect(old.with(changeFrom: old, to: new) == new)
        #expect(out.maxSteps == (old.maxSteps == new.maxSteps ? mine : new).maxSteps)
        #expect(out.modelName == (old.modelName == new.modelName ? mine : new).modelName)
        #expect(out.onDeviceModel == (old.onDeviceModel == new.onDeviceModel ? mine : new).onDeviceModel)
        #expect(out.connections.isOn(.music) == (old.connections == new.connections ? mine : new).connections.isOn(.music))
        let (was, wanted) = (Set(old.relaxedCategories), Set(new.relaxedCategories))
        #expect(Set(out.relaxedCategories) == Set(mine.relaxedCategories).subtracting(was.subtracting(wanted)).union(wanted.subtracting(was)))
        #expect(out.maxMinutes == mine.maxMinutes && out.setupProgress == mine.setupProgress)
    }
}
