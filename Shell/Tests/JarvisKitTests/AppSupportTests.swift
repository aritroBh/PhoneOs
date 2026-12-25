import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

private func tempDirectory() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-tests-\(UUID().uuidString)")
}

@Suite("JarvisSettings", .timeLimit(.minutes(1)))
struct SettingsTests {
    @Test("round trip; missing fields and unknown keys take defaults; a safety field that cannot be decoded fails the decode")
    func codable() throws {
        var settings = JarvisSettings()
        settings.policyMode = .stepByStep
        settings.denyCategories = [.payment]
        settings.setAsksBefore(.systemSetting, false)
        settings.appTrust.append(AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .trusted))
        let data = try JSONEncoder().encode(settings)
        #expect(try JSONDecoder().decode(JarvisSettings.self, from: data) == settings)

        let partial = #"{"policy_mode":"step_by_step","deny_categories":["payment"],"model_name":7,"future":1}"#
        let decoded = try JSONDecoder().decode(JarvisSettings.self, from: Data(partial.utf8))
        #expect(decoded.policyMode == .stepByStep)
        #expect(decoded.denyCategories == [.payment])
        #expect(decoded.maxSteps == 40, "a missing field takes the default")
        #expect(decoded.modelName == "local-model", "a wrongly typed non-safety field takes the default")
        #expect(decoded.appTrust == JarvisSettings.defaultAppTrust)

