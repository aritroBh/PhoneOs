import Foundation
import JarvisCore
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Where the app keeps its files.
public struct JarvisPaths: Sendable, Equatable {
    public var directory: URL

    public init(directory: URL) {
        self.directory = directory
    }

    public var settings: URL { directory.appendingPathComponent("settings.json") }
    public var history: URL { directory.appendingPathComponent("history.json") }
    /// What Jarvis did in the last tasks (`RunLogStore`).
    public var runLog: URL { directory.appendingPathComponent("run-log.json") }
    /// The core's memory for real runs.
    public var memory: URL { directory.appendingPathComponent("memory.json") }
    /// A separate memory for demo runs, so demo flows never mix with real ones.
    public var demoMemory: URL { directory.appendingPathComponent("demo-memory.json") }
    /// The owner's skills (`SkillLibrary`).
    public var skills: URL { directory.appendingPathComponent("skills.json") }
    /// The owner's workflows (`WorkflowLibrary`).
    public var workflows: URL { directory.appendingPathComponent("workflows.json") }
    /// The model files and their list (`ModelLibrary`).
    public var models: URL { directory.appendingPathComponent("Models", isDirectory: true) }
    /// Which scheduled minutes already fired (`WorkflowScheduler`).
    public var workflowSchedule: URL { directory.appendingPathComponent("workflow-schedule.json") }
    /// What the owner typed to be done next (`WaitingRequests`).
    public var waitingRequests: URL { directory.appendingPathComponent("waiting-requests.json") }
    /// One file per run that has not ended (`TaskLedger`).
    public var running: URL { directory.appendingPathComponent("running", isDirectory: true) }
    /// The alarms and timers Jarvis set (`AlarmBook`).
    public var alarms: URL { directory.appendingPathComponent("alarms.json") }
    /// Remote control's audit log (no secrets: the core keeps them out of audit entries).
    public var remoteAudit: URL { directory.appendingPathComponent("remote-audit.json") }

    /// Brings a restored backup that was cut off to its end, and removes what saves that were
    /// killed left behind (they hold the owner's data). For the launch, before anything reads
    /// or saves.
    public func removeLeftovers() {
        try? FileSwap.finish(in: self)
        StoredFile.removeLeftovers(in: directory)
        StoredFile.removeLeftovers(in: running)
        StoredFile.removeLeftovers(in: models)
    }
}

/// Which IO a run uses.
public enum BackendSelection: Sendable, Equatable {
    /// The LoopCtrl runner and the model backend from the settings.
    case live
    /// `DemoPhone` and a `ScriptedModel`: no runner, no model server (app demo mode and
    /// the app's own UI tests).
    case demo
}

/// Builds the model backend the settings select, when it is a server. The backends on this
/// phone have to be made ready first (a file checked and loaded): that is `PhoneModels.prepare`,
/// which the coordinator calls for them.
public enum ModelBackendFactory {
    /// Whether a model that Jarvis can use reads pictures. None does yet. "Show the real screen
    /// when Jarvis asks" hangs on it: the question shows the picture the model was given with the
    /// look it is about, and takes none of its own.
    public static let modelReadsPictures = false

    public enum FactoryError: Error, Equatable, CustomStringConvertible {
        case invalidBaseURL(String)
        case invalidRunnerURL(String)
        /// The settings choose a model on this phone.
        case notAServer

        public var description: String {
            switch self {
            case .invalidBaseURL(let s):
                "The address of the model, “\(s)”, cannot be used: it has to start with http:// or https://. You can change it in Control, On-device model."
            case .invalidRunnerURL(let s):
                "The address of the runner, “\(s)”, cannot be used: it has to start with http:// or https://. You can change it in Apps."
            case .notAServer: "the chosen model runs on this phone, not on a server"
            }
        }
    }

    public static func make(settings: JarvisSettings, screenshots: ScreenshotStore, transport: (any HTTPTransport)? = nil) throws -> any ModelProvider {
        switch settings.modelBackend {
        case .openAICompatible:
            let url = try validURL(settings.modelBaseURL)
            let configuration = OpenAICompatibleModel.Configuration(
                baseURL: url,
                model: settings.modelName,
                capabilities: ModelCapabilities(
                    contextTokens: UInt32(min(max(settings.modelContextTokens, 1_024), 1_000_000)),
                    supportsVision: modelReadsPictures,
                    constrainedDecoding: .jsonSchema
                ),
                promptCaching: settings.modelPromptCaching
            )
            return OpenAICompatibleModel(configuration: configuration, screenshots: screenshots, transport: transport)
        case .onDevice, .apple:
            throw FactoryError.notAServer
        }
    }

