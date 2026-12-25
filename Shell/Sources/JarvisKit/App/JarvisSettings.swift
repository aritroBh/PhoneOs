import Foundation
import JarvisCore

/// Codable mirror of the core's `RiskCategory` (the generated enum is not Codable).
public enum RiskCategoryOption: String, Codable, CaseIterable, Sendable, Identifiable {
    case sendMessage = "send_message"
    case payment
    case purchase
    case delete
    case publicPost = "public_post"
    case accountChange = "account_change"
    case systemSetting = "system_setting"
    case credential
    case unverified
    case call

    public var id: String { rawValue }

    public var core: RiskCategory {
        switch self {
        case .sendMessage: .sendMessage
        case .payment: .payment
        case .purchase: .purchase
        case .delete: .delete
        case .publicPost: .publicPost
        case .accountChange: .accountChange
        case .systemSetting: .systemSetting
        case .credential: .credential
        case .unverified: .unverified
        case .call: .call
        }
    }

    /// The option for a core category (`nil` for `none` and `firstUse`, which the settings
    /// do not expose as categories).
    public init?(_ category: RiskCategory) {
        guard let match = Self.allCases.first(where: { $0.core == category }) else { return nil }
        self = match
    }

    /// What `JarvisSettings.ownerCheckBeforePaying` is about.
    public var needsOwnerCheck: Bool {
        switch self {
        case .payment, .purchase, .accountChange: true
        case .sendMessage, .delete, .publicPost, .systemSetting, .credential, .unverified, .call: false
        }
    }

    /// Owner-facing name.
    public var title: String {
        switch self {
        case .sendMessage: "Sending a message"
        case .payment: "Paying"
        case .purchase: "Buying"
        case .delete: "Deleting"
        case .publicPost: "Posting publicly"
        case .accountChange: "Changing an account"
        case .systemSetting: "Changing a system setting"
        case .credential: "Using a password or code"
        case .unverified: "Tapping something it cannot read"
        case .call: "Placing a call"
        }
    }
}

/// Short owner-facing name of any core category (the chip on confirmation sheets).
public func riskCategoryTitle(_ category: RiskCategory) -> String {
    switch category {
    case .none: "Action"
    case .sendMessage: "Send message"
    case .payment: "Payment"
    case .purchase: "Purchase"
    case .delete: "Delete"
    case .publicPost: "Public post"
    case .accountChange: "Account change"
    case .systemSetting: "System setting"
    case .credential: "Password or code"
    case .unverified: "Control it cannot read"
    case .call: "Phone call"
    case .firstUse: "First time in this app"
    }
}

/// Codable mirror of the core's `VoiceSpeakAnswers`.
public enum SpeakAnswersOption: String, Codable, CaseIterable, Sendable, Identifiable {
    case never
    case whenUnlocked = "when_unlocked"

    public var id: String { rawValue }

    public var core: VoiceSpeakAnswers {
        switch self {
        case .never: .never
        case .whenUnlocked: .whenUnlocked
        }
    }

    public var title: String {
        switch self {
        case .never: "Never"
        case .whenUnlocked: "When unlocked"
        }
    }
}

extension JarvisSettings {
    /// The core's voice settings from these (push to talk always confirms by touch).
    public var voice: VoiceSettings {
        VoiceSettings(wakeWord: voiceWakeWord, speakAnswers: voiceSpeakAnswers.core, confirmPushToTalk: true,
                      listenInBackground: voiceListenInBackground)
    }
}

/// Codable mirror of `TrustLevel`.
public enum TrustLevelOption: String, Codable, CaseIterable, Sendable, Identifiable {
    case trusted
    case guarded
    case stepByStep = "step_by_step"
    case denied

    public var id: String { rawValue }

    public var core: TrustLevel {
        switch self {
        case .trusted: .trusted
        case .guarded: .guarded
        case .stepByStep: .stepByStep
        case .denied: .denied
        }
    }

    public var title: String {
        switch self {
        case .trusted: "Trusted"
        case .guarded: "Guarded"
        case .stepByStep: "Step by step"
        case .denied: "Denied"
        }
    }

    /// One line on what the level means, for the app named `app`.
    public func explanation(app: String) -> String {
        switch self {
        case .trusted: "Jarvis acts in \(app) without asking, except to pay, buy, delete, send, post or call."
        case .guarded: "Jarvis asks before the risky steps in \(app) and does the rest."
        case .stepByStep: "Jarvis asks before every action in \(app), not only the risky ones."
        case .denied: "Jarvis never opens or acts in \(app), whatever the task says."
        }
    }
}