        // Before: an unknown category was skipped and a wrongly typed limit took the default.
        // Both now fail the decode (the file is reported damaged, see StoredFileTests).
        let unknownCategory = #"{"deny_categories":["payment","teleport"]}"#
        #expect(throws: DecodingError.self) { try JSONDecoder().decode(JarvisSettings.self, from: Data(unknownCategory.utf8)) }
        let wrongLimit = #"{"max_steps":"x"}"#
        #expect(throws: DecodingError.self) { try JSONDecoder().decode(JarvisSettings.self, from: Data(wrongLimit.utf8)) }
    }

    @Test("apply maps onto the core's default policy and keeps its other defaults")
    func applyToPolicy() throws {
        var settings = JarvisSettings(policyMode: .stepByStep, firstUseApproval: false, denyCategories: [.purchase],
                                      maxSteps: 12, maxMinutes: 3)
        settings.setAsksBefore(.systemSetting, false)
        var policy = try defaultPolicy()
        let defaults = policy
        settings.apply(to: &policy)
        #expect(policy.mode == .stepByStep)
        #expect(!policy.firstUseApproval)
        #expect(policy.denyCategories.contains(.purchase))
        #expect(!policy.confirm.contains(.systemSetting))
        #expect(policy.confirm.contains(.payment))
        #expect(policy.maxSteps == 12)
        #expect(policy.maxDurationMs == 180_000)
        #expect(policy.maxLockedWaitMs == 30 * 60_000, "the default lock wait")
        #expect(policy.deniedApps == defaults.deniedApps, "Passwords and Wallet stay denied")
        // Each rule carries the app's display name (the core matches icons by it).
        #expect(policy.appRules.contains(AppRule(bundleIdPrefix: "com.apple.MobileSMS", level: .stepByStep, name: "Messages")))
        #expect(policy.appRules.contains(AppRule(bundleIdPrefix: "com.apple.Passbook", level: .denied, name: "Wallet")))

        settings.maxSteps = 0
        settings.maxMinutes = 10_000
        settings.maxLockedWaitMinutes = 0
        settings.apply(to: &policy)
        #expect(policy.maxLockedWaitMs == 60_000)
        #expect(policy.maxSteps == 1)
        #expect(policy.maxDurationMs == 120 * 60_000)
    }

    @Test("apply passes each app's display name; a blank name is left out")
    func applyPassesDisplayNames() throws {
        let settings = JarvisSettings(appTrust: [
            AppTrust(bundleIdPrefix: " com.examplebank.mobile ", name: "  My Bank ", level: .denied),
            AppTrust(bundleIdPrefix: "com.example.notes", name: "   ", level: .trusted),
        ])
        var policy = try defaultPolicy()
        settings.apply(to: &policy)
        // The owner's rules come first; the catalog's suggestions follow them.
        #expect(Array(policy.appRules.prefix(2)) == [
            AppRule(bundleIdPrefix: "com.examplebank.mobile", level: .denied, name: "My Bank"),
            AppRule(bundleIdPrefix: "com.example.notes", level: .trusted, name: nil),
        ])
        let suggested = KnownApps.all.filter { $0.suggestedTrust != nil }.map(\.bundleId)
        #expect(policy.appRules.dropFirst(2).map(\.bundleIdPrefix) == suggested)
        // The generated initializer still accepts rules without a name.
        #expect(AppRule(bundleIdPrefix: "com.example", level: .guarded).name == nil)
    }

    @Test("trust lookup uses the longest prefix at dot boundaries")
    func trust() {
        var settings = JarvisSettings(appTrust: [
            AppTrust(bundleIdPrefix: "com.apple", name: "Apple", level: .guarded),
            AppTrust(bundleIdPrefix: "com.apple.MobileSMS", name: "Messages", level: .stepByStep),
        ])
        #expect(settings.trust(for: "com.apple.MobileSMS") == .stepByStep)
        #expect(settings.trust(for: "com.apple.Preferences") == .guarded)
        #expect(settings.trust(for: "com.applesauce") == nil)
        settings.appTrust = []
        #expect(settings.trust(for: "com.apple.Preferences") == nil)
    }

    /// The core's own answer for each of `apps` under `settings`.
    private func core(_ settings: JarvisSettings, _ apps: [String]) throws -> [TrustLevel] {
        var policy = try defaultPolicy()
        settings.apply(to: &policy)
        return try backupAppLevels(policy: policy, apps: apps).map(\.level)
    }

    /// Typed by hand under "Or by app ID", in small letters; later the row with the right id was
    /// set to Denied. The list had two rows, and the core went by the first.
    @Test("an app whose id was typed in other capitals is one app: one row, and Denied there is Denied")
    func typedInOtherCapitals() throws {
        var settings = JarvisSettings()
        settings.addApp("com.apple.maps", name: "", level: .guarded)
        settings.addApp(" COM.Apple.Maps ", name: "Maps", level: .guarded)
        #expect(settings.appTrust.count == JarvisSettings.defaultAppTrust.count + 1, "it is there already")

        func rows() -> [AppAccess] {
            AppAccessCatalog.make(settings: settings, knownApps: KnownApps.common, tools: [])
                .filter { $0.bundleId.lowercased() == "com.apple.maps" }
        }
        let row = try #require(rows().first)
        #expect(rows().count == 1 && row.bundleId == "com.apple.Maps" && row.name == "Maps" && row.trust == .guarded, "\(rows())")
        settings.setTrust(.denied, for: row.bundleId, name: row.name)
        #expect(rows().map(\.trust) == [.denied])
        #expect(settings.trust(for: "com.apple.Maps") == .denied && settings.trust(for: "com.apple.maps.beta") == .denied)
        #expect(try core(settings, ["com.apple.Maps", "com.apple.maps"]) == [.denied, .denied])
        // And it can be loosened again.
        settings.setTrust(.trusted, for: row.bundleId, name: row.name)
        #expect(rows().map(\.trust) == [.trusted])
        #expect(try core(settings, ["com.apple.Maps"]) == [.trusted])

        // The catalog's search and the names know it, too.
        let found = AppDirectory(settings: JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "net.whatsapp.whatsapp", name: "Chat", level: .denied)]),
                                 knownApps: KnownApps.common, tools: [], coreDeniedApps: [])
        #expect(found.lists("net.whatsapp.WhatsApp") && !found.lists("ph.telegra.Telegraph"))
        #expect(found.name(of: "net.whatsapp.WhatsApp") == "Chat" && found.names["net.whatsapp.WhatsApp"] == "Chat")
        #expect(found.apps.first?.bundleId == "net.whatsapp.WhatsApp" && found.apps.first?.trust == .denied)
        // An id only a tool names is spelled as the tool has it, and the tool is found.
        let shop = ToolSpecs.spec(name: "shop_order", description: "order", tier: .shortcut, app: "com.example.Shop")
        let typed = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "com.example.shop", name: "com.example.shop", level: .guarded)])
        let shops = AppAccessCatalog.make(settings: typed, knownApps: [], tools: [shop])
        #expect(shops.map(\.bundleId) == ["com.example.Shop"] && shops.map(\.appActions) == [["shop_order"]] && shops[0].trust == .guarded)
    }

    /// `com.example.shop.deals` can be a stranger's app: ids are unique, but nobody owns what goes
    /// on after one. It was worked in as Trusted, without the question that shows its id.
    @Test("Trusted is for one app: not for another whose id goes on after it, and Denied is for that one, too")
    func oneApp() throws {
        let (shop, deals) = ("com.example.shop", "com.example.shop.deals")
        func level(_ own: TrustLevelOption, _ id: String = shop, _ app: String = deals, _ mode: PolicyModeOption = .guarded,
                   beside: [AppTrust] = []) throws -> TrustLevelOption? {
            let settings = JarvisSettings(policyMode: mode, appTrust: beside + [AppTrust(bundleIdPrefix: id, name: "Shop", level: own)])
            let shown = settings.trust(for: app)
            #expect(try core(settings, [app]) == [shown?.core ?? (mode == .guarded ? .guarded : .stepByStep)], "\(own) \(id) \(app) \(mode)")
            return shown
        }
        #expect(try level(.trusted, shop, shop) == .trusted && level(.trusted) == nil)
        #expect(try level(.stepByStep) == .stepByStep && level(.denied) == .denied)
        // Where every step asks, Guarded lets Jarvis do more as well.
        #expect(try level(.guarded, shop, shop, .stepByStep) == .guarded && level(.guarded, shop, deals, .stepByStep) == nil)
        // One or two parts, or a star, stand for all apps whose ids begin so.
        for all in ["com", "com.example", "com.example.shop.*"] { #expect(try level(.trusted, all) == .trusted, "\(all)") }
        // A denied maker's other apps stay denied, whatever the shop is set to.
        let maker = AppTrust(bundleIdPrefix: "com.example", name: "Example", level: .denied)
        for own in TrustLevelOption.allCases { #expect(try level(own, beside: [maker]) == .denied && level(own, shop, shop, beside: [maker]) == own) }
        // The one such pair of the catalog.
        #expect(try level(.trusted, "com.apple.Music", "com.apple.music.classical") == nil)
        #expect(try level(.denied, "com.apple.Music", "com.apple.music.classical") == .denied)
    }

    /// A settings file written before the ids were compared without regard to capitals.
    @Test("a file that holds one app twice is read with one entry, the stricter")
    func readAsOne() throws {
        func read(_ entries: [(String, String, TrustLevelOption)]) throws -> [AppTrust] {
            let settings = JarvisSettings(appTrust: entries.map { AppTrust(bundleIdPrefix: $0.0, name: $0.1, level: $0.2) })
            return try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(settings)).appTrust
        }
        for looser in [TrustLevelOption.trusted, .guarded, .stepByStep, .denied] {
            let typed = ("com.apple.maps", "com.apple.maps", looser), real = ("com.apple.Maps", "Maps", TrustLevelOption.denied)
            let denied = [AppTrust(bundleIdPrefix: "com.apple.Maps", name: "Maps", level: .denied)]
            #expect(try read([typed, real]) == denied && read([real, typed]) == denied, "\(looser)")
        }
        #expect(try read([("com.x.*", "X", .trusted), ("com.y", "Y", .guarded), ("COM.X\u{200B}", "x", .stepByStep)])
            == [AppTrust(bundleIdPrefix: "com.y", name: "Y", level: .guarded), AppTrust(bundleIdPrefix: "COM.X\u{200B}", name: "x", level: .stepByStep)])
        // The core refuses a denied app by the names of its entries: none of them goes.
        let two = try read([("com.apple.maps", "Karten", .denied), ("com.apple.Maps", "Maps", .denied), ("com.apple.MAPS", "karten", .denied)])
        #expect(two.map(\.name) == ["Karten", "Maps"])
        #expect(try read([("com.apple.maps", "Karten", .guarded), ("com.apple.Maps", "Maps", .denied)]).map(\.name) == ["Maps"])
        // Different apps stay as they are, in their order.
        #expect(try read([("com.b", "B", .denied), ("com.a", "A", .trusted), ("com.b.a", "BA", .trusted)]).map(\.name) == ["B", "A", "BA"])
    }

    @Test("what the Apps screen shows for an app is what the core applies to it", arguments: 1...300)
    func shownIsApplied(seed: UInt64) throws {
        var n = SeededNumbers(seed)
        let ids = ["com", "com.example", "com.example.shop", "com.example.Shop", "COM.example.shop.*", "com.example.shop\u{200B}", "com.example.shop.lite",
                   "com.apple.maps", "com.apple.Maps", "com.apple", "net.whatsapp.whatsapp", "com.lastpass.iLastPass", "com.Apple.Music"]
        var settings = JarvisSettings(policyMode: Bool.random(using: &n) ? .guarded : .stepByStep, appTrust: [])
        for _ in 0..<Int.random(in: 0...6, using: &n) {
            settings.appTrust.append(AppTrust(bundleIdPrefix: ids.randomElement(using: &n)!, name: "x", level: TrustLevelOption.allCases.randomElement(using: &n)!))
        }
        let mode: TrustLevel = settings.policyMode == .guarded ? .guarded : .stepByStep
        func check(_ why: String) throws {
            let rows = AppAccessCatalog.make(settings: settings, knownApps: KnownApps.common + [AppInfo(bundleId: "com.example.shop.lite", name: "Lite")], tools: [],
                                             coreDeniedApps: try defaultPolicy().deniedApps)
            #expect(Set(rows.map { $0.bundleId.lowercased() }).count == rows.count, "\(why)")
            let shown = rows.map { $0.deniedByCore ? TrustLevel.denied : $0.trust?.core ?? mode }
            #expect(try core(settings, rows.map { AppTrust.key($0.bundleId) }) == shown, "\(why)\n\(rows.map(\.bundleId))\n\(settings.appTrust)")
        }
        try check("as set")
        // The owner's touch on any row does what it says there.
        for _ in 0..<3 {
            let rows = AppAccessCatalog.make(settings: settings, knownApps: KnownApps.common, tools: [])
            let row = rows.randomElement(using: &n)!, level = TrustLevelOption.allCases.randomElement(using: &n)!
            settings.setTrust(level, for: row.bundleId, name: row.name)
            #expect(settings.trust(for: row.bundleId) == level)
            try check("\(row.bundleId) set to \(level)")
        }
    }

    @Test("the store returns defaults for a missing or corrupt file and saves atomically")
    func store() throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = SettingsStore(fileURL: dir.appendingPathComponent("settings.json"))
        #expect(store.load() == JarvisSettings())
        var s = JarvisSettings()
        s.modelName = "m"
        try store.save(s)
        #expect(store.load() == s)
        try Data("not json".utf8).write(to: store.fileURL)
        #expect(store.load() == JarvisSettings())
    }

    @Test("category names for the owner")
    func titles() {
        #expect(riskCategoryTitle(.systemSetting) == "System setting")
        #expect(riskCategoryTitle(.firstUse) == "First time in this app")
        #expect(RiskCategoryOption(.none) == nil)
        #expect(RiskCategoryOption(.call) == .call)
        #expect(TrustLevelOption.stepByStep.explanation(app: "Messages").contains("every action in Messages"))
    }
}