    static func validURL(_ text: String) throws -> URL {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = URL(string: trimmed), let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https", url.host != nil else {
            throw FactoryError.invalidBaseURL(text)
        }
        return url
    }
}

/// A `ModelProvider` wrapper that reports each prompt (user part) and reply, and what the reply
/// took when the model counts that.
public final class TappedModel: ModelProvider {
    private let inner: any ModelProvider
    private let onPrompt: @Sendable (ModelRequest) -> Void
    private let onReply: @Sendable (String, ModelCost?) -> Void

    public init(_ inner: any ModelProvider, onPrompt: @escaping @Sendable (ModelRequest) -> Void,
                onReply: @escaping @Sendable (String, ModelCost?) -> Void) {
        self.inner = inner
        self.onPrompt = onPrompt
        self.onReply = onReply
    }

    public var capabilities: ModelCapabilities { inner.capabilities }

    public func generate(_ request: ModelRequest) async throws -> String {
        onPrompt(request)
        let reply: String
        var cost: ModelCost?
        if let counting = inner as? any CountingModel {
            (reply, cost) = try await counting.generateCounted(request)
        } else {
            reply = try await inner.generate(request)
        }
        // Nobody waits any more (the deadline passed, the phone locked, the task was stopped):
        // the driver drops this answer, so nobody is shown it as the model's choice either.
        if !Task.isCancelled { onReply(reply, cost) }
        return reply
    }
}

/// How a task request ended.
public enum TaskRunOutcome: Sendable, Equatable {
    /// The session ran (in any way, including failure or cancellation).
    case finished(TaskSpec, RunResult)
    /// The run could not be set up (bad settings, core rejected the config).
    case notStarted(String)
    /// The owner stopped it before it began, while the model was being checked and loaded.
    case stoppedBeforeStart
}