/// Codable mirror of `PolicyMode`.
public enum PolicyModeOption: String, Codable, CaseIterable, Sendable, Identifiable {
    case guarded
    case stepByStep = "step_by_step"

    public var id: String { rawValue }

    public var core: PolicyMode {
        switch self {
        case .guarded: .guarded
        case .stepByStep: .stepByStep
        }
    }

    public var title: String {
        switch self {
        case .guarded: "Guarded"
        case .stepByStep: "Step by step"
        }
    }

    public var explanation: String {
        switch self {
        case .guarded: "Asks before the risky steps and does the rest."
        case .stepByStep: "Asks before every action that changes something."
        }
    }
}

/// Which model backend runs the agent. The single selection point for backends: a server is
/// built in `ModelBackendFactory`, a model on this phone is made ready by `PhoneModels`.
public enum ModelBackendKind: String, Codable, CaseIterable, Sendable {
    /// A model file on this phone (`LocalModelProvider`), named by
    /// `JarvisSettings.onDeviceModel`. Nothing leaves the phone.
    case onDevice = "on_device"
    /// Apple's built-in model (the app's `AppleModelProvider`). Nothing leaves the phone.
    case apple
    /// An OpenAI-compatible HTTP server (`OpenAICompatibleModel`): the text of the screens
    /// goes to it.
    case openAICompatible = "openai_compatible"
}

/// Which runner drives the phone.
public enum RunnerKind: String, Codable, CaseIterable, Sendable {
    /// The third-party runner's JSON-RPC surface and text tree (`LoopCtrlRunner`). Every
    /// state-changing action on a text screen asks first.
    case textRunner = "text_runner"
    /// Jarvis's own XCUITest runner over the authenticated loopback protocol
    /// (`JarvisRunnerClient`, typed trees; docs/JARVIS-RUNNER.md).
    case jarvis
}

/// One app's trust level, as the owner set it.
public struct AppTrust: Codable, Sendable, Equatable, Identifiable {
    /// Bundle id, or what several begin with (matched at `.` boundaries by the core): one or two
    /// parts (`com.example`) or anything with a `*` at its end stand for all apps whose ids begin
    /// so. A whole id is one app's, and its level lets Jarvis do no more in any other.
    public var bundleIdPrefix: String
    /// Display name.
    public var name: String
    public var level: TrustLevelOption

    public var id: String { bundleIdPrefix }

    public init(bundleIdPrefix: String, name: String, level: TrustLevelOption) {
        self.bundleIdPrefix = bundleIdPrefix
        self.name = name
        self.level = level
    }
}