@Suite("Task history and memory snapshot", .timeLimit(.minutes(1)))
struct HistoryTests {
    @Test("records are kept newest first and bounded")
    func history() throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = TaskHistoryStore(fileURL: dir.appendingPathComponent("h.json"), capacity: 2)
        #expect(store.load().isEmpty)
        for i in 1...3 {
            try store.append(TaskRecord(id: "\(i)", task: "t\(i)", status: .success, summary: "", steps: i,
                                        modelCalls: 0, durationMs: 61_500, finishedAt: Date(timeIntervalSince1970: Double(i))))
        }
        let records = store.load()
        #expect(records.map(\.id) == ["3", "2"])
        #expect(records.first?.durationText == "1:01")
    }

    @Test("the snapshot reads log, flows and approved apps from real core memory")
    func snapshot() async throws {
        var h = Harness()
        h.firstUseApproval = true
        let (result, _) = try await h.run()
        #expect(result.outcome.status == .success)
        let snapshot = MemorySnapshot(json: try #require(h.memory.saves.first))
        #expect(snapshot.log.count == 1)
        #expect(snapshot.log.first?.task == "Turn off Wi-Fi")
        #expect(snapshot.log.first?.outcome == "success")
        #expect(snapshot.log.first?.steps == 2)
        #expect(snapshot.log.first?.apps == [settingsBundle])
        #expect(snapshot.flows.count == 1)
        #expect(snapshot.flows.first?.app == settingsBundle)
        #expect(snapshot.flows.first?.intentKey.isEmpty == false)
        #expect(snapshot.approvedApps == [settingsBundle])
        #expect(MemorySnapshot(json: "") == .empty)
        #expect(MemorySnapshot(json: "[1,2]") == .empty)
    }
}

