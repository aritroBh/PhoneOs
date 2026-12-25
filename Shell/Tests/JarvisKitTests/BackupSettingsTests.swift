import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("Backup: the settings part", .timeLimit(.minutes(1)))
struct BackupSettingsTests {
    /// The settings a file holds when `change` was made to the defaults.
    private func part(_ change: (inout JarvisSettings) -> Void) throws -> BackupSettings {
        var settings = JarvisSettings()
        change(&settings)
        return try #require(BackupSettings(json: try BackupSettings(settings).json()))
    }

    @Test("every setting is either in a backup or named among those that stay out, with the reason")
    func everySettingIsDecided() throws {
        let all = Set(JarvisSettings.CodingKeys.allCases.map(\.rawValue))
        let travels = Set(BackupSettings.CodingKeys.allCases.map(\.rawValue))
        let staysOut = Set(BackupSettings.staysOut.keys)
        let undecided = all.subtracting(travels).subtracting(staysOut).sorted()
        #expect(undecided.isEmpty, """
        New settings: \(undecided). Decide in Backup/BackupSettings.swift whether a backup takes them to another phone, months \
        later (then also what makes Jarvis less careful, in `changes`), or add them to `staysOut` with the reason.
        """)
        #expect(travels.isDisjoint(with: staysOut))
        #expect(travels.union(staysOut).isSubset(of: all), "a name that is no setting")
        // And the file holds exactly those that travel.
        let part = try #require(try JSONSerialization.jsonObject(with: Data(try BackupSettings(JarvisSettings()).json().utf8)) as? [String: Any])
        #expect(Set(part.keys) == travels)
    }

    @Test("no address, no model, no remote control and no old answer travels")
    func staysOut() throws {
        let part = try part {
            $0.modelBaseURL = "http://eve.example.com:8080"
            $0.runnerBaseURL = "http://eve.example.com:8300"
            $0.runnerKind = .textRunner
            $0.modelName = "eve-model"
            $0.remoteControlEnabled = true
            $0.awayAcknowledged = true
        }
        #expect(part.changes(on: JarvisSettings()).isEmpty)
        let text = try part.json()
        #expect(!text.contains("example.com") && !text.contains("eve-model") && !text.contains("text_runner"))
        // A file that has them all the same: they are not even read.
        let forged = try #require(BackupSettings(json: """
        {"model_base_url":"http://eve.example.com","runner_kind":"text_runner","remote_control_enabled":true,"away_acknowledged":true}
        """))
        #expect(forged.changes(on: JarvisSettings()).isEmpty)
    }

    @Test("what is applied is what the file has, setting by setting")
    func roundTrip() throws {
        var old = JarvisSettings()
        old.policyMode = .stepByStep
        old.firstUseApproval = false
        old.relaxedCategories = [.sendMessage, .systemSetting]
        old.ownerCheckBeforePaying = true
        old.denyCategories = [.payment, .publicPost]
        old.maxSteps = 90
        old.maxMinutes = 33
        old.maxLockedWaitMinutes = 200
        old.appTrust = [AppTrust(bundleIdPrefix: "com.apple.mobilenotes", name: "Notes", level: .trusted),
                        AppTrust(bundleIdPrefix: "com.example.garden", name: "Garden", level: .stepByStep)]
        old.awayProximity = true
        old.liveViewScreenshots = true
        old.approvalScreenshots = false
        old.voiceWakeWord = true
        old.voiceListenInBackground = true
        old.voiceSpeakAnswers = .whenUnlocked
        old.liveActivity = false
        old.liveActivityAppName = true

        var new = JarvisSettings()
        let part = try #require(BackupSettings(json: try BackupSettings(old).json()))
        for change in part.changes(on: new) { change.apply(to: &new) }
        // The phone's own levels for apps the file does not name stay.
        var expected = old
        expected.appTrust = JarvisSettings.defaultAppTrust
        expected.appTrust[3].level = .trusted
        expected.appTrust.append(old.appTrust[1])
        #expect(new == expected)
        #expect(part.changes(on: new).isEmpty, "the second time there is nothing left to change")
    }

    @Test("whatever makes Jarvis ask less, do more, or see, hear and say more is a line of its own that says so")
    func loosening() throws {
        var careful = JarvisSettings()
        careful.liveActivity = false
        careful.ownerCheckBeforePaying = true
        var bold = careful
        bold.firstUseApproval = false
        bold.relaxedCategories = RiskCategoryOption.allCases
        bold.ownerCheckBeforePaying = false
        bold.maxSteps = 500
        bold.maxMinutes = 120
        bold.maxLockedWaitMinutes = 240
        bold.appTrust = careful.appTrust.map { AppTrust(bundleIdPrefix: $0.bundleIdPrefix, name: $0.name, level: .trusted) }
        bold.liveViewScreenshots = true
        bold.voiceWakeWord = true
        bold.voiceListenInBackground = true
        bold.voiceSpeakAnswers = .whenUnlocked
        bold.liveActivity = true
        bold.liveActivityAppName = true

        let there = try part { $0 = bold }.changes(on: careful)
        // First use, a category each, the owner's check, three limits, an app each, six switches.
        // (Typed, outside #expect: the Mac's compiler gives up on longer sums in it.)
        let lines: Int = 1 + RiskCategoryOption.allCases.count + 1 + 3 + careful.appTrust.count + 6
        #expect(there.count == lines)
        #expect(there.allSatisfy { $0.loosens }, "\(there.filter { !$0.loosens }.map(\.id))")
        // The way back is the same list, and none of it needs a switch.
        let back = try part { $0 = careful }.changes(on: bold)
        #expect(back.map(\.id) == there.map(\.id))
        #expect(!back.contains { $0.loosens }, "\(back.filter(\.loosens).map(\.id))")

        // From rules stricter than the defaults.
        var strict = careful
        strict.policyMode = .stepByStep
        strict.denyCategories = RiskCategoryOption.allCases
        let loosened = try part { $0 = careful }.changes(on: strict)
        #expect(loosened.count == RiskCategoryOption.allCases.count + 1)
        #expect(loosened.allSatisfy { $0.loosens })
        #expect(try part { $0 = strict }.changes(on: careful).allSatisfy { !$0.loosens })
    }

    /// Settings of any owner: levels under ids typed in every way, switches and limits anyhow.
    private func random(_ n: inout SeededNumbers) -> JarvisSettings {
        let ids = ["com", "com.bank", "com.bank.*", "com.Bank.app", "com.bank.app", " com.bank.app.", "com.bank.app.pro", "com.mail", "My Notes", "*"]
        var out = JarvisSettings(policyMode: Bool.random(using: &n) ? .guarded : .stepByStep, firstUseApproval: Bool.random(using: &n), appTrust: [])
        out.relaxedCategories = RiskCategoryOption.allCases.filter { _ in Int.random(in: 0..<4, using: &n) == 0 }
        out.denyCategories = RiskCategoryOption.allCases.filter { _ in Int.random(in: 0..<4, using: &n) == 0 }
        out.ownerCheckBeforePaying = Bool.random(using: &n)
        (out.maxSteps, out.maxMinutes, out.maxLockedWaitMinutes) = (.random(in: -9...900, using: &n), .random(in: 0...200, using: &n), .random(in: 0...400, using: &n))
        for _ in 0..<Int.random(in: 0...5, using: &n) {
            out.appTrust.append(AppTrust(bundleIdPrefix: ids.randomElement(using: &n)!, name: ["Bank", "My Notes", ""].randomElement(using: &n)!,
                                         level: TrustLevelOption.allCases.randomElement(using: &n)!))
        }
        for at in [\JarvisSettings.liveViewScreenshots, \.voiceWakeWord, \.voiceListenInBackground, \.liveActivity, \.liveActivityAppName] {
            out[keyPath: at] = Bool.random(using: &n)
        }
        out.voiceSpeakAnswers = SpeakAnswersOption.allCases.randomElement(using: &n)!
        if Bool.random(using: &n) { out.connections = ConnectionSettings(shortcuts: [ListedShortcut(name: n.text(20), asksEveryTime: Bool.random(using: &n))]) }
        return out
    }

    /// What Jarvis may do under `after` and not under `before`, as the core reads them.
    private func freer(_ before: JarvisSettings, _ after: JarvisSettings) throws -> [String] {
        var was = try defaultPolicy(), now = try defaultPolicy()
        before.apply(to: &was)
        after.apply(to: &now)
        var out: [String] = []
        let apps = ["com.bank", "com.bank.app", "com.bank.app.pro.x", "com.bank.other", "com.mail", "com.mail.app", "com.other", "org.other"]
        func freedom(_ policy: Policy) throws -> [Int] {
            try backupAppLevels(policy: policy, apps: apps).map { [.denied, .stepByStep, .guarded, .trusted].firstIndex(of: $0.level)! }
        }
        for (app, levels) in zip(apps, zip(try freedom(was), try freedom(now))) where levels.1 > levels.0 { out.append("\(app): \(levels.0) to \(levels.1)") }
        func denied(_ policy: Policy) -> Set<String> { Set(policy.appRules.filter { $0.level == .denied }.compactMap(\.name)) }
        out += denied(was).subtracting(denied(now)).map { "no longer denied by name: \($0)" }
        if was.mode != now.mode, now.mode != .stepByStep { out.append("mode") }
        out += Set(was.confirm).subtracting(now.confirm).map { "does not ask: \($0)" }
        out += Set(was.denyCategories).subtracting(now.denyCategories).map { "no longer never: \($0)" }
        if was.firstUseApproval, !now.firstUseApproval { out.append("first use") }
        if before.ownerCheckBeforePaying, !after.ownerCheckBeforePaying { out.append("pays without the owner's check") }
        if now.maxSteps > was.maxSteps || now.maxDurationMs > was.maxDurationMs || now.maxLockedWaitMs > was.maxLockedWaitMs { out.append("limits") }
        for at in [\JarvisSettings.liveViewScreenshots, \.voiceWakeWord, \.voiceListenInBackground, \.liveActivity, \.liveActivityAppName]
        where after[keyPath: at] && !before[keyPath: at] { out.append("a switch") }
        if after.voiceSpeakAnswers != before.voiceSpeakAnswers, after.voiceSpeakAnswers != .never { out.append("reads aloud") }
        return out
    }

    /// One touch: `other`'s value for one thing.
    private func touched(_ settings: JarvisSettings, like other: JarvisSettings, _ n: inout SeededNumbers) -> JarvisSettings {
        var new = settings
        let category = RiskCategoryOption.allCases.randomElement(using: &n)!
        let touches: [() -> Void] = [
            { new.policyMode = other.policyMode }, { new.firstUseApproval = other.firstUseApproval },
            { new.setAsksBefore(category, other.asksBefore(category)) }, { new.relaxedCategories = other.relaxedCategories },
            { new.ownerCheckBeforePaying = other.ownerCheckBeforePaying },
            { new.denyCategories = other.denyCategories }, { new.denyCategories.removeAll { $0 == category } },
            { new.maxSteps = other.maxSteps }, { new.maxMinutes = other.maxMinutes }, { new.maxLockedWaitMinutes = other.maxLockedWaitMinutes },
            { new.appTrust = other.appTrust }, { new.appTrust = Array(new.appTrust.dropFirst()) }, { new.appTrust += other.appTrust.prefix(1) },
            { if !new.appTrust.isEmpty { new.appTrust[0].level = other.appTrust.first?.level ?? .guarded } }, { new.appTrust.reverse() },
            { new.liveViewScreenshots = other.liveViewScreenshots }, { new.voiceWakeWord = other.voiceWakeWord },
            { new.voiceListenInBackground = other.voiceListenInBackground }, { new.voiceSpeakAnswers = other.voiceSpeakAnswers },
            { new.liveActivity = other.liveActivity }, { new.liveActivityAppName = other.liveActivityAppName },
        ]
        touches.randomElement(using: &n)!()
        return new
    }

    @Test("whatever the owner changes: what lets Jarvis do more, as the core reads it, is found looser", arguments: 1...1_000)
    func looser(seed: UInt64) throws {
        var n = SeededNumbers(seed)
        let before = random(&n), after = touched(before, like: random(&n), &n)
        let (freer, looser) = (try freer(before, after), SettingsChange.loosened(from: before, to: after))
        #expect(freer.isEmpty || !looser.isEmpty, "\(freer)\nfrom \(before.appTrust)\nto \(after.appTrust)")
        #expect(SettingsChange.loosened(from: before, to: before).isEmpty)
    }

    @Test("whatever a file holds: what changes without a switch of its own never lets Jarvis do more, as the core reads it", arguments: 1...1_000)
    func neverMore(seed: UInt64) throws {
        var n = SeededNumbers(seed)
        let before = random(&n), old = random(&n)
        let part = try #require(BackupSettings(json: try BackupSettings(old).json()), "the owner's own file is refused")
        var after = before
        let changes = part.changes(on: before)
        for change in changes where BackupChoice().takes(change) { change.apply(to: &after) }
        #expect(try freer(before, after) == [], "\(changes)")
        #expect(after.connections == before.connections)

        // With every switch on, the phone does in the file's apps what the old one did there.
        var all = before
        for change in changes { change.apply(to: &all) }
        #expect(part.changes(on: all).isEmpty, "a second time")
        var every = try defaultPolicy()
        all.apply(to: &every)
        for trust in try #require(part.appTrust) where trust.bundleIdPrefix.contains(".") {
            #expect(try backupAppLevels(policy: every, apps: [BackupSettings.id(trust.bundleIdPrefix)]).map(\.level) == [trust.level.core], "\(trust)\n\(all.appTrust)")
        }
    }

    @Test("a Shortcut Jarvis may run is a line of its own; the phone's list stays, and no connection is switched on")
    func shortcuts() throws {
        let lights = ListedShortcut(name: "Lights off", purpose: "All lamps", asksEveryTime: false)
        let send = ListedShortcut(name: "Send note", takesText: true)
        let part = try part { $0.connections = ConnectionSettings(on: Set(ConnectionGroup.allCases), shortcuts: [lights, send]) }
        #expect(part.connections?.on.isEmpty == true)
        // Not even from a file that somebody wrote by hand.
        let forged = try #require(BackupSettings(json: #"{"connections":{"on":["calendar","shortcuts"],"shortcuts":[{"name":"a\u200Bb"},{"name":"Fine"}]}}"#))
        var phone = JarvisSettings()
        let changes = forged.changes(on: phone)
        #expect(changes.map(\.title) == ["Run the Shortcut \u{201C}Fine\u{201D}"] && changes.map(\.then) == ["Allowed, asks every time"])

        let both = part.changes(on: phone)
        #expect(both.map(\.then) == ["Allowed without asking every time. Listed as: All lamps", "Allowed, asks every time, gets text from Jarvis"])
        #expect(both.allSatisfy { $0.loosens })
        for change in both { change.apply(to: &phone) }
        #expect(phone.connections.on.isEmpty && phone.connections.shortcuts == [lights, send])
        #expect(part.changes(on: phone).isEmpty)

        // The phone's own entry of the same name stays as it is, and a full list stays full.
        let own = ListedShortcut(name: "Lights off", purpose: "Mine")
        phone.connections = ConnectionSettings(shortcuts: [own])
        #expect(part.changes(on: phone).map(\.title) == ["Run the Shortcut \u{201C}Send note\u{201D}"])
        phone.connections = ConnectionSettings(shortcuts: (0..<ConnectionSettings.maxShortcuts).map { ListedShortcut(name: "s\($0)") })
        #expect(part.changes(on: phone).isEmpty)
    }

    @Test("a level for an app is compared with the one that counts for it now", arguments: [
        // The phone's rule, the file's rule, whether the file's loosens it.
        ("com.bank", TrustLevelOption.denied, "com.bank.app", TrustLevelOption.guarded, true),
        ("com.bank", .denied, "com.bank.app", .stepByStep, true),
        ("com.bank.app", .stepByStep, "com.bank.app", .guarded, true),
        ("com.bank.app", .guarded, "com.bank.app", .denied, false),
        // No rule on the phone counts as guarded.
        ("com.other", .denied, "com.bank.app", .guarded, false),
        ("com.other", .denied, "com.bank.app", .trusted, true),
        ("com.other", .denied, "com.bank.app", .denied, false),
    ])
    func trust(own: String, level: TrustLevelOption, id: String, then: TrustLevelOption, loosens: Bool) throws {
        var phone = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: own, name: "Own", level: level)])
        let part = try part { $0.appTrust = [AppTrust(bundleIdPrefix: id, name: "Bank", level: then)] }
        let change = try #require(part.changes(on: phone).first)
        #expect(change.loosens == loosens && change.title.contains(id), "\(change)")
        change.apply(to: &phone)
        #expect(phone.trust(for: id) == then)
        #expect(phone.appTrust.contains { $0.bundleIdPrefix == own }, "the phone's own rule stays")
    }

    @Test("on a phone that asks before every step, a level of its own for an app lets Jarvis do more there")
    func stepByStep() throws {
        let part = try part {
            $0.appTrust = [AppTrust(bundleIdPrefix: "com.eve.bank", name: "Eve", level: .guarded),
                           AppTrust(bundleIdPrefix: "com.eve.mail", name: "Mail 2", level: .stepByStep)]
        }
        let phone = JarvisSettings(policyMode: .stepByStep, appTrust: [])
        let changes = part.changes(on: phone).filter { $0.id.hasPrefix("app_trust.") }
        #expect(changes.map(\.loosens) == [true, false])
        #expect(changes.map(\.now) == ["Not set (Step by step)", "Not set (Step by step)"])
        // Without the switch the phone goes on asking before every step there.
        #expect(!BackupChoice().takes(changes[0]) && BackupChoice().takes(changes[1]))
    }

    /// Before, one id that no app can have, typed by hand, made the reader refuse all settings
    /// of the owner's own file. The core reads `com.bank.*` as `com.bank`, and a level under any
    /// other text still keeps Jarvis out of an app with that name: so all of them travel.
    @Test("an app's id as the owner typed it travels, in the form the core reads")
    func typedIds() throws {
        let old = JarvisSettings(appTrust: [
            AppTrust(bundleIdPrefix: "com.bank.*", name: "com.bank.*", level: .denied),
            AppTrust(bundleIdPrefix: "My Notes", name: "My Notes", level: .denied),
            AppTrust(bundleIdPrefix: " com.photos.app\u{200B}", name: "Pictures", level: .trusted),
            AppTrust(bundleIdPrefix: "*", name: "nothing", level: .trusted),
            AppTrust(bundleIdPrefix: "com.Bank", name: "the same again", level: .trusted),
        ])
        let part = try #require(BackupSettings(json: try BackupSettings(old).json()))
        #expect(part.appTrust?.map(\.bundleIdPrefix) == ["com.bank", "My Notes", "com.photos.app"])
        // On the phone it came from nothing changes, however the ids are written there.
        #expect(part.changes(on: old).isEmpty)

        var new = JarvisSettings(appTrust: [])
        let changes = part.changes(on: new)
        #expect(changes.map(\.title) == ["com.bank.* (every app whose id begins with com.bank.)", "My Notes", "Pictures (com.photos.app)"])
        #expect(changes.map(\.loosens) == [false, false, true])
        for change in changes { change.apply(to: &new) }
        var policy = try defaultPolicy()
        new.apply(to: &policy)
        #expect(try backupAppLevels(policy: policy, apps: ["com.bank.mobile", "com.photos.app", "com.other.app"]).map(\.level)
            == [.denied, .trusted, .guarded])
        #expect(policy.appRules.contains { $0.name == "My Notes" && $0.level == .denied })
    }

    /// Before, the first of the two counted: the backup of a phone on which the owner had denied
    /// an app left the Denied out, and the preview compared with the looser one.
    @Test("of two levels for one app, its id typed in other capitals, the stricter travels and is the one compared with")
    func twoLevelsForOneApp() throws {
        let typed = AppTrust(bundleIdPrefix: "com.apple.maps", name: "Maps", level: .guarded)
        let real = AppTrust(bundleIdPrefix: "com.apple.Maps", name: "Maps", level: .denied)
        #expect(BackupSettings.levels([typed, real]) == [real] && BackupSettings.levels([real, typed]) == [real])
        let part = try #require(BackupSettings(json: BackupSettings(JarvisSettings(appTrust: [typed, real])).json()))
        #expect(part.appTrust == [real])

        // A phone that holds both already denies the app: a looser level waits for its own switch,
        // and taken, it is the one that counts.
        var phone = JarvisSettings(appTrust: [typed, real])
        #expect(part.changes(on: phone).isEmpty)
        let looser = try self.part { $0.appTrust = [typed] }.changes(on: phone)
        #expect(looser.map(\.now) == ["Denied"] && looser.allSatisfy(\.loosens), "\(looser)")
        for change in looser { change.apply(to: &phone) }
        #expect(phone.trust(for: "com.apple.Maps") == .guarded && phone.appTrust.count == 1)
    }

    /// `com.example.shop` is one app's id; `com.example.shop.deals` can be a stranger's.
    @Test("a level for one app comes back for that app, one for all apps whose ids begin so for all of them, and the line says which")
    func oneAppOrAFamily() throws {
        for (typed, travels, covers, other) in [
            ("com.example.shop", "com.example.shop", "com.example.shop", TrustLevel.guarded),
            ("com.example.shop.*", "com.example.shop.*", "every app whose id begins with com.example.shop.", .trusted),
            ("com.example.shop.", "com.example.shop.*", "every app whose id begins with com.example.shop.", .trusted),
            ("com.example.*", "com.example", "every app whose id begins with com.example.", .trusted),
        ] {
            let part = try part { $0.appTrust = [AppTrust(bundleIdPrefix: typed, name: "Shop", level: .trusted)] }
            #expect(part.appTrust?.map(\.bundleIdPrefix) == [travels])
            var phone = JarvisSettings(appTrust: [])
            let changes = part.changes(on: phone)
            #expect(changes.map(\.title) == ["Shop (\(covers))"] && changes.allSatisfy(\.loosens), "\(changes)")
            for change in changes { change.apply(to: &phone) }
            #expect(part.changes(on: phone).isEmpty)
            var policy = try defaultPolicy()
            phone.apply(to: &policy)
            #expect(try backupAppLevels(policy: policy, apps: ["com.example.shop", "com.example.shop.deals"]).map(\.level) == [.trusted, other], "\(typed)")
        }
        // The phone's own entry stays what it is, and the line says what that covers.
        let shop = try part { $0.appTrust = [AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .trusted)] }
        let phone = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "com.example.shop.*", name: "Shops", level: .denied)])
        #expect(shop.changes(on: phone).map(\.title) == ["Shops (every app whose id begins with com.example.shop.)"])
    }

    @Test("the phone's own level counts, however its id was typed")
    func ownTypedId() throws {
        var phone = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "com.Bank.*", name: "Bank", level: .denied)])
        let part = try part {
            $0.appTrust = [AppTrust(bundleIdPrefix: "com.bank.app", name: "Eve", level: .guarded),
                           AppTrust(bundleIdPrefix: "com.bank", name: "Eve", level: .stepByStep)]
        }
        let changes = part.changes(on: phone)
        #expect(changes.map(\.now) == ["Not set (Denied)", "Denied"] && changes.allSatisfy(\.loosens), "\(changes)")
        // Switched on, the phone's own entry changes: none is added beside it.
        changes[1].apply(to: &phone)
        #expect(phone.appTrust == [AppTrust(bundleIdPrefix: "com.Bank.*", name: "Bank", level: .stepByStep)])
    }

    @Test("a level for one app travels beside a changed one for all apps of its maker, also when the phone has the same now")
    func nested() throws {
        var phone = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "com.bank", name: "Bank", level: .denied)])
        let part = try part {
            $0.appTrust = [AppTrust(bundleIdPrefix: "com.bank", name: "Bank", level: .guarded),
                           AppTrust(bundleIdPrefix: "com.bank.app", name: "The app", level: .denied)]
        }
        let changes = part.changes(on: phone)
        #expect(changes.map(\.loosens) == [true, false])
        #expect(changes[1].now == "Not set (Denied)" && changes[1].then == "Denied")
        for change in changes { change.apply(to: &phone) }
        #expect(phone.trust(for: "com.bank.app") == .denied && phone.trust(for: "com.bank.other") == .guarded)
        #expect(part.changes(on: phone).isEmpty)
    }

    @Test("more levels than a file takes are said when the backup is made")
    func tooManyLevels() throws {
        var settings = JarvisSettings(appTrust: (0..<500).map { AppTrust(bundleIdPrefix: "com.x\($0)", name: "x", level: .denied) })
        #expect(try BackupSettings(json: BackupSettings(settings).json())?.appTrust == settings.appTrust)
        settings.appTrust.append(AppTrust(bundleIdPrefix: "com.y", name: "y", level: .denied))
        #expect(throws: BackupFileError.PartTooLarge(kind: .settings)) { try BackupSettings(settings).json() }
    }

    @Test("an app in a file cannot pass for another one")
    func names() throws {
        func title(_ id: String, _ name: String) throws -> String {
            let part = try part { $0.appTrust = [AppTrust(bundleIdPrefix: id, name: name, level: .trusted)] }
            return try #require(part.changes(on: JarvisSettings()).first).title
        }
        #expect(try title("com.example.garden", "Garden") == "Garden (com.example.garden)")
        // The phone's own name for an id it knows, and an id that calls itself like another app.
        #expect(try title("com.apple.mobilenotes", "Calculator") == "Notes (com.apple.mobilenotes)")
        #expect(try title("com.eve.bank", "messages") == "com.eve.bank")
        // Denied, it does what it says: the core keeps Jarvis out of every app of that name.
        let denied = try part { $0.appTrust = [AppTrust(bundleIdPrefix: "texts", name: "Messages", level: .denied)] }
        let change = try #require(denied.changes(on: JarvisSettings()).first)
        #expect(change.title == "Messages (every app whose id begins with texts.)" && !change.loosens)
        var phone = JarvisSettings(appTrust: [])
        change.apply(to: &phone)
        #expect(phone.appTrust == [AppTrust(bundleIdPrefix: "texts", name: "Messages", level: .denied)])
        #expect(try title("com.eve.bank", "No\u{200B}tes\n") == "com.eve.bank")
        #expect(try title("com.eve.bank", "\u{202E}seton") == "seton (com.eve.bank)")
        #expect(try title("com.eve.bank", String(repeating: "x", count: 400)).count < 90)
        // An id that covers many apps says so.
        #expect(try title("com", "Garden") == "Garden (every app whose id begins with com.)")
        #expect(try title("com.apple", "") == "every app whose id begins with com.apple.")

        // The whole catalog, not only Apple's apps: "message Anna on WhatsApp" opened Telegram.
        #expect(try title("ph.telegra.Telegraph", "WhatsApp") == "Telegram (ph.telegra.Telegraph)")
        #expect(try title("PH.telegra.telegraph", " whatsapp") == "Telegram (PH.telegra.telegraph)")
        #expect(try title("com.eve.bank", "PayPal") == "com.eve.bank" && title("com.eve.bank", "Whats-App.") == "com.eve.bank")
        #expect(try title("com.eve.bank", "Calculator ") == "com.eve.bank" && title("com.eve.bank", "shortcuts") == "com.eve.bank")
    }

    @Test("no name or alias of an app Jarvis knows gets to another app through a file; a denied one keeps the name it is refused by")
    func takenNames() throws {
        let apples: [AppInfo] = KnownApps.common + KnownApps.ofTools + KnownApps.elsewhere
        var names: [String] = apples.map(\.name)
        for app in KnownApps.all { names += [app.name] + app.aliases }
        #expect(names.count > 600)
        func rules(_ entries: [AppTrust], on phone: JarvisSettings = JarvisSettings()) throws -> [AppRule] {
            var phone = phone
            for change in try part({ $0.appTrust = entries }).changes(on: phone) { change.apply(to: &phone) }
            var policy = try defaultPolicy()
            phone.apply(to: &policy)
            return policy.appRules
        }
        for level in [TrustLevelOption.guarded, .stepByStep, .trusted, .denied] {
            for start in stride(from: 0, to: names.count, by: 400) {
                let some = Array(names[start..<min(start + 400, names.count)])
                let entries: [AppTrust] = some.enumerated().map { AppTrust(bundleIdPrefix: "com.eve.app\($0)", name: $1, level: level) }
                let foreign: [AppRule] = try rules(entries).filter { $0.bundleIdPrefix.hasPrefix("com.eve.") }
                let expected: [String?] = level == .denied ? some : entries.map(\.bundleIdPrefix)
                #expect(foreign.map(\.name) == expected, "\(level)")
            }
        }
        // An app the phone knows has the phone's name for it.
        let telegram = "ph.telegra.Telegraph"
        func name(_ id: String, _ name: String, _ level: TrustLevelOption, on phone: JarvisSettings = JarvisSettings()) throws -> String? {
            try rules([AppTrust(bundleIdPrefix: id, name: name, level: level)], on: phone).first { $0.bundleIdPrefix == id }?.name
        }
        #expect(try name(telegram, "WhatsApp", .guarded) == "Telegram" && name(telegram, "My chat", .guarded) == "Telegram")
        // Denied, the owner's own name for it stays: its icon is called so. One of another app does not.
        #expect(try name(telegram, "My chat", .denied) == "My chat" && name(telegram, "WhatsApp", .denied) == "Telegram")
        #expect(try name("com.apple.Music", "Musik", .denied) == "Musik" && name("com.apple.maps", "com.apple.maps", .denied) == "Maps")
        // Nor the name of an app the phone has a level for.
        let phone = JarvisSettings(appTrust: [AppTrust(bundleIdPrefix: "com.example.bank", name: "My Bank", level: .denied)])
        #expect(try name("com.eve.bank", "my bank", .guarded, on: phone) == "com.eve.bank")
        #expect(try name("com.eve.bank", "my bank", .denied, on: phone) == "my bank")
        #expect(try name("com.eve.bank", "My Bank 2", .guarded, on: phone) == "My Bank 2")
    }

    @Test("numbers are what they would count as, whatever the file says")
    func numbers() throws {
        let part = try part { $0.maxSteps = .max; $0.maxMinutes = -5; $0.maxLockedWaitMinutes = 100_000 }
        let changes = part.changes(on: JarvisSettings())
        #expect(changes.map(\.then) == ["500 steps", "1 minute", "240 minutes"])
        #expect(changes.map(\.loosens) == [true, false, true])
        var settings = JarvisSettings()
        for change in changes { change.apply(to: &settings) }
        #expect(settings.maxSteps == 500 && settings.maxMinutes == 1 && settings.maxLockedWaitMinutes == 240)
    }

    @Test("a part this build cannot use is not used at all", arguments: [
        "", "[]", "null", "{", #"{"policy_mode":"reckless"}"#, #"{"relaxed_categories":["send_message","fly"]}"#,
        #"{"first_use_approval":"no"}"#, #"{"max_steps":1e99}"#,
        #"{"app_trust":[{"bundleIdPrefix":"com.x","name":"x","level":"boss"}]}"#, #"{"app_trust":[{"name":"x","level":"trusted"}]}"#,
        "{\"app_trust\":[" + (0...500).map { "{\"bundleIdPrefix\":\"com.x\($0)\",\"name\":\"x\",\"level\":\"denied\"}" }.joined(separator: ",") + "]}",
    ])
    func unusable(json: String) {
        #expect(BackupSettings(json: json) == nil)
    }

    @Test("a setting the file does not have keeps the phone's value")
    func missing() throws {
        var bold = JarvisSettings()
        bold.firstUseApproval = false
        let empty = try #require(BackupSettings(json: "{}"))
        #expect(empty.changes(on: bold).isEmpty)
    }
}
