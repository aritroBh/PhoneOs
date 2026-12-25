import Foundation
import Synchronization

// iOS suspends an app seconds after another one comes to the front, and driving another app is
// what Jarvis does. An app that plays sound is not suspended, so Jarvis plays silence, for as
// long as something needs it to run and not longer (docs/ARCHITECTURE.md, *Background running
// and Live Activity*).

/// Where Jarvis is on the screen.
public enum AppScene: Sendable, Equatable {
    /// In front, nothing over it.
    case front
    /// Under Control Centre, Notification Centre, the App Switcher or a system alert.
    case covered
    /// Another app is in front, or the phone is locked.
    case background
}

/// The seconds iOS gives an app that has just left the front (`beginBackgroundTask`).
@MainActor
public protocol BackgroundTimePort: AnyObject {
    /// Asks for them; `nil` when iOS refuses. `expired` is called when they are used up: the
    /// adapter has given them back by then.
    func begin(expired: @escaping @MainActor () -> Void) -> Int?
    func end(_ id: Int)
}

/// Keeps iOS from suspending Jarvis while there is a reason to run, and says so when that
/// failed.
///
/// - **On before Jarvis leaves the front.** `silencePlays(within:)`: Apple asks apps to start
///   their sound in front, and may refuse it from behind another app. A run waits for it before
///   it does the first thing that can bring another app forward.
/// - **On only for a reason.** `set(_:_:)` holds and drops reasons; the first one claims the
///   audio session (`AudioClaim.stayingAwake`), and `linger` after the last one it is given
///   back. While nothing needs it there is no timer, no sound and no session. Other features
///   that must keep Jarvis running add a `Reason` of their own.
/// - **The seconds iOS grants on request** (`BackgroundTimePort`) are held all the time Jarvis
///   is not in front. They cover the switch to the background, where the session may still be
///   changing hands (voice stops listening at that moment), and a loss of the sound that nobody
///   reports: with them Jarvis has about half a minute to get it back, without them iOS
///   suspends it after some 5 seconds (`docs/research/iphone/audio-keepalive.md`).
/// - **An interruption** (a call, Siri, another app) takes the session. It is claimed again when
///   the interruption ends, when Jarvis comes to the front, and every `retry` until then,
///   because iOS does not promise to report the end.
/// - **Suspended after all.** A suspended app cannot say so. While Jarvis is in the background
///   a notification waits `noticeAfter` ahead and is moved on as long as Jarvis runs, so iOS
///   itself shows it when Jarvis no longer does. If Jarvis wakes before that and finds that it
///   was suspended, it posts it at once. Either way the owner is told once, until Jarvis is
///   opened or nothing needs it any more.
@MainActor
public final class KeepAlive {
    /// Why Jarvis must go on running.
    public struct Reason: Hashable, Sendable, CustomStringConvertible {
        public let name: String
        public init(_ name: String) { self.name = name }
        public var description: String { name }

        /// A task or a workflow runs.
        public static let run = Reason("run")
        /// A question to the owner is open.
        public static let question = Reason("question")
        /// The run waits for the owner to unlock the phone.
        public static let unlock = Reason("unlock")
        /// The phone test runs (docs/PHONE-TEST.md).
        public static let phoneTest = Reason("phone_test")
    }

    public enum State: String, Sendable, Equatable {
        /// Nothing needs Jarvis to run.
        case off
        /// The silence plays.
        case on
        /// Something needs it, but the audio session is not Jarvis's now; it is claimed again.
        case interrupted
    }

    /// How long Jarvis stays awake after the last reason went: the end of a run is still
    /// written down and shown (the history, the Live Activity, the notifications), and a
    /// workflow's next step finds the session in place.
    public static let linger: Duration = .seconds(3)
    /// Between two tries to get the session back. iOS suspends Jarvis about half a minute
    /// after the sound is lost (the seconds it holds), so this gives some fifteen tries; right
    /// after an alarm or a call the first ones can fail.
    public static let retry: Duration = .seconds(2)
    /// How old the granted seconds get while the silence plays, before they are given back and
    /// asked for again. By Apple's code their clock stands still until the sound is lost; no
    /// phone has shown that yet, and this way at least 20 of the 30 are always left. In that
    /// order: iOS counts all requests of an app as one, and a second one beside the first
    /// brings no new time.
    public static let renewEvery: Duration = .seconds(10)
    /// How far ahead the notification waits; moved on every `noticeEvery`. A minute: Jarvis
    /// runs for up to about half a minute without the sound, so a short interruption is over
    /// before the owner is told of it.
    public static let noticeAfter: Duration = .seconds(60)
    static let noticeEvery: Duration = .seconds(20)
    /// How long a run waits for the silence before it leaves the front. Switching the session on
    /// takes some hundredths of a second, with wireless headphones it can take much longer; the
    /// run goes on then, and the granted seconds cover the rest.
    public static let startLimit: Duration = .seconds(1)
    /// After waking, before the notification is posted: when it is the owner who opened
    /// Jarvis, it is in front by then and there is nothing to tell.
    static let wakeGrace: Duration = .seconds(2)

