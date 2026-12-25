import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// Setup: what Jarvis needs before it can work, read from this phone, the first run, and the
/// notices before the installation ends. The checks only look; whatever makes iOS ask the owner
/// something is reached from `tapped(_:of:)` or from a start by touch.
extension AppModel {
    /// The end of this installation. It cannot change while Jarvis runs: installing it again
    /// ends it.
    nonisolated static let installationEnd = Installation.end()

    /// What the first task should find in Settings: this phone's version, or the demo phone's.
    private var phoneVersion: PhoneVersion {
        launch.playground
            ? PhoneVersion(DemoPhone.version.split(separator: ".").compactMap { Int($0) })
            : PhoneVersion(ProcessInfo.processInfo.operatingSystemVersion)
    }

    func makeSetup() -> SetupService {
        SetupService(
            checks: launch.playground ? makePlaygroundChecks() : makeReadinessChecks(),
            // Tests of the other screens start past the first run.
            progress: launch.firstRun ? settings.setupProgress : SetupProgress(phase: .finished),
            phone: phoneVersion,
            isBusy: { [weak self] in self?.center.isBusy ?? true },
            // `watchRunner` looks for Jarvis's own runner for as long as Jarvis is in front.
            watchedElsewhere: { [weak self] in
                guard let self, !self.launch.playground, self.settings.runnerKind == .jarvis else { return [] }
                return [.runner]
            },
            save: { [weak self] progress in
                guard let self, self.launch.firstRun else { return }
                self.settings.setupProgress = progress
            }
        )
    }

    /// At launch (`init`).
    func startSetup() {
        center.observe { [weak self] event in
            guard let self else { return }
            self.setup.taskEvent(event)
            switch event {
            case .sessionStarted, .workflowStarted: self.askedText = nil
            case .sessionRefused(let session, _): self.didNotStart(session.origin, session.unasked)
            case .workflowRefused(let slot, _): self.didNotStart(slot.origin, slot.unasked)
            default: break
            }
        }
        // Rules that cannot be read say nothing about the first run either. A phone test that goes
        // on after a start in its middle comes first.
        if settingsProblem == nil, !phoneTestState.isShown { setup.openAtLaunch() }
        setupBecameActive()
    }

    /// Something is missing, and the card on Ask says what. Nothing may lie over it: the result
    /// of the run before goes ("Run again"), and typed words are back in the field. (What a paired
    /// device, a schedule or an automation could not start changes nothing on this screen: the
    /// owner may be reading a result. A step of a workflow that runs is told on the workflow's
    /// own screen.)
    private func didNotStart(_ origin: TaskOrigin, _ unasked: UnaskedRun?) {
        guard !origin.isRemote, origin.workflow == nil, unasked == nil || unasked == .siri else { return }
        if let words = askedText { unstartedText = words }
        askedText = nil
        if showingRun { dismissRun() }
        if showingWorkflowRun { dismissWorkflowRun() }
    }

    /// Jarvis is in front (again): the owner may have changed something in the Settings app.
    func setupBecameActive() {
        Task { @MainActor [weak self] in
            await self?.setup.becameActive()
            await self?.planInstallationReminders()
        }
    }

    /// The saved rules became readable (`reloadSettings`): so did the place in the first run.
    func setupSettingsLoaded() {
        guard launch.firstRun, settingsProblem == nil else { return }
        setup.restore(settings.setupProgress)
        if !phoneTestState.isShown { setup.openAtLaunch() }
    }

    // MARK: - The checks

    /// In the order they are fixed and shown.
    private func makeReadinessChecks() -> [any ReadinessCheck] {
        [
            RunnerCheck(read: { [weak self] in await self?.lookAtRunner() ?? .unknown },
                        start: { [weak self] in self?.settings.localNetworkAsked = true }),
            RoomCheck(model: { [weak self] in await self?.modelNeeds() ?? .elsewhere }, room: { PhoneReadings.room() }),
            makeModelCheck(),
            InstallationCheck(end: { AppModel.installationEnd }),
            NotificationsCheck(read: { await NotificationPermission.current() },
                               ask: { [weak self] in await self?.askForNotifications() }),
            BackgroundCheck(read: { PhoneReadings.background() }),
            makeCallsCheck(),
            BackupCheck(last: { [weak self] in await self?.setup.progress.lastBackup.map { Date(timeIntervalSince1970: TimeInterval($0)) } }),
            VoiceCheck(read: { VoiceAdapters.readiness() }, ask: { _ = await VoiceAdapters.authorize() }),
            ConnectionsCheck(read: { [weak self] in await self?.connectionPermissions() ?? [:] }),
            LocalNetworkCheck(read: { [weak self] in await self?.localNetwork() ?? .notUsed }),
            AwayCheck(explained: { [weak self] in await self?.settings.awayAcknowledged ?? false }),
        ]
    }

    /// The fixture's, all of them; with `-jarvis-model-needed` the scripted models of the model
    /// screen decide about the model, so that getting one can be tried out. The button on the page
    /// about calls works as in the app itself.
    private func makePlaygroundChecks() -> [any ReadinessCheck] {
        SetupFixture.checks(launch.setupFixture, column: setupColumn).map { check -> any ReadinessCheck in
            switch check.id {
            case .model where launch.modelNeeded: return makeModelCheck()
            case .calls: return makeCallsCheck { await check.look().isReady }
            default: return check
            }
        }
    }

    private func makeCallsCheck(otherwise: @escaping @Sendable () async -> Bool = { false }) -> CallsCheck {
        CallsCheck(areBanners: { [weak self] in
            if await self?.setup.progress.callsAreBanners == true { return true }
            return await otherwise()
        })
    }

    private func makeModelCheck() -> ModelCheck {
        ModelCheck(read: { [weak self] in await self?.lookAtModel() ?? .none }, start: { [weak self] in await self?.fixModel() })
    }