/// Builds a `SessionDriver` from the settings and runs one task: loads the memory (and
/// quarantines memory the core rejects), picks the runner and model for the selection,
/// streams `RunEvent`s, and keeps the run in the task history (`ledger`). Views never touch the
/// driver directly; to stop a run, cancel the task that awaits `run`.
public final class JarvisCoordinator: Sendable {
    public let paths: JarvisPaths
    public let selection: BackendSelection
    /// Jarvis's own bundle ids (never need first-use approval; matched exactly).
    public let agentBundleIds: [String]
    /// The tools every run has (the clock).
    private let tools: ToolRegistry
    /// The native tools and Shortcuts, offered as far as the owner switched them on.
    private let native: NativeToolkit?
    private let configuration: DriverConfiguration
    private let demoDelay: Duration
    private let demoLockedPolls: Int
    private let demoOwnerLooks: Int
    /// Draws the demo phone's screens as pictures (`nil`: it has none).
    private let demoPicture: DemoPhone.Picture?
    private let maxLockedWaitOverrideMs: UInt64?
    /// The file calls of the stores this makes (tests put failures in them).
    let files: any FileLayer
    /// The task history, true also when Jarvis is closed while a run goes on.
    public let ledger: TaskLedger
    /// What the owner had taken out of the memory (`forgetRoutines`, `delete`).
    let memoryChanges = MemoryChanges()
    /// Why what the last run learned was not saved.
    private let unsavedMemory = Mutex<String?>(nil)
    /// The memory as it was last parsed for the screens, with the text it was parsed from.
    private let parsedMemory = Mutex<(json: String, snapshot: MemorySnapshot)?>(nil)
    /// The Live view's real-screen frames (memory only; emptied when a run starts). Filled
    /// only while `JarvisSettings.liveViewScreenshots` is on.
    public let viewerFrames: ViewerFrameStore
    /// The approval sheet's real-screen frame (one, memory only, held only while the owner
    /// is asked; emptied when a run starts and ends). Filled only while
    /// `JarvisSettings.approvalScreenshots` is on.
    public let approvalFrames: ApprovalFrameStore
    /// Test seam: how long a run waits for the owner (default: the core's own limit).
    private let maxOwnerWaitMs: UInt64?
    /// Test seam: the runner of a demo run (default `DemoPhone(delay:lockedPolls:)`).
    private let demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)?
    /// Test seam: the model of a demo run for the task's text (default `ScriptedModel`).
    private let demoModel: (@Sendable (String) -> any ModelProvider)?
    /// Jarvis's own runner for a live run with `JarvisSettings.runnerKind == .jarvis`: the
    /// app passes a factory building `JarvisRunnerClient` over its loopback connector;
    /// `nil` from it (or no factory) means no runner key is set up, and the run does not
    /// start. Never replaced by the text runner.
    private let jarvisRunner: (@Sendable () -> (any PhoneRunner)?)?
    /// Makes the model on this phone ready for one task (`PhoneModels.prepare`); throws the
    /// owner's sentence when it cannot. Without it only a server can run a live task.
    private let phoneModel: (@Sendable (JarvisSettings) async throws -> PreparedModel)?

    /// Why a run with Jarvis's own runner did not start: no key on this phone.
    public static let jarvisRunnerMissing =
        "Jarvis's runner has not been started on this iPhone yet. \(RunnerReadiness.neverStarted.explanation)"

    /// `agentBundleIds`: Jarvis's own bundle ids, an exact list (twenty-fifth review: the core
    /// applies no prefix or suffix rule). The app passes `JarvisOwnBundles.ids(_:)` (facts of
    /// its own package); by default no app is Jarvis's own.
    public convenience init(
        paths: JarvisPaths,
        selection: BackendSelection,
        agentBundleIds: [String] = [],
        tools: ToolRegistry? = nil,
        native: NativeToolkit? = nil,
        configuration: DriverConfiguration = DriverConfiguration(),
        demoDelay: Duration = .milliseconds(350),
        demoLockedPolls: Int = 0,
        demoOwnerLooks: Int = 0,
        demoPicture: DemoPhone.Picture? = nil,
        maxLockedWaitOverrideMs: UInt64? = nil,
        viewerFrames: ViewerFrameStore = ViewerFrameStore(),
        approvalFrames: ApprovalFrameStore = ApprovalFrameStore(),
        jarvisRunner: (@Sendable () -> (any PhoneRunner)?)? = nil,
        phoneModel: (@Sendable (JarvisSettings) async throws -> PreparedModel)? = nil
    ) {
        self.init(
            paths: paths, selection: selection, agentBundleIds: agentBundleIds, tools: tools, native: native, configuration: configuration,
            demoDelay: demoDelay, demoLockedPolls: demoLockedPolls, demoOwnerLooks: demoOwnerLooks, demoPicture: demoPicture,
            maxLockedWaitOverrideMs: maxLockedWaitOverrideMs,
            viewerFrames: viewerFrames, approvalFrames: approvalFrames, demoRunner: nil, jarvisRunner: jarvisRunner,
            phoneModel: phoneModel
        )
    }

    /// The designated initialiser; `demoRunner` and `demoModel` replace the demo phone and its
    /// model (tests).
    init(
        paths: JarvisPaths,
        selection: BackendSelection,
        agentBundleIds: [String],
        tools: ToolRegistry?,
        native: NativeToolkit? = nil,
        configuration: DriverConfiguration,
        demoDelay: Duration,
        demoLockedPolls: Int,
        demoOwnerLooks: Int = 0,
        demoPicture: DemoPhone.Picture? = nil,
        maxLockedWaitOverrideMs: UInt64?,
        maxOwnerWaitMs: UInt64? = nil,
        viewerFrames: ViewerFrameStore,
        approvalFrames: ApprovalFrameStore,
        demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)?,
        demoModel: (@Sendable (String) -> any ModelProvider)? = nil,
        jarvisRunner: (@Sendable () -> (any PhoneRunner)?)? = nil,
        phoneModel: (@Sendable (JarvisSettings) async throws -> PreparedModel)? = nil,
        files: any FileLayer = DiskFiles()
    ) {
        self.files = files
        self.ledger = TaskLedger(paths: paths, files: files)
        self.paths = paths
        self.phoneModel = phoneModel
        self.approvalFrames = approvalFrames
        self.demoRunner = demoRunner
        self.demoModel = demoModel
        self.jarvisRunner = jarvisRunner
        self.viewerFrames = viewerFrames
        self.selection = selection
        self.agentBundleIds = agentBundleIds
        self.configuration = configuration
        self.demoDelay = demoDelay
        self.demoLockedPolls = demoLockedPolls
        self.demoOwnerLooks = demoOwnerLooks
        self.demoPicture = demoPicture
        self.maxLockedWaitOverrideMs = maxLockedWaitOverrideMs
        self.maxOwnerWaitMs = maxOwnerWaitMs
        self.native = native
        if let tools {
            self.tools = tools
        } else {
            let registry = ToolRegistry()
            SampleTools.registerClockNow(in: registry)
            self.tools = registry
        }
    }

    /// How long a question waits for the owner (`DriverConfiguration.humanTimeout`).
    var humanTimeout: Duration? { configuration.humanTimeout }

    public var memoryURL: URL { selection == .demo ? paths.demoMemory : paths.memory }

    /// The apps the agent knows by name for this selection.
    public var knownApps: [AppInfo] { selection == .demo ? DemoPhone.knownApps : KnownApps.common }

    /// The tools runs offer the core under these connections (the Apps screen derives "app
    /// actions" and "direct" from them).
    public func toolSpecs(_ connections: ConnectionSettings = ConnectionSettings()) async -> [ToolSpec] {
        await toolHost(connections, runner: nil).toolSpecs()
    }

    private func toolHost(_ connections: ConnectionSettings, runner: (any PhoneRunner)?) -> any ToolHost {
        native?.host(base: tools, settings: connections, runner: runner) ?? tools
    }

    /// The memory JSON as saved (for promoting a learned flow to a skill).
    public func memoryJSON() async -> String {
        (try? await FileMemoryStore(fileURL: memoryURL, files: files).load()) ?? ""
    }

    /// The memory as the Activity tab reads it.
    public func memorySnapshot() async -> MemorySnapshot { await memory().snapshot }

    /// The memory as saved with what the screens read in it. The file is read every time (a run
    /// may have saved a new one) and parsed only when its text is another one than last time.
    public func memory() async -> (json: String, snapshot: MemorySnapshot) {
        let json = await memoryJSON()
        if let parsed = parsedMemory.withLock({ $0 }), parsed.json == json { return parsed }
        let parsed = (json: json, snapshot: MemorySnapshot(json: json))
        parsedMemory.withLock { $0 = parsed }
        return parsed
    }

    /// Keeps what Jarvis did in the run of `task` for its page in Activity, without anything private
    /// (`RunLog.safeToKeep`). When that cannot be written the page has no steps; the entry and its
    /// answer are the ledger's.
    public func keepLog(_ lines: [RunLog.Line], of task: TaskSpec) {
        // Not of a task the owner has deleted already.
        let history = Set(ledger.records().map(\.id))
        guard history.contains(task.id) else { return }
        try? RunLogStore(paths: paths, files: files).save(RunLog.safeToKeep(lines, of: task.text), for: task.id, history: history)
    }

    /// What Jarvis did in the run of `task`; `nil` when it is not kept (any more).
    public func log(of task: String) -> [RunLog.Line]? { RunLogStore(paths: paths, files: files).lines(for: task) }

    /// What is wrong with saving now, in the owner's words: finished tasks that are not in the
    /// history file, what the last task learned, and a restored backup that is not in place
    /// yet. Empty when everything is saved.
    public var storageProblems: [String] {
        let restore = FileSwap.isUnfinished(in: paths, files: files) ? BackupText.unfinished : nil
        return [ledger.problem, unsavedMemory.withLock { $0 }, restore].compactMap { $0 }
    }

    /// Jarvis's own app, as a place to begin a run: the first of its ids (the others are its
    /// runner's and its tests' apps). Not when the owner keeps Jarvis away from it by a rule of
    /// theirs: the run would end there before it began.
    private func ownPage(_ settings: JarvisSettings) -> String? {
        guard let own = agentBundleIds.first, settings.trust(for: own) != .denied else { return nil }
        return own
    }

    /// Opens Jarvis's own app, as it is, behind a run that has ended. Only from the app the run
    /// ended in (`app`; `nil`: not known): in any other the owner has gone on by themselves. Not
    /// on a locked phone. Returns whether Jarvis was opened; `false` when it was in front already.
    ///
    /// `willOpen`: called right before.
    func comeForward(from app: String?, settings: JarvisSettings, willOpen: @MainActor () -> Void) async -> Bool {
        let runner: (any PhoneRunner)? = switch selection {
        case .demo: demoRunner?(demoDelay, demoLockedPolls)
        case .live: settings.runnerKind == .jarvis ? jarvisRunner?() : nil
        }
        guard let runner, runner.opensAppsAsTheyAre, let own = ownPage(settings), (try? await runner.lockState()) == .unlocked,
              let front = try? await runner.frontBundleId(), front != own, app == nil || front == app, !Task.isCancelled
        else { return false }
        await willOpen()
        return (try? await runner.perform(.launchApp(bundleId: own)))?.ok == true
    }

    private func noteMemory(_ status: MemorySaveStatus) {
        unsavedMemory.withLock { problem in
            switch status {
            case .saved:
                problem = nil
            case .saveFailed(let why), .unavailable(let why):
                problem = "What Jarvis learned in the last task could not be saved (\(why)). It may ask again before it acts in an app you allowed."
            }
        }
    }

    /// Why a run did not start when its memory file could not be read (owner-facing).
    public static let memoryUnreadable =
        "Jarvis cannot read what it has learned yet, so it did not start. Unlock the phone and try again; nothing was changed."

    /// The demo script for a task text: the first task (`TryIt`), the Delete-account task, a
    /// task that asks the owner a question first ("Ask me …"), one for the native tools, or the
    /// Wi-Fi task.
    public static func demoScript(for text: String) -> [ScriptStep] {
        if text == TryIt.task { return DemoPhone.versionScript }
        let words = text.lowercased()
        if words.hasPrefix("ask me") { return DemoPhone.askOwnerScript }
        if let steps = NativeToolsDemo.script(for: text) { return steps }
        return words.contains("delete") ? DemoPhone.deleteAccountScript : DemoPhone.wifiOffScript
    }

    /// Runs `text` to the end, under `skill` when given (from `WorkflowLibrary.resolve`,
    /// `SkillLibrary.context(…)`; the core puts its guidance in the prompt and, when
    /// confined, refuses actions outside its apps). `origin` only tags the history record.
    /// `wantsAnswer`: something reads the summary (a workflow's next step), so the end is read
    /// from the screen even when a learned routine does the task.
    /// `beforeLeaving` is waited for before the first thing that can bring another app to the
    /// front. `entrance`: how the run takes the phone (Jarvis's own id is filled in here).
    /// `onEvent` is called from the driver's context.
    ///
    /// Apps call this through `TaskCenter.start`, the one entry every request takes (Ask,
    /// Siri, Run now, a workflow step, a paired device), so all of them get the same policy,
    /// the same confirmation gate and the same lock handling.
    public func run(
        task text: String,
        settings: JarvisSettings,
        skill: SkillContext? = nil,
        origin: TaskOrigin = .owner,
        wantsAnswer: Bool = false,
        human: any HumanGate,
        attention: any OwnerAttention = NoOwnerAttention(),
        beforeLeaving: (@Sendable () async -> Void)? = nil,
        entrance: Entrance = Entrance(),
        onEvent: @escaping @Sendable (RunEvent) -> Void
    ) async -> TaskRunOutcome {
        // Fifteenth review (R2): a task a paired device asked for is not the owner's words for
        // the typing gate (text Jarvis types for it asks on the phone). Voice: nor is one the
        // microphone started without a touch. The step of a workflow is, whoever started it; the
        // core is told when a voice did, because then nothing the owner allowed in advance counts.
        // When it was asked for, so that the core can tell what "No, the other Anna" means: its own
        // clock starts at zero in every run. A workflow's step was not asked for just now.
        let askedMs = origin.workflow == nil ? UInt64(max(0, Date().timeIntervalSince1970 * 1_000)) : 0
        let task = TaskSpec(id: UUID().uuidString, text: text, remote: origin.isRemote, voice: origin.isVoice, wantsAnswer: wantsAnswer,
                            fromFile: origin.isFromFile, askedMs: askedMs, startedByVoice: origin.workflow?.startedByVoice ?? false)
        let screenshots = ScreenshotStore()
        let runner: any PhoneRunner
        let baseModel: any ModelProvider
        let knownApps: [AppInfo]
        // Gives a model on this phone back when the task has ended, however it ends.
        var finishModel: @Sendable () -> Void = {}
        defer { finishModel() }
        var replyLimit: Duration?
        switch selection {
        case .demo:
            runner = demoRunner?(demoDelay, demoLockedPolls)
                ?? DemoPhone(delay: demoDelay, lockedPolls: demoLockedPolls, ownerLooks: demoOwnerLooks, picture: demoPicture,
                             page: text == TryIt.task ? .general : .home)
            baseModel = demoModel?(text) ?? ScriptedModel(steps: Self.demoScript(for: text))
            knownApps = self.knownApps
        case .live:
            do {
                switch settings.modelBackend {
                case .openAICompatible:
                    baseModel = try ModelBackendFactory.make(settings: settings, screenshots: screenshots)
                case .onDevice, .apple:
                    // Before anything else happens: the file is checked and loaded now, so a
                    // model that cannot run the task is told once and nothing was touched.
                    guard let phoneModel else { throw PhoneModels.notSetUp }
                    let prepared = try await phoneModel(settings)
                    baseModel = prepared.provider
                    finishModel = prepared.finish
                    replyLimit = prepared.replyLimit
                }
                // Best effort, never awaited: the server evaluates the fixed prompt prefix meanwhile.
                if let system = try? systemPrompt(vision: baseModel.capabilities.supportsVision) {
                    startPromptWarmUp(for: baseModel, system: system)
                }
                switch settings.runnerKind {
                case .textRunner:
                    guard let runnerURL = try? ModelBackendFactory.validURL(settings.runnerBaseURL) else {
                        throw ModelBackendFactory.FactoryError.invalidRunnerURL(settings.runnerBaseURL)
                    }
                    // LoopCtrl can say whether the screen is locked (`device_info`): check it after
                    // every command, so a tap that landed on the lock screen is not trusted.
                    runner = LockCheckingRunner(LoopCtrlRunner(configuration: LoopCtrlRunner.Configuration(baseURL: runnerURL)))
                case .jarvis:
                    // Jarvis's runner checks the lock before and after every command itself.
                    guard let own = jarvisRunner?() else { return .notStarted(Self.jarvisRunnerMissing) }
                    runner = own
                }
            } catch is CancellationError {
                return .stoppedBeforeStart
            } catch {
                return .notStarted(String(describing: error))
            }
            knownApps = self.knownApps
        }
        // One line for everything the run reports, in the order it happens: a prompt comes from
        // the model call, an update from the driver, and what is slow here (the history, written
        // at every step) must not let the one overtake the other.
        let (events, line) = AsyncStream.makeStream(of: RunEvent.self)
        let model = TappedModel(
            baseModel,
            onPrompt: { line.yield(.prompt($0.userParts)) },
            onReply: { reply, cost in
                line.yield(.reply(reply))
                if let cost { line.yield(.cost(cost)) }
            }
        )

        // The groups and Shortcuts as they are on now; this run's runner opens a Shortcut
        // while Jarvis is behind another app.
        let tools = toolHost(settings.connections, runner: runner)
        let rules = settings.forTask(of: origin)
        let config: SessionConfig
        do {
            config = try SessionConfigBuilder.make(
                capabilities: model.capabilities,
                tools: await tools.toolSpecs().map { $0.offered(toTaskOf: origin) },
                knownApps: knownApps,
                // [app catalog] apps `open_app` can name; never listed in a prompt.
                catalog: selection == .demo ? [] : KnownApps.catalogApps,
                agentBundleIds: agentBundleIds,
                frontAppByChance: !entrance.meansFrontApp,
                skill: skill,
                adjustPolicy: { [maxLockedWaitOverrideMs, maxOwnerWaitMs] policy in
                    rules.apply(to: &policy)
                    // The app's UI tests: a lock that never clears must end the run in seconds.
                    if let maxLockedWaitOverrideMs { policy.maxLockedWaitMs = maxLockedWaitOverrideMs }
                    if let maxOwnerWaitMs { policy.maxOwnerWaitMs = maxOwnerWaitMs }
                }
            )
        } catch {
            return .notStarted("Jarvis could not start with these settings: \(error)")
        }

        // The memory holds the learned flows and the apps the owner approved. A run saves it
        // when it ends, so a run that could not read it must not start: it would replace the
        // file with a fresh memory (and forget every first-use approval).
        let memory = FileMemoryStore(fileURL: memoryURL, files: files)
        let memoryOfRun = MemoryOfRun(store: memory, changes: memoryChanges, before: memoryChanges.count)
        let memoryJSON: String
        switch await memory.read() {
        case .loaded(let json):
            memoryJSON = json
        case .missing:
            memoryJSON = ""
        case .unreadable:
            return .notStarted(Self.memoryUnreadable)
        case .damaged(_, let setAside):
            // Set aside (never deleted): the run starts with a fresh memory.
            guard setAside != nil else { return .notStarted(Self.memoryUnreadable) }
            memoryJSON = ""
        }
        // The Live view shows this run only: the last run's frames go now, and none are
        // accepted unless the owner turned the option on.
        viewerFrames.removeAll()
        viewerFrames.isEnabled = settings.liveViewScreenshots
        // The approval sheet's frame: none carried over; none at all with the option off.
        approvalFrames.removeAll()
        approvalFrames.isEnabled = settings.approvalScreenshots
        var entrance = entrance
        entrance.ownBundleId = runner.opensAppsAsTheyAre ? ownPage(settings) : nil
        let deps = DriverDependencies(
            runner: runner, model: model, tools: tools, human: human, memory: memoryOfRun, screenshots: screenshots,
            attention: attention, viewerFrames: viewerFrames, approvalFrames: approvalFrames,
            onUpdate: { line.yield(.update($0)) }, beforeLeaving: beforeLeaving, entrance: entrance
        )
        var configuration = self.configuration
        configuration.viewerScreenshots = settings.liveViewScreenshots
        configuration.approvalScreenshots = settings.approvalScreenshots
        if let replyLimit { configuration.inferTimeout = max(configuration.inferTimeout, replyLimit) }
        let driver: SessionDriver
        switch await Self.startDriver(memoryJSON: memoryJSON, memory: memory, make: {
            try SessionDriver(config: config, task: task, memoryJSON: $0, dependencies: deps, configuration: configuration)
        }) {
        case .success(let started): driver = started
        case .failure(let refusal): return .notStarted(refusal.text)
        }

        // From here on the run acts. What the history says if Jarvis is closed before the end.
        let entry = TaskRecord.unfinished(task, skill: skill, origin: origin, at: Date())
        ledger.open(entry)
        let started = ContinuousClock.now
        let toolApps = Dictionary(config.tools.compactMap { tool in tool.app.map { (tool.name, $0) } }, uniquingKeysWith: { first, _ in first })
        let forward = Task { [ledger] in
            var entry = entry
            // The apps it read or changed through a tool, without being in them.
            var throughTools: [String] = []
            for await event in events {
                if case .update(.effect(.callTool(let call), _)) = event, let app = toolApps[call.name] { throughTools.append(app) }
                if case .update(.progress(let p)) = event {
                    if let app = p.app, !entry.apps.contains(app) { entry.apps.append(app) }
                    // Once per step (at most `maxSteps` times), before anyone hears of it.
                    if Int(p.step) != entry.steps {
                        entry.steps = Int(p.step)
                        entry.modelCalls = Int(p.modelCalls)
                        entry.durationMs = Int(clamping: (ContinuousClock.now - started).wholeMilliseconds)
                        entry.finishedAt = Date()
                        ledger.update(entry)
                    }
                }
                onEvent(event)
            }
            return (entry.apps, throughTools)
        }
        var result = await withTaskCancellationHandler {
            await driver.run()
        } onCancel: {
            Task { await driver.cancel() }
        }
        line.finish()
        let (apps, throughTools) = await forward.value
        result.apps = apps + throughTools.filter { !apps.contains($0) }
        // Nobody watches this run's Live view (started remotely or by a schedule, or the app
        // is in the background): its real-screen frames go now; the wireframe stays.
        viewerFrames.runEnded()
        // No question is open once the run has ended.
        approvalFrames.removeAll()
        ledger.close(TaskRecord(task: task, result: result, apps: apps, skill: skill, origin: origin))
        noteMemory(result.memory)
        return .finished(task, result)
    }
}