@Suite("HumanPromptBroker", .timeLimit(.minutes(1)))
struct BrokerTests {
    @Test("confirm and answer resolve through the pending prompt")
    func resolve() async throws {
        let seen = Mutex<[HumanPrompt?]>([])
        let broker = HumanPromptBroker { p in seen.withLock { $0.append(p) } }
        let request = ConfirmRequest(category: .delete, summary: "Delete?", app: "x", phoneOnly: false)
        let decision = Task { try await broker.confirm(request) }
        try await waitUntil { broker.pending != nil }
        let prompt = try #require(broker.pending)
        #expect(prompt == .confirm(id: 1, request: request))
        #expect(!broker.reply(prompt.id, "wrong kind"), "a confirmation is not answered with text")
        #expect(broker.pending != nil)
        #expect(broker.approve(prompt.id))
        #expect(try await decision.value)
        #expect(broker.pending == nil)

        let answer = Task { try await broker.answer("Which?") }
        try await waitUntil { broker.pending != nil }
        let question = try #require(broker.pending)
        #expect(!broker.approve(question.id))
        #expect(broker.reply(question.id, "That one"))
        #expect(try await answer.value == "That one")
        #expect(seen.withLock { $0.count } == 4)
    }

    @Test("a newer prompt or cancelAll withdraws the pending one")
    func withdraw() async throws {
        let broker = HumanPromptBroker()
        let first = Task { try await broker.confirm(ConfirmRequest(category: .payment, summary: "Pay", app: "a", phoneOnly: false)) }
        try await waitUntil { broker.pending != nil }
        let second = Task { try await broker.answer("Q?") }
        try await waitUntil { if case .question? = broker.pending { true } else { false } }
        await #expect(throws: HumanPromptError.withdrawn) { try await first.value }
        broker.cancelAll()
        await #expect(throws: HumanPromptError.withdrawn) { try await second.value }
        #expect(broker.pending == nil)
        #expect(!broker.decline(1))
    }