    /// The model the owner chose: one on this phone is looked up, a server is asked, once the
    /// owner has said that Jarvis may look there.
    private func lookAtModel() async -> ModelReadiness {
        if let readiness = phoneModels.readiness(for: settings) { return readiness }
        switch await lookAtModelStatus() {
        case .reachable:
            modelNetworkIsRefused = false
            return .connectedAnswers
        case .unreachable:
            modelNetworkIsRefused = await PhoneReadings.isLocalNetworkRefused(at: settings.modelBaseURL)
            return modelNetworkIsRefused ? .connectedRefused : .connectedSilent
        case .unknown:
            return .connectedNotTried
        }
    }

    private func modelNeeds() -> ModelNeeds { phoneModels.needs(for: settings) }

    /// The button of the model's line where Jarvis does it itself.
    private func fixModel() async {
        if let id = phoneModels.pausedDownload(for: settings) {
            guard await getModel(id) else {
                // Mobile data is asked about, and a refusal explained, on the model screen.
                modelScreen.mobileData = nil
                setupPage = .model
                return
            }
        } else if settings.modelBackend == .openAICompatible {
            // The look that follows brings up iOS's question about the local network.
            settings.localNetworkAsked = true
        }
    }

    /// Something about the models on this phone changed (`mirrorModels`).
    func setupModelsChanged() {
        guard !launch.playground || launch.modelNeeded, let readiness = phoneModels.readiness(for: settings) else { return }
        setup.list.note(ModelCheck.state(readiness), for: .model)
    }

    /// iOS's permission for every connection the owner switched on.
    private func connectionPermissions() async -> [ConnectionGroup: ConnectionPermission] {
        var found: [ConnectionGroup: ConnectionPermission] = [:]
        for group in ConnectionGroup.allCases where settings.connections.isOn(group) {
            found[group] = await native.ports.permissions.state(of: group)
        }
        return found
    }

    /// What the model on the owner's network says about it, then what Remote control does.
    private func localNetwork() -> LocalNetworkReadiness {
        let hasModelThere = settings.modelBackend == .openAICompatible && LocalNetwork.has(settings.modelBaseURL)
        if hasModelThere, modelNetworkIsRefused { return .refused }
        guard settings.remoteControlEnabled else {
            guard hasModelThere else { return .notUsed }
            return switch modelStatus {
            case .reachable: .modelAnswers
            case .unreachable: .modelSilent
            case .unknown: .modelNotTried
            }
        }
        switch remote.status {
        case .off: return .notUsed
        case .starting: return .starting
        case .listening: return .working
        // kDNSServiceErr_PolicyDenied (-65570): what a listener meets when the owner said no.
        case .failed(let why): return why.contains("PolicyDenied") || why.contains("-65570") ? .refused : .failing
        case .storeProblem: return .failing
        }
    }

    // MARK: - Starting a task

    /// What a task lacks, looked at before every start, whoever asked for it (`TaskCenter`).
    func missingBeforeStart(_ origin: TaskOrigin, unasked: UnaskedRun?) async -> ReadinessBlock? {
        // The owner may leave Jarvis right after Start: it goes on looking, and then begins.
        background.keepAlive.set(.look, true)
        defer { background.keepAlive.set(.look, false) }
        if let block = await setup.list.block(for: .task) { return block }
        // The first task: iOS's question about notifications is answered before the task begins,
        // so it never lies over the screen that Jarvis reads. Only after a touch on this phone (a
        // schedule or an automation would wait for an answer that nobody gives); not for a spoken
        // request that was just confirmed, which has to start within seconds.
        if origin == .owner, unasked == nil, voicePhase == .idle { await askForNotifications() }
        return nil
    }

    // MARK: - What the owner taps

    /// The button of a notice or of a line on the Setup page.
    func tapped(_ action: SetupAction, of check: ReadinessCheckID?) {
        switch action.kind {
        case .page(let page) where page == .firstRun:
            setupPage = nil
            setup.resume()
        case .page(let page):
            setupPage = page
        case .systemSettings:
            let page = check == .notifications ? UIApplication.openNotificationSettingsURLString : UIApplication.openSettingsURLString
            if let url = URL(string: page) { UIApplication.shared.open(url) }
        case .systemQuestion, .work, .lookAgain:
            guard let check else { return }
            Task { await setup.list.act(on: check) }
        }
    }

    /// "I have read it" under the page about Away mode: remembered, and Away mode stays off.
    func awayRead() {
        acknowledgeAway()
        Task { await setup.list.look(at: [.away]) }
    }

    /// The first task of the first run.
    func startTryIt() {
        runAgain(TryIt.task, skill: nil)
    }

    /// The microphone was tapped while something is known to be missing: nothing is recorded for
    /// a task that could not start, the notice on Ask says why. A microphone iOS has not asked
    /// about yet is no reason: this touch is what brings the question up.
    func voiceIsBlocked() -> Bool {
        guard let block = setup.report.knownBlock(for: .voice) else { return false }
        if block.missing.count == 1, block.missing[0].id == .voice, block.action.kind == .systemQuestion { return false }
        setup.startWasBlocked(for: .voice)
        return true
    }

    // MARK: - The end of the installation

    /// Plans the two notices anew: after a renewal the old ones would be wrong. Never asks
    /// whether it may; without permission there are none, and the card on Ask says it.
    private func planInstallationReminders() async {
        guard !launch.playground else { return }
        await InstallationReminders.plan(Installation.reminders(end: Self.installationEnd, now: Date(), calendar: .current))
    }
}

private extension KeepAlive.Reason {
    /// Jarvis looks at what a task needs before it begins.
    static let look = KeepAlive.Reason("look")
}