extension JarvisCoordinator {
    /// An empty Live view for a run started here under `settings` (`framesEnabled`: the driver
    /// keeps real-screen frames for it). Like the model, it shows nothing of Jarvis's own
    /// screen, and nothing of an app the owner denies.
    public func makeLiveView(settings: JarvisSettings, framesEnabled: Bool = false) -> LiveViewModel {
        var rules = try? defaultSessionConfig().policy
        if var policy = rules {
            settings.apply(to: &policy)
            rules = policy
        }
        return LiveViewModel(framesEnabled: framesEnabled, ownApps: agentBundleIds, rules: rules)
    }
}

/// Why `JarvisCoordinator.startDriver` did not start a driver (owner-facing text).
struct DriverStartRefusal: Error, Equatable {
    let text: String
}

extension JarvisCoordinator {
    /// Creates the driver with `make(memoryJSON)`. Only the core's "memory rejected" error
    /// (`JarvisError.InvalidMemory`, for saved memory that is not empty) sets the memory
    /// file aside and retries with fresh memory; if it cannot be set aside the run does not
    /// start (its save would overwrite the file). Any other error ends the run as not
    /// started and leaves the memory file as it is.
    static func startDriver<D>(
        memoryJSON: String,
        memory: FileMemoryStore,
        make: (String) throws -> D
    ) async -> Result<D, DriverStartRefusal> {
        do {
            return .success(try make(memoryJSON))
        } catch {
            guard CoreErrorMessage(error).isInvalidMemory, !memoryJSON.isEmpty else {
                return .failure(DriverStartRefusal(text: "Jarvis could not start the task: \(CoreErrorMessage(error).message)"))
            }
        }
        // The core rejected the saved memory: set it aside and start fresh.
        do {
            _ = try await memory.quarantine()
        } catch {
            return .failure(DriverStartRefusal(text: memoryUnreadable))
        }
        do {
            return .success(try make(""))
        } catch {
            return .failure(DriverStartRefusal(text: "Jarvis could not start the task: \(CoreErrorMessage(error).message)"))
        }
    }
}

