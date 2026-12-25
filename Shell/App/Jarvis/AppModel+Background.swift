import Foundation
import SwiftUI
import UIKit
import UserNotifications
import JarvisKit

// The app's side of running in the background (JarvisKit's `BackgroundRunning`), of the Live
// Activity's Stop and of what the controls and the Lock Screen widget open.

/// Launch arguments of `BackgroundUITests` (with `-jarvis-playground` only).
enum BackgroundQA {
    private static let arguments = Set(ProcessInfo.processInfo.arguments)
    /// `-jarvis-background-qa`: the run view and the approval sheet show in words what keeps
    /// Jarvis awake and what the Live Activity was told, with a button that presses its Stop.
    static let isOn = arguments.isSuperset(of: ["-jarvis-playground", "-jarvis-background-qa"])
    /// `-jarvis-real-background`: with the phone's own audio session, Live Activity and
    /// background time instead of simulated ones. (Notifications stay simulated: a UI test must
    /// not meet the permission alert.)
    static let usesThePhone = isOn && arguments.contains("-jarvis-real-background")
}

/// What `AppModel` keeps for the extension below.
@MainActor
final class BackgroundLinks {
    var noticeTaps: NoticeTaps?
    var opening = AskOpening()
    let clock = SystemMonotonicClock()
    /// Playground: everything the Live Activity was told, and the notifications.
    var told: SimulatedRunActivity?
    var notices: SimulatedNotices?
    /// The run whose Stop the QA button presses.
    var qaRun = ""
}

extension AppModel {
    // MARK: - Set-up

    static func makeAudioSession(_ launch: LaunchOptions) -> AudioSessionCoordinator {
        let simulated = launch.playground && !BackgroundQA.usesThePhone
        return AudioSessionCoordinator(port: simulated ? SimulatedAudioSession() as any AudioSessionPort : SystemAudioSession())
    }

    func makeBackground() -> BackgroundRunning {
        let simulated = launch.playground && !BackgroundQA.usesThePhone
        if launch.playground {
            links.told = SimulatedRunActivity(passingOnTo: simulated ? nil : SystemRunActivity())
            links.notices = SimulatedNotices()
        }
        let ports = BackgroundPorts(
            audio: audioSession,
            time: simulated ? SimulatedBackgroundTime() as any BackgroundTimePort : SystemBackgroundTime(),
            notices: links.notices ?? SystemNotices() as any NoticePort,
            activity: links.told ?? SystemRunActivity() as any RunActivityPort
        )
        return BackgroundRunning(center: center, ports: ports, settings: { [weak self] in self?.settings ?? JarvisSettings() },
                                 stopRun: { [weak self] in self?.stop() },
                                 workflowNotified: { [weak self] in self?.workflowRunner.progress?.notes.isEmpty == false },
                                 model: phoneModels.runtime, away: away)
    }

    /// At the end of `init`.
    func startBackground() {
        // Until the first scene phase comes. A Shortcut or the Live Activity's Stop can start
        // Jarvis in the background, and then there is no scene to report one. Voice too: it would
        // take itself for being in front and switch the microphone on, which iOS refuses there.
        let phase: ScenePhase = switch UIApplication.shared.applicationState {
        case .active: .active
        case .inactive: .inactive
        case .background: .background
        @unknown default: .inactive
        }
        backgroundSceneChanged(phase)
        voiceSceneChanged(phase)
        background.onStartsAt = { [weak self] in self?.startsAt = $0 }
        if launch.gallery.startsSoon { startsAt = Date.now + 60 }
        background.start()
        if !launch.playground {
            let taps = NoticeTaps(opened: { [weak self] in self?.noticeTapped() },
                                  stopped: { [weak self] in self?.background.stop(run: $0) })
            links.noticeTaps = taps
            UNUserNotificationCenter.current().delegate = taps
            SystemNotices.announceStop()
        }
        // Every change comes from where it is made: the broker's next question, the settings'
        // `didSet`, `mirrorVoice`.
        background.questionChanged()
        if BackgroundQA.isOn {
            background.activity.onChange = { [weak self] in self?.mirrorBackgroundQA() }
            background.keepAlive.onChange = { [weak self] in self?.mirrorBackgroundQA() }
            mirrorBackgroundQA()
        }
    }

    /// From RootView (`BackgroundScene`).
    func backgroundSceneChanged(_ phase: ScenePhase) {
        switch phase {
        case .active: background.setScene(.front)
        case .inactive: background.setScene(.covered)
        case .background: background.setScene(.background)
        @unknown default: background.setScene(.covered)
        }
        followAskOpening()
    }

    // MARK: - From the lock screen

    /// Stop on the Live Activity of `run` (`StopRunIntent`).
    func stopFromLiveActivity(run: String) async {
        await background.stopAndSettle(run: run)
    }