/// Everything the owner can set, persisted as JSON. Every field is optional when decoding
/// (missing fields take the defaults), so older files keep loading; a safety field that is
/// present but cannot be decoded makes the file damaged (see `init(from:)`).
public struct JarvisSettings: Codable, Sendable, Equatable {
    public var policyMode: PolicyModeOption
    /// Ask the first time Jarvis acts in an app.
    public var firstUseApproval: Bool
    /// Categories the owner chose not to be asked about (removed from the core's default
    /// confirmation list). Empty by default: the core asks for every risky category. The core
    /// still asks, on the phone only, about a request whose category it guessed (a presumed
    /// submit, a send whose form may hold an amount, a link the owner did not give).
    public var relaxedCategories: [RiskCategoryOption]
    /// "Face ID before payments, purchases and account changes": the owner's yes to such a question
    /// counts once iOS has made sure that it is them (`CheckedYes`), and such a question is always
    /// asked, whatever `relaxedCategories` says. Off by default.
    public var ownerCheckBeforePaying: Bool
    /// Categories never executed.
    public var denyCategories: [RiskCategoryOption]
    /// Step budget per task.
    public var maxSteps: Int
    /// Time budget per task, in minutes.
    public var maxMinutes: Int
    /// How long a run waits for the owner to unlock the phone before it ends Interrupted,
    /// in minutes (the core's `max_locked_wait_ms`).
    public var maxLockedWaitMinutes: Int
    public var modelBackend: ModelBackendKind
    /// OpenAI-compatible server base URL.
    public var modelBaseURL: String
    /// The `model` field sent to it.
    public var modelName: String
    /// Context window assumed for the model.
    public var modelContextTokens: Int
    /// Whether model requests ask the server to cache the prompt prefix (`cache_prompt`).
    public var modelPromptCaching: PromptCaching
    /// The LoopCtrl runner.
    public var runnerBaseURL: String
    /// Which runner drives the phone. Jarvis's own by default: it is installed with Jarvis and
    /// sends a typed tree, so not every action has to ask.
    public var runnerKind: RunnerKind
    /// Per-app trust, feeding `Policy.appRules`.
    public var appTrust: [AppTrust]
    /// The owner accepted what Away mode costs (shown once, before first use).
    public var awayAcknowledged: Bool
    /// Away mode blanks the display with the proximity sensor (off by default).
    public var awayProximity: Bool
    /// Remote control's listener runs (off by default; the paired devices live in the
    /// Keychain, not here).
    public var remoteControlEnabled: Bool
    /// The Live view shows real screenshots (kept in memory only) instead of an outline of
    /// the screen. Off by default; a value that cannot be decoded reads as off.
    public var liveViewScreenshots: Bool
    /// "Show the real screen when Jarvis asks": the approval sheet shows the real screen
    /// Jarvis evaluated (one frame, memory only, held only while the question is open)
    /// with the target outlined when that observation carried pixels the core asked for
    /// (twenty-fourth review: nothing is captured at question time); otherwise, and off, an
    /// outline of the screen only. On by default; a value that cannot be decoded reads as on
    /// (the default). Separate from `liveViewScreenshots`.
    public var approvalScreenshots: Bool
    /// The model file tasks run with (`LocalModelEntry.id`) when `modelBackend` is
    /// `.onDevice`; nil until one was chosen. Whether it is still installed is the model
    /// library's to say.
    public var onDeviceModel: String?
    /// The Live Activity shows a run on the lock screen and in the Dynamic Island. On by
    /// default; a value that cannot be decoded reads as on (the activity never says what the
    /// task is about, and it carries Stop).
    public var liveActivity: Bool
    /// The Live Activity names the app Jarvis works in. Off by default: the lock screen is
    /// read by others. A value that cannot be decoded reads as off.
    public var liveActivityAppName: Bool
    /// Which groups of native tools are on and which Shortcuts Jarvis may run ("Connections").
    /// Nothing is on by default; what cannot be decoded reads as off.
    public var connections: ConnectionSettings
    /// How far the owner is in the first run. A value that cannot be used reads as "not
    /// started": it is shown again.
    public var setupProgress: SetupProgress
    /// iOS has asked about the local network at the owner's tap, so using it cannot bring the
    /// question up by itself any more. A value that cannot be used reads as "not asked".
    public var localNetworkAsked: Bool
    /// The iOS this phone had when Jarvis's own runner answered last (`know`). A value that
    /// cannot be used reads as "never".
    public var runnerAnsweredOn: PhoneVersion?
    /// Voice: listen for "Hey Jarvis" while Jarvis is in front. Off by default; push to talk
    /// works without it. A value that cannot be decoded reads as off.
    public var voiceWakeWord: Bool
    /// Voice: with the wake word on, go on listening for it while other apps are used. Off by
    /// default; never while the phone is locked. A value that cannot be decoded reads as off.
    public var voiceListenInBackground: Bool
    /// Voice: when the task's answer is read aloud. Never by default, never while the phone
    /// is locked; a value that cannot be decoded reads as never.
    public var voiceSpeakAnswers: SpeakAnswersOption

    public static let defaultAppTrust: [AppTrust] = [
        AppTrust(bundleIdPrefix: "com.apple.Preferences", name: "Settings", level: .guarded),
        AppTrust(bundleIdPrefix: "com.apple.MobileSMS", name: "Messages", level: .stepByStep),
        AppTrust(bundleIdPrefix: "com.apple.mobilesafari", name: "Safari", level: .guarded),
        AppTrust(bundleIdPrefix: "com.apple.mobilenotes", name: "Notes", level: .guarded),
        AppTrust(bundleIdPrefix: "com.apple.Passbook", name: "Wallet", level: .denied),
    ]