    @Test("withdraw by id removes only that prompt; a newer prompt is never touched by an older id")
    func withdrawById() async throws {
        let broker = HumanPromptBroker()
        let request = ConfirmRequest(category: .payment, summary: "Pay", app: "a", phoneOnly: false)
        let first = Task { try await broker.confirm(request) }
        try await waitUntil { broker.pending != nil }
        let p1 = try #require(broker.pendingConfirmation)
        let second = Task { try await broker.confirm(request) }
        try await waitUntil { broker.pendingConfirmation.map { $0.id != p1.id } ?? false }
        let p2 = try #require(broker.pendingConfirmation)
        await #expect(throws: HumanPromptError.withdrawn) { try await first.value }

        // A late withdrawal of p1 (a lock handled late) leaves p2 on screen.
        #expect(!broker.withdraw(p1.id))
        #expect(broker.pendingConfirmation?.id == p2.id)
        #expect(broker.withdraw(p2.id))
        await #expect(throws: HumanPromptError.withdrawn) { try await second.value }
        #expect(broker.pending == nil)
        #expect(broker.latestPromptId == p2.id)
        #expect(broker.confirmations(after: 0).map(\.id) == [p1.id, p2.id])
        #expect(broker.confirmations(after: p1.id).map(\.id) == [p2.id])
    }

    @Test("a cancelled ask withdraws its own prompt at once (the driver abandoning a wait on a lock), and only it")
    func cancelledAskWithdrawsItsPrompt() async throws {
        let broker = HumanPromptBroker()
        let request = ConfirmRequest(category: .delete, summary: "Delete?", app: "x", phoneOnly: false)
        // The driver's lock watch abandons the confirmation through an IORace: the race ends
        // and cancels the task that asks.
        let race = IORace<Bool>()
        let waiting = Task { try await race.run(kind: .confirm, timeout: nil) { try await broker.confirm(request) } }
        try await waitUntil { broker.pending != nil }
        let abandoned = try #require(broker.pendingConfirmation)
        race.resolve(false)
        _ = try await waiting.value
        try await waitUntil { broker.pending == nil }

        // A question asked next is not affected by the abandoned one.
        let question = Task { try await broker.answer("Which?") }
        try await waitUntil { broker.pending != nil }
        #expect(!broker.withdraw(abandoned.id))
        let pending = try #require(broker.pending)
        #expect(broker.reply(pending.id, "That one"))
        #expect(try await question.value == "That one")

        // An ask whose task is cancelled before its prompt is shown never shows it.
        let early = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await broker.confirm(request)
        }
        await #expect(throws: HumanPromptError.withdrawn) { try await early.value }
        #expect(broker.pending == nil)
    }
}

@Suite("Coordinator, live run state and connection probes", .timeLimit(.minutes(1)))
struct CoordinatorTests {
    /// Approves every confirmation through the broker, as the sheet's Approve button does.
    private func autoApprovingBroker() -> HumanPromptBroker {
        let ref = BrokerRef()
        let broker = HumanPromptBroker { prompt in
            guard case .confirm(let id, _)? = prompt else { return }
            Task { ref.broker.withLock { $0 }?.approve(id) }
        }
        ref.broker.withLock { $0 = broker }
        return broker
    }

    /// Lets the broker's own callback reach the broker: a `Mutex` cannot be captured by a
    /// `sending` closure directly, a `Sendable` class holding it can.
    private final class BrokerRef: Sendable {
        let broker = Mutex<HumanPromptBroker?>(nil)
    }

