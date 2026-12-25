import Foundation
import JarvisCore

/// The settings part of a backup: the owner's rules and switches, and nothing that belongs to
/// one phone or one day. Every setting is listed in `travels` with the reason why it stays out
/// when it does; a test fails when a setting is in neither list.
///
/// Every field may be missing (a file from before it existed): the phone's own value then
/// stays. A value this build does not know makes the whole part unreadable, never a guess.
struct BackupSettings: Codable, Equatable, Sendable {
    var policyMode: PolicyModeOption?
    var firstUseApproval: Bool?
    var relaxedCategories: [RiskCategoryOption]?
    var ownerCheckBeforePaying: Bool?
    var denyCategories: [RiskCategoryOption]?
    var maxSteps: Int?
    var maxMinutes: Int?
    var maxLockedWaitMinutes: Int?
    var appTrust: [AppTrust]?
    var awayProximity: Bool?
    var liveViewScreenshots: Bool?
    var approvalScreenshots: Bool?
    var voiceWakeWord: Bool?
    var voiceListenInBackground: Bool?
    var voiceSpeakAnswers: SpeakAnswersOption?
    var liveActivity: Bool?
    var liveActivityAppName: Bool?
    /// Only "Shortcuts Jarvis may run". Which groups are on is never in a file: a group is
    /// switched on where iOS asks for its permission, and that is on this phone.
    var connections: ConnectionSettings?

    /// The names in the file are those of the settings file (`JarvisSettings.CodingKeys`).
    enum CodingKeys: String, CodingKey, CaseIterable {
        case policyMode = "policy_mode"
        case firstUseApproval = "first_use_approval"
        case relaxedCategories = "relaxed_categories"
        case ownerCheckBeforePaying = "owner_check_before_paying"
        case denyCategories = "deny_categories"
        case maxSteps = "max_steps"
        case maxMinutes = "max_minutes"
        case maxLockedWaitMinutes = "max_locked_wait_minutes"
        case appTrust = "app_trust"
        case awayProximity = "away_proximity"
        case liveViewScreenshots = "live_view_screenshots"
        case approvalScreenshots = "approval_screenshots"
        case voiceWakeWord = "voice_wake_word"
        case voiceListenInBackground = "voice_listen_in_background"
        case voiceSpeakAnswers = "voice_speak_answers"
        case liveActivity = "live_activity"
        case liveActivityAppName = "live_activity_app_name"
        case connections
    }

    /// The settings that are never in a backup, by their name in the settings file, and why.
    static let staysOut: [String: String] = [
        "model_backend": "which model runs is a matter of this phone",
        "on_device_model": "the model's file is not in the backup, and another phone may be too small for it",
        "model_base_url": "an address in the network the phone was in: months later another computer has it, and everything on the screen would go there",
        "model_name": "belongs to the model behind that address",
        "model_context_tokens": "belongs to the model",
        "model_prompt_caching": "belongs to the model's server",
        "runner_base_url": "an address; whoever answers there sees and taps the phone",
        "runner_kind": "which runner is installed is a matter of this phone",
        "remote_control_enabled": "opens the phone to the network, and the paired devices are not in the file",
        "away_acknowledged": "an answer the owner gave on another day",
        "setup_progress": "how far the first run is on this phone",
        "local_network_asked": "what iOS has asked on this phone",
        "runner_answered_on": "the iOS of this phone",
    ]

    init(_ settings: JarvisSettings) {
        policyMode = settings.policyMode
        firstUseApproval = settings.firstUseApproval
        relaxedCategories = settings.relaxedCategories
        ownerCheckBeforePaying = settings.ownerCheckBeforePaying
        denyCategories = settings.denyCategories
        maxSteps = settings.maxSteps
        maxMinutes = settings.maxMinutes
        maxLockedWaitMinutes = settings.maxLockedWaitMinutes
        appTrust = Self.levels(settings.appTrust)
        awayProximity = settings.awayProximity
        liveViewScreenshots = settings.liveViewScreenshots
        approvalScreenshots = settings.approvalScreenshots
        voiceWakeWord = settings.voiceWakeWord
        voiceListenInBackground = settings.voiceListenInBackground
        voiceSpeakAnswers = settings.voiceSpeakAnswers
        liveActivity = settings.liveActivity
        liveActivityAppName = settings.liveActivityAppName
        connections = ConnectionSettings(shortcuts: settings.connections.shortcuts)
    }

