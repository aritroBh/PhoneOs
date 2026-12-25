import Foundation
import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// Launch arguments the app understands (UI tests pass them).
struct LaunchOptions {
    /// `-jarvis-playground`: show the Playground fixtures (QA target screens) and run tasks
    /// on the in-app demo backend (DemoPhone + scripted model), with its own data folder.
    /// Remote control then uses the in-memory transport and secret store (no network, no
    /// Keychain).
    var playground: Bool
    /// `-jarvis-reset`: start from empty settings, memory, history, skills and workflows.
    var reset: Bool
    /// `-jarvis-demo-locked` (with `-jarvis-playground`): the demo phone starts locked and
    /// unlocks itself after a few polls, to show "Unlock to continue".
    var demoLocked: Bool
    /// `-jarvis-seed-damaged-skills`: write a skills file with an entry the core cannot load.
    var seedDamagedSkills: Bool
    /// `-jarvis-seed-ambiguous-skills`: two skills sharing the phrase "network off".
    var seedAmbiguousSkills: Bool
    /// `-jarvis-seed-scheduled-workflow`: save `WorkflowSeeds.scheduled` (the list shows
    /// "Next run").
    var seedScheduledWorkflow: Bool
    /// A moment at which something else may start a workflow while the owner is busy with Jarvis.
    enum WorkflowMoment: String {
        /// A task has ended, its result is open.
        case taskEnded = "task-ended"
        /// The black screen of Away mode is up.
        case away
        /// The owner has filled in a field of a form.
        case fieldFilled = "field-filled"
        /// A question like "Delete this workflow?" is open.
        case questionOpen = "question-open"
    }
    /// `-jarvis-workflow-when <moment>` (with `-jarvis-playground` and a seeded workflow): the
    /// workflow starts by itself a second after the first such moment, as a schedule, an
    /// automation or a paired device would start it.
    var workflowWhen: WorkflowMoment?
    /// `-jarvis-seed-remote-device` (with `-jarvis-playground`): turn remote control on and
    /// pair an in-process device ("Test Mac") over the in-memory transport.
    var seedRemoteDevice: Bool
    /// `-jarvis-voice-scripted` (with `-jarvis-playground`): voice uses `ScriptedVoice`'s
    /// ports instead of the microphone, with the wake word on: it hears "Hey Jarvis, open
    /// Settings" once, then "yes" every time the recogniser starts.
    var voiceScripted: Bool
    /// `-jarvis-voice-scripted-long` (with `-jarvis-playground`): voice uses `ScriptedVoice`'s
    /// ports with the wake word off; push to talk hears `ScriptedVoice.uiTestLongTranscript`.
    var voiceScriptedLong: Bool
    /// `-jarvis-voice-scripted-phrase` (with `-jarvis-playground`): the same, but push to talk
    /// hears the phrase of `WorkflowSeeds.spoken`, which is saved at the start.
    var voiceScriptedPhrase: Bool
    /// What push to talk hears instead of the microphone, with the wake word off.
    var scriptedTalk: String? {
        guard playground else { return nil }
        if voiceScriptedLong { return ScriptedVoice.uiTestLongTranscript }
        return voiceScriptedPhrase ? ScriptedVoice.uiTestPhrase : nil
    }
    /// `-jarvis-model-needed` (with `-jarvis-playground`): a task is refused while no model is
    /// installed, as in the app proper. Without it the playground's tasks, which run on the
    /// scripted demo model, need none.
    var modelNeeded: Bool
    /// `-jarvis-model-mobile-data` (with `-jarvis-playground`): the model screen finds the
    /// phone on mobile data.
    var modelOnMobileData: Bool
    /// `-jarvis-model-little-memory` (with `-jarvis-playground`): iOS gives Jarvis less memory
    /// than the models need.
    var modelLittleMemory: Bool
    /// `-jarvis-phone-test-quick`: the phone test goes through its steps with short times and asks
    /// for no permission.
    var phoneTestQuick: Bool
    /// `-jarvis-seed-connections` (with `-jarvis-playground`): `NativeToolsDemo.connections`, as
    /// after some weeks of use.
    var seedConnections: Bool
    /// `-jarvis-real-connections` (with `-jarvis-playground`): the native tools reach the
    /// simulator's own calendar, contacts and the rest instead of a phone in memory.
    var realConnections: Bool
    /// The screen gallery's states (playground mode only).
    var gallery: GalleryStates
    /// The first run comes up as on a new phone, and Jarvis's own skills are there. Always in a
    /// normal start; a start with `-jarvis-playground` or `-jarvis-reset` goes past both (those
    /// are for the tests of the other screens) unless `-jarvis-first-run` is given too.
    var firstRun: Bool
    /// `-jarvis-setup <name>` (with `-jarvis-playground`): what the setup finds
    /// (`SetupFixture`). Without it nothing is missing.
    var setupFixture: String

    /// The Playground tab is there (it takes the Workflows tab's place).
    var showsPlayground: Bool { playground && !gallery.regularTabs }

    static let current = LaunchOptions(arguments: ProcessInfo.processInfo.arguments)

    init(arguments: [String]) {
        playground = arguments.contains("-jarvis-playground")
        reset = arguments.contains("-jarvis-reset")
        demoLocked = arguments.contains("-jarvis-demo-locked")
        seedDamagedSkills = arguments.contains("-jarvis-seed-damaged-skills")
        seedAmbiguousSkills = arguments.contains("-jarvis-seed-ambiguous-skills")
        seedScheduledWorkflow = arguments.contains("-jarvis-seed-scheduled-workflow")
        if playground, let option = arguments.firstIndex(of: "-jarvis-workflow-when"), arguments.indices.contains(option + 1) {
            workflowWhen = WorkflowMoment(rawValue: arguments[option + 1])
        }
        seedRemoteDevice = arguments.contains("-jarvis-seed-remote-device")
        voiceScripted = arguments.contains("-jarvis-voice-scripted")
        voiceScriptedLong = arguments.contains("-jarvis-voice-scripted-long")
        voiceScriptedPhrase = arguments.contains("-jarvis-voice-scripted-phrase")
        modelNeeded = arguments.contains("-jarvis-model-needed")
        modelOnMobileData = arguments.contains("-jarvis-model-mobile-data")
        modelLittleMemory = arguments.contains("-jarvis-model-little-memory")
        phoneTestQuick = arguments.contains("-jarvis-phone-test-quick")
        seedConnections = arguments.contains("-jarvis-seed-connections")
        realConnections = arguments.contains("-jarvis-real-connections")
        gallery = GalleryStates(arguments: arguments)
        firstRun = arguments.contains("-jarvis-first-run") || !(playground || reset)
        setupFixture = arguments.firstIndex(of: "-jarvis-setup")
            .flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil } ?? SetupFixture.ready
    }
}

/// What Ask needs from the owner before something can run.
enum SkillChoice: Identifiable {
    /// The core could not pick: offer `workflows`, `candidates` and "Just do what I said".
    case choose(task: String, candidates: [SkillCandidate], workflows: [Workflow])
    /// Values for `params`. With a `candidate` it came from the owner's words (`task`);
    /// without, it is "Run now" from the skill's page.
    case arguments(task: String?, candidate: SkillCandidate?, skill: Skill, params: [SkillParam])

    var id: String {
        switch self {
        case .choose(let task, let candidates, let workflows):
            "choose:\(task):\(candidates.map(\.id).joined(separator: ",")):\(workflows.map(\.id).joined(separator: ","))"
        case .arguments(let task, _, let skill, _): "arguments:\(skill.id):\(task ?? "")"
        }
    }
}

/// The app's state, on the main actor. A thin layer over JarvisKit: settings, the one task
/// entry (`TaskCenter`), the live run, the pending owner prompt, history, skills,
/// workflows, remote control, Away mode and connection status.
///
/// `@Observable`: a view is drawn again when a property it read was set, and only then
/// (`ObservableObject` stays for `@EnvironmentObject`, and never publishes). So:
/// - no `@Published` here (`AppModelSourceTests` looks), and `@ObservationIgnored` on what no
///   view reads;
/// - a property is set only when its value is another one (`update`): a set draws, whatever the
///   value;
/// - what a view gets from a function here must come from properties of this class, or the view
///   does not hear that it changed.
@MainActor
@Observable
final class AppModel: ObservableObject {
    /// One model for the scene and the App Intents.
    static let shared = AppModel(launch: .current)

    /// The owner's rules and switches, as they count. What a screen sets goes through
    /// `SettingsChanges`: whatever lets Jarvis do more waits for iOS's check of the owner.
    var settings: JarvisSettings {
        get {
            // After a no, every view that shows a setting draws again: the touched switch goes back.
            _ = settingsRefused
            return rules
        }
        set { settingsChanges.change(to: newValue) }
    }
    @ObservationIgnored private lazy var settingsChanges = SettingsChanges(
        owner: ownerCheck, current: { [unowned self] in rules }, take: { [unowned self] in rules = $0 },
        refused: { [unowned self] in changeWasRefused($0) }
    )
    /// Why the last change of the settings came to nothing, for some seconds (`RefusedChange`).
    private(set) var settingsRefused: String?
    @ObservationIgnored private var refusalGoes: Task<Void, Never>?

    private func changeWasRefused(_ why: String?) {
        update(\.settingsRefused, to: why)
        refusalGoes?.cancel()
        guard let why else { return }
        announce(why)
        guard !launch.gallery.isPictured else { return }
        refusalGoes = Task { [weak self] in
            try? await Task.sleep(for: .seconds(6))
            if !Task.isCancelled { self?.update(\.settingsRefused, to: nil) }
        }
    }
    let ownerCheck: OwnerCheck
    @ObservationIgnored private lazy var checkedYes = CheckedYes(
        broker: broker, owner: ownerCheck, settings: { [unowned self] in rules }, refused: { [unowned self] in update(\.yesRefused, to: $0) }
    )
    /// The question whose yes did not count, because iOS did not confirm the owner.
    private(set) var yesRefused: HumanPrompt.ID?
    private var rules: JarvisSettings {
        didSet {
            guard settings != oldValue else { return }
            // Refused while the rules file cannot be read: it is never overwritten. The owner
            // is told, because the file's value comes back the next time it is read.
            do {
                try settingsGate.save(settings)
            } catch {
                standingProblem = StandingProblem(SettingsGate.unsavedMessage(error), .unsaved)
                // Rules that were never read are not the owner's: theirs, if they can be read now.
                if case .unreadable? = settingsGate.problem { Task { [weak self] in self?.reloadSettings() } }
            }
            update(\.rulesUnsaved, to: settingsGate.unsavedMessage)
            followProblem()
            refreshAppDirectory()
            if settings.liveActivity != oldValue.liveActivity || settings.liveActivityAppName != oldValue.liveActivityAppName {
                background.settingsChanged()
            }
            if settings.voice != oldValue.voice { voiceSettingsChanged() }
            modelSettingsChanged(from: oldValue)
            if settings.connections != oldValue.connections {
                native.ownerChanged(settings.connections)
                Task { await readToolSpecs() }
            }
            // The tiles speak of who was asked; nobody has asked the new runner or server yet.
            if settings.runnerKind != oldValue.runnerKind || settings.runnerBaseURL != oldValue.runnerBaseURL { runnerStatus = .unknown }
            if settings.modelBaseURL != oldValue.modelBaseURL, !modelIsOnThisPhone { modelStatus = .unknown }
            if settings.runnerKind != oldValue.runnerKind { watchRunner(appIsActive) }
        }
    }
    /// Why the last change of the rules is not saved. Stands beside them until it is.
    private(set) var rulesUnsaved: String?
    /// Why the owner's rules cannot be used yet (tasks are refused with these words).
    private(set) var settingsProblem: String?
    /// The rules file was damaged and set aside: tasks wait for "I have reviewed my rules".
    private(set) var settingsNeedReview = false
    /// The run view's state (the current or last run), set at most once for an event of the run.
    private let run = RunScreen()
    var live: LiveRun { run.live }
    /// The Live view: what Jarvis did, step by step, with a cursor. The core's viewer behind it
    /// holds the logic.
    var viewer: LiveViewModel { run.viewer }
    var viewerTimeline: CoreViewerTimeline { run.timeline }
    /// What Jarvis asks, and whether the owner has put it aside.
    private(set) var question = OpenQuestion()
    /// The question that is open, put aside or not.
    var prompt: HumanPrompt? { question.prompt }
    /// Half an answer in words, for when its sheet comes back. No view is drawn anew for it.
    @ObservationIgnored var answerDraft = AnswerDraft()
    private(set) var history: [TaskRecord] = []
    /// `history` as Activity lists it, and the tasks Ask offers from it.
    private(set) var activity = ActivityList()
    private(set) var suggestions: [AskSuggestion] = []
    /// Damaged files that were set aside and the owner has not seen the notice of.
    private(set) var setAsideNotices: [SetAsideNotices.Notice] = []
    /// What cannot be saved now, in the owner's words.
    private(set) var storageProblems: [String] = []
    private(set) var memory: MemorySnapshot = .empty
    private(set) var runnerStatus: ConnectionStatus = .unknown
    /// Where Jarvis's own runner stands (`.unknown` while the text runner is chosen).
    private(set) var runnerReadiness: RunnerReadiness = .unknown
    /// Set here and in `AppModel+OnDeviceModel.swift`.
    var modelStatus: ConnectionStatus = .unknown
    /// Why the last request did not start, or a change was not saved, for as long as it is so
    /// (`followProblem`).
    private(set) var standingProblem: StandingProblem?
    var setupError: String? { standingProblem?.text }
    private(set) var lastTask: String?
    /// The skill context of the last run ("Run again" reuses it).
    private(set) var lastSkill: SkillContext?
    /// What covers the tabs: a run view (a task or a workflow is going, or its result is shown),
    /// or the Away screen. Set here and in `AppModel+Background.swift`.
    var covers = RunCovers()
    /// Whether a task's run view is in front.
    var showingRun: Bool { covers.shown == .task }
    /// Something runs (a task or a workflow): the composer and suggestions are disabled.
    private(set) var isRunning = false
    /// A start was taken and Jarvis looks whether everything it needs is there. The run view comes
    /// up after that: after a moment, or after some seconds when the runner says nothing.
    var isStarting: Bool { isRunning && covers.shown == nil }