    public init(
        policyMode: PolicyModeOption = .guarded,
        firstUseApproval: Bool = true,
        relaxedCategories: [RiskCategoryOption] = [],
        ownerCheckBeforePaying: Bool = false,
        denyCategories: [RiskCategoryOption] = [],
        maxSteps: Int = 40,
        maxMinutes: Int = 10,
        maxLockedWaitMinutes: Int = 30,
        modelBackend: ModelBackendKind = .onDevice,
        modelBaseURL: String = "http://127.0.0.1:8080",
        modelName: String = "local-model",
        modelContextTokens: Int = 8_192,
        modelPromptCaching: PromptCaching = .automatic,
        runnerBaseURL: String = "http://127.0.0.1:8300",
        runnerKind: RunnerKind = .jarvis,
        appTrust: [AppTrust] = JarvisSettings.defaultAppTrust,
        awayAcknowledged: Bool = false,
        awayProximity: Bool = false,
        remoteControlEnabled: Bool = false,
        liveViewScreenshots: Bool = false,
        approvalScreenshots: Bool = true,
        onDeviceModel: String? = nil,
        liveActivity: Bool = true,
        liveActivityAppName: Bool = false,
        connections: ConnectionSettings = ConnectionSettings(),
        setupProgress: SetupProgress = SetupProgress(),
        localNetworkAsked: Bool = false,
        runnerAnsweredOn: PhoneVersion? = nil,
        voiceWakeWord: Bool = false,
        voiceListenInBackground: Bool = false,
        voiceSpeakAnswers: SpeakAnswersOption = .never
    ) {
        self.onDeviceModel = onDeviceModel
        self.liveActivity = liveActivity
        self.liveActivityAppName = liveActivityAppName
        self.connections = connections
        self.setupProgress = setupProgress
        self.localNetworkAsked = localNetworkAsked
        self.runnerAnsweredOn = runnerAnsweredOn
        self.voiceWakeWord = voiceWakeWord
        self.voiceListenInBackground = voiceListenInBackground
        self.voiceSpeakAnswers = voiceSpeakAnswers
        self.policyMode = policyMode
        self.firstUseApproval = firstUseApproval
        self.relaxedCategories = relaxedCategories
        self.ownerCheckBeforePaying = ownerCheckBeforePaying
        self.denyCategories = denyCategories
        self.maxSteps = maxSteps
        self.maxMinutes = maxMinutes
        self.maxLockedWaitMinutes = maxLockedWaitMinutes
        self.modelBackend = modelBackend
        self.modelBaseURL = modelBaseURL
        self.modelName = modelName
        self.modelContextTokens = modelContextTokens
        self.modelPromptCaching = modelPromptCaching
        self.runnerBaseURL = runnerBaseURL
        self.runnerKind = runnerKind
        self.appTrust = appTrust
        self.awayAcknowledged = awayAcknowledged
        self.awayProximity = awayProximity
        self.remoteControlEnabled = remoteControlEnabled
        self.liveViewScreenshots = liveViewScreenshots
        self.approvalScreenshots = approvalScreenshots
    }

    enum CodingKeys: String, CodingKey, CaseIterable {
        case policyMode = "policy_mode"
        case firstUseApproval = "first_use_approval"
        case relaxedCategories = "relaxed_categories"
        case ownerCheckBeforePaying = "owner_check_before_paying"
        case denyCategories = "deny_categories"
        case maxSteps = "max_steps"
        case maxMinutes = "max_minutes"
        case maxLockedWaitMinutes = "max_locked_wait_minutes"
        case modelBackend = "model_backend"
        case modelBaseURL = "model_base_url"
        case modelName = "model_name"
        case modelContextTokens = "model_context_tokens"
        case modelPromptCaching = "model_prompt_caching"
        case runnerBaseURL = "runner_base_url"
        case runnerKind = "runner_kind"
        case appTrust = "app_trust"
        case awayAcknowledged = "away_acknowledged"
        case awayProximity = "away_proximity"
        case remoteControlEnabled = "remote_control_enabled"
        case liveViewScreenshots = "live_view_screenshots"
        case approvalScreenshots = "approval_screenshots"
        case onDeviceModel = "on_device_model"
        case liveActivity = "live_activity"
        case liveActivityAppName = "live_activity_app_name"
        case connections
        case setupProgress = "setup_progress"
        case localNetworkAsked = "local_network_asked"
        case runnerAnsweredOn = "runner_answered_on"
        case voiceWakeWord = "voice_wake_word"
        case voiceListenInBackground = "voice_listen_in_background"
        case voiceSpeakAnswers = "voice_speak_answers"
    }