    func json() throws -> String {
        // What is written here can be read again.
        guard (appTrust ?? []).count <= Self.maxApps else { throw BackupFileError.PartTooLarge(kind: .settings) }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return String(decoding: try encoder.encode(self), as: UTF8.self)
    }

    /// The part as a file holds it, or `nil` when this build cannot use it.
    init?(json: String) {
        guard var read = try? JSONDecoder().decode(BackupSettings.self, from: Data(json.utf8)) else { return nil }
        guard (read.appTrust ?? []).count <= Self.maxApps else { return nil }
        read.appTrust = read.appTrust.map(Self.levels)
        self = read
    }

    /// Most apps with a level of their own.
    static let maxApps = 500

    /// The levels for apps, each under its id as the core reads it. The owner can type anything
    /// for an id, and all of it counts: `com.bank.*` stands for `com.bank`, `com.bank.app.*` for
    /// all apps whose ids begin so, and what no app's id can be still keeps Jarvis out of an app
    /// with that name. As in the core, the stricter of two levels for one id counts, and one
    /// without an id does not.
    static func levels(_ all: [AppTrust]) -> [AppTrust] {
        let counting = AppLevels(all)
        var seen: Set<String> = []
        return all.compactMap { entry in
            guard !id(entry.bundleIdPrefix).isEmpty, seen.insert(entry.key).inserted,
                  var level = counting.entry(for: entry.bundleIdPrefix) else { return nil }
            level.bundleIdPrefix = level.writtenId
            return level
        }
    }

    /// An id as the owner typed or pasted it, without spaces around it and hidden characters: no
    /// app's id has any, and what is shown is what is there.
    static func typed(_ text: String) -> String { BackupText.oneLine(text, most: 256) }

    /// An app's id as the core reads it (`rule_prefix` in `jarvis_safety`): `typed`, also without
    /// a `*` or `.` at its end.
    static func id(_ text: String) -> String {
        var id = typed(text)[...]
        while id.last == "*" { id = id.dropLast() }
        while id.last == "." { id = id.dropLast() }
        return id.trimmingCharacters(in: .whitespaces)
    }

    /// A bundle id, or the beginning of several: letters, digits, `.`, `-` and `_`, as Apple
    /// allows them.
    static func isApp(_ id: String) -> Bool {
        (1...256).contains(id.utf8.count) && id.utf8.allSatisfy { c in
            (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(c) || (UInt8(ascii: "A")...UInt8(ascii: "Z")).contains(c)
                || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(c) || [UInt8(ascii: "."), UInt8(ascii: "-"), UInt8(ascii: "_")].contains(c)
        }
    }
}

/// One setting a backup would change on this phone, with its value now and then.
public struct SettingsChange: Sendable, Equatable, Identifiable {
    /// What the value is about; stable for the same setting.
    public let id: String
    public let title: String
    /// The value on this phone.
    public let now: String
    /// The value in the file.
    public let then: String
    /// Jarvis would ask less, may do more, or sees, hears, keeps or says more than now. Such a
    /// change happens only when the owner switches this very line on.
    public let loosens: Bool
    let value: Value

    /// The new value.
    enum Value: Sendable, Equatable {
        case policyMode(PolicyModeOption)
        case firstUseApproval(Bool)
        case asks(RiskCategoryOption, Bool)
        case ownerCheckBeforePaying(Bool)
        case never(RiskCategoryOption, Bool)
        case maxSteps(Int)
        case maxMinutes(Int)
        case maxLockedWaitMinutes(Int)
        case trust(AppTrust)
        case awayProximity(Bool)
        case liveViewScreenshots(Bool)
        case approvalScreenshots(Bool)
        case voiceWakeWord(Bool)
        case voiceListenInBackground(Bool)
        case voiceSpeakAnswers(SpeakAnswersOption)
        case liveActivity(Bool)
        case liveActivityAppName(Bool)
        case shortcut(ListedShortcut)
    }

