import ActivityKit
import AVFoundation
import Foundation
import UIKit
import UserNotifications
import JarvisKit

// iOS behind `BackgroundRunning` (JarvisKit/Background): the audio session, the seconds at the
// switch to the background, the notifications and the Live Activity. They decide nothing.
// Mac-only: not compiled on Linux.

/// The app's one `AVAudioSession` and the silence that keeps Jarvis running. Only
/// `AudioSessionCoordinator` uses it: voice and staying awake both go through the coordinator.
///
/// Mode `.default`, not `.voiceChat`: that mode is for calls (it applies the system's voice
/// processing and call-style gain, and on iOS changes how other audio is mixed and routed);
/// Jarvis's echo rule does not depend on it — the core ignores what it hears while it speaks and
/// for a tail after, and anything contained in what it just said.
final class SystemAudioSession: AudioSessionPort, @unchecked Sendable {
    private struct PlayerRefused: LocalizedError {
        var errorDescription: String? { "the silent player did not start" }
    }

    private let stream: AsyncStream<AudioSystemEvent>
    private let sink: AsyncStream<AudioSystemEvent>.Continuation
    private var observers: [NSObjectProtocol] = []
    /// Guards `player`: the coordinator's calls and the notifications come on different threads.
    private let lock = NSLock()
    private var player: AVAudioPlayer?

    init() {
        (stream, sink) = AsyncStream.makeStream(of: AudioSystemEvent.self)
        let center = NotificationCenter.default
        let sink = sink
        observers.append(center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { note in
            guard let info = note.userInfo,
                  let raw = info[AVAudioSessionInterruptionTypeKey] as? UInt,
                  let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            switch type {
            case .began:
                sink.yield(.interruptionBegan)
            case .ended:
                let options = AVAudioSession.InterruptionOptions(rawValue: info[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
                sink.yield(.interruptionEnded(shouldResume: options.contains(.shouldResume)))
            @unknown default:
                break
            }
        })
        observers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { note in
            let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt)
                .flatMap(AVAudioSession.RouteChangeReason.init(rawValue:))
            switch reason {
            case .oldDeviceUnavailable:
                // Headphones unplugged: speech must not carry on out of the speaker.
                sink.yield(.routeChanged)
                sink.yield(.outputChanged)
            case .newDeviceAvailable:
                sink.yield(.outputChanged)
            default:
                // Also what Jarvis's own change of the category causes: only a look.
                sink.yield(.silenceStopped)
            }
        })
        observers.append(center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil) { _ in
            sink.yield(.servicesReset)
        })
    }

    deinit {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
    }

    func events() -> AsyncStream<AudioSystemEvent> { stream }

    func setCategory(_ category: AudioSessionConfiguration.Category, options: AudioSessionConfiguration.Options) throws {
        var system: AVAudioSession.CategoryOptions = []
        if options.contains(.mixWithOthers) { system.insert(.mixWithOthers) }
        if options.contains(.duckOthers) { system.insert(.duckOthers) }
        if options.contains(.defaultToSpeaker) { system.insert(.defaultToSpeaker) }
        if options.contains(.allowBluetoothA2DP) { system.insert(.allowBluetoothA2DP) }
        let name: AVAudioSession.Category = switch category {
        case .playback: .playback
        case .playAndRecord: .playAndRecord
        }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(name, mode: .default, options: system)
        // Otherwise iOS mutes haptics and system sounds, the listening cue among them, as long
        // as the microphone is on.
        if category == .playAndRecord { try? session.setAllowHapticsAndSystemSoundsDuringRecording(true) }
    }

    func activate() throws {
        let session = AVAudioSession.sharedInstance()
        // A call that only rings (shown as a banner), or that the owner declines, then does not
        // take the session away. Only a wish: without it everything works as before.
        try? session.setPrefersNoInterruptionsFromSystemAlerts(true)
        try session.setActive(true)
    }

    func deactivate() throws {
        try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// Always a new player: one that lost its output, or lived through a restart of the audio
    /// service, may never sound again.
    func startSilence() throws {
        try lock.withLock {
            player?.stop()
            let new = try AVAudioPlayer(data: Self.silence, fileTypeHint: AVFileType.wav.rawValue)
            new.numberOfLoops = -1
            player = new
            guard new.play() else { throw PlayerRefused() }
        }
    }

    func stopSilence() {
        lock.withLock {
            player?.stop()
            player = nil
        }
    }

    var isPlayingSilence: Bool { lock.withLock { player?.isPlaying ?? false } }
    var silencePosition: TimeInterval { lock.withLock { player?.currentTime ?? 0 } }

    var isOtherAudioPlaying: Bool { AVAudioSession.sharedInstance().isOtherAudioPlaying }

    /// Ten seconds of silence as a WAV file in memory (8 kHz, 16 bit, one channel: the least
    /// work for the audio hardware's driver; 160 kB), played over and over. Longer than the
    /// second between two looks at `silencePosition`, which must not find the sound once round
    /// and at the same place.
    private static let silence: Data = {
        let seconds = 10
        let rate: UInt32 = 8_000
        let bytesPerSample: UInt16 = 2
        let samples = Data(count: seconds * Int(rate) * Int(bytesPerSample))
        var wav = Data()
        func text(_ s: String) { wav.append(contentsOf: s.utf8) }
        func number<T: FixedWidthInteger>(_ n: T) { withUnsafeBytes(of: n.littleEndian) { wav.append(contentsOf: $0) } }
        text("RIFF")
        number(UInt32(36 + samples.count))
        text("WAVEfmt ")
        number(UInt32(16)) // length of the format block
        number(UInt16(1)) // PCM
        number(UInt16(1)) // channels
        number(rate)
        number(rate * UInt32(bytesPerSample)) // bytes a second
        number(bytesPerSample) // bytes of one frame
        number(bytesPerSample * 8) // bits of one sample
        text("data")
        number(UInt32(samples.count))
        return wav + samples
    }()
}