    /// Decoding has two rules. A **missing** key takes the default, so older files keep
    /// loading. A key that is **present** but cannot be decoded (wrong type, `null`, an enum
    /// value this build does not know, also inside a list) fails the whole decode when the
    /// field is one of the owner's safety rules: the policy mode, first-use approval, the
    /// relaxed and denied categories, the owner's check before paying, the app trust list, remote
    /// control, and the step, time and lock-wait limits. `SettingsStore.read()` then reports the
    /// file as damaged and sets it aside, so no task runs under weaker rules than the owner chose.
    /// The other fields
    /// (model and runner addresses, the model's context size, Away mode, the Live view's
    /// real-screen option, the approval sheet's real-screen option) take the default when
    /// their value cannot be decoded; for the Live view option the default is off, which
    /// keeps fewer pixels, never more; for the approval option it is on (its default).
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = JarvisSettings()
        policyMode = try Self.strict(c, .policyMode, d.policyMode)
        firstUseApproval = try Self.strict(c, .firstUseApproval, d.firstUseApproval)
        relaxedCategories = try Self.strict(c, .relaxedCategories, d.relaxedCategories)
        ownerCheckBeforePaying = try Self.strict(c, .ownerCheckBeforePaying, d.ownerCheckBeforePaying)
        denyCategories = try Self.strict(c, .denyCategories, d.denyCategories)
        maxSteps = try Self.strict(c, .maxSteps, d.maxSteps)
        maxMinutes = try Self.strict(c, .maxMinutes, d.maxMinutes)
        maxLockedWaitMinutes = try Self.strict(c, .maxLockedWaitMinutes, d.maxLockedWaitMinutes)
        // Every version wrote this key, so a stored choice of a server stays. A value this
        // build does not know reads as the default, a model on this phone: the text of the
        // screens then goes nowhere.
        modelBackend = (try? c.decodeIfPresent(ModelBackendKind.self, forKey: .modelBackend)) ?? d.modelBackend
        modelBaseURL = (try? c.decodeIfPresent(String.self, forKey: .modelBaseURL)) ?? d.modelBaseURL
        modelName = (try? c.decodeIfPresent(String.self, forKey: .modelName)) ?? d.modelName
        modelContextTokens = (try? c.decodeIfPresent(Int.self, forKey: .modelContextTokens)) ?? d.modelContextTokens
        modelPromptCaching = (try? c.decodeIfPresent(PromptCaching.self, forKey: .modelPromptCaching)) ?? d.modelPromptCaching
        runnerBaseURL = (try? c.decodeIfPresent(String.self, forKey: .runnerBaseURL)) ?? d.runnerBaseURL
        // No value: the default. A value this build cannot use reads as the text runner, whose
        // screens always ask.
        do {
            runnerKind = try c.decodeIfPresent(RunnerKind.self, forKey: .runnerKind) ?? d.runnerKind
        } catch {
            runnerKind = .textRunner
        }
        appTrust = AppTrust.merged(try Self.strict(c, .appTrust, d.appTrust))
        awayAcknowledged = (try? c.decodeIfPresent(Bool.self, forKey: .awayAcknowledged)) ?? d.awayAcknowledged
        awayProximity = (try? c.decodeIfPresent(Bool.self, forKey: .awayProximity)) ?? d.awayProximity
        remoteControlEnabled = try Self.strict(c, .remoteControlEnabled, d.remoteControlEnabled)
        liveViewScreenshots = (try? c.decodeIfPresent(Bool.self, forKey: .liveViewScreenshots)) ?? d.liveViewScreenshots
        approvalScreenshots = (try? c.decodeIfPresent(Bool.self, forKey: .approvalScreenshots)) ?? d.approvalScreenshots
        // A value that cannot be used reads as none chosen: tasks wait until the owner chooses.
        onDeviceModel = (try? c.decodeIfPresent(String.self, forKey: .onDeviceModel)) ?? d.onDeviceModel
        liveActivity = (try? c.decodeIfPresent(Bool.self, forKey: .liveActivity)) ?? d.liveActivity
        liveActivityAppName = (try? c.decodeIfPresent(Bool.self, forKey: .liveActivityAppName)) ?? d.liveActivityAppName
        connections = (try? c.decodeIfPresent(ConnectionSettings.self, forKey: .connections)) ?? d.connections
        setupProgress = (try? c.decodeIfPresent(SetupProgress.self, forKey: .setupProgress)) ?? d.setupProgress
        localNetworkAsked = (try? c.decodeIfPresent(Bool.self, forKey: .localNetworkAsked)) ?? d.localNetworkAsked
        runnerAnsweredOn = try? c.decodeIfPresent(PhoneVersion.self, forKey: .runnerAnsweredOn)
        // Voice: a value that cannot be used reads as the default, which listens and says
        // less (wake word off, answers never spoken).
        voiceWakeWord = (try? c.decodeIfPresent(Bool.self, forKey: .voiceWakeWord)) ?? d.voiceWakeWord
        voiceListenInBackground = (try? c.decodeIfPresent(Bool.self, forKey: .voiceListenInBackground)) ?? d.voiceListenInBackground
        voiceSpeakAnswers = (try? c.decodeIfPresent(SpeakAnswersOption.self, forKey: .voiceSpeakAnswers)) ?? d.voiceSpeakAnswers
    }

    /// The keys whose value must decode when present (see `init(from:)`).
    static let safetyKeys: [CodingKeys] = [
        .policyMode, .firstUseApproval, .relaxedCategories, .ownerCheckBeforePaying, .denyCategories, .maxSteps, .maxMinutes,
        .maxLockedWaitMinutes, .appTrust, .remoteControlEnabled,
    ]

    /// A safety field: the default when the key is missing, the decoded value when present,
    /// and an error naming the key when the value is there but cannot be used.
    private static func strict<T: Decodable>(_ c: KeyedDecodingContainer<CodingKeys>, _ key: CodingKeys, _ fallback: T) throws -> T {
        guard c.contains(key) else { return fallback }
        do {
            return try c.decode(T.self, forKey: key)
        } catch {
            throw DecodingError.dataCorrupted(DecodingError.Context(
                codingPath: [key],
                debugDescription: "\"\(key.rawValue)\" holds a value this version of Jarvis cannot use (\(StoredFile.describe(error)))",
                underlyingError: error
            ))
        }
    }

    // MARK: - Validated values

    /// `maxSteps` clamped to 1…500.
    public var clampedMaxSteps: UInt32 { UInt32(min(max(maxSteps, 1), 500)) }
    /// `maxMinutes` clamped to 1…120, in milliseconds.
    public var maxDurationMs: UInt64 { UInt64(min(max(maxMinutes, 1), 120)) * 60_000 }

    /// `maxLockedWaitMinutes` clamped to 1…240, in milliseconds.
    public var maxLockedWaitMs: UInt64 { UInt64(min(max(maxLockedWaitMinutes, 1), 240)) * 60_000 }

    /// Applies the settings on top of the core's default policy. The core's own defaults
    /// stay for everything not exposed here (the denied Passwords and Wallet apps, failure
    /// and parse-retry caps, categories added to the core later).
    public func apply(to policy: inout Policy) {
        policy.mode = policyMode.core
        policy.firstUseApproval = firstUseApproval
        let relaxed = Set(relaxedCategories.filter { !isAlwaysAsked($0) }.map(\.core))
        policy.confirm.removeAll { relaxed.contains($0) }
        var deny = policy.denyCategories
        for category in denyCategories.map(\.core) where !deny.contains(category) {
            deny.append(category)
        }
        policy.denyCategories = deny
        policy.maxSteps = clampedMaxSteps
        policy.maxDurationMs = maxDurationMs
        policy.maxLockedWaitMs = maxLockedWaitMs
        policy.appRules = appTrust
            .filter { !$0.bundleIdPrefix.trimmingCharacters(in: .whitespaces).isEmpty }
            .map { trust in
                // The name the owner sees: the core refuses a denied app's home-screen icon,
                // app-switcher card or `open_app` by it.
                let name = trust.name.trimmingCharacters(in: .whitespacesAndNewlines)
                return AppRule(bundleIdPrefix: BackupSettings.typed(trust.bundleIdPrefix),
                               level: trust.level.core,
                               name: name.isEmpty ? nil : name)
            }
            + suggestedRules()
    }

    /// The settings a task of `origin` runs under. A question the owner has switched off is
    /// switched off for what they ask for themselves. Whose voice it was, or who holds a paired
    /// device, nobody can tell, so in such a task, and in a step of a workflow that a voice
    /// started, every question is asked again. What Jarvis must never do, the levels of the apps
    /// and the limits stay as the owner set them.
    func forTask(of origin: TaskOrigin) -> JarvisSettings {
        guard !origin.isOwnersRequest else { return self }
        var asking = self
        asking.relaxedCategories = []
        asking.firstUseApproval = true
        return asking
    }

    /// The catalog's proposals (`AppLevels.suggestion`) as rules for the core. Only a denied one
    /// carries the app's name (the core then also refuses a home-screen icon so labelled); a
    /// name on the others would make their icons known ones, which launch unasked.
    private func suggestedRules() -> [AppRule] {
        let levels = self.levels
        return KnownApps.all.compactMap { app in
            guard let level = levels.suggestion(for: app) else { return nil }
            return AppRule(bundleIdPrefix: app.bundleId, level: level.core, name: level == .denied ? app.name : nil)
        }
    }

    /// Whether the owner wants to be asked before `category`.
    public func asksBefore(_ category: RiskCategoryOption) -> Bool {
        !relaxedCategories.contains(category)
    }

    /// Whether the core asks for `category` whatever the owner said about it: a check of the
    /// owner needs a question to come with.
    public func isAlwaysAsked(_ category: RiskCategoryOption) -> Bool {
        ownerCheckBeforePaying && category.needsOwnerCheck
    }

    /// Sets whether the core asks for `category`.
    public mutating func setAsksBefore(_ category: RiskCategoryOption, _ asks: Bool) {
        relaxedCategories.removeAll { $0 == category }
        if !asks { relaxedCategories.append(category) }
    }
}