    /// The history is written at every step, before anyone hears of the step. While that takes
    /// a moment the model is asked already, and its prompt used to arrive before the steps it
    /// follows: the Live view then named the wrong element (12 of 25 runs on a busy machine).
    @Test("what a run reports comes in the order it happened, also when the history is slow to write")
    func reportsInOrder() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(
            paths: JarvisPaths(directory: dir), selection: .demo, agentBundleIds: [], tools: nil,
            configuration: DriverConfiguration(), demoDelay: .zero, demoLockedPolls: 0, maxLockedWaitOverrideMs: nil,
            viewerFrames: ViewerFrameStore(), approvalFrames: ApprovalFrameStore(), demoRunner: nil, files: SlowFiles()
        )
        let live = Mutex(LiveRun(maxSteps: 40))
        // The effect the core asked for last, when a prompt or a reply came.
        let askedFor = Mutex<(last: Effect?, atPrompts: [Effect?])>((nil, []))
        _ = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: autoApprovingBroker()) { event in
            live.withLock { $0.apply(event) }
            askedFor.withLock { seen in
                switch event {
                case .update(.effect(let effect, _)): seen.last = effect
                case .prompt, .reply: seen.atPrompts.append(seen.last)
                default: break
                }
            }
        }
        let atPrompts = askedFor.withLock { $0.atPrompts }
        #expect(atPrompts.count == 6, "three prompts and three replies")
        #expect(atPrompts.allSatisfy { if case .infer? = $0 { true } else { false } }, "a prompt overtook the effect that asked for it")
        #expect(live.withLock { $0.steps.map(\.label) } == ["Tap \u{201C}Wi-Fi\u{201D}", "Tap \u{201C}Wi-Fi\u{201D}"])
    }

    /// The disk of a busy phone: every file takes a moment to be put in place.
    private struct SlowFiles: FileLayer {
        private let disk = DiskFiles()
        func read(_ url: URL) throws -> Data { try disk.read(url) }
        func exists(_ url: URL) -> Bool { disk.exists(url) }
        func names(in directory: URL) throws -> [String] { try disk.names(in: directory) }
        func createDirectory(_ directory: URL) throws { try disk.createDirectory(directory) }
        func write(_ data: Data, to url: URL) throws { try disk.write(data, to: url) }
        func sync(_ url: URL) throws { try disk.sync(url) }
        func rename(_ url: URL, to target: URL) throws {
            Thread.sleep(forTimeInterval: 0.03)
            try disk.rename(url, to: target)
        }
        func remove(_ url: URL) throws { try disk.remove(url) }
    }

    @Test("a demo run streams events, saves memory and history, and the second run replays")
    func demoRun() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let events = Mutex<[RunEvent]>([])
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: autoApprovingBroker()) { e in
            events.withLock { $0.append(e) }
        }
        guard case .finished(let task, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(result.modelCalls == 3)

        var live = LiveRun(maxSteps: 40)
        var captions: [String] = []
        for e in events.withLock({ $0 }) {
            live.apply(e)
            captions.append(live.caption)
        }
        #expect(live.status == .done)
        #expect(live.task == "Turn off Wi-Fi")
        #expect(live.steps.count == 2)
        #expect(live.steps.allSatisfy { $0.source == .model && $0.state == .done })
        #expect(live.steps.map(\.label) == ["Tap \u{201C}Wi-Fi\u{201D}", "Tap \u{201C}Wi-Fi\u{201D}"])
        #expect(live.sight.contains { $0.role == "Switch" })
        #expect(live.chosenVerb == "done")
        // The step's number while the task runs, and no longer when it is over (it stayed before).
        #expect(captions.contains("DEMO SETTINGS · STEP 1") && captions.contains("DEMO SETTINGS · STEP 2"), "\(captions)")
        #expect(live.caption == "DEMO SETTINGS")
        #expect(live.maxSteps == 40)

        let history = TaskHistoryStore(fileURL: coordinator.paths.history).load()
        #expect(history.first?.id == task.id)
        #expect(history.first?.modelCalls == 3)
        #expect(history.first?.stepsText == "2 steps", "Activity counts other steps than the run view lists")
        #expect(history.first?.apps == [DemoPhone.bundleId])
        let snapshot = await coordinator.memorySnapshot()
        #expect(snapshot.flows.count == 1)
        #expect(snapshot.approvedApps == [DemoPhone.bundleId])
        #expect(!FileManager.default.fileExists(atPath: coordinator.paths.memory.path), "demo memory is separate")

        let replayEvents = Mutex<[RunEvent]>([])
        let replay = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: autoApprovingBroker()) { e in
            replayEvents.withLock { $0.append(e) }
        }
        guard case .finished(_, let second) = replay else {
            Issue.record("not started")
            return
        }
        #expect(second.modelCalls == 0)
        var replayed = LiveRun()
        for e in replayEvents.withLock({ $0 }) { replayed.apply(e) }
        #expect(replayed.steps.count == 2)
        #expect(replayed.steps.allSatisfy { $0.source == .replay })
        // Was "Tap [1]": a learned step names its control by its position in a list the owner
        // never sees.
        #expect(replayed.steps.first?.label == "Tap the learned control")
        #expect(TaskHistoryStore(fileURL: coordinator.paths.history).load().first?.stepsText == "2 steps, as learned")
        // The Live view has seen what stands there, and has as many steps.
        let viewer = coordinator.makeLiveView(settings: JarvisSettings(), framesEnabled: false)
        for e in replayEvents.withLock({ $0 }) { viewer.apply(e) }
        let shown = replayed.shownSteps(captions: viewer.timeline.steps.map(\.caption)).map(\.label)
        #expect(shown == ["Tap \u{201C}Wi-Fi\u{201D}", "Tap \u{201C}Wi-Fi\u{201D}"], "\(viewer.timeline.steps.map(\.caption))")
    }

    @Test("needs-you while a confirmation waits; cancelling the run stops it")
    func cancelWhileWaiting() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let live = Mutex(LiveRun())
        let broker = HumanPromptBroker()
        let run = Task {
            await coordinator.run(task: "Delete my account", settings: JarvisSettings(), human: broker) { e in
                live.withLock { $0.apply(e) }
            }
        }
        // The question and the run's state come over two ways, in no order.
        try await waitUntil { broker.pending != nil && live.withLock { $0.status } == .needsYou }
        run.cancel()
        guard case .finished(_, let result) = try await value(of: run, "the cancelled run to end") else {
            Issue.record("not started")
            return
        }
        #expect(result.endReason == .cancelled)
        #expect(live.withLock { $0.status } == .stopped)
    }

    @Test("a demo run on a locked phone waits, tells the owner, and finishes after the unlock")
    func demoLocked() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(
            paths: JarvisPaths(directory: dir), selection: .demo,
            configuration: DriverConfiguration(unlockPollInterval: .milliseconds(1)),
            demoDelay: .zero, demoLockedPolls: 3
        )
        let attention = RecordingAttention()
        let live = Mutex(LiveRun())
        let sawLocked = Mutex(false)
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: autoApprovingBroker(),
                                            attention: attention) { e in
            live.withLock { l in
                l.apply(e)
                if l.status == .locked { sawLocked.withLock { $0 = true } }
            }
        }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(sawLocked.withLock { $0 }, "the run view state went to Unlock to continue")
        #expect(live.withLock { $0.lockWaits } == 1)
        #expect(attention.log == ["await", "ended"])
        #expect(LiveRun.Status.locked.title == "Unlock to continue")
    }

    @Test("a lock that never clears ends the run as interrupted within the override")
    func demoLockedOverride() async throws {
        let dir = tempDirectory()
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(
            paths: JarvisPaths(directory: dir), selection: .demo,
            configuration: DriverConfiguration(unlockPollInterval: .milliseconds(20)),
            demoDelay: .zero, demoLockedPolls: 1_000_000, maxLockedWaitOverrideMs: 300
        )
        let start = ContinuousClock.now
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: autoApprovingBroker()) { _ in }
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started")
            return
        }
        #expect(result.outcome.status == .interrupted, "\(result.outcome.status): \(result.outcome.summary)")
        #expect(ContinuousClock.now - start < .seconds(10), "the locked wait was not cut short")
    }

    @Test("bad settings do not start a live run")
    func badSettings() async {
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: tempDirectory()), selection: .live)
        var settings = JarvisSettings()
        // About a server's address: a server has to be chosen now that a fresh install runs
        // on the phone.
        settings.modelBackend = .openAICompatible
        settings.modelBaseURL = "not a url"
        let outcome = await coordinator.run(task: "x", settings: settings, human: HumanPromptBroker()) { _ in }
        guard case .notStarted(let why) = outcome else {
            Issue.record("expected notStarted, got \(outcome)")
            return
        }
        // Was "the model base URL \"not a url\" is not a valid http(s) URL", then "… You can
        // change it in Apps.": the field moved to the screen of the models.
        #expect(why == "The address of the model, “not a url”, cannot be used: it has to start with http:// or https://. You can change it in Control, On-device model.")

        // The runner's address has its own sentence (it was told as the model's).
        settings.modelBaseURL = "http://127.0.0.1:8080"
        settings.runnerKind = .textRunner
        settings.runnerBaseURL = "nowhere"
        #expect(await coordinator.run(task: "x", settings: settings, human: HumanPromptBroker()) { _ in }
            == .notStarted("The address of the runner, “nowhere”, cannot be used: it has to start with http:// or https://. You can change it in Apps."))
    }

    @Test("probes: any HTTP answer is reachable; a closed port and a bad URL are not")
    func probes() async throws {
        let server = try StubHTTPServer { r in r.path == "/v1/models" ? .json(["data": []]) : .text("nope", status: 404) }
        defer { server.stop() }
        let probe = ConnectionProbe(timeout: 2)
        // Any answer counts, also the 404 this server gives. Was "runner answered HTTP 404",
        // which reads as a failure under the word Connected.
        #expect(await probe.runner(server.baseURL.absoluteString) == .reachable("The runner answers."))
        #expect(await probe.model(server.baseURL.absoluteString) == .reachable("The model answers."))
        #expect(await probe.model(server.baseURL.absoluteString + "/v1").isReachable)
        #expect(server.requests.map(\.path) == ["/whoami", "/v1/models", "/v1/models"])
        #expect(!(await probe.runner("http://127.0.0.1:1")).isReachable)
        #expect(!(await probe.model("ftp://x")).isReachable)
    }

    /// Before, a model server's 404 counted as reachable: the check was green and every task
    /// failed. 404 says that nothing at this address speaks the API the model calls use.
    @Test("a model server that answers 404 is not reachable, and the reason names the address")
    func modelProbe404() async throws {
        let server = try StubHTTPServer { _ in .text("nope", status: 404) }
        defer { server.stop() }
        let status = await ConnectionProbe(timeout: 2).model(server.baseURL.absoluteString)
        guard case .unreachable(let why) = status else {
            Issue.record("expected unreachable, got \(status)")
            return
        }
        #expect(why.contains(server.baseURL.absoluteString + "/v1/models"))
        // A server that wants a key is there, but no task could use it.
        let locked = try StubHTTPServer { _ in .text("no key", status: 401) }
        defer { locked.stop() }
        let address = locked.baseURL.absoluteString
        #expect(await ConnectionProbe(timeout: 2).model(address) == .unreachable("The server at \(address) wants a key, and Jarvis has none to give."))
    }
}

