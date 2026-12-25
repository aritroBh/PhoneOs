import Foundation

/// Tells the owner that Jarvis is about to take the phone for a run nobody has just touched it
/// for (`UnaskedRun`), and gives them the time to stop it. A schedule, an automation, a paired
/// device or a request that waited (`WaitingRequests`) would otherwise take it out of their hand
/// in the middle of a sentence.
///
/// While another app is in front a notification says so, `notice` ahead, and names neither the
/// workflow nor an app nor a device. On Jarvis's own page the time runs down over Stop
/// (`startsAt`); when the owner leaves it meanwhile, the notification comes then. Whoever knows
/// already is not kept waiting: who has just spoken to Jarvis (it answers aloud, and "stop" ends
/// the run) or to Siri, and who has opened Jarvis on a run that goes on. (After a suspension it
/// may have been the runner that opened it, `RunnerHost`.)
///
/// It looks at the clock with every beat of `KeepAlive`, which runs meanwhile: iOS delivers its
/// timer on time also behind another app.
@MainActor
final class BeforeRun {
    /// Between the notification and the run: to read it and to open Jarvis. Its words say so.
    static let notice: Duration = .seconds(10)
    /// With Stop on the screen: to see it and to press it.
    static let onPage: Duration = .seconds(5)
    /// How long Jarvis may take to be in front once iOS (for Siri) or the runner has opened it.
    static let arrival: Duration = .seconds(3)
    /// After an unlock the runner can know of it before iOS says that Jarvis is in front again.
    static let reappearance: Duration = .seconds(1)

    private let keepAlive: KeepAlive
    private let notices: OwnerNotices
    private let clock: any MonotonicClock
    private let isAway: @MainActor () -> Bool

    /// When the run takes the phone, while the owner is being told.
    private(set) var startsAt: Date? { didSet { if startsAt != oldValue { onChange?(startsAt) } } }
    var onChange: (@MainActor (Date?) -> Void)?
    /// Tells the newest call from one that was given up (the phone locked) and still cleans up.
    private var calls = 0
    /// The last call could only be told on Jarvis's own page, which the runner opens for it.
    private var openedForIt = false
    /// Who waits for the next beat.
    private var waiting: [CheckedContinuation<Void, Never>] = []

    /// `isAway`: Away mode is on, so nobody has the phone in their hand while Jarvis is in front.
    init(keepAlive: KeepAlive, notices: OwnerNotices, clock: any MonotonicClock, isAway: @escaping @MainActor () -> Bool) {
        self.keepAlive = keepAlive
        self.notices = notices
        self.clock = clock
        self.isAway = isAway
    }

    /// Returns when the owner had the time to stop `run`; Stop cancels the task that waits here.
    func tell(_ why: UnaskedRun, run: String?) async -> Told {
        calls += 1
        let call = calls
        let cameForIt = openedForIt
        openedForIt = false
        switch why {
        case .voice:
            return .told
        case .siri:
            await arrive()
            if isOnPage, !cameForIt { return .told }
        case .goingOn:
            await arrive(within: Self.reappearance)
            if isOnPage, !cameForIt, !keepAlive.hasJustWokenUp { return .told }
        case .next:
            // The owner looks at the page they typed it on.
            if isOnPage, !cameForIt { return .told }
        case .schedule, .shortcut, .device:
            break
        }
        if cameForIt { await arrive() }
        if isOnPage, isAway() { return .told }

        let words = why == .goingOn ? OwnerNotice.goesOnSoon : .startsSoon
        defer {
            if call == calls {
                startsAt = nil
                notices.remove(words)
            }
        }
        var onPage = isOnPage
        if !onPage {
            guard await notices.areSeen() else {
                openedForIt = !cameForIt
                return .needsOwnPage
            }
            guard call == calls, !Task.isCancelled else { return .notNow }
            notices.post(words, stops: run)
        }
        // A page that came up by itself is as unexpected as a notification.
        var until = begin(in: onPage && !cameForIt ? Self.onPage : Self.notice)
        let suspensions = keepAlive.suspensions
        while clock.nowMs() < until {
            await nextBeat()
            // The run was stopped or the phone locked; or iOS had suspended Jarvis, and the ten
            // seconds that the owner was told of are long over.
            guard !Task.isCancelled, keepAlive.suspensions == suspensions else { return .notNow }
            guard isOnPage != onPage else { continue }
            onPage.toggle()
            if onPage {
                // The notification was tapped, most likely to stop the run. (It has gone with that.)
                let left = Duration.milliseconds(Int64(until) - Int64(clock.nowMs()))
                until = begin(in: max(left, Self.onPage))
            } else if await notices.areSeen() {
                // They have left Jarvis: from the app they are in now the phone would be taken
                // without a word.
                guard call == calls, !Task.isCancelled else { return .notNow }
                notices.post(words, stops: run)
                until = begin(in: Self.notice)
            }
        }
        startsAt = nil
        // The runner makes no gesture while a notification lies on the screen.
        notices.remove(words)
        let deadline = ContinuousClock.now + Self.arrival
        while !notices.isSettled, ContinuousClock.now < deadline, !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(10))
        }
        return .told
    }

    /// Jarvis's page is on the screen, be it under Control Centre.
    private var isOnPage: Bool { keepAlive.scene != .background }

    private func arrive(within limit: Duration = arrival) async {
        let deadline = clock.nowMs() &+ limit.wholeMilliseconds
        while !isOnPage, clock.nowMs() < deadline, !Task.isCancelled { await nextBeat() }
    }

    /// Shows that the run begins in `time`, and returns when that is on the clock.
    private func begin(in time: Duration) -> UInt64 {
        startsAt = Date.now + TimeInterval(time.wholeMilliseconds) / 1_000
        return clock.nowMs() &+ time.wholeMilliseconds
    }

    /// A second has passed, or Jarvis came to the front or left it.
    func beat() {
        let all = waiting
        waiting = []
        all.forEach { $0.resume() }
    }

    /// Returns with the next beat, or when the waiting task is cancelled.
    private func nextBeat() async {
        await withTaskCancellationHandler {
            await withCheckedContinuation { waiting in
                if Task.isCancelled { waiting.resume() } else { self.waiting.append(waiting) }
            }
        } onCancel: {
            Task { @MainActor [weak self] in self?.beat() }
        }
    }
}