    // Skills
    private(set) var skillList: [Skill] = []
    private(set) var skillIssues: [String] = []
    /// The chooser or the values sheet on Ask.
    var skillChoice: SkillChoice?
    /// Finished tasks whose learned flow can become a skill: task text → flow id.
    private(set) var promotableFlows: [String: String] = [:]
    /// What Activity calls the learned tasks: flow id → the owner's words.
    private(set) var learnedNames: [String: String] = [:]

    // Workflows
    private(set) var workflowList: [Workflow] = []
    private(set) var workflowIssues: [String] = []
    /// The workflows whose last scheduled times passed without a run: their cards say so.
    private(set) var missedRuns: [String: MissedRun] = [:]
    /// The workflow run (current or last), for the workflow run view.
    private(set) var workflowProgress: WorkflowRunner.Progress?
    var showingWorkflowRun: Bool { covers.workflow }

    // Remote control
    private(set) var remoteStatus: RemoteControlService.Status = .off
    private(set) var remoteDevices: [DeviceInfo] = []
    /// Devices paired with a code and waiting for the owner's Confirm here (they hold no
    /// permission until then).
    private(set) var remotePending: [PendingDevice] = []
    /// Wrong codes tried against the open pairing offer (the pairing sheet warns).
    private(set) var remoteWrongCodes: UInt32 = 0
    private(set) var remotePairing: RemotePairingOffer?
    private(set) var remoteError: String?
    /// A change could not be saved: remote control is paused until it is.
    private(set) var remoteUnsaved = false
    /// The saved list of paired devices cannot be used; the owner may go on without it.
    private(set) var remoteDevicesRefused = false
    private(set) var remoteAudit: [RemoteAuditRecord] = []
    /// A device was let in or may do more, and the owner has not looked yet (`DeviceNewsCard`).
    private(set) var remoteDeviceNews = false
    /// Seconds until pairing is possible again after wrong codes (0: it is).
    private(set) var pairingLockedForSeconds = 0
    private(set) var remoteConnected: Set<String> = []
    /// Devices that watch the Live view now ("watching now" in the device row).
    private(set) var remoteWatching: Set<String> = []
    /// Where a controller reaches this phone (the connection details row).
    private(set) var remoteAddresses: [RemotePhoneAddress] = []

    // Controlling another phone ("Control another phone")
    private(set) var controllerState = RemoteControllerModel.State()
    /// The other phone's Live view timeline (republished when it changed).
    private(set) var controllerTimeline = CoreViewerTimeline.empty

    // Apps
    /// Set in `AppModel+Tools.swift`.
    var toolSpecs: [ToolSpec] = [] {
        didSet { if toolSpecs != oldValue { refreshAppDirectory() } }
    }
    /// The Apps screen's list, with the names by bundle id.
    private(set) var appDirectory = AppDirectory()

    // Voice
    /// The transcript row on Ask (a push-to-talk transcript waits here for Start).
    private(set) var voiceTranscript: VoiceService.Transcript?
    /// The core's voice exchange (listening, confirming, a task it started).
    private(set) var voicePhase: VoicePhase = .idle
    /// On-device recognition can run (the mic button is offered).
    private(set) var voiceAvailable = false
    private(set) var voiceError: String?
    /// Whether "Hey Jarvis" is heard now, and why not.
    private(set) var voiceListening = ListeningState.notListening(.notYet)
    /// "Try it" beside it, while it goes on and until the owner leaves the page.
    private(set) var voiceTrial: WakeWordTrial?
    private(set) var voiceCanTry = false
    /// Playground: final transcripts heard while a question was pending (the UI test reads it).
    private(set) var voiceHeardDuringQuestion = 0

    // Newer features keep their code in AppModel+<Feature>.swift; what must be stored in the
    // class goes under the feature's mark, here and at the end of `init`.

    // "Do this next" (AppModel+Next.swift)
    @ObservationIgnored private(set) lazy var waitingRequests: WaitingRequests = makeWaitingRequests()
    /// What waits for the task that runs, or for the owner's touch.
    var waiting = WaitingRequests.State()
    /// What the tasks right before the one on the run view found.
    var answersBefore: [RunScreen.Answer] { run.before }

    /// The models that run on this phone (`AppModel+OnDeviceModel.swift`).
    let phoneModels: PhoneModels
    /// What the model screen shows. Changes with every megabyte of a download.
    var modelScreen = ModelScreenState()
    /// Its `chosenName`, for the screens that show nothing else of it.
    var chosenModelName = ""
    /// "Try it", while it runs.
    @ObservationIgnored var modelTrial: Task<Void, Never>?
    @ObservationIgnored var modelObservers: [any NSObjectProtocol] = []

    // Backups (AppModel+Backup.swift)
    @ObservationIgnored private(set) lazy var backups = BackupService(
        coordinator: coordinator, settings: settingsGate, skills: skills, workflows: workflows, owner: ownerCheck, random: SecureRandomSource(),
        appVersion: JarvisBuild(info: Bundle.main.infoDictionary).version, isBusy: { [weak self] in self?.center.isBusy ?? true }
    )
    /// A backup another app handed over, until a screen shows it.
    var openedBackup: BackupRestore?

    // Background running, the Live Activity, the controls (AppModel+Background.swift)
    /// The one audio session: voice and what keeps Jarvis awake share it.
    @ObservationIgnored private(set) lazy var audioSession = AppModel.makeAudioSession(launch)
    @ObservationIgnored private(set) lazy var background = makeBackground()
    let links = BackgroundLinks()
    /// Counts the times a control or the widget opened Ask (RootView shows its tab).
    var askOpenings = 0
    /// Ask should take the keyboard (AskView does, and clears it).
    var askWantsKeyboard = false
    /// Playground: the background UI tests' line.
    var backgroundQA = ""

    // The phone test (PhoneTest/AppModel+PhoneTest.swift)
    @ObservationIgnored private(set) lazy var phoneTest = makePhoneTest()
    let phoneTestParts = PhoneTestParts()
    /// What its screens show.
    var phoneTestState = PhoneTestState()

    // Native tools, Shortcuts and Connections (AppModel+Tools.swift)
    let native: NativeToolkit
    /// What iOS allows, and what the owner's last touch on a switch came to.
    var connections = ConnectionsScreen()
    /// What Jarvis needs, the first run and the notice on Ask (AppModel+Setup.swift). It says
    /// itself when it changed, like this class.
    @ObservationIgnored private(set) lazy var setup: SetupService = makeSetup()
    /// The page of the setup that lies over the screen.
    var setupPage: SetupPage?
    /// The words sent from Ask, until what they ask for has begun. When it does not begin
    /// because something is missing, they go back into the field (`unstartedText`).
    @ObservationIgnored var askedText: String?
    /// iOS kept Jarvis out of the local network at the last look at a model there.
    @ObservationIgnored var modelNetworkIsRefused = false
    /// UI tests: which states the checks of `-jarvis-setup states-all` are in.
    @ObservationIgnored let setupColumn = SetupFixture.Column()
    var unstartedText: String?
    /// The words of a task that did not work out, for Ask's field: the owner wants to change them.
    var wordsToChange: String?

    // Away mode
    private(set) var awayPhase: AwayModeController.Phase = .off {
        didSet {
            switch (oldValue, awayPhase) {
            case (.on, .off), (.working, .off):
                covers.leave(.away)
                remindsOfAutoLock = true
            case (_, .off):
                covers.leave(.away)
            case (.off, _):
                covers.show(.away)
            // A run has ended while nobody looks: the black screen, not its result.
            case (.working, .on):
                covers.darken()
            // The explanation was accepted; or a run began, and its page is in front already.
            default:
                break
            }
            if awayPhase == .on, oldValue != .on { workflowMoment(.away) }
        }
    }
    /// When a run that nobody touched the phone for takes it, while the owner is being told
    /// (`BackgroundRunning.startsAt`): the run's page counts down to it.
    var startsAt: Date?
    /// Away mode was left and the owner has not closed the line about Auto-Lock.
    var remindsOfAutoLock = false

    /// The line about a nearly empty battery, or Low Power Mode, on Ask.
    private(set) var batteryLine: String?

    /// Keeps that line true until the calling task is cancelled (Ask went away).
    func watchBattery() async {
        while !Task.isCancelled {
            if appIsActive { update(\.batteryLine, to: BatteryRule.line(await native.ports.device.battery())) }
            // A percent takes minutes, but a charger is plugged in while the owner looks.
            try? await Task.sleep(for: .seconds(10))
        }
    }

    // Notifications ("Unlock to continue", Notify steps)
    private(set) var notificationAccess: NotificationAccess = .unknown
    /// Permission was asked in this launch (it is asked once, while Jarvis is in front).
    @ObservationIgnored private var askedForNotifications = false