@Suite("FormCaptureServer", .timeLimit(.minutes(1)))
struct FormCaptureServerTests {
    @Test("serves the form and records a submission")
    func roundTrip() async throws {
        let server = try FormCaptureServer()
        defer { server.stop() }
        let session = URLSession(configuration: .ephemeral)
        let (page, _) = try await session.data(from: server.baseURL)
        #expect(String(decoding: page, as: UTF8.self).contains(#"aria-label="Full name""#))

        var post = URLRequest(url: server.baseURL.appendingPathComponent("submit"))
        post.httpMethod = "POST"
        post.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        post.httpBody = Data("name=Ada+Lovelace&email=ada%40example.com".utf8)
        let (thanks, _) = try await session.data(for: post)
        #expect(String(decoding: thanks, as: UTF8.self).contains("Thanks, Ada Lovelace"))
        let submitted = await server.waitForSubmission(timeout: .seconds(2))
        #expect(submitted == ["name": "Ada Lovelace", "email": "ada@example.com"])
        #expect(server.log.count == 2)
        #expect(server.log.last?.hasPrefix("POST /submit") == true)
    }

    @Test("serves a page by its path and query, and the form for any other path")
    func pagesByPath() async throws {
        let server = try FormCaptureServer(pages: { path, query in
            path == "/search" ? "<h1>\(query["q"] ?? "nothing asked")</h1>" : nil
        })
        defer { server.stop() }
        let session = URLSession(configuration: .ephemeral)
        func page(_ address: String) async throws -> String {
            let url = try #require(URL(string: server.baseURL.absoluteString + address))
            return String(decoding: try await session.data(from: url).0, as: UTF8.self)
        }
        #expect(try await page("/search?q=green+tea&n=1") == "<h1>green tea</h1>")
        #expect(try await page("/search") == "<h1>nothing asked</h1>")
        #expect(try await page("/other") == FormCaptureServer.defaultForm)
        #expect(server.log.first?.hasPrefix("GET /search?q=green+tea&n=1 ") == true)
        #expect(server.submissions.isEmpty)
    }

    @Test("form decoding and HTML escaping")
    func decoding() {
        #expect(FormCaptureServer.parseForm("a=1&b=&c&d=x%20y+z") == ["a": "1", "b": "", "c": "", "d": "x y z"])
        #expect(FormCaptureServer.escapeHTML("<b>\"&") == "&lt;b&gt;&quot;&amp;")
    }
}