/// `beginBackgroundTask`. iOS closes an app that keeps one past its time, so it is always
/// given back when the time is up.
@MainActor
final class SystemBackgroundTime: BackgroundTimePort {
    private var tasks: [Int: UIBackgroundTaskIdentifier] = [:]
    private var last = 0

    func begin(expired: @escaping @MainActor () -> Void) -> Int? {
        last += 1
        let id = last
        let task = UIApplication.shared.beginBackgroundTask(withName: "Jarvis run") { [weak self] in
            // iOS calls this on the main thread and waits for it.
            MainActor.assumeIsolated {
                expired()
                self?.end(id)
            }
        }
        guard task != .invalid else { return nil }
        tasks[id] = task
        return id
    }

    func end(_ id: Int) {
        guard let task = tasks.removeValue(forKey: id) else { return }
        UIApplication.shared.endBackgroundTask(task)
    }
}

/// Jarvis's own notifications. Without the owner's permission nothing is posted, and it is not
/// asked for here (`NotificationPermission`). A tap opens Jarvis, and an approval is a touch on
/// its sheet. The only button there is stops a run that is about to begin.
struct SystemNotices: NoticePort {
    /// The button Stop, and the kind of notification that has it.
    static let stop = "jarvis.stop"
    /// Which run it stops: a random id.
    static let run = "run"

    /// At launch: iOS shows the button of a kind it knows. No unlock is asked for it, and Jarvis
    /// does not come to the front.
    static func announceStop() {
        let button = UNNotificationAction(identifier: stop, title: "Stop", options: [])
        UNUserNotificationCenter.current().setNotificationCategories([
            UNNotificationCategory(identifier: stop, actions: [button], intentIdentifiers: [], options: []),
        ])
    }

    /// What this Jarvis posts carries its mark, so it can take that back and leave what a Jarvis
    /// before it had to say. (Under one identifier for both, iOS would replace the one with the
    /// other.)
    private static let launch = UUID().uuidString

    private static func identifier(_ notice: OwnerNotice) -> String { "\(notice.identifier).\(launch)" }

    func showsBanners() async -> Bool {
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        return settings.authorizationStatus == .authorized && settings.alertSetting == .enabled && settings.alertStyle != .none
    }

    func post(_ notice: OwnerNotice, after delay: Duration, stops run: String?) async {
        guard await NotificationPermission.current() == .allowed else { return }
        let content = UNMutableNotificationContent()
        content.body = notice.text
        content.sound = notice.makesSound ? .default : nil
        if let run {
            content.categoryIdentifier = Self.stop
            content.userInfo = [Self.run: run]
        }
        let trigger = delay > .zero
            ? UNTimeIntervalNotificationTrigger(timeInterval: TimeInterval(max(1, delay.components.seconds)), repeats: false)
            : nil
        // The same identifier replaces the one before, shown or waiting.
        try? await UNUserNotificationCenter.current()
            .add(UNNotificationRequest(identifier: Self.identifier(notice), content: content, trigger: trigger))
    }

    func takeBack(_ notice: OwnerNotice) async {
        Self.remove([Self.identifier(notice)])
    }

    func remove(_ notice: OwnerNotice) async {
        // Its own by name: one that iOS is about to show stands in neither list.
        Self.remove([Self.identifier(notice)])
        Self.remove(await Self.present().filter { $0.hasPrefix(notice.identifier) })
    }