/// What reading the settings file found (see `StoredFileRead`).
public typealias SettingsRead = StoredFileRead<JarvisSettings>

/// `JarvisSettings` in one JSON file. The settings are the owner's safety rules, so a read
/// reports which case it was (`read()`): a missing file means the defaults; an unreadable
/// one (before the first unlock, an I/O error) is never overwritten; a damaged one is set
/// aside. Writes are atomic and protected like `FileMemoryStore`.
public struct SettingsStore: Sendable {
    public let fileURL: URL
    private let files: any FileLayer
    private let now: @Sendable () -> Date

    public init(fileURL: URL, now: @escaping @Sendable () -> Date = Date.init) {
        self.init(fileURL: fileURL, files: DiskFiles(), now: now)
    }

    init(fileURL: URL, files: any FileLayer, now: @escaping @Sendable () -> Date = Date.init) {
        self.fileURL = fileURL
        self.files = files
        self.now = now
    }

    /// Reads the file. A damaged file (not a JSON object the settings decode from) is
    /// renamed to `settings.json.corrupt-<ms>` and reported with its new URL.
    public func read() -> SettingsRead {
        StoredFile.read(fileURL, files: files, now: now) { try JSONDecoder().decode(JarvisSettings.self, from: $0) }
    }

    /// The settings, or the defaults when there are none to use. Nothing that runs a task
    /// may use this: it cannot tell "no file" from "could not read the file". Use `read()`
    /// (or `SettingsGate`).
    public func load() -> JarvisSettings {
        read().value(or: JarvisSettings())
    }

