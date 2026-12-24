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
        let setup = SetupService(
            checks: launch.playground ? SetupFixture.checks(launch.setupFixture) : makeReadinessChecks(),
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
        setup.onChange = { [weak self] in self?.objectWillChange.send() }
        return setup
    }

    /// At launch (`init`).
    func startSetup() {
        center.observe { [weak self] event in
            guard let self else { return }
            self.setup.taskEvent(event)
            if case .sessionRefused(let session, _) = event, session.text == self.askedText { self.unstartedText = session.text }
        }
        // Rules that cannot be read say nothing about the first run either.
        if settingsProblem == nil { setup.openAtLaunch() }
        setupBecameActive()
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
        setup.openAtLaunch()
    }

    // MARK: - The checks

    /// In the order they are fixed and shown.
    private func makeReadinessChecks() -> [any ReadinessCheck] {
        [
            RunnerCheck(read: { [weak self] in await self?.lookAtRunner() ?? .unknown },
                        start: { [weak self] in self?.settings.localNetworkAsked = true }),
            RoomCheck(model: { [weak self] in await self?.modelNeeds() }, room: { PhoneReadings.room() }),
            ModelCheck(read: { [weak self] in await self?.lookAtModel() ?? .none },
                       start: { [weak self] in self?.settings.localNetworkAsked = true }),
            InstallationCheck(end: { AppModel.installationEnd }),
            NotificationsCheck(read: { await NotificationPermission.current() },
                               ask: { [weak self] in await self?.askForNotifications() }),
            BackgroundCheck(read: { PhoneReadings.background() }),
            VoiceCheck(read: { VoiceAdapters.readiness() }, ask: { _ = await VoiceAdapters.authorize() }),
            LocalNetworkCheck(read: { [weak self] in await self?.localNetwork() ?? .notUsed }),
            AwayCheck(explained: { [weak self] in await self?.settings.awayAcknowledged ?? false }),
            // [native tools] checks
        ]
    }

    /// The model the settings name.
    private func lookAtModel() async -> ModelReadiness {
        guard mayLook(at: settings.modelBaseURL) else { return .connectedNotTried }
        if await modelServerAnswers() { return .connectedAnswers }
        // Nobody connected one: what is missing is a model on this phone.
        guard settings.modelBaseURL == JarvisSettings().modelBaseURL else { return .connectedSilent }
        return localModelsBuiltIn() ? .none : .noEngine
    }

    /// What a model on this phone will take, before one is chosen: a download of 2 to 3 GB, of
    /// which the larger number counts. `nil` with a model the owner connected.
    private func modelNeeds() async -> ModelNeeds? {
        switch await lookAtModel() {
        case .connectedAnswers, .connectedSilent, .connectedNotTried: nil
        default: ModelNeeds(storage: 3_000_000_000, memory: nil)
        }
    }

    private func localNetwork() -> LocalNetworkReadiness {
        guard settings.remoteControlEnabled else { return .notUsed }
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
    func missingBeforeStart(_ origin: TaskOrigin) async -> ReadinessBlock? {
        // The owner may leave Jarvis right after Start: it goes on looking, and then begins.
        background.keepAlive.set(.look, true)
        defer { background.keepAlive.set(.look, false) }
        if let block = await setup.list.block(for: .task) { return block }
        // The first task: iOS's question about notifications is answered before the task begins,
        // so it never lies over the screen that Jarvis reads. Only after a touch on this phone;
        // not for a spoken request that was just confirmed, which has to start within seconds.
        if origin == .owner, voicePhase == .idle { await askForNotifications() }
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