    let launch: LaunchOptions
    let coordinator: JarvisCoordinator
    /// What is read from the disk while the first screen is put together.
    private struct Stores: Sendable {
        let skills: SkillLibrary
        let workflows: WorkflowLibrary
        let audit: RemoteAuditLog
    }
    private let stores: Loaded<Stores>
    var skills: SkillLibrary { stores.value.skills }
    var workflows: WorkflowLibrary { stores.value.workflows }
    let paths: JarvisPaths
    private let settingsGate: SettingsGate
    private let coreDeniedApps: [String]
    /// The in-memory transport of playground mode (the seeded device connects through it).
    private let memoryTransport = InMemoryRemoteTransport()
    /// Jarvis's own runner (docs/JARVIS-RUNNER.md), used when `settings.runnerKind` is
    /// `.jarvis`: one client (it reconnects by itself), its key in the Keychain.
    let ownRunner: JarvisRunnerClient
    /// Looks for it while Jarvis is in front (`watchRunner`).
    @ObservationIgnored private var runnerWatch: Task<Void, Never>?
    @ObservationIgnored private var seededRemote: InProcessRemote?
    @ObservationIgnored private var schedulerLoop: Task<Void, Never>?
    /// Jarvis is not in the background (`sceneIsVisible`).
    @ObservationIgnored private(set) var isVisible = true
    /// Something changed on the disk while nobody could see it.
    @ObservationIgnored private var refreshWhenVisible = false
    /// The time zone `activity` was grouped in.
    @ObservationIgnored private var activityZone = TimeZone.current
    @ObservationIgnored private var refreshes = Newest()
    private let promotableTasks = PromotableTasks()

    @ObservationIgnored private lazy var broker: HumanPromptBroker = HumanPromptBroker { [weak self] _ in
        Task { @MainActor [weak self] in
            guard let self else { return }
            self.background.questionChanged()
            self.showQuestion()
        }
    }
    @ObservationIgnored private var arrival = QuestionArrival()
    /// The one entry every task takes (Ask, Siri, Run now, workflow steps, paired devices).
    @ObservationIgnored private(set) lazy var center = TaskCenter(coordinator: coordinator, broker: broker, attention: UnlockNotifier(),
                                              settings: { [weak self] in self?.settings ?? JarvisSettings() },
                                              settingsProblem: { [weak self] in self?.phoneTest.refusal ?? self?.settingsGate.refusal },
                                              modelProblem: { [weak self] in self?.modelProblem },
                                              missing: { [weak self] in await self?.missingBeforeStart($0, unasked: $1) })
    @ObservationIgnored private(set) lazy var workflowRunner: WorkflowRunner = {
        let runner = WorkflowRunner(library: workflows, center: center,
                                    notifier: launch.playground ? SilentWorkflowNotifier() as any WorkflowNotifier : UserNotificationWorkflowNotifier())
        runner.onChange = { [weak self] in self?.mirrorWorkflow() }
        return runner
    }()
    @ObservationIgnored private lazy var scheduler = WorkflowScheduler(library: workflows, stateURL: paths.workflowSchedule)
    /// This device as the controller of another phone. Playground: the phone in this
    /// process over the in-memory transport (no network, no Keychain).
    @ObservationIgnored private(set) lazy var controller: RemoteControllerModel = {
        let playground = launch.playground
        let model = RemoteControllerModel(
            secrets: playground ? InMemorySecretStore() as any SecretStore : KeychainSecretStore(service: Self.controllerKeychainService),
            random: SecureRandomSource(),
            dialer: playground ? InMemoryRemoteDialer(transport: memoryTransport) as any RemoteDialer : NetworkRemoteDialer(),
            deviceName: UIDevice.current.name
        )
        model.onChange = { [weak self] in self?.mirrorController() }
        return model
    }()
    static let controllerKeychainService = KeychainService.controller
    /// The controller's Live view never has real-screen frames (the stream carries none);
    /// an empty store of its own.
    let controllerFrames = ViewerFrameStore()
    @ObservationIgnored private(set) lazy var remote: RemoteControlService = {
        let playground = launch.playground
        let transport = memoryTransport
        let service = RemoteControlService(
            secrets: playground ? InMemorySecretStore() as any SecretStore : KeychainSecretStore(),
            random: SecureRandomSource(),
            transport: { () -> any RemoteTransport in
                if playground { return transport }
                return NetworkRemoteTransport()
            },
            phoneName: UIDevice.current.name,
            center: center, runner: workflowRunner, owner: ownerCheck,
            notices: playground ? SimulatedNotices() as any NoticePort : SystemNotices(), desk: broker,
            audit: stores.value.audit
        )
        service.onChange = { [weak self] in self?.mirrorRemote() }
        return service
    }()
    /// Voice: the wake phrase, push to talk and spoken status lines. Tasks start through the
    /// same entry as Ask (`startVoiceRun` → `TaskCenter.start`) with the origin the core
    /// chose, and stop through `stop()`, like the Stop button.
    @ObservationIgnored private(set) lazy var voice: VoiceService = {
        let scripted = launch.playground && launch.voiceScripted
        let ports: VoicePorts
        if let talk = launch.scriptedTalk {
            ports = ScriptedVoice.ports(wakeLines: [], recognizerLines: [talk], delay: .seconds(1))
        } else if scripted {
            ports = ScriptedVoice.ports(wakeLines: ScriptedVoice.uiTestWakeLines,
                                        recognizerLines: ScriptedVoice.uiTestRecognizerLines, delay: .seconds(1))
        } else {
            ports = VoiceAdapters.ports(audio: audioSession)
        }
        let service = VoiceService(
            ports: ports, center: center, settings: voiceSettings,
            startTask: { [weak self] text, origin, request in
                guard let self else { return .busy }
                return self.startVoiceRun(text, origin: origin, request: request)
            },
            stopTask: { [weak self] in self?.stop() }
        )
        service.onChange = { [weak self] in self?.mirrorVoice() }
        return service
    }()

    /// The core's voice settings: the owner's, with the wake word on for the scripted UI test and
    /// off while the phone test runs.
    private var voiceSettings: VoiceSettings {
        var s = settings.voice
        if launch.playground && launch.voiceScripted { s.wakeWord = true }
        if phoneTestState.isRunning { s.wakeWord = false }
        return s
    }

    /// `voiceSettings` changed: the owner's, or whether the phone test runs.
    func voiceSettingsChanged() {
        voice.isPhoneTestRunning = phoneTestState.isRunning && settings.voiceWakeWord
        voice.setSettings(voiceSettings)
    }

    @ObservationIgnored private(set) lazy var away: AwayModeController = {
        let away = AwayModeController(display: UIKitAwayDisplay(), acknowledged: settings.awayAcknowledged,
                                      proximity: settings.awayProximity)
        // A run and Jarvis coming back to the front change it too (`BackgroundRunning`).
        away.onChange = { [weak self, weak away] in if let self, let away { self.update(\.awayPhase, to: away.phase) } }
        return away
    }()
    @ObservationIgnored private var terminateObserver: NSObjectProtocol?
    @ObservationIgnored private var protectedDataObserver: NSObjectProtocol?
    /// The phone is locking: the approval sheet's screenshot goes.
    @ObservationIgnored private var protectedDataLockObserver: NSObjectProtocol?
    @ObservationIgnored private var fieldObserver: NSObjectProtocol?
    @ObservationIgnored private var workflowMomentCame = false
    /// The scene is active (the approval sheet draws the screenshot only then; it is
    /// captured and held whichever app is in front).
    private(set) var appIsActive = true
    /// The start chosen in the Ask sheet, made when the sheet has gone.
    @ObservationIgnored private var pendingStart: PendingStart?

    private enum PendingStart {
        case task(String, SkillContext?)
        case workflow(String)
    }