    func apply(to settings: inout JarvisSettings) {
        switch value {
        case .policyMode(let mode): settings.policyMode = mode
        case .firstUseApproval(let on): settings.firstUseApproval = on
        case .asks(let category, let asks): settings.setAsksBefore(category, asks)
        case .ownerCheckBeforePaying(let on): settings.ownerCheckBeforePaying = on
        case .never(let category, let never):
            settings.denyCategories.removeAll { $0 == category }
            if never { settings.denyCategories.append(category) }
        case .maxSteps(let n): settings.maxSteps = n
        case .maxMinutes(let n): settings.maxMinutes = n
        case .maxLockedWaitMinutes(let n): settings.maxLockedWaitMinutes = n
        case .trust(let trust): settings.setTrust(trust.level, for: trust.bundleIdPrefix, name: trust.name)
        case .awayProximity(let on): settings.awayProximity = on
        case .liveViewScreenshots(let on): settings.liveViewScreenshots = on
        case .approvalScreenshots(let on): settings.approvalScreenshots = on
        case .voiceWakeWord(let on): settings.voiceWakeWord = on
        case .voiceListenInBackground(let on): settings.voiceListenInBackground = on
        case .voiceSpeakAnswers(let option): settings.voiceSpeakAnswers = option
        case .liveActivity(let on): settings.liveActivity = on
        case .liveActivityAppName(let on): settings.liveActivityAppName = on
        case .shortcut(let shortcut): try? settings.connections.save(shortcut)
        }
    }
}

extension BackupSettings {
    /// What taking this part over would change on a phone with `settings`: only what differs,
    /// in the order of the Control screen. An app the phone has a level for and the file does
    /// not keeps its level.
    func changes(on settings: JarvisSettings) -> [SettingsChange] {
        var out: [SettingsChange] = []

        func add(_ id: String, _ title: String, now: String, then: String, loosens: Bool, _ value: SettingsChange.Value) {
            out.append(SettingsChange(id: id, title: title, now: now, then: then, loosens: loosens, value: value))
        }
        func add(_ id: String, _ title: String, now: Bool, then: Bool?, loosens: Bool, _ value: SettingsChange.Value) {
            guard let then, then != now else { return }
            add(id, title, now: now ? "On" : "Off", then: then ? "On" : "Off", loosens: loosens, value)
        }
        // The value that would count: the core's limits, whatever number a file holds.
        func add(_ id: String, _ title: String, now: Int, then: Int?, _ limits: ClosedRange<Int>, _ text: (Int) -> String,
                 _ value: (Int) -> SettingsChange.Value) {
            guard let then = then.map({ min(max($0, limits.lowerBound), limits.upperBound) }) else { return }
            let now = min(max(now, limits.lowerBound), limits.upperBound)
            guard then != now else { return }
            add(id, title, now: text(now), then: text(then), loosens: then > now, value(then))
        }

        if let mode = policyMode, mode != settings.policyMode {
            add("policy_mode", "How careful", now: settings.policyMode.title, then: mode.title,
                loosens: mode == .guarded, .policyMode(mode))
        }
        for category in RiskCategoryOption.allCases {
            let now = settings.asksBefore(category)
            if let relaxedCategories, relaxedCategories.contains(category) == now {
                add("asks.\(category.rawValue)", category.title, now: now ? "Asks first" : "Does not ask",
                    then: now ? "Does not ask" : "Asks first", loosens: now, .asks(category, !now))
            }
        }
        if let on = ownerCheckBeforePaying {
            add("owner_check_before_paying", "Face ID before payments, purchases and account changes",
                now: settings.ownerCheckBeforePaying, then: on, loosens: !on, .ownerCheckBeforePaying(on))
        }
        for category in RiskCategoryOption.allCases {
            let now = settings.denyCategories.contains(category)
            if let denyCategories, denyCategories.contains(category) != now {
                add("never.\(category.rawValue)", category.title, now: now ? "Never" : "Allowed",
                    then: now ? "Allowed" : "Never", loosens: now, .never(category, !now))
            }
        }
        if let on = firstUseApproval {
            add("first_use_approval", "Ask the first time in an app", now: settings.firstUseApproval, then: on,
                loosens: !on, .firstUseApproval(on))
        }
        let minutes = { (n: Int) in OwnerText.duration(ms: n * 60_000) }
        add("max_steps", "Stop a task after", now: settings.maxSteps, then: maxSteps, 1...500, OwnerText.steps) { .maxSteps($0) }
        add("max_minutes", "Stop a task after", now: settings.maxMinutes, then: maxMinutes, 1...120, minutes) { .maxMinutes($0) }
        add("max_locked_wait_minutes", "Wait for you to unlock", now: settings.maxLockedWaitMinutes, then: maxLockedWaitMinutes,
            1...240, minutes) { .maxLockedWaitMinutes($0) }

        let levels = appTrust ?? []
        let own = AppLevels(settings.appTrust)
        for (trust, counts) in zip(levels, Self.counting(levels.map { Self.id($0.bundleIdPrefix) }, under: settings)) {
            let id = Self.id(trust.bundleIdPrefix)
            let mine = own.entry(for: id)
            // Only the phone's own level for this very id makes the file's one superfluous: one
            // that says the same for more apps, or by an app's name, may change with this file.
            if mine?.level == trust.level { continue }
            let entry = AppTrust(bundleIdPrefix: mine?.bundleIdPrefix ?? trust.bundleIdPrefix,
                                 name: mine?.name ?? Self.name(of: trust, on: settings), level: trust.level)
            // What the level covers: this app, or every one whose id goes on after a dot.
            let covers = Self.isApp(id) && !entry.isForOneApp ? "every app whose id begins with \(id)." : id
            let now = mine != nil ? counts.level.title
                : counts.byRule || counts.level != .guarded ? "Not set (\(counts.level.title))" : "Not set"
            add("app_trust.\(id)", entry.name == id ? covers : "\(entry.name) (\(covers))",
                now: now, then: trust.level.title, loosens: trust.level.freedom > counts.level.freedom, .trust(entry))
        }

        if let on = liveViewScreenshots {
            add("live_view_screenshots", "Show the real screen in Live view", now: settings.liveViewScreenshots, then: on,
                loosens: on, .liveViewScreenshots(on))
        }
        if let on = approvalScreenshots {
            add("approval_screenshots", "Show the real screen when Jarvis asks", now: settings.approvalScreenshots, then: on,
                loosens: false, .approvalScreenshots(on))
        }
        if let on = voiceWakeWord {
            add("voice_wake_word", "Listen for \u{201C}Hey Jarvis\u{201D}", now: settings.voiceWakeWord, then: on,
                loosens: on, .voiceWakeWord(on))
        }
        if let on = voiceListenInBackground {
            add("voice_listen_in_background", "Listen while I use other apps", now: settings.voiceListenInBackground, then: on,
                loosens: on, .voiceListenInBackground(on))
        }
        if let option = voiceSpeakAnswers, option != settings.voiceSpeakAnswers {
            add("voice_speak_answers", "Read answers aloud", now: settings.voiceSpeakAnswers.title, then: option.title,
                loosens: option != .never, .voiceSpeakAnswers(option))
        }
        // On, the lock screen shows more to whoever looks at it.
        if let on = liveActivity {
            add("live_activity", "Show tasks on the lock screen", now: settings.liveActivity, then: on,
                loosens: on, .liveActivity(on))
        }
        if let on = liveActivityAppName {
            add("live_activity_app_name", "Show the app\u{2019}s name on the lock screen", now: settings.liveActivityAppName, then: on,
                loosens: on, .liveActivityAppName(on))
        }
        if let on = awayProximity {
            add("away_proximity", "Away mode: black screen by the proximity sensor", now: settings.awayProximity, then: on,
                loosens: false, .awayProximity(on))
        }
        // A listed Shortcut is one Jarvis may run, and the model reads what it is good for: the
        // owner sees both. The phone's own entry of the same name stays.
        let listed = settings.connections.shortcuts
        let new = (connections?.shortcuts ?? []).filter { entry in !listed.contains { $0.id == entry.id || $0.name == entry.name } }
        for shortcut in new.prefix(max(0, ConnectionSettings.maxShortcuts - listed.count)) {
            let purpose = BackupText.oneLine(shortcut.purpose, most: ListedShortcut.maxPurpose)
            add("shortcut.\(shortcut.id.uuidString)", "Run the Shortcut \u{201C}\(BackupText.oneLine(shortcut.name, most: ListedShortcut.maxName))\u{201D}",
                now: "Not allowed",
                then: (shortcut.asksEveryTime ? "Allowed, asks every time" : "Allowed without asking every time")
                    + (shortcut.takesText ? ", gets text from Jarvis" : "") + (purpose.isEmpty ? "" : ". Listed as: \(purpose)"),
                loosens: true, .shortcut(shortcut))
        }
        return out
    }