    /// The owner tapped one of Jarvis's notifications: what it is about is on the screen of
    /// what runs, a question as its sheet, also one they had put aside.
    private func noticeTapped() {
        if awayPhase != .off { exitAway() }
        showWhatRuns()
        bringQuestionBack()
    }

    private func showWhatRuns() {
        if center.workflow != nil {
            covers.show(.workflow)
        } else if center.session != nil {
            covers.show(.task)
        }
    }

    // MARK: - The controls and the Lock Screen widget

    func openAsk(_ target: AskTarget) {
        switch target {
        case .type: open(.type)
        case .talk: open(.talk)
        }
    }

    /// Every link that iOS hands to Jarvis: a backup file another app hands over, the widget's,
    /// or the answer of a Shortcut that a run waits for. Anything else does nothing, and no
    /// link starts a task or answers a question (`LinkEntryTests` reads these lines); a file
    /// only opens the restore sheet.
    func opened(url: URL) {
        if url.isFileURL { openBackup(url) } else if let entry = AskEntry(url: url) { open(entry) } else { native.returns.receive(url) }
    }

    private func open(_ entry: AskEntry) {
        if awayPhase != .off { exitAway() }
        links.opening.opened(entry, atMs: links.clock.nowMs())
        followAskOpening()
        guard links.opening.isOpen else { return }
        // Listening that cannot start in time: the owner types.
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: AskOpening.patience)
            self?.followAskOpening()
        }
    }

    /// Takes the step an opened entry waits for, once everything it needs is there.
    func followAskOpening() {
        guard links.opening.isOpen else { return }
        let scripted = launch.playground && launch.voiceScripted || launch.scriptedTalk != nil
        let now = AskOpening.Now(isBusy: center.isBusy, isInFront: background.keepAlive.scene == .front,
                                 mayListen: scripted || VoiceAdapters.isAuthorized, voiceIsReady: voice.canPushToTalk)
        switch links.opening.next(now, atMs: links.clock.nowMs()) {
        case nil:
            return
        case .showRun?:
            showWhatRuns()
        case .type?:
            showAsk()
            askWantsKeyboard = true
        case .listen?:
            showAsk()
            if voicePhase != .listening { toggleTalk() }
        }
    }

    /// Ask, without the result of the last run or an open choice over it.
    func showAsk() {
        skillChoice = nil
        if showingRun { dismissRun() }
        if showingWorkflowRun { dismissWorkflowRun() }
        askOpenings += 1
    }

    // MARK: - QA

    private func mirrorBackgroundQA() {
        let reasons = background.keepAlive.reasons.map(\.name).sorted().joined(separator: ",")
        var line = "awake=\(background.keepAlive.state.rawValue) for=\(reasons.isEmpty ? "nothing" : reasons)"
            + " activity=\(links.told?.now.history.joined(separator: " > ") ?? "")"
        if BackgroundQA.usesThePhone {
            let notices = (links.notices?.now.alerts ?? []).map(\.identifier).joined(separator: ",")
            line += " up=\(SystemRunActivity.up) notices=\(notices.isEmpty ? "none" : notices)"
        }
        backgroundQA = line
    }

    /// Presses the Live Activity's Stop, through its intent, as iOS does: of the run that goes
    /// on, or again of the one stopped last.
    func pressStopOnTheActivity() {
        links.qaRun = background.currentRun ?? links.qaRun
        let intent = StopRunIntent(run: links.qaRun)
        Task { _ = try? await intent.perform() }
    }
}

/// What RootView passes on: the scene, the Lock Screen widget's link, and Ask when a control or
/// the widget opened it.
struct BackgroundScene: ViewModifier {
    @EnvironmentObject private var model: AppModel
    @Environment(\.scenePhase) private var scenePhase
    @Binding var tab: AppTab

    func body(content: Content) -> some View {
        content
            // From the first phase on: staying awake, the question's notification, the Live Activity.
            .onChange(of: scenePhase, initial: true) { _, phase in model.backgroundSceneChanged(phase) }
            .onOpenURL { model.opened(url: $0) }
            // `initial`: a control may have started Jarvis, before this view was there.
            .onChange(of: model.askOpenings, initial: true) { _, count in
                if count > 0 { tab = .ask }
            }
    }
}

/// The background UI tests' line, on the run view and the approval sheet; nothing without
/// their launch argument.
struct BackgroundQALine: View {
    @EnvironmentObject private var model: AppModel
    /// Part of the identifiers: the run view stays behind the sheet.
    var place: String

    var body: some View {
        if BackgroundQA.isOn {
            HStack(spacing: Theme.gapSmall) {
                Text(model.backgroundQA)
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textTertiary)
                    .lineLimit(2)
                    .accessibilityIdentifier("background.qa.\(place)")
                Button("Stop (activity)") { model.pressStopOnTheActivity() }
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textSoft)
                    .frame(minHeight: Theme.minTarget)
                    .accessibilityIdentifier("background.qa.\(place).stop")
            }
        }
    }
}
