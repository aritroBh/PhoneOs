import Foundation
import JarvisCore

/// What the app gives `BackgroundRunning`: the thin adapters to iOS, or their simulated twins
/// (tests, playground mode).
public struct BackgroundPorts {
    public var audio: AudioSessionCoordinator
    public var time: any BackgroundTimePort
    public var notices: any NoticePort
    public var activity: any RunActivityPort

    public init(audio: AudioSessionCoordinator, time: any BackgroundTimePort, notices: any NoticePort,
                activity: any RunActivityPort) {
        self.audio = audio
        self.time = time
        self.notices = notices
        self.activity = activity
    }
}

/// Everything Jarvis does so that a run goes on, and is seen, while another app is in front:
/// it keeps Jarvis awake (`KeepAlive`), tells the owner when a run begins or ends there and when
/// a question waits (`OwnerNotices`) and shows the run in the Live Activity
/// (`RunActivityController`).
///
/// It follows what is true, not a count of what began and ended: on every event of a run, on
/// every change of the open question and on every beat it asks `TaskCenter` and the broker
/// what there is now. So however a run ends (done, stopped, failed, not started, its task
/// cancelled), and also if an event were ever missed, nothing keeps Jarvis awake a beat
/// longer than something runs.
@MainActor
public final class BackgroundRunning {
    public let keepAlive: KeepAlive
    public let activity: RunActivityController
    private let audio: AudioSessionCoordinator
    private let notices: OwnerNotices
    private let center: TaskCenter
    private let settings: @MainActor () -> JarvisSettings
    private let stopRun: @MainActor () -> Void
    private let workflowNotified: @MainActor () -> Bool
    /// The model on this phone.
    private let model: (any RunningModel)?
    private let clock: any MonotonicClock

    private var tracker = RunActivityTracker()
    /// When the run that `tracker` names ended.
    private var endedAtMs: UInt64 = 0
    /// The question the owner was notified about.
    private var notifiedQuestion: Int?
    /// The run whose owner was asked to swipe a notification away: once is enough.
    private var bannerRun: String?
    private var observer: UUID?

    /// `settings`: read at every use, the owner may change them in the middle of a run.
    /// `stopRun`: the app's Stop (the workflow with its task, or the task). `workflowNotified`:
    /// whether the workflow that ran last had a Notify step carried out. `model`: hears that the
    /// microphone is open and that no run goes on, and says when it rests. `beats`: whether the
    /// one-second beat runs by itself (tests drive it).
    public init(center: TaskCenter, ports: BackgroundPorts, settings: @escaping @MainActor () -> JarvisSettings,
                stopRun: @escaping @MainActor () -> Void, workflowNotified: @escaping @MainActor () -> Bool = { false },
                model: (any RunningModel)? = nil, clock: any MonotonicClock = SystemMonotonicClock(), beats: Bool = true) {
        self.center = center
        self.model = model
        self.settings = settings
        self.stopRun = stopRun
        self.workflowNotified = workflowNotified
        self.clock = clock
        audio = ports.audio
        notices = OwnerNotices(port: ports.notices)
        keepAlive = KeepAlive(audio: ports.audio, time: ports.time, notices: notices, clock: clock, beats: beats)
        activity = RunActivityController(port: ports.activity, clock: clock)
        keepAlive.onBeat = { [weak self] in
            self?.follow()
            self?.activity.tick()
        }
    }

    /// At launch: takes away what a Jarvis that was closed in the middle of a run left behind
    /// (nothing runs now), then follows what runs. That it was interrupted, or how the last run
    /// ended, may stay to be read until Jarvis is opened.
    public func start() {
        guard observer == nil else { return }
        observer = center.observe { [weak self] event in self?.taskEvent(event) }
        center.beforeLeaving = { [keepAlive] in await keepAlive.silencePlays() }
        Task { [audio] in await audio.start() }
        activity.isOn = settings().liveActivity
        activity.start()
        notices.remove(.needsYourOK)
        notices.remove(.started)
        notices.remove(.inTheWay)
        if keepAlive.scene != .background {
            notices.remove(.interrupted)
            tell(nil)
        }
        follow()
    }

    // MARK: - What is reported

    public func setScene(_ scene: AppScene) {
        keepAlive.setScene(scene)
        if scene == .background, !center.isBusy { model?.rest() }
        followQuestion()
        guard scene == .front else { return }
        activity.cameToFront()
        tell(nil)
    }

    /// The broker's open question changed.
    public func questionChanged() { follow() }

    /// The owner changed a setting.
    public func settingsChanged() {
        if activity.isOn != settings().liveActivity { activity.isOn = settings().liveActivity }
        follow()
    }

    /// Stop on the Live Activity of `run`. Nothing is stopped when that run is over (pressed
    /// twice, or on an activity iOS has not taken away yet), also when another one runs now.
    /// Returns whether it stopped something.
    @discardableResult
    public func stop(run: String) -> Bool {
        guard center.isBusy, tracker.run == run, tracker.ended == nil else { return false }
        stopRun()
        return true
    }