    /// The level that counts now for each of `ids`, as the core finds it, and whether a level
    /// the owner set says so (else the rule for all apps does). When the core cannot say, an
    /// app counts as denied: every level of the file then waits for a switch of its own.
    private static func counting(_ ids: [String], under settings: JarvisSettings) -> [(level: TrustLevelOption, byRule: Bool)] {
        levels(of: ids, under: settings) ?? ids.map { _ in (.denied, true) }
    }

    /// The same, `nil` when the core cannot say.
    fileprivate static func levels(of ids: [String], under settings: JarvisSettings) -> [(level: TrustLevelOption, byRule: Bool)]? {
        guard !ids.isEmpty else { return [] }
        guard var policy = try? defaultPolicy() else { return nil }
        settings.apply(to: &policy)
        guard let levels = try? backupAppLevels(policy: policy, apps: ids), levels.count == ids.count else { return nil }
        return levels.map { counts in
            (TrustLevelOption.allCases.first { $0.core == counts.level } ?? .denied, counts.byRule)
        }
    }

    /// What an app in the file is called: the phone's own name for an id it knows; else the
    /// file's, unless another app has it (one Jarvis knows, by name or alias, or one the phone has
    /// a level for); else the id. What an app is called is what Jarvis opens it by and what its
    /// questions say, so no file may call Telegram "WhatsApp". A denied app keeps the file's name:
    /// the core refuses every app that is called so. Only where the phone knows the app and the
    /// name is another's, its own name says what is denied.
    static func name(of trust: AppTrust, on settings: JarvisSettings) -> String {
        let id = Self.id(trust.bundleIdPrefix)
        let name = BackupText.oneLine(trust.name, most: 60)
        let known = KnownApps.name(of: id)
        let taken = KnownApps.isCalled(name, besides: id)
            || settings.appTrust.contains { $0.key != trust.key && KnownApps.spoken($0.name) == KnownApps.spoken(name) }
        let hasName = !name.isEmpty && AppTrust.key(name) != trust.key
        if trust.level == .denied, hasName, known == nil || !taken { return name }
        return known ?? (name.isEmpty || taken ? id : name)
    }
}

extension SettingsChange {
    /// What gets looser when the owner's settings go from `old` to `new`: the names of the
    /// settings, as in a restore (`id`), none when nothing does. The owner can also take back or
    /// change what a file only adds (a level for an app, a listed Shortcut) and say where the
    /// text of the screens goes, which no file does.
    static func loosened(from old: JarvisSettings, to new: JarvisSettings) -> Set<String> {
        var simple = BackupSettings(new)
        (simple.appTrust, simple.connections) = (nil, nil)
        var names = Set(simple.changes(on: old).filter(\.loosens).map(\.id))

        if new.appTrust != old.appTrust {
            let apps = BackupSettings.levels(old.appTrust + new.appTrust).map { BackupSettings.id($0.bundleIdPrefix) }
            // A level can count for the app itself and not for those below its id, or for them
            // too, and the core reads an id without a dot as a name: both are looked up.
            let all = apps + apps.map { "\($0).0" }
            if let before = BackupSettings.levels(of: all, under: old), let after = BackupSettings.levels(of: all, under: new) {
                for (app, levels) in zip(apps + apps, zip(before, after)) where levels.1.level.freedom > levels.0.level.freedom {
                    names.insert("app_trust.\(app)")
                }
            } else {
                names.insert("app_trust")
            }
            // The core also keeps Jarvis out of whatever is called like a denied app.
            let denied = { (all: [AppTrust]) in Set(all.filter { $0.level == .denied }.map { $0.name.lowercased() }) }
            if !denied(old.appTrust).isSubset(of: denied(new.appTrust)) { names.insert("app_trust") }
        }
        for shortcut in new.connections.shortcuts {
            // Asking every time and getting no text are the careful sides.
            if let was = old.connections.shortcuts.first(where: { $0.id == shortcut.id }) {
                var careful = was
                careful.asksEveryTime = was.asksEveryTime || shortcut.asksEveryTime
                careful.takesText = was.takesText && shortcut.takesText
                if shortcut == careful { continue }
            }
            names.insert("shortcut.\(shortcut.id.uuidString)")
        }
        // Whoever answers there reads every screen, and at the runner's address also taps.
        if new.modelBackend == .openAICompatible, old.modelBackend != .openAICompatible || old.modelBaseURL != new.modelBaseURL {
            names.insert("model_base_url")
        }
        if new.runnerKind == .textRunner, old.runnerKind != .textRunner || old.runnerBaseURL != new.runnerBaseURL {
            names.insert("runner_base_url")
        }
        return names
    }
}

extension TrustLevelOption {
    /// How much Jarvis may do in an app without asking, least first.
    var freedom: Int {
        switch self {
        case .denied: 0
        case .stepByStep: 1
        case .guarded: 2
        case .trusted: 3
        }
    }
}