    private static func remove(_ identifiers: [String]) {
        guard !identifiers.isEmpty else { return }
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: identifiers)
        center.removeDeliveredNotifications(withIdentifiers: identifiers)
    }

    /// The identifiers of all of Jarvis's notifications, waiting and shown.
    private static func present() async -> [String] {
        let center = UNUserNotificationCenter.current()
        let waiting: [String] = await withCheckedContinuation { answer in
            center.getPendingNotificationRequests { answer.resume(returning: $0.map(\.identifier)) }
        }
        let shown: [String] = await withCheckedContinuation { answer in
            center.getDeliveredNotifications { answer.resume(returning: $0.map(\.request.identifier)) }
        }
        return waiting + shown
    }
}

/// Taps on Jarvis's notifications, and on Stop where one has it.
///
/// With completion handlers, not `async`: UIKit wants its answer on the main thread, and an
/// `async` delegate method may give it on another one.
final class NoticeTaps: NSObject, UNUserNotificationCenterDelegate {
    private let opened: @MainActor @Sendable () -> Void
    private let stopped: @MainActor @Sendable (_ run: String) -> Void

    init(opened: @escaping @MainActor @Sendable () -> Void, stopped: @escaping @MainActor @Sendable (_ run: String) -> Void) {
        (self.opened, self.stopped) = (opened, stopped)
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                withCompletionHandler completionHandler: @escaping () -> Void) {
        let opened = opened
        let stopped = stopped
        let isStop = response.actionIdentifier == SystemNotices.stop
        let run = response.notification.request.content.userInfo[SystemNotices.run] as? String
        nonisolated(unsafe) let done = completionHandler
        DispatchQueue.main.async {
            MainActor.assumeIsolated { if isStop { stopped(run ?? "") } else { opened() } }
            done()
        }
    }

    /// Jarvis is in front: its own screen shows what most notifications would say.
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler(OwnerNotice.showsInFront(notification.request.identifier) ? [.banner, .list, .sound] : [])
    }
}

/// The Live Activity through ActivityKit.
final class SystemRunActivity: RunActivityPort, @unchecked Sendable {
    /// The controller calls one thing at a time; the lock is for the compiler's sake as much
    /// as for ours.
    private let lock = NSLock()
    private var current: Activity<JarvisActivityAttributes>?

    /// How many iOS shows now, without those that have ended (QA).
    static var up: Int {
        Activity<JarvisActivityAttributes>.activities.filter { $0.activityState == .active || $0.activityState == .stale }.count
    }

    func removeAll() async {
        lock.withLock { current = nil }
        for activity in Activity<JarvisActivityAttributes>.activities {
            await activity.end(nil, dismissalPolicy: .immediate)
        }
    }

    /// Throws when the owner has them off for Jarvis in Settings, and from the background.
    func start(run: String, since: Date, _ state: RunActivityState, staleAfter: Duration) async throws {
        let activity = try Activity.request(
            attributes: JarvisActivityAttributes(run: run, startedAt: since),
            content: Self.content(state, staleAfter: staleAfter), pushType: nil
        )
        lock.withLock { current = activity }
    }

    /// iOS drops it without an error while Jarvis runs behind other apps only because it plays
    /// sound; the activity stays true without it (`staleAfter`).
    func update(_ state: RunActivityState, staleAfter: Duration) async {
        let activity = lock.withLock { current }
        await activity?.update(Self.content(state, staleAfter: staleAfter))
    }

    func end(_ state: RunActivityState, dismissAfter: Duration) async {
        let activity = lock.withLock { () -> Activity<JarvisActivityAttributes>? in
            defer { current = nil }
            return current
        }
        let policy: ActivityUIDismissalPolicy = dismissAfter > .zero
            ? .after(Date(timeIntervalSinceNow: TimeInterval(dismissAfter.components.seconds)))
            : .immediate
        await activity?.end(Self.content(state, staleAfter: nil), dismissalPolicy: policy)
    }

    private static func content(_ state: RunActivityState,
                                staleAfter: Duration?) -> ActivityContent<JarvisActivityAttributes.ContentState> {
        let phase: JarvisActivityAttributes.ContentState.Phase = switch state.phase {
        case .working: .working
        case .resting: .resting
        case .cooling: .cooling
        case .needsOK: .needsOK
        case .needsUnlock: .needsUnlock
        case .needsYou: .needsYou
        case .done: .done
        case .stopped: .stopped
        case .failed: .failed
        }
        return ActivityContent(
            state: .init(phase: phase, step: state.step, maxSteps: state.maxSteps, appName: state.appName),
            staleDate: staleAfter.map { Date(timeIntervalSinceNow: TimeInterval($0.components.seconds)) }
        )
    }
}