    init(launch: LaunchOptions) {
        self.launch = launch
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let directory = base.appendingPathComponent(launch.playground ? "Jarvis-playground" : "Jarvis", isDirectory: true)
        if launch.reset {
            try? FileManager.default.removeItem(at: directory)
            // The paired devices live in the Keychain, not in the folder.
            if !launch.playground {
                for key in [RemoteControlService.secretKey, RemoteControlService.portKey] {
                    try? KeychainSecretStore().delete(key)
                }
                try? KeychainSecretStore(service: Self.controllerKeychainService).delete(RemoteControllerModel.secretKey)
                try? KeychainSecretStore(service: KeychainService.runner).delete(ProvisionedRunnerKeySource.secretKey)
            }
        }
        let paths = JarvisPaths(directory: directory)
        self.paths = paths
        paths.removeLeftovers()
        Self.seedSkills(launch, at: paths.skills)
        launch.gallery.seed(paths)
        let settingsGate = SettingsGate(store: SettingsStore(fileURL: paths.settings))
        self.settingsGate = settingsGate
        // Jarvis's own runner hands a key over in the launch environment, good for one handshake;
        // the key that comes out of it is kept in the Keychain (docs/JARVIS-RUNNER.md, 4b).
        let ownRunnerKeys = ProvisionedRunnerKeySource(store: KeychainSecretStore(service: KeychainService.runner))
        var runnerKeyProblem: String?
        // Whether the runner started this process, to give it a key.
        var isByRunner = false
        if !launch.playground {
            do {
                isByRunner = try ownRunnerKeys.adopt(environment: ProcessInfo.processInfo.environment)
            } catch {
                // The value is never repeated; the stored key (if any) stays.
                runnerKeyProblem = "Jarvis's runner passed a key this build cannot use (\(error))."
            }
            // Read once: nothing in this process can pick the key up from here later.
            unsetenv(ProvisionedRunnerKeySource.environmentVariable)
        }
        let ownRunner = JarvisRunnerClient(connector: NWRunnerConnector(), keySource: ownRunnerKeys, random: SecureRandomSource())
        self.ownRunner = ownRunner
        self.rules = settingsGate.settings
        self.ownerCheck = OwnerCheck(port: launch.playground
            ? PlaygroundOwnerCheck(refuses: launch.gallery.ownerRefuses) as any OwnerCheckPort : SystemOwnerCheck())
        let phoneModels = Self.makePhoneModels(launch, paths)
        self.phoneModels = phoneModels
        let native = Self.makeNativeToolkit(launch, paths)
        self.native = native
        // Playground mode backs the UI tests: lock polls and the lock watch run every
        // 0.5 s / 1 s and a lock wait ends after 20 s, so a wrong lock signal fails a test in
        // seconds. The demo phone stays locked for 12 polls (about 6 s) so the "Unlock to
        // continue" card is on screen long enough to be checked.
        // An unanswered question is withdrawn (and counts as declined) after 120 s here, 600 s
        // in the app proper. It was 30 s: on a slow simulator a UI test's own checks of the
        // sheet (whole-tree queries of 10-30 s each, runs 115 and 117) outlasted it and the
        // run ended "the owner declined" before the test tapped Approve.
        self.coordinator = JarvisCoordinator(
            paths: paths, selection: launch.playground ? .demo : .live,
            // Seventeenth review: Jarvis's own bundle id is an OS fact, never a literal.
            // Twenty-fifth review: the exact list of Jarvis's own bundles built from it, for
            // whatever id this installation was built and signed with.
            agentBundleIds: JarvisOwnBundles.ids(JarvisBundleFacts(app: .main, builtIdIn: .main)),
            native: native,
            configuration: launch.playground
                ? DriverConfiguration(humanTimeout: .seconds(120), unlockPollInterval: .milliseconds(500),
                                      ownerPollInterval: .milliseconds(500), lockWatchInterval: .seconds(1))
                : DriverConfiguration(),
            demoDelay: launch.gallery.demoDelay,
            demoLockedPolls: launch.gallery.demoLockedPolls(startsLocked: launch.playground && launch.demoLocked),
            demoOwnerLooks: launch.gallery.demoOwnerLooks,
            demoPicture: launch.gallery.demoPicture,
            maxLockedWaitOverrideMs: launch.playground ? 20_000 : nil,
            // No key on this phone: the run does not start (never the text runner instead).
            jarvisRunner: { () -> (any PhoneRunner)? in
                guard ownRunnerKeys.runnerKeys() != nil else { return nil }
                return ownRunner
            },
            phoneModel: { settings in try await phoneModels.prepare(settings) }
        )
        // None of this is needed to draw Ask: it is read beside the main thread, which waits only
        // if somebody is quicker (`refresh` shows the lists).
        var seeds: [WorkflowDraft] = []
        if launch.seedScheduledWorkflow { seeds.append(WorkflowSeeds.scheduled) }
        if launch.playground, launch.voiceScriptedPhrase { seeds.append(WorkflowSeeds.spoken) }
        self.stores = Loaded { [seeds, asOnANewPhone = launch.firstRun] in
            let skills = SkillLibrary(fileURL: paths.skills)
            if asOnANewPhone { skills.addBuiltInIfNew() }
            let workflows = WorkflowLibrary(fileURL: paths.workflows, skills: skills)
            for seed in seeds { _ = try? workflows.save(seed) }
            return Stores(skills: skills, workflows: workflows, audit: RemoteAuditLog(fileURL: paths.remoteAudit))
        }
        self.coreDeniedApps = (try? defaultPolicy().deniedApps) ?? []
        refreshAppDirectory()
        if let offers = Self.demoTasks(launch) { suggestions = AskSuggestion.make(offers, routines: [], memoryJSON: "") }
        // `center` first: it puts what an earlier launch did not live to finish into the history.
        center.observe { [weak self] event in self?.taskEvent(event) }
        // The scheduler hears of every start, whoever asked for it. It is made at the first event,
        // not here: it needs the workflows, and the launch does not wait for them.
        center.observe { [weak self] event in
            guard let self else { return }
            self.scheduler.heard(event)
            // A start takes the mark of a missed time away, and one that came to nothing leaves it.
            switch event {
            case .workflowStarted, .workflowRefused: self.refreshMissedRuns()
            default: break
            }
        }
        // The history: read now, shown by the first `refresh`.
        Task.detached(priority: .userInitiated) { [coordinator] in _ = coordinator.ledger.records() }
        // What an older version stored with the learned tasks and this one does not keep.
        Task.detached(priority: .utility) { [weak self, coordinator] in
            if await coordinator.cleanMemory() { await self?.refresh() }
        }
        watchForMoments()
        // The brightness must come back even when the app is closed from the switcher.
        terminateObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.willTerminateNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.appWillTerminate() }
        }
        // The first unlock after a restart: the rules can be read now.
        protectedDataObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.protectedDataDidBecomeAvailableNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                // Unlocked again: the approval picture may be captured again.
                self?.coordinator.approvalFrames.isPhoneUnlocked = true
                self?.reloadSettings()
                self?.voice.setLocked(false)
            }
        }
        protectedDataLockObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil, queue: .main
        ) { [weak self] _ in
            // The phone is locking: the approval picture goes now, and none is kept until
            // it is unlocked again.
            MainActor.assumeIsolated {
                self?.coordinator.approvalFrames.isPhoneUnlocked = false
                // Voice: no answer is read aloud on a locked phone, and nothing listens.
                self?.voice.setLocked(true)
            }
        }
        mirrorSettingsProblem()
        if launch.playground && launch.seedRemoteDevice {
            settings.remoteControlEnabled = true
        }
        if launch.gallery.demoPictures { settings.liveViewScreenshots = true }
        if settings.remoteControlEnabled {
            // (A device seeded for a UI test pairs at once.)
            if launch.seedRemoteDevice { remote.setEnabled(true) } else { startRemoteControl() }
        }
        if let runnerKeyProblem { standingProblem = StandingProblem(runnerKeyProblem) }
        if launch.playground && launch.seedRemoteDevice { seedRemoteDevice() }
        refreshNotificationAccess()
        // "Unlock to continue" of a run Jarvis did not live to finish: nothing continues.
        if !launch.playground {
            Task {
                await UnlockNotifier().unlockWaitEnded()
                await UnlockNotifier().ownerWaitEnded()
            }
        }
        // The lock state at launch (the notifications only report changes): no answer is
        // read and nothing listens on a phone that launched locked.
        voice.setLocked(!UIApplication.shared.isProtectedDataAvailable)
        voice.notices = background.notices
        Task { [weak self] in await self?.voice.start() }
        startPhoneModels()
        startBackground()
        startPhoneTest(byRunner: isByRunner)
        if launch.playground && launch.seedConnections { settings.connections = NativeToolsDemo.connections }
        startSetup()
        startBackups()
        startWaitingRequests()
    }

    private static func seedSkills(_ launch: LaunchOptions, at url: URL) {
        let seed: String? = launch.seedDamagedSkills ? SkillSeeds.damaged
            : launch.seedAmbiguousSkills ? SkillSeeds.ambiguous : nil
        guard let seed else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? Data(seed.utf8).write(to: url, options: [.atomic])
    }

    /// Learned flows by their task key, for the Ask screen and Activity.
    var learnedFlowKeys: [String] { memory.flows.map(\.intentKey) }

    // MARK: - Asking

    var askDesk: AskDesk {
        AskDesk(workflows: workflows, center: center, runner: workflowRunner,
                isMissing: { [setup] in setup.report.knownBlock(for: .task) != nil })
    }

    /// The owner's request from Ask: a workflow or a skill runs it, or a sheet asks which one
    /// or for missing values, or it is refused (`AskDesk`). `waited`: the words come from the list
    /// of what is done next, not from the field; when nothing comes of them they go back there.
    @discardableResult
    func ask(_ text: String, waited: Bool = false) -> AskDesk.Answer {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        standingProblem = nil
        askedText = nil
        let answer = askDesk.ask(trimmed)
        if !waited, !answer.keepsWords { askedText = trimmed }
        switch answer {
        case .startedTask(let note):
            // It runs once Jarvis has looked whether anything is missing (AppModel+Setup.swift).
            update(\.isRunning, to: center.isBusy)
            standingProblem = note.map { StandingProblem($0) }
        case .startedWorkflow:
            update(\.isRunning, to: center.isBusy)
        case .askArguments(let candidate):
            skillChoice = .arguments(task: trimmed, candidate: candidate, skill: candidate.skill, params: candidate.missingParams)
        case .choose(let workflows, let candidates):
            skillChoice = .choose(task: trimmed, candidates: candidates, workflows: workflows)
        case .refused(let why):
            standingProblem = why
        case .missing:
            setup.startWasBlocked(for: .task)
        }
        return answer
    }

    /// The owner picked `candidate` in the chooser.
    func choose(_ candidate: SkillCandidate, for task: String) {
        if candidate.missingParams.isEmpty {
            do {
                finishChoice(.task(task, try skills.context(for: candidate)))
            } catch {
                skillChoice = nil
                standingProblem = StandingProblem(String(describing: error))
            }
        } else {
            skillChoice = .arguments(task: task, candidate: candidate, skill: candidate.skill, params: candidate.missingParams)
        }
    }

    /// The owner picked a workflow in the chooser.
    func choose(workflow: Workflow) {
        finishChoice(.workflow(workflow.id))
    }

    /// "Just do what I said": the words as a plain task.
    func runWithoutSkill(_ task: String) {
        finishChoice(.task(task, nil))
    }

    /// Closes the sheet; the start happens in `skillSheetDismissed`.
    private func finishChoice(_ start: PendingStart) {
        // A second tap while the sheet is still leaving: the first one counts.
        guard pendingStart == nil else { return }
        pendingStart = start
        if skillChoice == nil {
            skillSheetDismissed()
        } else {
            skillChoice = nil
        }
    }

    /// The sheet is gone (chosen, or swiped away: then nothing runs). Words from Ask that
    /// started nothing go back to where they were typed.
    func skillSheetDismissed() {
        // The chooser made way for the values sheet.
        guard skillChoice == nil else { return }
        let start = pendingStart
        pendingStart = nil
        let started = switch start {
        case .task(let text, let skill)?: startRun(text, skill: skill) != nil
        case .workflow(let id)?: startWorkflow(id) == nil
        case nil: false
        }
        // The words may have come from the list of what is done next.
        guard !started else { return waitingRequests.hasStarted() }
        waitingRequests.putBack()
        if let words = askedText { unstartedText = words }
        askedText = nil
    }

    /// Values entered for a skill. Returns the core's reason when it refuses them.
    func submitArguments(_ choice: SkillChoice, values: [String: String]) -> String? {
        guard case .arguments(let task, let candidate, let skill, let params) = choice else { return nil }
        if let problem = FormProblem.values(values, for: params) { return problem }
        do {
            let context: SkillContext
            let text: String
            if let candidate, let task {
                context = try skills.context(for: candidate, values: values)
                text = task
            } else {
                context = try skills.context(skillId: skill.id, values: values)
                text = try skills.taskText(skillId: skill.id, values: values)
            }
            finishChoice(.task(text, context))
            return nil
        } catch {
            return OwnerText.problem(error)
        }
    }

    /// "Run now" on a skill's page: asks for its parameters first when it has any. Returns why
    /// it cannot start (the owner's rules cannot be read, something else runs). What a task
    /// lacks is said on Ask, with the button for it, before anybody fills in a value.
    func runNow(_ skill: Skill) -> String? {
        if let refusal = center.workflowRefusal { return refusal.description }
        guard setup.report.knownBlock(for: .task) == nil else {
            setup.startWasBlocked(for: .task)
            return nil
        }
        if !skill.params.isEmpty {
            skillChoice = .arguments(task: nil, candidate: nil, skill: skill, params: skill.params)
            return nil
        }
        return submitArguments(.arguments(task: nil, candidate: nil, skill: skill, params: []), values: [:])
    }

    func start(_ text: String) {
        ask(text)
    }

    /// "Run again" on the result: the same words under the same skill.
    ///
    /// The screen of the run before stays until this one begins. When it does not, that screen
    /// goes: the reason is on Ask, behind it (`startSetup` does the same after the look).
    func runAgain(_ text: String, skill: SkillContext?) {
        if startRun(text, skill: skill) == nil { dismissRun() }
    }

    /// "Change the words" under a task that did not work out: they stand in Ask's field, ready to
    /// be changed. Nothing starts before the owner sends them.
    func changeWords() {
        let words = live.task
        showAsk()
        wordsToChange = words
        askWantsKeyboard = true
    }

    // MARK: - Siri and Shortcuts

    /// Takes what the two App Intents ask for (`ExternalDesk`).
    private var externalDesk: ExternalDesk {
        ExternalDesk(workflows: workflows, center: center, runner: workflowRunner, scheduler: scheduler,
                     settingsRefusal: { [settingsGate] in settingsGate.refusal },
                     words: { [weak self] in self?.outcomeText($0) ?? $0 },
                     onStart: { [weak self] in self?.startedFromOutside() })
    }

    /// The composer waits from now on, not only once the run shows itself.
    func startedFromOutside() {
        standingProblem = nil
        update(\.isRunning, to: center.isBusy)
    }

    /// How long an intent waits for the end of what it started: iOS ends an intent after about
    /// 30 s.
    private static let intentLimit = Duration.seconds(25)

    /// "Ask Jarvis": runs `text` and returns what became of it.
    func runAndWait(_ text: String) async -> ExternalAnswer.Reply {
        reply(await externalDesk.ask(text, limit: Self.intentLimit))
    }

    /// Whether Jarvis has to come to the front before `runExternal(key)`.
    func workflowNeedsFront(_ key: String) -> Bool {
        // The first unlock may have happened since the files were last read.
        reloadSettings()
        return externalDesk.needsFront(key, scene: background.keepAlive.scene, phoneLocked: isPhoneLocked)
    }

    private var isPhoneLocked: Bool { !UIApplication.shared.isProtectedDataAvailable }

    /// "Run Jarvis workflow": runs the workflow that `key` names and returns its outcome in one
    /// line.
    func runExternal(_ key: String) async -> ExternalAnswer.Reply {
        reloadSettings()
        return reply(await externalDesk.runWorkflow(key, limit: Self.intentLimit))
    }

    /// `answer` for the phone as it is now. On the lock screen it names nothing and says that
    /// Jarvis shows why something did not start; otherwise Siri has said it, and it does not stand
    /// on Ask as well.
    private func reply(_ answer: ExternalAnswer) -> ExternalAnswer.Reply {
        if isPhoneLocked, case .refused(let why) = answer { standingProblem = why }
        return answer.reply(phoneLocked: isPhoneLocked,
                            mayReadAnswers: settings.voiceSpeakAnswers == .whenUnlocked && background.keepAlive.scene == .front)
    }

    /// Starts a task that a touch on this phone asked for, through `TaskCenter`; the run view
    /// follows its events.
    @discardableResult
    private func startRun(_ text: String, skill: SkillContext?) -> Task<TaskRunOutcome, Never>? {
        standingProblem = nil
        switch center.start(text, skill: skill, origin: .owner, unasked: nil) {
        case .success(let task):
            update(\.isRunning, to: center.isBusy)
            return task
        case .failure(let refusal):
            if refusal != .emptyTask { standingProblem = StandingProblem(refusal) }
            return nil
        }
    }

    /// Starts a task voice asked for, through the same entry as Ask's tasks, with the core's
    /// origin (`.voice` without a touch, `.owner` for a transcript confirmed on Ask). `request` is
    /// voice's id for the request: the session carries it, so voice takes only this session's
    /// start for its own.
    private func startVoiceRun(_ text: String, origin: TaskOrigin, request: UInt64) -> TaskCenter.Refusal? {
        standingProblem = nil
        guard let refusal = askDesk.startSpoken(text, origin: origin, request: request) else {
            update(\.isRunning, to: center.isBusy)
            return nil
        }
        if refusal != .emptyTask { standingProblem = StandingProblem(refusal) }
        return refusal
    }

    // MARK: - Voice

    /// The mic button: starts listening, or ends the request while listening.
    func toggleTalk() {
        if voicePhase != .listening, voiceIsBlocked() { return }
        voice.pushToTalk(pressed: voicePhase != .listening)
    }

    /// Start on the transcript row (the text as the owner left it). The row stays when nothing
    /// came of the words, as typed ones stay in their field.
    func confirmVoiceTranscript(_ text: String) {
        switch askDesk.route(ofConfirmed: text) {
        case .voice: voice.confirmTranscript(text)
        case .ask: if !ask(text).keepsWords { voice.discardTranscript() }
        }
    }

    func discardVoiceTranscript() {
        voice.discardTranscript()
    }

    func setVoiceWakeWord(_ on: Bool) {
        settings.voiceWakeWord = on
        if !on { tryWakeWord(false) }
    }

    /// "Try it" under the switch, and Done.
    func tryWakeWord(_ on: Bool) { voice.tryWakeWord(on) }

    func setVoiceListenInBackground(_ on: Bool) {
        settings.voiceListenInBackground = on
        // A call can end it behind another app, and then Jarvis says so.
        if on { requestNotificationPermission() }
    }

    func setVoiceSpeakAnswers(_ option: SpeakAnswersOption) {
        settings.voiceSpeakAnswers = option
    }

    private func mirrorVoice() {
        if voiceTranscript != voice.transcript { voiceTranscript = voice.transcript }
        if voicePhase != voice.status.phase { voicePhase = voice.status.phase }
        if voiceAvailable != voice.canPushToTalk {
            voiceAvailable = voice.canPushToTalk
            followAskOpening()
        }
        if voiceError != voice.lastError { voiceError = voice.lastError }
        update(\.voiceListening, to: voice.listeningState)
        update(\.voiceCanTry, to: voice.canTry)
        update(\.voiceTrial, to: voice.trial)
        if voiceHeardDuringQuestion != voice.heardWhileQuestionPending {
            voiceHeardDuringQuestion = voice.heardWhileQuestionPending
        }
    }

    /// Stops what runs: the workflow (with its session) or the task.
    func stop() {
        if workflowRunner.isRunning {
            workflowRunner.cancel()
        } else {
            center.cancelSession()
        }
    }

    /// Leaves the finished run view. The Live view's replay and its frames go with it.
    func dismissRun() {
        guard center.session == nil else { return }
        covers.leave(.task)
        resetRun()
        coordinator.viewerFrames.removeAll()
    }

    /// The Live view's real-screen frames (memory only).
    var viewerFrames: ViewerFrameStore { coordinator.viewerFrames }

    /// The run view starts over: `run`, and an empty Live view, here and for the devices that
    /// may watch. Nothing of the run before stays with remote control.
    /// `workflowRun`: the workflow run the task is a step of. `follows`: it waited for the run whose
    /// page this is.
    private func resetRun(to run: LiveRun = LiveRun(), of workflowRun: String? = nil, framesEnabled: Bool = false, follows: Bool = false) {
        self.run.reset(to: run, of: workflowRun, viewer: coordinator.makeLiveView(settings: settings, framesEnabled: framesEnabled), follows: follows)
        remote.resetLiveView(to: self.run.viewer)
    }

    /// Whether the workflow's page shows the task the Live view is about (`RunScreen.belongs`).
    func showsTask(of workflow: WorkflowRunner.Progress) -> Bool { run.belongs(to: workflow) }

    /// One event of the run, for the run view and its Live view (one FFI call; while remote
    /// control is on the same call streams it to paired devices that may watch the screen
    /// layout).
    private func showRun(_ event: RunEvent) {
        run.apply(event) { viewer, event in
            remote.feedLiveView(viewer, event)
        }
        if arrival.take(event) { showQuestion() }
    }

    /// Brings up the sheet of the question that is open, or takes it away. A question whose picture
    /// is on its way comes with it (`QuestionArrival`).
    private func showQuestion() {
        let pending = broker.pending
        if pending == nil { arrival.forget() }
        guard !arrival.isComplete(pending) else { return follow(pending) }
        Task { [weak self] in
            try? await Task.sleep(for: QuestionArrival.patience)
            // Answered, or another one: that has its own turn.
            guard let self, self.broker.pending == pending else { return }
            self.follow(pending)
        }
    }

    private func follow(_ pending: HumanPrompt?) {
        var next = question
        next.follow(pending)
        update(\.question, to: next)
    }

    /// What Jarvis did in the run that ended, for the task's page in Activity.
    private func keepLog(of task: TaskSpec) {
        let lines = run.log(appName: name(ofApp:))
        Task.detached(priority: .utility) { [coordinator] in coordinator.keepLog(lines, of: task) }
    }

    /// What Jarvis did in a past task; `nil` when it is not kept (any more).
    func log(of record: TaskRecord) async -> [RunLog.Line]? {
        await Task.detached(priority: .userInitiated) { [coordinator] in coordinator.log(of: record.id) }.value
    }

    /// Jarvis asks again before it uses what the owner had allowed once. Why not, in the owner's
    /// words; `nil` when it is done.
    func askAgain(about allowed: OnceAllowed) async -> String? {
        defer { Task { await refresh() } }
        do {
            try await coordinator.askAgain(about: allowed)
            return nil
        } catch {
            return OwnerText.problem(error)
        }
    }

    /// Deletes a past task for good, or all of them (`nil`). Why not, in the owner's words; `nil`
    /// when it is gone.
    func deletePastTask(_ record: TaskRecord?) async -> String? {
        let problem = await Task.detached(priority: .userInitiated) { [coordinator] () -> String? in
            do {
                if let record { try await coordinator.delete(record) } else { try await coordinator.deleteAllTasks() }
                return nil
            } catch {
                return TaskRecord.notDeleted(error)
            }
        }.value
        await refresh()
        return problem
    }

    // MARK: - Approval preview

    /// The approval sheet's screenshot (one, memory only, held only while asked).
    var approvalFrames: ApprovalFrameStore { coordinator.approvalFrames }

    /// The approval sheet's picture of `prompt`: the core's picture of the pending
    /// confirmation (from the Live view's viewer) bound to that request and the open
    /// question, with the screenshot only when a frame of exactly the evaluated observation
    /// is held, its aspect matches the screen's, and the app is active. `nil` for any other
    /// prompt.
    func approvalPreview(for prompt: HumanPrompt) -> ApprovalPreview? {
        ApprovalPreview.make(prompt: prompt, target: run.approvalTarget, frames: coordinator.approvalFrames,
                             appActive: appIsActive)
    }

    /// The outline of the evaluated screen (the "Drawing of the screen" / "Drawing, less
    /// certain" backdrop).
    func approvalScreen(_ preview: ApprovalPreview) -> CoreViewerScreen? {
        viewer.screen(id: preview.screenId)
    }

    /// For the screen gallery (`GalleryStates.asksLongQuestion`).
    func askLongQuestion() {
        Task { [broker] in _ = try? await broker.decide(ExampleData.longQuestion) }
    }

    /// "Show the real screen when Jarvis asks". Turning it off drops a held frame at once.
    func setApprovalScreenshots(_ on: Bool) {
        settings.approvalScreenshots = on
        if !on { coordinator.approvalFrames.isEnabled = false }
    }

    /// "Show real screen in Live view". Turning it off drops the frames at once, also those
    /// of a run that is going.
    func setLiveViewScreenshots(_ on: Bool) {
        settings.liveViewScreenshots = on
        if !on { coordinator.viewerFrames.isEnabled = false }
    }

    // MARK: - What runs (every task, whoever asked)

    private func taskEvent(_ event: TaskCenter.Event) {
        var next = covers
        next.apply(event)
        if next != covers { covers = next }
        switch event {
        case .sessionStarted(let session):
            lastTask = session.text
            lastSkill = session.skill
            resetRun(to: LiveRun(task: session.text, maxSteps: Int(settings.clampedMaxSteps), skillName: session.skill?.name,
                                 heardByVoice: session.origin.isVoice, requestedBy: session.origin.remoteDeviceName,
                                 model: settings.modelFile),
                     of: session.origin.workflow?.runId, framesEnabled: settings.liveViewScreenshots,
                     follows: session.origin.workflow == nil && waitingRequests.startsByItself)
        case .session(_, let runEvent):
            // A lock abandoned the pending question or confirmation: the broker withdrew that
            // prompt by its id when the driver gave up the wait (never a newer one).
            showRun(runEvent)
        case .sessionFinished(let session, let outcome):
            if case .notStarted(let why) = outcome { standingProblem = StandingProblem(why) }
            if case .finished(let task, _) = outcome { keepLog(of: task) }
            if let end = outcome.endOfNoRun { showRun(end) }
            let ran: String? = if case .finished = outcome { session.skill?.id } else { nil }
            Task {
                if let ran { await recordRun(ofSkill: ran) }
                await refresh()
            }
            workflowMoment(.taskEnded)
        case .workflowStarted:
            resetRun()
        case .workflowFinished:
            refreshWorkflows()
            Task { await refresh() }
        case .workflowRefused(_, let block) where block.isLowBattery:
            // Activity has a line about it.
            Task { await refresh() }
        case .sessionRefused, .workflowRefused:
            // Something is missing and nothing ran: the setup's notice says what (AppModel+Setup).
            break
        }
        update(\.isRunning, to: center.isBusy)
        followProblem()
    }

    /// The red line goes when its reason has gone.
    func followProblem() {
        guard let standingProblem,
              standingProblem.isOver(isBusy: center.isBusy, model: modelProblem, rules: phoneTest.refusal ?? settingsGate.refusal,
                                     unsaved: settingsGate.unsavedMessage) else { return }
        self.standingProblem = nil
    }

    /// Counts a run of a skill. It writes the whole skills file: not on the main thread.
    private func recordRun(ofSkill id: String) async {
        let skills = skills
        await Task.detached { try? skills.recordRun(id: id) }.value
    }

    /// Sets a property when its value is another one.
    private func update<T: Equatable>(_ property: ReferenceWritableKeyPath<AppModel, T>, to value: T) {
        if self[keyPath: property] != value { self[keyPath: property] = value }
    }

    // MARK: - Seen or not

    /// Whether anything Jarvis draws can be seen: in front, also behind Control Centre or the app
    /// switcher, but not in the background. What a run, a workflow, remote control and a finished
    /// task change there is kept and shown in one go when Jarvis comes back.
    func sceneIsVisible(_ visible: Bool) {
        guard visible != isVisible else { return }
        isVisible = visible
        guard visible else {
            run.hold()
            return
        }
        run.release()
        mirrorWorkflow()
        mirrorRemote()
        mirrorController()
        mirrorModels()
        // Also in another time zone: the tasks are listed by day.
        if refreshWhenVisible || activityZone != .current {
            refreshWhenVisible = false
            Task { await refresh() }
        }
    }

    private func mirrorWorkflow() {
        guard isVisible else { return }
        update(\.workflowProgress, to: workflowRunner.progress)
    }

    // MARK: - Owner answers

    func approve(_ prompt: HumanPrompt) { checkedYes.approve(prompt) }
    func decline(_ prompt: HumanPrompt) { broker.decline(prompt.id) }
    func reply(_ prompt: HumanPrompt, _ text: String) { broker.reply(prompt.id, text) }
    func answer(_ prompt: HumanPrompt, yes: Bool) { broker.answerYesNo(prompt.id, yes: yes) }

    /// The sheet of a question went without an answer (swiped down): the question stays open, and
    /// a row on every page opens it again (`QuestionWaits`).
    func putAside(_ id: HumanPrompt.ID) {
        var next = question
        next.putAside(id)
        update(\.question, to: next)
    }

    /// The owner wants to answer the question they put aside.
    func bringQuestionBack() {
        var next = question
        next.bringBack()
        update(\.question, to: next)
    }

    // MARK: - Skills

    func refreshSkills() {
        update(\.skillList, to: skills.skills)
        update(\.skillIssues, to: skills.loadIssues)
        remote.refreshCatalog()
    }

    /// Saves a draft; the core's refusal comes back for the form to show.
    func saveSkill(_ draft: SkillDraft) -> Result<Skill, SkillLibraryError> {
        defer { refreshSkills() }
        do {
            return .success(try skills.save(draft))
        } catch let error as SkillLibraryError {
            return .failure(error)
        } catch {
            return .failure(.core(String(describing: error)))
        }
    }

    /// Switches a skill on or off. When it goes off, what was learned for it goes too: the same
    /// words would still do what it did.
    func setSkillEnabled(_ enabled: Bool, id: String) -> String? {
        defer { refreshSkills() }
        do {
            try skills.setEnabled(enabled, id: id)
        } catch {
            return OwnerText.problem(error)
        }
        if !enabled, let skill = skills.skills.first(where: { $0.id == id }) {
            Task {
                do {
                    try await coordinator.forgetRoutines(of: skill)
                    await refresh()
                } catch {
                    let why = OwnerText.problem(error)
                    standingProblem = StandingProblem("\u{201C}\(skill.name)\u{201D} is off, but Jarvis could not forget the way it learned for it (\(why)). The same words may still use it: see Learned tasks in Activity.")
                }
            }
        }
        return nil
    }

    /// Deletes a skill and what Jarvis learned for it. What went wrong, if something did: then
    /// the skill is still there.
    /// The owner has looked at the words of a skill or workflow from a file: it is theirs, and on.
    func adopt(_ words: FileWords) -> String? {
        defer {
            refreshSkills()
            refreshWorkflows()
        }
        do {
            switch words.kind {
            case .skill: try skills.adopt(id: words.id)
            case .workflow: try workflows.adopt(id: words.id)
            }
            return nil
        } catch {
            return OwnerText.problem(error)
        }
    }

    func deleteSkill(id: String) async -> String? {
        defer { refreshSkills() }
        do {
            try await coordinator.deleteSkill(id: id, from: skills)
        } catch {
            return OwnerText.problem(error)
        }
        await refresh()
        return nil
    }

    /// Makes the learned flow of `record`'s task a Learned skill named `name`.
    func promote(_ record: TaskRecord, name: String) async -> Result<Skill, SkillLibraryError> {
        guard let flowID = promotableFlows[record.task] else {
            return .failure(.invalidSkill("no learned flow for \"\(record.task)\""))
        }
        let memoryJSON = await coordinator.memoryJSON()
        defer {
            refreshSkills()
            Task { await refresh() }
        }
        do {
            return .success(try skills.promote(flowId: flowID, memoryJSON: memoryJSON, name: name))
        } catch let error as SkillLibraryError {
            return .failure(error)
        } catch {
            return .failure(.core(String(describing: error)))
        }
    }

    // MARK: - Learned tasks

    /// The learned tasks with their steps, for their list.
    func learnedTasks() async throws -> [RoutineInfo] { try await coordinator.routines(appNames: appDirectory.names) }

    /// Forgets the learned task `id`, or all there are. What went wrong, if something did.
    func forgetLearnedTask(_ id: String?) async -> String? {
        do {
            if let id { try await coordinator.forgetRoutines([id]) } else { try await coordinator.forgetAllRoutines() }
        } catch {
            return "Jarvis could not forget it (\(OwnerText.problem(error)))."
        }
        await refresh()
        return nil
    }

    // MARK: - Workflows

    func refreshWorkflows() {
        update(\.workflowList, to: workflows.workflows)
        update(\.workflowIssues, to: workflows.loadIssues)
        refreshMissedRuns()
        remote.refreshCatalog()
    }

    private func refreshMissedRuns() {
        update(\.missedRuns, to: scheduler.missedRuns(at: LocalTime(date: Date())))
    }

    func saveWorkflow(_ draft: WorkflowDraft) -> Result<Workflow, WorkflowLibraryError> {
        defer { refreshWorkflows() }
        do {
            let workflow = try workflows.save(draft)
            if workflow.hasNotifyStep { requestNotificationPermission() }
            return .success(workflow)
        } catch let error as WorkflowLibraryError {
            return .failure(error)
        } catch {
            return .failure(.core(String(describing: error)))
        }
    }

    func setWorkflowEnabled(_ enabled: Bool, id: String) -> String? {
        defer { refreshWorkflows() }
        do {
            try workflows.setEnabled(enabled, id: id)
            return nil
        } catch {
            return OwnerText.problem(error)
        }
    }

    func deleteWorkflow(id: String) -> String? {
        defer { refreshWorkflows() }
        do {
            _ = try workflows.remove(id: id)
            return nil
        } catch {
            return OwnerText.problem(error)
        }
    }

    /// What will make a step fail when the workflow runs, in the owner's words. Checked against
    /// the skills as they are now: whoever asks hears when they change.
    func workflowWarnings(_ draft: WorkflowDraft) -> [String] { ownerWarnings { workflows.warnings(for: draft) } }
    func workflowWarnings(_ workflow: Workflow) -> [String] { ownerWarnings { workflows.warnings(for: workflow) } }

    private func ownerWarnings(_ check: () -> [String]) -> [String] {
        let skills = skillList
        return check().map { line in FormProblem.warning(line) { id in skills.first { $0.id == id }?.name } }
    }

    /// "Run now", or the owner's choice between workflows: starts workflow `id` for a touch.
    /// Returns why it did not start.
    @discardableResult
    func startWorkflow(_ id: String) -> String? {
        standingProblem = nil
        switch workflowRunner.start(id: id, unasked: nil) {
        case .success:
            update(\.isRunning, to: center.isBusy)
            return nil
        case .failure(let refusal):
            standingProblem = StandingProblem(refusal)
            return refusal.description
        }
    }

    /// Fires due schedules while Jarvis runs (every 20 s, and at once when it comes back).
    func startSchedulerLoop() {
        guard schedulerLoop == nil else { return }
        schedulerLoop = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                self?.checkSchedules()
                await self?.saveAgain()
                try? await Task.sleep(for: .seconds(20))
            }
        }
    }

    /// What could not be saved when it should have been (a full disk) is tried again, whatever is
    /// on the screen: Jarvis may be ended before the owner comes back.
    private func saveAgain() async {
        phoneModels.library.saveAgain()
        settingsGate.saveAgain()
        waitingRequests.saveAgain()
        update(\.rulesUnsaved, to: settingsGate.unsavedMessage)
        guard coordinator.ledger.problem != nil else { return }
        await Task.detached { [ledger = coordinator.ledger] in ledger.saveAgain() }.value
        refreshStorage()
    }

    func checkSchedules() {
        scheduler.tick(at: LocalTime(date: Date()), runner: workflowRunner) { [weak self] in
            // Activity has a line about a time that passed without a run.
            Task { await self?.refresh() }
        }
        refreshMissedRuns()
        refreshStorage()
    }

    /// Minutes until `workflow` next runs on its schedule.
    func minutesUntilNextRun(_ workflow: Workflow, now: Date = Date()) -> UInt32? {
        WorkflowLibrary.minutesUntilNextRun(of: workflow, at: LocalTime(date: now))
    }

    /// Leaves the finished workflow's view; as with a task, the Live view goes with it.
    func dismissWorkflowRun() {
        guard !workflowRunner.isRunning else { return }
        covers.leave(.workflow)
        // A task that began meanwhile keeps its own view.
        guard center.session == nil else { return }
        resetRun()
        coordinator.viewerFrames.removeAll()
    }

    /// The view in front went away.
    func dismissCover() {
        switch covers.shown {
        case .task?: dismissRun()
        case .workflow?: dismissWorkflowRun()
        case .away?: exitAway()
        case nil: break
        }
    }

    /// QA (`LaunchOptions.workflowWhen`): `moment` has come.
    private func workflowMoment(_ moment: LaunchOptions.WorkflowMoment) {
        guard launch.workflowWhen == moment, !workflowMomentCame, let seeded = workflowList.first else { return }
        workflowMomentCame = true
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            self?.startWorkflow(seeded.id)
        }
    }

    /// QA: looks out for the moments nobody else tells of.
    private func watchForMoments() {
        switch launch.workflowWhen {
        case .fieldFilled:
            fieldObserver = NotificationCenter.default.addObserver(
                forName: UITextField.textDidEndEditingNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.workflowMoment(.fieldFilled) }
            }
        case .questionOpen:
            Task { [weak self] in
                while let self, !self.workflowMomentCame {
                    if Presented.isQuestion { self.workflowMoment(.questionOpen) }
                    try? await Task.sleep(for: .milliseconds(500))
                }
            }
        case .taskEnded, .away, nil:
            break
        }
    }

    // MARK: - Remote control

    /// At launch, when it is on. It reads its devices from the Keychain and lists the skills and
    /// workflows, which are being read: it waits for them away from the main thread, and Ask is
    /// drawn meanwhile. (`reloadSettings` may be quicker.)
    private func startRemoteControl() {
        Task { [weak self, stores] in
            await Task.detached(priority: .userInitiated) { _ = stores.value }.value
            guard let self, self.settings.remoteControlEnabled, !self.remote.isOn else { return }
            self.remote.setEnabled(true)
        }
    }

    private func mirrorRemote() {
        // While remote control is on this runs every second.
        guard isVisible else { return }
        update(\.remoteStatus, to: remote.status)
        update(\.remoteDevices, to: remote.devices)
        update(\.remotePending, to: remote.pendingDevices)
        update(\.remoteWrongCodes, to: remote.pairingFailedAttempts)
        update(\.remotePairing, to: remote.pairing)
        update(\.remoteError, to: remote.lastError)
        update(\.remoteUnsaved, to: remote.changesUnsaved)
        update(\.remoteDevicesRefused, to: remote.savedStateRefused)
        update(\.remoteAudit, to: remote.audit.entries)
        update(\.remoteDeviceNews, to: remote.hasDeviceNews)
        update(\.remoteConnected, to: Set(remote.connected.values))
        update(\.remoteWatching, to: remote.watching)
        update(\.remoteAddresses, to: remote.connectionDetails)
        let until = remote.pairingLockedUntilMs
        let now = remote.nowMs()
        update(\.pairingLockedForSeconds, to: until > now ? Int((until - now + 999) / 1_000) : 0)
    }

    func setRemoteEnabled(_ on: Bool) {
        settings.remoteControlEnabled = on
        remote.setEnabled(on)
        mirrorRemote()
        // A paired device's task can wait for an unlock while the phone is in a pocket.
        if on { requestNotificationPermission() }
    }

    /// Opens a pairing offer; returns why it could not.
    func openPairing() -> String? {
        defer { mirrorRemote() }
        do {
            try remote.openPairing()
            return nil
        } catch {
            return String(describing: error)
        }
    }

    func cancelPairing() {
        remote.cancelPairing()
        mirrorRemote()
    }

    /// The offer's time left in whole seconds (0 when expired). Pure: the service's
    /// one-second tick drops an expired offer, and the sheet then shows that it ended.
    func pairingSecondsLeft() -> Int {
        guard let offer = remotePairing else { return 0 }
        let now = remote.nowMs()
        return offer.expiresAtMs > now ? Int((offer.expiresAtMs - now + 999) / 1_000) : 0
    }

    /// Goes on without the paired devices whose saved list cannot be used.
    func startRemoteAgainWithoutDevices() -> String? {
        remoteAction { try remote.startAgainWithoutDevices() }
    }

    func renameDevice(_ id: String, to name: String) -> String? {
        remoteAction { try remote.rename(deviceId: id, to: name) }
    }

    /// `report` hears why it could not, or `nil`; later when iOS has to ask for the owner first.
    func setPermissions(_ id: String, _ permissions: RemotePermissions, report: @escaping (String?) -> Void) {
        letDevice(id, report) { [remote] in try remote.setPermissions(deviceId: id, permissions) }
    }

    /// "Watch the screen layout" for a paired device (stored with the device).
    func setWatchScreen(_ id: String, _ on: Bool, report: @escaping (String?) -> Void) {
        letDevice(id, report) { [remote] in try remote.setWatchScreen(deviceId: id, on) }
    }

    func removeDevice(_ id: String) -> String? {
        remoteAction { try remote.revoke(deviceId: id) }
    }

    /// The owner confirms a device waiting for confirmation (its check string matched the
    /// one on the device they paired).
    func confirmDevice(_ id: String, report: @escaping (String?) -> Void) {
        letDevice(id, report) { [remote] in try remote.confirm(deviceId: id) }
    }

    /// At once when nobody has to be asked, so that a switch does not go back and forth.
    private func letDevice(_ id: String, _ report: @escaping (String?) -> Void, _ action: @escaping @MainActor () throws -> Void) {
        do {
            defer { mirrorRemote() }
            try action()
            report(nil)
        } catch RemoteControlError.notOwner {
            Task {
                do {
                    try await remote.asOwner(of: id, action)
                    report(nil)
                } catch {
                    report(String(describing: error))
                }
                mirrorRemote()
            }
        } catch {
            report(String(describing: error))
        }
    }

    /// The Remote control screen came up.
    func remoteControlSeen() {
        remote.devicesSeen()
    }

    private func remoteAction(_ action: () throws -> Void) -> String? {
        defer { mirrorRemote() }
        do {
            try action()
            return nil
        } catch {
            return String(describing: error)
        }
    }

    /// Categories no device can ever approve (from the core).
    let neverRemoteCategories: [RiskCategory] = (try? neverRemoteApprove()) ?? []

    // MARK: - Controlling another phone

    private func mirrorController() {
        guard isVisible else { return }
        update(\.controllerState, to: controller.state)
        update(\.controllerTimeline, to: controller.live.model.timeline)
    }

    /// The controller screen appeared: connect with the stored pairing, if any.
    func controllerActivate() {
        controller.activate()
        mirrorController()
    }

    /// The name this device gives a phone it pairs with, unless the owner types another
    /// (`UIDevice.current.name` reads "iPhone" without the device-name entitlement).
    var controllerDefaultDeviceName: String { controller.defaultDeviceName }

    /// Pairs with the phone at the typed address with the typed code under `name`; returns
    /// why not.
    func controllerPair(code: String, host: String, port: String, name: String? = nil) async -> String? {
        let address: RemotePhoneAddress
        switch RemotePhoneAddress.parse(host: host, port: port) {
        case .success(let parsed): address = parsed
        case .failure(let problem): return problem.description
        }
        return await controllerPair(code: Redacted(code), address: address, name: name)
    }

    /// Pairs with a phone found on this Wi-Fi (or the in-process one).
    func controllerPair(code: Redacted<String>, address: RemotePhoneAddress, name: String? = nil) async -> String? {
        defer { mirrorController() }
        do {
            try await controller.pair(code: code, address: address, name: name)
            return nil
        } catch {
            return String(describing: error)
        }
    }

    /// QA (playground only): opens a pairing offer on this phone and pairs the controller
    /// with it over the in-memory transport. The code is handed over in-process: it stays
    /// out of the accessibility tree (the pairing sheet labels it "Pairing code" on purpose).
    /// The new device then waits for the owner's Confirm on this phone's Remote control
    /// screen, like any other (the UI test taps that row).
    func controllerPairWithThisPhoneForQA(name: String? = nil) async -> String? {
        guard launch.playground else { return "Only in playground mode." }
        if !settings.remoteControlEnabled { setRemoteEnabled(true) }
        let offer: RemotePairingOffer
        do {
            offer = try remote.openPairing()
        } catch {
            mirrorRemote()
            return String(describing: error)
        }
        mirrorRemote()
        let failure = await controllerPair(code: offer.code, address: .inProcess, name: name)
        mirrorRemote()
        return failure
    }

    /// QA (playground only): what a camera would read off this phone's pairing sheet.
    func pairingPayloadForQA() -> String {
        guard launch.playground else { return "" }
        if !settings.remoteControlEnabled { setRemoteEnabled(true) }
        defer { mirrorRemote() }
        return (try? remote.openPairing())?.qrPayload.reveal() ?? ""
    }

    func controllerStart(_ text: String) -> String? { controllerAction { try controller.startTask(text) } }
    /// Runs a skill of the other phone, or opens its form when it asks for values.
    func controllerRunSkill(_ id: String) -> String? { controllerAction { try controller.runSkill(id) } }
    func controllerRunWorkflow(_ id: String) -> String? { controllerAction { try controller.runWorkflow(id) } }
    /// "Run" in that form. It says itself what keeps the skill from starting.
    func controllerRunForm(_ values: [String: String]) {
        controller.runForm(values)
        mirrorController()
    }
    func controllerCloseForm() {
        controller.closeForm()
        mirrorController()
    }
    func controllerStop() -> String? { controllerAction { try controller.stop() } }
    /// Answers the question `requestId`, the one the owner saw when they tapped.
    func controllerAnswer(approved: Bool, to requestId: UInt64) -> String? {
        controllerAction { try controller.answer(approved: approved, to: requestId) }
    }
    func controllerWatch(_ on: Bool) -> String? {
        controllerAction {
            if on {
                try controller.startWatching()
            } else {
                try controller.stopWatching()
            }
        }
    }

    func controllerReconnect() {
        controller.reconnect()
        mirrorController()
    }

    /// Connects to the paired phone at the address the owner typed.
    func controllerReconnect(host: String, port: String) -> String? {
        switch RemotePhoneAddress.parse(host: host, port: port) {
        case .success(let address):
            controller.reconnect(at: address)
            mirrorController()
            return nil
        case .failure(let problem):
            return problem.description
        }
    }

    /// The text of a task that did not reach the other phone, for the composer.
    func controllerTakeReturnedTask() -> String? {
        defer { mirrorController() }
        return controller.takeReturnedTask()
    }

    func controllerDisconnect() {
        controller.disconnect()
        mirrorController()
    }

    func controllerForget() {
        controller.forget()
        mirrorController()
    }

    /// The owner says the phone showed this device's check string when they confirmed it.
    func controllerCheckMatched() {
        controller.confirmCheckMatched()
        mirrorController()
    }

    private func controllerAction(_ action: () throws -> Void) -> String? {
        defer { mirrorController() }
        do {
            try action()
            return nil
        } catch {
            return String(describing: error)
        }
    }

    /// QA: the device of `seedRemoteDevice` starts a task.
    func seededDeviceStarts(_ text: String) {
        do {
            try seededRemote?.send(.startTask(text: text))
        } catch {
            remoteError = "The QA device could not start a task: \(error)"
        }
    }

    /// QA: pairs "Test Mac" in-process over the in-memory transport and confirms it, as the
    /// owner would after comparing the check strings (playground only; the confirm step's
    /// own UI test confirms through the Remote control screen instead).
    private func seedRemoteDevice() {
        Task { @MainActor [weak self] in
            guard let self, self.remote.isOn else { return }
            guard (self.remote.devices).isEmpty else { return }
            do {
                let offer = try self.remote.openPairing()
                let seeded = try await InProcessRemote.pair(code: offer.code, name: "Test Mac", over: self.memoryTransport,
                                                           random: SecureRandomSource())
                self.seededRemote = seeded
                // The hub keeps the device (pending) once its first frame arrives, which can
                // be just after the client says it is connected.
                var confirmed = false
                for _ in 0..<500 where !confirmed {
                    if let id = seeded.deviceId, self.remote.pendingDevices.contains(where: { $0.device.id == id }) {
                        try self.remote.confirm(deviceId: id)
                        confirmed = true
                    } else {
                        try await Task.sleep(for: .milliseconds(10))
                    }
                }
                if !confirmed { self.remoteError = "The QA device paired but could not be confirmed." }
            } catch {
                self.remoteError = "The QA device could not pair: \(error)"
            }
            self.mirrorRemote()
        }
    }

    // MARK: - Apps

    var appAccess: [AppAccess] { appDirectory.apps }

    /// The apps a skill's form lists; `named`: those the skill names.
    func skillAppChoices(_ named: [String]) -> [AppAccess] { AppAccess.forSkill(appAccess, naming: named) }

    func name(ofApp bundleId: String) -> String { appDirectory.name(of: bundleId) }

    /// The list depends on the settings (trust levels, Connections) and the tools: made again after
    /// every change of either, a tenth of a millisecond.
    private func refreshAppDirectory() {
        update(\.appDirectory, to: AppDirectory(settings: settings, knownApps: coordinator.knownApps, tools: toolSpecs,
                                               coreDeniedApps: coreDeniedApps))
    }

    /// How a run ended, in the owner's words.
    func outcomeText(_ summary: String) -> String { OwnerText.outcome(summary, appName: name(ofApp:)) }

    // MARK: - Away mode

    func requestAway() {
        awayPhase = away.request()
    }

    func acknowledgeAway() {
        away.acknowledge()
        settings.awayAcknowledged = true
        awayPhase = away.phase
    }

    func dismissAwayExplanation() {
        away.dismissExplanation()
        awayPhase = away.phase
    }

    func exitAway() {
        away.exit()
        awayPhase = away.phase
    }

    func setAwayProximity(_ on: Bool) {
        away.setProximity(on)
        settings.awayProximity = on
    }

    /// Voice's scene, from the scene phase (RootView). `.inactive` (a permission alert,
    /// Control Centre, Notification Centre, the App Switcher) is covered: the microphone
    /// keeps listening so the stop words work, but a hands-free request starts nothing and
    /// gets no reply, no answer is read, and a push-to-talk exchange already open goes on to
    /// its row. `.background`: nothing listens.
    func voiceSceneChanged(_ phase: ScenePhase) {
        switch phase {
        case .active: voice.setScene(.active)
        case .inactive: voice.setScene(.inactive)
        case .background: voice.setScene(.background)
        @unknown default: voice.setScene(.inactive)
        }
    }

    /// Scene phase changes (RootView): the screen is put back whenever Jarvis is not active;
    /// schedules are checked when it comes back.
    func sceneBecameActive(_ active: Bool) {
        // The approval sheet's screenshot is drawn only while Jarvis is in front
        // (`approvalPreview(for:)` reads this). It is captured and held while Jarvis is in
        // the background: when Jarvis asks, the target app is in front, and the owner is on
        // the way to the sheet. It goes when the question is resolved or the phone locks.
        appIsActive = active
        if active {
            reloadSettings()
            settingsGate.saveAgain()
            update(\.rulesUnsaved, to: settingsGate.unsavedMessage)
            followProblem()
            away.appReturnedToForeground()
            checkSchedules()
            // An NWListener often fails while the app is suspended: listen again.
            if remote.ensureListening() { mirrorRemote() }
            controller.cameToFront()
            watchRunner(true)
            refreshNotificationAccess()
            phoneModelsBecameActive()
            // The owner may have been in Settings and changed what iOS allows.
            Task { await readToolSpecs() }
            setupBecameActive()
        } else {
            away.appLeftForeground()
            watchRunner(false)
        }
        update(\.awayPhase, to: away.phase)
    }

    private func appWillTerminate() {
        phoneTest.closing()
        away.appWillTerminate()
        awayPhase = away.phase
    }

    // MARK: - Notifications

    /// Asks for notification permission while Jarvis is in front, where the system can show
    /// the alert (once per launch; the system itself asks only once). Called when the owner
    /// turns on remote control or listening behind other apps, or saves a workflow with a Notify
    /// step.
    private func requestNotificationPermission() {
        Task { await askForNotifications() }
    }

    /// The same, and back when the owner has answered: before the first task begins, and from
    /// the button in Setup. Never in playground mode (UI tests must not meet a system alert).
    func askForNotifications() async {
        guard !launch.playground, !askedForNotifications,
              UIApplication.shared.applicationState == .active else { return }
        askedForNotifications = true
        notificationAccess = await NotificationPermission.request()
    }

    /// Reads the permission again (the owner may have changed it in Settings).
    private func refreshNotificationAccess() {
        guard !launch.playground else { return }
        Task { @MainActor [weak self] in
            let access = await NotificationPermission.current()
            self?.update(\.notificationAccess, to: access)
        }
    }

    // MARK: - The owner's rules

    /// Reads the rules again while they could not be read (the app became active, or
    /// protected data became available after the first unlock).
    func reloadSettings() {
        if settingsGate.refresh() {
            takeSettings()
            mirrorSettingsProblem()
            setupSettingsLoaded()
        }
        if [skills.reloadIfBlocked(), workflows.reloadIfBlocked()].contains(true) { refreshSkills(); refreshWorkflows() }
        readModelsIfBlocked()
        mirrorSettingsProblem()
        Task { await waitingRequests.load() }
    }

    /// A restored backup has replaced the rules file, and the gate has read it.
    func settingsReplaced() {
        takeSettings()
        mirrorSettingsProblem()
    }

    /// What the gate has read becomes what the app works with.
    private func takeSettings() {
        let loaded = settingsGate.settings
        if rules != loaded { rules = loaded }
        // Remote control follows the rules file both ways.
        if settings.remoteControlEnabled != remote.isOn {
            remote.setEnabled(settings.remoteControlEnabled)
            mirrorRemote()
        }
        away.applySaved(acknowledged: settings.awayAcknowledged, proximity: settings.awayProximity)
    }

    /// "I have reviewed my rules" after a damaged rules file was set aside.
    func acknowledgeRulesReview() {
        settingsGate.acknowledgeReview()
        mirrorSettingsProblem()
    }

    private func mirrorSettingsProblem() {
        update(\.settingsProblem, to: settingsGate.refusal)
        let needsReview = if case .damaged? = settingsGate.problem { true } else { false }
        update(\.settingsNeedReview, to: needsReview)
        followProblem()
    }

    // MARK: - Data

    /// Shows what a task, a workflow or an earlier launch left in the files. In the background it
    /// waits until Jarvis can be seen.
    func refresh() async {
        guard isVisible else {
            refreshWhenVisible = true
            return
        }
        let number = refreshes.begin()
        // The days on the list are days of this zone.
        let zone = TimeZone.current
        let shown = zone == activityZone && !activity.isEmpty ? history : nil
        let offers = Self.demoTasks(launch)
        let news = await Task.detached(priority: .userInitiated) { [coordinator, stores] in
            await ScreenNews(coordinator: coordinator, skills: stores.value.skills, workflows: stores.value.workflows,
                             shown: shown, offers: offers)
        }.value
        // Another one that began later has shown more already.
        guard refreshes.shows(number) else { return }
        activityZone = zone
        update(\.history, to: news.history)
        if let activity = news.activity { update(\.activity, to: activity) }
        update(\.suggestions, to: news.suggestions)
        update(\.memory, to: news.memory)
        refreshSkills()
        refreshWorkflows()
        mirrorRemote()
        refreshStorage()
        await readToolSpecs()
        // Takes longest and only Activity shows it: the rest does not wait for it.
        let (promotable, names) = await Task.detached(priority: .userInitiated) { [promotableTasks, stores] in
            let skills = stores.value.skills.skills
            let found = promotableTasks.find(in: news.history, memoryJSON: news.memoryJSON, routines: news.memory.flows, skills: skills)
            return (found, LearnedTaskNames.make(news.memory.flows, tasks: found, history: news.history, skills: skills))
        }.value
        guard refreshes.isShown(number) else { return }
        update(\.promotableFlows, to: promotable)
        update(\.learnedNames, to: names)
    }

    /// What Ask offers in playground mode; `nil` elsewhere (it offers past tasks).
    private static func demoTasks(_ launch: LaunchOptions) -> [String]? {
        launch.playground ? ["Turn off Wi-Fi", "Delete my account"] : nil
    }

    /// What the owner should know about Jarvis's own files (`StorageCard`).
    private func refreshStorage() {
        guard isVisible else { return }
        let notices = SetAsideNotices(paths: paths).unseen()
        update(\.setAsideNotices, to: notices)
        let problems = coordinator.storageProblems + [scheduler.problem].compactMap { $0 }
        update(\.storageProblems, to: problems)
    }

    /// "OK" on the notices about damaged files. One that cannot be saved comes back at the
    /// next launch.
    func acknowledgeSetAside() {
        try? SetAsideNotices(paths: paths).markSeen(setAsideNotices)
        setAsideNotices = []
    }

    /// Looks for the runner and the model; Apps shows what it finds. `byTouch` ("Check again"):
    /// also outside this phone, where iOS asks about the local network the first time. Without a
    /// touch such an address waits until the owner has said so once.
    func checkConnections(byTouch: Bool = false) async {
        if launch.playground {
            runnerStatus = .reachable("A demo phone, for trying things out")
            modelStatus = .reachable("A scripted model, for trying things out")
            return
        }
        let addresses = (settings.modelBackend == .openAICompatible ? [settings.modelBaseURL] : [])
            + (settings.runnerKind == .jarvis ? [] : [settings.runnerBaseURL])
        if byTouch, !addresses.allSatisfy({ ThisPhone.has($0) }) { settings.localNetworkAsked = true }
        async let runner = lookAtRunner()
        async let model = lookAtModelStatus()
        _ = await (runner, model)
    }

    /// Whether Jarvis may connect to `address` now without making iOS ask the owner something.
    func mayLook(at address: String) -> Bool {
        ThisPhone.has(address) || settings.localNetworkAsked
    }

    /// One look at the runner the owner chose (`.unknown`: it is not on this phone, and the owner
    /// has not said yet that Jarvis may look there).
    func lookAtRunner() async -> RunnerReadiness {
        if settings.runnerKind == .jarvis { return showRunner(await ownRunnerWatch.look()) }
        update(\.runnerReadiness, to: .unknown)
        guard mayLook(at: settings.runnerBaseURL) else {
            update(\.runnerStatus, to: .unknown)
            return .unknown
        }
        // An answer that comes after the owner chose another runner or typed another address is
        // not about that one.
        let asked = settings.runnerBaseURL
        let found = await ConnectionProbe().runner(asked)
        guard settings.runnerKind != .jarvis, settings.runnerBaseURL == asked else { return .unknown }
        update(\.runnerStatus, to: found)
        return found.isReachable ? .ready : .notRunning
    }

    /// One look at the model the owner chose: one on this phone is looked up, a server is asked
    /// (`.unknown`: it is not on this phone, and the owner has not said yet that Jarvis may look
    /// there).
    @discardableResult
    func lookAtModelStatus() async -> ConnectionStatus {
        let mayAsk = settings.modelBackend != .openAICompatible || mayLook(at: settings.modelBaseURL)
        // As with the runner: an answer about the server before a change is dropped.
        let asked = settings
        let found = mayAsk ? await modelConnection(ConnectionProbe()) : .unknown
        if settings.modelBackend == asked.modelBackend, settings.onDeviceModel == asked.onDeviceModel,
           settings.modelBaseURL == asked.modelBaseURL { update(\.modelStatus, to: found) }
        return modelStatus
    }

    /// One look is one cheap authenticated request: the runner proved the key and answered.
    private var ownRunnerWatch: RunnerWatch {
        RunnerWatch(probe: { [ownRunner] in _ = try await ownRunner.frontBundleId() })
    }

    /// While Jarvis is in front it keeps looking for its own runner, so a runner that comes up
    /// is found without a touch and one that went is noticed. While a task runs it looks until
    /// it has found the runner once; the task talks to the runner itself.
    private func watchRunner(_ on: Bool) {
        runnerWatch?.cancel()
        runnerWatch = nil
        guard on, !launch.playground else { return }
        let watch = ownRunnerWatch
        guard settings.runnerKind == .jarvis else {
            runnerWatch = Task { await watch.showItself() }
            return
        }
        runnerWatch = Task { [weak self] in
            await watch.run(
                skip: { [weak self] in await self?.usesRunner ?? true },
                report: { [weak self] in await self?.showRunner($0) }
            )
        }
    }

    /// A task or the phone test talks to the runner itself.
    private var usesRunner: Bool { isRunning || phoneTestState.isRunning }

    /// Shows what a look at Jarvis's own runner found, and returns it as the owner is told it.
    @discardableResult
    private func showRunner(_ found: RunnerReadiness) -> RunnerReadiness {
        guard settings.runnerKind == .jarvis else { return found }
        var kept = settings
        let readiness = kept.know(found, on: phoneVersion)
        // Rules that cannot be read are never replaced, and nobody has changed one here.
        if settingsProblem == nil { update(\.settings, to: kept) }
        update(\.runnerReadiness, to: readiness)
        setup.list.note(RunnerCheck.state(readiness), for: .runner)
        let status: ConnectionStatus = switch readiness {
        case .unknown: .unknown
        case .ready: .reachable(readiness.explanation)
        case .neverStarted, .notRunning, .silent, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .iOSUpdated, .failing:
            .unreachable(readiness.title)
        }
        update(\.runnerStatus, to: status)
        return readiness
    }

    func setTrust(_ level: TrustLevelOption, for bundleId: String, name: String? = nil) {
        settings.setTrust(level, for: bundleId, name: name)
    }

    /// Adds a catalog app at its suggested level.
    func addApp(_ app: KnownApp) {
        settings.addApp(app.bundleId, name: app.name, level: app.suggestedTrust ?? .guarded)
    }

    func addApp(bundleId: String, name: String) {
        settings.addApp(bundleId, name: name, level: .guarded)
    }
}

/// The UIKit side of Away mode. The screen is the one of the app's window scene
/// (`UIScreen.main` is deprecated); without a scene, brightness reads 1 and writes nothing.
@MainActor
final class UIKitAwayDisplay: AwayDisplay {
    private var screen: UIScreen? {
        UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first?.screen
    }

    var brightness: Double {
        get { screen.map { Double($0.brightness) } ?? 1 }
        set { screen?.brightness = CGFloat(min(max(newValue, 0), 1)) }
    }

    var isIdleTimerDisabled: Bool {
        get { UIApplication.shared.isIdleTimerDisabled }
        set { UIApplication.shared.isIdleTimerDisabled = newValue }
    }

    var isProximityMonitoringEnabled: Bool {
        get { UIDevice.current.isProximityMonitoringEnabled }
        set { UIDevice.current.isProximityMonitoringEnabled = newValue }
    }
}