    public private(set) var reasons: Set<Reason> = []
    public private(set) var state: State = .off
    public private(set) var scene: AppScene = .front
    /// The suspensions noticed since something needed Jarvis to run.
    var suspensions: Int { watch.check().count }
    /// iOS had suspended Jarvis, and let it go on within the last minute.
    var hasJustWokenUp: Bool {
        suspensions != suspensionsSeen || wokeAtMs.map { clock.nowMs() &- $0 < Self.justWoken.wholeMilliseconds } ?? false
    }
    private static let justWoken: Duration = .seconds(60)
    /// Called on every beat while Jarvis stays awake, after the beat's own work.
    public var onBeat: (@MainActor () -> Void)?
    /// Called when `state` or `reasons` changed.
    public var onChange: (@MainActor () -> Void)?

    private let audio: AudioSessionCoordinator
    private let time: any BackgroundTimePort
    private let notices: OwnerNotices
    private let clock: any MonotonicClock
    private let watch: SuspensionWatch
    private let beats: Bool

    private var lingerUntilMs: UInt64 = 0
    private var retryAtMs: UInt64 = 0
    private var working = false
    private var workAgain = false
    private var timer: StrictTimer?
    private var reader: Task<Void, Never>?
    /// The seconds iOS granted, and when they were asked for.
    private var granted: (id: Int, atMs: UInt64)?
    /// When the waiting notification is due and when it is moved on, while one waits.
    private var waiting: (dueMs: UInt64, moveAtMs: UInt64)?
    /// The owner was told (or iOS did it): not again before Jarvis was opened, be it halfway.
    private var told = false
    /// A suspension was found; the owner is told at this time unless Jarvis is in front.
    private var tellAtMs: UInt64?
    private var suspensionsSeen = 0
    private var wokeAtMs: UInt64?

    /// `beats`: whether the one-second beat runs by itself (tests call `beat()`).
    public init(audio: AudioSessionCoordinator, time: any BackgroundTimePort, notices: OwnerNotices,
                clock: any MonotonicClock = SystemMonotonicClock(), beats: Bool = true) {
        self.audio = audio
        self.time = time
        self.notices = notices
        self.clock = clock
        self.watch = SuspensionWatch(clock: clock)
        self.beats = beats
        let events = audio.events()
        reader = Task { @MainActor [weak self] in
            for await event in events {
                guard let self else { return }
                self.audioChanged(event)
            }
        }
    }

    deinit {
        timer?.cancel()
        reader?.cancel()
    }

    // MARK: - What is reported

    /// Holds or drops `reason` (saying the same again changes nothing).
    public func set(_ reason: Reason, _ on: Bool) {
        guard on != reasons.contains(reason) else { return }
        let before = reasons
        if on { reasons.insert(reason) } else { reasons.remove(reason) }
        if before.isEmpty {
            retryAtMs = 0
            watch.start()
            suspensionsSeen = 0
            startBeating()
        } else if reasons.isEmpty {
            lingerUntilMs = clock.nowMs() &+ Self.linger.wholeMilliseconds
            // What the notification would say is no longer true.
            (tellAtMs, told) = (nil, false)
        }
        // Started by a schedule or a paired device while another app is in front: iOS may
        // suspend Jarvis again before the silence plays.
        holdTime()
        follow()
        onChange?()
    }