    /// Writes `settings` atomically. Refused (`StoredFileError`, nothing changes on disk)
    /// while the existing file cannot be read, or is damaged and could not be set aside.
    public func save(_ settings: JarvisSettings) throws {
        try StoredFile.exclusively(fileURL) {
            try StoredFile.requireWritable(read(), fileURL)
            try StoredFile.write(try Self.encoded(settings), to: fileURL, files: files)
        }
    }

    /// What the file holds for `settings`.
    static func encoded(_ settings: JarvisSettings) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return try encoder.encode(settings)
    }

    /// The damaged rules file that was set aside and whose review the owner has not
    /// confirmed, `nil` when there is none.
    var unreviewed: URL? {
        notices.newestUnseen(of: fileURL.lastPathComponent)
            .map { fileURL.deletingLastPathComponent().appendingPathComponent($0) }
    }

    /// The owner confirmed the review of every damaged rules file set aside so far.
    func markReviewed() throws {
        try notices.markSeen(of: fileURL.lastPathComponent)
    }

    private var notices: SetAsideNotices {
        SetAsideNotices(directory: fileURL.deletingLastPathComponent(), files: files)
    }
}

/// Why the owner's rules cannot be used yet.
public enum SettingsProblem: Sendable, Equatable {
    /// The file is there but could not be read (before the first unlock after a restart,
    /// or an I/O error). Tasks wait until it can be read.
    case unreadable(reason: String)
    /// The file was damaged and set aside (`setAside`, `nil` when it could not be moved):
    /// the defaults are in effect, and tasks wait until the owner has reviewed the rules.
    case damaged(reason: String, setAside: URL?)

    /// Plain words for the owner (also the text of `TaskCenter.Refusal.settingsUnavailable`).
    public var ownerMessage: String {
        switch self {
        case .unreadable:
            return "Jarvis cannot read your rules yet. Unlock the phone and try again."
        case .damaged(_, let setAside):
            let kept = setAside.map { " It was kept as \($0.lastPathComponent); nothing was deleted." }
                ?? " It could not be moved aside, so Jarvis leaves it as it is."
            return "Your rules file was damaged and has been set aside." + kept
                + " Your rules are back to the defaults until you review them: you find them in Control and in Apps. Then tap \u{201C}I have checked my rules\u{201D} in Ask."
        }
    }