/// Whether a runner or model endpoint answers.
public enum ConnectionStatus: Sendable, Equatable {
    case unknown
    case reachable(String)
    case unreachable(String)

    public var isReachable: Bool {
        if case .reachable = self { return true }
        return false
    }
}

/// Probes endpoints with one GET each: an HTTP answer means the server is up.
public struct ConnectionProbe: Sendable {
    private let transport: any HTTPTransport

    public init(transport: (any HTTPTransport)? = nil, timeout: TimeInterval = 3) {
        self.transport = transport ?? URLSessionTransport(timeout: timeout)
    }

    /// LoopCtrl answers `/whoami` without pairing [readme]; any HTTP status counts, and the
    /// words do not name it: to the owner "answered HTTP 404" would read as a failure.
    public func runner(_ baseURL: String) async -> ConnectionStatus {
        await probe(baseURL, what: "runner") { $0.appendingPathComponent("whoami") }
    }

    /// OpenAI-compatible servers list models at `/v1/models`, beside the endpoint the model
    /// calls use. 404 there means that a server answers but not one that a task can use, and
    /// 401 and 403 that it wants a key, which the settings have no place for: every task would
    /// fail, so they count as not reachable. Any other status counts.
    public func model(_ baseURL: String) async -> ConnectionStatus {
        await probe(baseURL, what: "model", refused: [401, 403, 404]) { ModelEndpoint.url($0, "/v1/models") }
    }

    private func probe(
        _ base: String, what: String, refused: Set<Int> = [], endpoint: (URL) -> URL
    ) async -> ConnectionStatus {
        guard let server = try? ModelBackendFactory.validURL(base) else {
            return .unreachable("“\(base)” is not an address: it has to start with http:// or https://.")
        }
        let url = endpoint(server)
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        do {
            let (_, response) = try await transport.send(request)
            guard !refused.contains(response.statusCode) else {
                return .unreachable(response.statusCode == 404
                    ? "Something answers at \(base), but there is no \(what) at \(url.absoluteString)."
                    : "The server at \(base) wants a key, and Jarvis has none to give.")
            }
            return .reachable("The \(what) answers.")
        } catch {
            return .unreachable("The \(what) does not answer at \(base) (\(error)).")
        }
    }
}