    /// Returns as soon as the silence plays or nothing needs it, at the latest after `limit`.
    public func silencePlays(within limit: Duration = KeepAlive.startLimit) async {
        let deadline = clock.nowMs() &+ limit.wholeMilliseconds
        while isNeeded, state != .on, clock.nowMs() < deadline, !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(10))
        }
    }

    public func setScene(_ new: AppScene) {
        guard new != scene else { return }
        scene = new
        // The notification goes, also when Jarvis is opened only halfway: the next suspension is
        // told again.
        if new != .background { (tellAtMs, told) = (nil, false) }
        if new == .front { retryAtMs = 0 }
        // Already when covered: the App Switcher comes before the background, and once there
        // iOS may leave no time to ask.
        holdTime()
        follow()
    }

    /// One beat (a second): the timer calls it while Jarvis stays awake, tests call it.
    public func beat() {
        let now = clock.nowMs()
        let suspensions = watch.check().count
        if suspensions != suspensionsSeen {
            suspensionsSeen = suspensions
            wokeUp(now)
        }
        if let tell = tellAtMs, now >= tell {
            tellAtMs = nil
            if scene == .background, !told, !reasons.isEmpty {
                // The waiting one stayed for the case that iOS suspends Jarvis again; it may have
                // come due in these seconds.
                let isShown = waiting.map { now >= $0.dueMs } ?? false
                (waiting, told) = (nil, true)
                if !isShown { notices.post(.interrupted) }
            }
        }
        holdTime()
        follow()
        onBeat?()
    }

    private func audioChanged(_ event: AudioSessionCoordinator.Event) {
        switch event {
        case .interruptionBegan(let ended), .lost(let ended):
            guard ended.contains(.stayingAwake) else { return }
            retryAtMs = clock.nowMs() &+ Self.retry.wholeMilliseconds
            // Before `holdTime`: without the silence the granted seconds are all there is, and
            // they are not given back for new ones.
            if state == .on, isNeeded {
                state = .interrupted
                onChange?()
            }
            holdTime()
        case .interruptionEnded:
            retryAtMs = 0
        case .routeChanged:
            return
        }
        follow()
    }

    // MARK: - Following

    /// Something needs Jarvis awake, or did until a moment ago.
    private var isNeeded: Bool { !reasons.isEmpty || clock.nowMs() < lingerUntilMs }

    /// Brings the waiting notification and the audio session in line with what is needed.
    private func follow() {
        followNotice()
        workAgain = true
        guard !working else { return }
        working = true
        Task { @MainActor [weak self] in
            while let self, self.workAgain {
                self.workAgain = false
                await self.followAudio()
            }
            self?.working = false
        }
    }

    private func followAudio() async {
        await audio.setInFront(scene == .front)
        await audio.check()
        // What is needed is asked anew after every wait: it may have changed meanwhile.
        let held = await audio.holds(.stayingAwake)
        if isNeeded, !held, clock.nowMs() >= retryAtMs {
            do {
                try await audio.claim(.stayingAwake)
            } catch {
                retryAtMs = clock.nowMs() &+ Self.retry.wholeMilliseconds
            }
        } else if !isNeeded, held {
            await audio.release(.stayingAwake)
        }
        let holds = await audio.holds(.stayingAwake)
        if holds != isNeeded, holds || clock.nowMs() >= retryAtMs { workAgain = true }
        let new: State = holds ? .on : isNeeded ? .interrupted : .off
        guard new != state else { return }
        state = new
        if new == .off { endGranted() }
        onChange?()
    }

    private func startBeating() {
        guard beats, timer == nil else { return }
        let messenger = BeatMessenger()
        timer = StrictTimer("jarvis.keep-awake", every: watch.beat) { [weak self, watch] in
            // Here and not only in `beat`: a main thread that is busy for long is no suspension.
            watch.check()
            guard messenger.leaves() else { return }
            Task { @MainActor in
                messenger.arrives()
                self?.timerBeat()
            }
        }
    }

    private func timerBeat() {
        guard timer != nil else { return }
        beat()
        // Nothing needs it and the session is given back: no timer until next time. What the beat
        // has just set going comes to its end without one.
        guard !isNeeded, state == .off else { return }
        timer?.cancel()
        timer = nil
    }

    // MARK: - The granted seconds

    /// Held while something needs Jarvis and it is not in front; renewed while the silence
    /// plays. Refused or used up, they are asked for again with the next beat.
    private func holdTime() {
        guard isNeeded, scene != .front else { return endGranted() }
        let now = clock.nowMs()
        if let granted {
            guard state == .on, now &- granted.atMs >= Self.renewEvery.wholeMilliseconds else { return }
            endGranted()
        }
        if let id = time.begin(expired: { [weak self] in self?.granted = nil }) { granted = (id, now) }
    }

    private func endGranted() {
        guard let granted else { return }
        self.granted = nil
        time.end(granted.id)
    }

    // MARK: - Telling the owner

    /// Jarvis runs again after a suspension.
    private func wokeUp(_ now: UInt64) {
        wokeAtMs = now
        // The session is probably gone, whether that was reported or not.
        retryAtMs = 0
        Task { [audio] in await audio.reapply() }
        // The waiting notification was due meanwhile: iOS has shown it.
        if let waiting, now >= waiting.dueMs { (self.waiting, told) = (nil, true) }
        if !reasons.isEmpty, scene != .front, !told { tellAtMs = now &+ Self.wakeGrace.wholeMilliseconds }
    }

    /// The notification that waits ahead: there while something runs in the background, moved
    /// on in time, gone otherwise.
    private func followNotice() {
        guard scene == .background, !reasons.isEmpty else {
            // In the background only its own: one that iOS showed for a Jarvis it had ended in the
            // middle of a run stays until the owner opens Jarvis.
            if scene == .background { notices.takeBack(.interrupted) } else { notices.remove(.interrupted) }
            waiting = nil
            return
        }
        guard !told, tellAtMs == nil else { return }
        let now = clock.nowMs()
        if let waiting, now < waiting.moveAtMs { return }
        waiting = (now &+ Self.noticeAfter.wholeMilliseconds, now &+ Self.noticeEvery.wholeMilliseconds)
        notices.post(.interrupted, after: Self.noticeAfter)
    }
}

/// Lets one beat at a time go from the timer's thread to the main one: a main thread that is busy
/// for long finds one waiting, not hundreds. (A class: Xcode 26's compiler refuses a `Mutex` that
/// is a local of `startBeating`, "sending risks causing data races".)
private final class BeatMessenger: Sendable {
    private let underWay = Atomic(false)

    /// Whether this one may go: none is under way.
    func leaves() -> Bool { !underWay.exchange(true, ordering: .acquiringAndReleasing) }
    func arrives() { underWay.store(false, ordering: .releasing) }
}