    /// The technical reason (for a details line).
    public var reason: String {
        switch self {
        case .unreadable(let reason), .damaged(let reason, _): reason
        }
    }
}

/// The owner's rules as the app runs them: reads them through `SettingsStore.read()`, keeps
/// why they cannot be used (`problem`) and feeds `TaskCenter` (`settings` and
/// `settingsProblem`), so no task runs under defaults because the rules were unreadable or
/// damaged.
///
/// - Unreadable: `settings` are the defaults (shown, never saved: the store refuses), and
///   `refresh()` reads again (call it when the app becomes active and when protected data
///   becomes available). Once readable, the file's rules are used and the problem is gone.
/// - Damaged: the file was set aside; the defaults are in effect, and the problem stays
///   until `acknowledgeReview()`, also over a relaunch: a damaged rules file that was set
///   aside and never reviewed is found again in the folder (`SettingsStore.unreviewed`), so
///   closing Jarvis is no way around the review, and neither is changing one rule.
@MainActor
public final class SettingsGate {
    public let store: SettingsStore
    public private(set) var settings: JarvisSettings
    public private(set) var problem: SettingsProblem?

    public init(store: SettingsStore) {
        self.store = store
        self.settings = JarvisSettings()
        self.problem = nil
        apply(store.read())
    }

    /// What `TaskCenter` refuses with, `nil` when tasks may start.
    public var refusal: String? { problem?.ownerMessage }

    /// Reads the file again while it could not be read. Returns whether `settings` or
    /// `problem` changed. A damaged file waits for `acknowledgeReview()` instead.
    @discardableResult
    public func refresh() -> Bool {
        guard case .unreadable = problem else { return false }
        let before = (settings, problem)
        apply(store.read())
        return before.0 != settings || before.1 != problem
    }

    /// The owner reviewed the rules after a damaged file was set aside: tasks may run again
    /// under the rules as they now are. No effect in any other state.
    public func acknowledgeReview() {
        guard case .damaged = problem else { return }
        problem = nil
        // When this cannot be written the review holds for this launch, and the next one asks
        // again.
        try? store.markReviewed()
    }

    /// Saves `settings` (the owner changed them). Refused while the rules have not been read:
    /// what is on the screen then are the defaults with one change, not the owner's rules, and
    /// the file may be readable again at this very moment. The rules on disk stay as they were;
    /// `refresh()` brings them.
    public func save(_ new: JarvisSettings) throws {
        do {
            if case .unreadable(let reason) = problem {
                throw StoredFileError.unreadable(file: store.fileURL.lastPathComponent, reason: reason)
            }
            try store.save(new)
        } catch {
            unsaved = (new, Self.unsavedMessage(error))
            throw error
        }
        settings = new
        unsaved = nil
    }

    /// The owner's rules that are not on disk, and why.
    private var unsaved: (settings: JarvisSettings, why: String)?

    /// What stands beside the rules while the last change of them is not saved.
    public var unsavedMessage: String? { unsaved?.why }

    /// Tries once more to save what could not be saved: there may be room now. (Never while the
    /// rules have not been read, `save`.)
    public func saveAgain() {
        guard let unsaved else { return }
        if case .unreadable = problem { return }
        try? save(unsaved.settings)
    }

    /// Takes the rules as the file has them now (a restored backup replaced it).
    func reload() {
        apply(store.read())
    }

    /// What the owner is told when `save` threw: the file keeps the rules it had, and they
    /// apply again the next time Jarvis reads it (after the first unlock, or at launch).
    public static func unsavedMessage(_ error: any Error) -> String {
        "Your change could not be saved (\(StoredFile.describe(error))). The saved rules apply again the next time Jarvis reads them."
    }

    private func apply(_ read: SettingsRead) {
        // The rules that were read apply now, whatever was to be changed before.
        unsaved = nil
        switch read {
        case .loaded(let loaded):
            settings = loaded
            problem = unfinishedReview()
        case .missing:
            settings = JarvisSettings()
            problem = unfinishedReview()
        case .unreadable(let reason):
            settings = JarvisSettings()
            problem = .unreadable(reason: reason)
        case .damaged(let reason, let setAside):
            settings = JarvisSettings()
            problem = .damaged(reason: reason, setAside: setAside)
        }
    }

    /// The review an earlier launch asked for and did not get.
    private func unfinishedReview() -> SettingsProblem? {
        store.unreviewed.map { .damaged(reason: "it was found damaged earlier", setAside: $0) }
    }
}