    /// How long the result of a run stays although its Stop is pressed again: one tap can arrive
    /// twice, a tenth of a second apart (`docs/research/iphone/live-activity-free.md`), an owner
    /// may press twice, and the run can end in between.
    static let resultStays: Duration = .seconds(5)

    /// `stop(run:)`, then waits until that run has ended and iOS has been told, at most `limit`
    /// (iOS gives a button's action about 30 seconds). iOS may have started Jarvis only for this
    /// button, after it had closed it: it suspends Jarvis again as soon as the action returns,
    /// and the activity left behind would stay up.
    ///
    /// The button of a run that is over is still there when iOS dropped the end. Its activity
    /// goes then, and what runs now gets its own: for a button iOS listens to Jarvis as in front.
    public func stopAndSettle(run: String, within limit: Duration = .seconds(5)) async {
        let stopped = stop(run: run)
        let hasJustEnded = tracker.run == run && tracker.ended != nil
            && clock.nowMs() &- endedAtMs < Self.resultStays.wholeMilliseconds
        if !stopped, !hasJustEnded { activity.cameToFront() }
        let deadline = ContinuousClock.now + limit
        while (stopped && currentRun == run) || !activity.isSettled, ContinuousClock.now < deadline {
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    /// The run that Stop on the Live Activity would stop now.
    public var currentRun: String? { tracker.ended == nil ? tracker.run : nil }

    // MARK: - Following

    private func taskEvent(_ event: TaskCenter.Event) {
        let before = tracker
        tracker.apply(event, maxSteps: Int(settings().clampedMaxSteps))
        if tracker.run != before.run { tell(.started) }
        if before.ended == nil, tracker.ended != nil { endedAtMs = clock.nowMs() }
        if before.ended == nil, let end = tracker.ended.flatMap(OwnerNotice.end) {
            // A workflow that told the owner something itself and went to its end needs no more:
            // a second notification would cover the owner's own words.
            let toldItself = if case .workflowFinished = event { end == .done && workflowNotified() } else { false }
            tell(toldItself ? nil : end)
        }
        if case .session(_, .update(.effectCompleted(.act, .actResult(let result)))) = event { followBanner(result) }
        follow()
    }

    /// What a command came to: a notification that does not go away by itself is in the way, or
    /// it is not any more.
    private func followBanner(_ result: RunnerResult) {
        if result.failure == .bannerStays {
            guard bannerRun != tracker.run else { return }
            bannerRun = tracker.run
            tell(.inTheWay)
        } else if result.ok {
            notices.remove(.inTheWay)
        }
    }

    /// One notification about the run itself, while Jarvis is behind another app or the phone is
    /// locked: that it began there, then how it ended. It goes when Jarvis is opened, when the
    /// next run begins, and with `nil`.
    private func tell(_ news: OwnerNotice?) {
        for old in OwnerNotice.ofARun where old != news { notices.remove(old) }
        guard let news, keepAlive.scene == .background else { return }
        // Siri starts the task while Jarvis is still on its way to the front.
        notices.post(news, after: news == .started ? KeepAlive.wakeGrace : .zero)
    }

    private func follow() {
        let asking = center.broker.pending != nil
        if let model { Task { [audio] in model.setMicrophoneOpen(await audio.isListening) } }
        // The model gives its memory back first, then the sound stops: iOS suspends Jarvis then.
        if !center.isBusy, keepAlive.scene == .background { model?.rest() }
        keepAlive.set(.run, center.isBusy)
        keepAlive.set(.question, asking)
        keepAlive.set(.unlock, tracker.awaitingUnlock && center.isBusy)
        followQuestion()
        guard let run = tracker.run, let state = tracker.state(asking: asking, appName: appName, pause: model?.pause) else { return }
        // A stop takes the question away before the run has ended. What the activity showed stays
        // until then: "Working" in between would tell the owner that the stop did not work.
        if center.isStopping, tracker.ended == nil { return }
        activity.show(state, for: run, since: tracker.startedAt)
    }

    /// One notification per question, while Jarvis is behind another app or the phone is
    /// locked. Jarvis under Control Centre is still where the owner is.
    private func followQuestion() {
        let question = keepAlive.scene == .background ? center.broker.pending?.id : nil
        guard question != notifiedQuestion else { return }
        notifiedQuestion = question
        if question == nil {
            notices.remove(.needsYourOK)
        } else {
            notices.post(.needsYourOK)
        }
    }

    private var appName: String? {
        let settings = settings()
        guard settings.liveActivityAppName, let id = tracker.bundleId else { return nil }
        return RunActivityState.name(ofApp: id, settings: settings, knownApps: center.coordinator.knownApps)
    }
}
