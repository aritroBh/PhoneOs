import Foundation
import JarvisCore
import Synchronization

/// One scheduled minute of one workflow that is due.
public struct ScheduledFire: Sendable, Equatable {
    public var workflow: Workflow
    /// The scheduled minute (minutes since 1970, UTC).
    public var scheduledMinute: Int64
    /// The scheduled local slot (`LocalTime.localMinute`: local day × 1440 + minute of day),
    /// `nil` when not known.
    public var localSlot: Int64?

    public init(workflow: Workflow, scheduledMinute: Int64, localSlot: Int64? = nil) {
        self.workflow = workflow
        self.scheduledMinute = scheduledMinute
        self.localSlot = localSlot
    }
}

/// Fires scheduled workflows while Jarvis runs. iOS does not wake an app at a set time, so
/// this only works while Jarvis is open (or kept alive); exact times need a Shortcuts
/// automation calling `RunJarvisWorkflowIntent`.
///
/// Each check asks the core which schedules fired within the last `catchUpMinutes`
/// (`JarvisWorkflows.due`), and fires each scheduled minute at most once: fired minutes are
/// remembered (in `stateURL` when given), so a relaunch inside the window catches up once
/// and never twice. Per workflow it keeps the latest fired UTC minute and the latest fired
/// local slot (local date and minute): a fire is refused when its UTC minute is not after
/// the one that fired, or when its local slot equals the one that fired (the night the
/// clocks go back, 01:30 happens twice; flying west repeats local times). These entries are
/// never pruned by time, so an ordinary correction of the clock cannot make a minute fire
/// again; only entries of workflows that no longer exist are dropped. A minute that
/// ended before the workflow was last saved or switched on is not caught up. While
/// something else runs, a due workflow waits for the next check (inside the window).
///
/// One run for one scheduled minute, whoever starts it: a workflow that something else starts
/// while its minute is due (the Shortcuts automation the app recommends, a phrase, Run now, a
/// paired device; `heard`) has had that minute's run. The other way round, an automation that
/// comes just after the schedule started the workflow is told so (`externalRefusal`).
///
/// A clock that ran ahead does not block a schedule either: a recorded minute more than an hour
/// from now has not been, so the workflow counts as fired up to now and the next minutes run as
/// usual (`believedAheadMinutes`), also the one that the wrong clock showed when it fired. A
/// workflow "saved" later than now is not caught up, and runs at its minute. While Jarvis runs,
/// real time stands beside the wall clock: no workflow starts twice within an hour, however the
/// clock is moved (`againAfterMs`).
///
/// A fire is on the disk before the workflow starts. When it cannot be written (a full disk)
/// the workflow waits, inside its window, and `problem` says why: started without a record it
/// would run a second time if Jarvis were closed and opened again.
///
/// Daylight saving: the catch-up window is real time. When the clocks go forward inside
/// the window, the window on the wall clock is widened by the skipped minutes, so a
/// schedule in the skipped hour (02:30 on the night 02:00 becomes 03:00) fires once, at the
/// first check after the gap (03:00), and is not lost.
///
/// A time that is over and did not start is not made up for. The record keeps which those are and
/// why (`PassedTimes`): `tick` finds them, Activity gets one line for those of a workflow in a
/// row, and `missedRuns` marks its card until it starts again.
///
/// The state file follows the store rules (`StoredFileRead`): while it cannot be read
/// (before the first unlock, an I/O error) nothing fires, because what already fired is
/// unknown, and nothing is written; every check reads it again. A damaged file is set aside
/// (`loadIssue` says where), and minutes up to the moment it was found are treated as
/// fired: a missed catch-up is better than a workflow running twice.
public final class WorkflowScheduler: Sendable {
    public let library: WorkflowLibrary
    public let catchUpMinutes: UInt32
    private let stateURL: URL?
    private let files: any FileLayer
    private let now: @Sendable () -> Date
    private let clock: any MonotonicClock

    /// How far ahead of now a recorded minute is still believed: an hour. Neither time zones nor
    /// daylight saving move the UTC minute, but an ordinary correction of the clock moves it by
    /// seconds or minutes, and a minute that fired must not fire again after one. More than that
    /// is a clock that was set wrong. A day, the first value here, lost a daily workflow's next
    /// run when the date had been set ahead by one day.
    private static let believedAheadMinutes: Int64 = 60

    /// The schedule starts no workflow a second time within an hour of real time: none comes round
    /// that soon, so it would be the clock's doing (set back for a while and put right, or put
    /// right in the very minute). Known only while Jarvis runs; after a relaunch the recorded
    /// minutes have to do. A workflow that was saved again since may run at its new time.
    private static let againAfterMs: UInt64 = 3_600_000

    /// For how many minutes after the schedule started a workflow an automation set to the same
    /// time may still come: iOS starts it within seconds, or both when the phone is unlocked.
    /// Later than that, whoever runs the shortcut means it.
    private static let sameMomentMinutes: Int64 = 2

    private struct State: Codable {
        /// Workflow id → the last scheduled minute that fired.
        var fired: [String: Int64] = [:]
        /// Workflow id → the local slot of that fire (`LocalTime.localMinute`). Absent in
        /// files written before it existed.
        var firedSlot: [String: Int64] = [:]
        /// Workflow id → the minute in which the schedule itself, not something else, last
        /// started it. Absent in files written before it existed.
        var ownStart: [String: Int64] = [:]
        /// Minutes up to this one count as fired for every workflow (set when a damaged
        /// state file was set aside).
        var firedThrough: Int64?
        /// What became of the times that are over. Absent in files written before it existed.
        var passed = PassedTimes()

        init(fired: [String: Int64] = [:], firedSlot: [String: Int64] = [:], firedThrough: Int64? = nil) {
            self.fired = fired
            self.firedSlot = firedSlot
            self.firedThrough = firedThrough
        }

        enum CodingKeys: String, CodingKey { case fired, firedSlot, ownStart, firedThrough, passed }

        init(from decoder: any Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            fired = try c.decode([String: Int64].self, forKey: .fired)
            firedSlot = try c.decodeIfPresent([String: Int64].self, forKey: .firedSlot) ?? [:]
            ownStart = try c.decodeIfPresent([String: Int64].self, forKey: .ownStart) ?? [:]
            firedThrough = try c.decodeIfPresent(Int64.self, forKey: .firedThrough)
            // It decides about words only, so what cannot be read of it does not cost the rest.
            passed = (try? c.decodeIfPresent(PassedTimes.self, forKey: .passed)) ?? PassedTimes()
        }

        /// Takes back what a clock that ran ahead left: a minute more than
        /// `believedAheadMinutes` from `now` counts as fired just before `now` instead. Nothing
        /// that ran minutes ago runs again, and the workflow is not blocked until that day
        /// comes, nor in the minute that has just begun. The local slot of such a minute goes
        /// too: that date and time have not been yet. Returns whether anything changed.
        mutating func correct(now: Int64) -> Bool {
            let most = now + believedAheadMinutes
            var changed = false
            for id in fired.filter({ $0.value > most }).keys {
                fired[id] = now - 1
                firedSlot[id] = nil
                changed = true
            }
            for id in ownStart.filter({ $0.value > most }).keys {
                ownStart[id] = nil
                changed = true
            }
            if let through = firedThrough, through > most {
                firedThrough = now - 1
                changed = true
            }
            return changed
        }

        /// Records `fire` as the latest of its workflow (an older minute changes nothing).
        mutating func mark(_ id: String, minute: Int64, slot: Int64?) {
            if let last = fired[id], last > minute { return }
            fired[id] = minute
            if let slot { firedSlot[id] = slot }
            passed.ran(id, slot: slot)
        }
    }

    private struct Guarded {
        /// `nil` while the state file cannot be read.
        var state: State?
        /// Marked while the file could not be read; merged in once it can.
        var pending = State()
        var issue: String?
        /// The record could not be saved the last time a workflow was due.
        var unsaved: String?
        /// `state` knows of a start that is not on the disk yet: written at the next check.
        var behind = false
        /// The run id of the schedule's last start.
        var ownRun: String?
        /// Workflow id → when it last had the run of a scheduled minute (real time, `clock`), and
        /// when it had been saved last by then.
        var began: [String: (atMs: UInt64, savedMs: UInt64)] = [:]
        /// What was recorded about the workflow of the schedule's last start before it.
        var before: (fired: Int64?, slot: Int64?, settled: Int64?, began: (atMs: UInt64, savedMs: UInt64)?)
        /// The workflow whose start came to nothing and is tried again: after the others that
        /// are due, which may need nothing of what it lacks.
        var triedAgain: String?
        /// Lines about missed times are being written to Activity.
        var isTelling = false
    }

    private let guarded: Mutex<Guarded>

    public convenience init(library: WorkflowLibrary, stateURL: URL? = nil, catchUpMinutes: UInt32 = 15,
                            clock: any MonotonicClock = SystemMonotonicClock(),
                            now: @escaping @Sendable () -> Date = Date.init) {
        self.init(library: library, stateURL: stateURL, catchUpMinutes: catchUpMinutes, files: DiskFiles(), clock: clock, now: now)
    }

    init(library: WorkflowLibrary, stateURL: URL?, catchUpMinutes: UInt32 = 15, files: any FileLayer,
         clock: any MonotonicClock = SystemMonotonicClock(),
         now: @escaping @Sendable () -> Date = Date.init) {
        self.library = library
        self.stateURL = stateURL
        self.files = files
        self.catchUpMinutes = max(1, catchUpMinutes)
        self.clock = clock
        self.now = now
        var g = Guarded()
        if stateURL == nil { g.state = State() }
        self.guarded = Mutex(g)
        if stateURL != nil { guarded.withLock { loadIfNeeded(&$0) } }
    }

    /// Why the schedule state could not be used as it was (unreadable now, or set aside).
    public var loadIssue: String? { guarded.withLock { $0.issue } }

    /// Why scheduled workflows wait now, in the owner's words; `nil` when they do not.
    public var problem: String? { guarded.withLock { $0.unsaved ?? ($0.state == nil ? $0.issue : nil) } }

    /// Reads the state file when it has not been read yet (called under the lock).
    private func loadIfNeeded(_ g: inout Guarded) {
        guard g.state == nil, let stateURL else { return }
        var loaded: State
        var write = false
        switch StoredFile.read(stateURL, files: files, now: now, decode: { try JSONDecoder().decode(State.self, from: $0) }) {
        case .loaded(let state):
            loaded = state
            g.issue = nil
        case .missing:
            loaded = State()
            // The first use, or a damaged record that was set aside by a Jarvis that ended before
            // the new one was on the disk: what counted as run for that one still does.
            if let found = SetAsideNotices(directory: stateURL.deletingLastPathComponent(), files: files)
                .newest(of: stateURL.lastPathComponent) {
                loaded.firedThrough = Self.minute(of: found)
                write = true
            }
            g.issue = nil
        case .unreadable(let reason):
            g.issue = "The schedule record could not be read (\(reason)); scheduled workflows wait until it can be."
            return
        case .damaged(let reason, let setAside):
            guard let setAside else {
                g.issue = "The schedule record is damaged (\(reason)) and could not be set aside; scheduled workflows wait."
                return
            }
            loaded = State(fired: [:], firedThrough: Self.minute(of: now()))
            write = true
            g.issue = "The schedule record was damaged (\(reason)) and was kept as \(setAside.lastPathComponent); "
                + "schedules missed before now are not caught up."
        }
        for (id, minute) in g.pending.fired { loaded.mark(id, minute: minute, slot: g.pending.firedSlot[id]) }
        if !g.pending.fired.isEmpty { write = true }
        g.pending = State()
        g.state = loaded
        if write { try? persist(loaded) }
    }

    private static func minute(of date: Date) -> Int64 { Int64((date.timeIntervalSince1970 / 60).rounded(.down)) }

    /// The scheduled minutes due at `time` that have not fired, ordered by workflow id.
    /// Empty while the state file cannot be read.
    public func due(at time: LocalTime) -> [ScheduledFire] {
        let nowMs = clock.nowMs()
        var justRan: [String: UInt64] = [:]
        let current = guarded.withLock { g -> State? in
            loadIfNeeded(&g)
            g.began = g.began.filter { nowMs &- $0.value.atMs < Self.againAfterMs }
            justRan = g.began.mapValues(\.savedMs)
            guard var state = g.state else { return nil }
            if state.correct(now: time.epochMinute) || g.behind || g.unsaved != nil {
                g.state = state
                // Not written: a correction is made again at the next launch, a start that is
                // not on the disk is tried again at the next check. Written: there is room again,
                // and nothing has to wait any more, whether or not something is due now.
                if (try? persist(state)) != nil {
                    g.behind = false
                    g.unsaved = nil
                }
            }
            return state
        }
        guard let state = current else { return [] }
        return candidates(at: time).filter { fire in
            let workflow = fire.workflow, minute = fire.scheduledMinute
            if justRan[workflow.id] == workflow.updatedMs { return false }
            if let last = state.fired[workflow.id], last >= minute { return false }
            // The same local date and minute fired already (clocks went back, flew west).
            if let lastSlot = state.firedSlot[workflow.id], lastSlot == fire.localSlot { return false }
            if let through = state.firedThrough, through >= minute { return false }
            // Saved or switched on after that minute ended: not a missed run. "Saved" later
            // than now is a clock that ran ahead then: no telling, so only the minute itself.
            let savedMs = Int64(clamping: workflow.updatedMs)
            if savedMs >= (time.epochMinute + 1) * 60_000 { return minute == time.epochMinute }
            return savedMs < (minute + 1) * 60_000
        }
    }

    /// The scheduled minutes inside the window at `time`, fired or not, ordered by workflow id.
    private func candidates(at time: LocalTime) -> [ScheduledFire] {
        library.due(at: time, windowMinutes: wallWindow(at: time)).compactMap { workflow in
            guard let since = Self.minutesSince(workflow, at: time) else { return nil }
            return ScheduledFire(workflow: workflow, scheduledMinute: time.epochMinute - Int64(since),
                                 localSlot: time.localMinute - Int64(since))
        }
    }

    private static func minutesSince(_ workflow: Workflow, at time: LocalTime) -> UInt32? {
        guard case .schedule(let schedule) = workflow.trigger else { return nil }
        return try? scheduleMinutesSinceLast(schedule: schedule, weekday: time.weekday, minuteOfDay: time.minuteOfDay)
    }

    /// The catch-up window on the wall clock: `catchUpMinutes`, plus the minutes the clocks
    /// skipped inside it (spring forward), so the window stays `catchUpMinutes` of real time.
    private func wallWindow(at time: LocalTime) -> UInt32 {
        guard let zone = time.timeZone else { return catchUpMinutes }
        let nowDate = Date(timeIntervalSince1970: Double(time.epochMinute) * 60)
        let start = nowDate.addingTimeInterval(-Double(catchUpMinutes) * 60)
        let skipped = (zone.secondsFromGMT(for: nowDate) - zone.secondsFromGMT(for: start)) / 60
        return skipped > 0 ? catchUpMinutes + UInt32(skipped) : catchUpMinutes
    }

    /// Remembers that `fire` ran (or must not be retried) and returns whether that is on the
    /// disk. When it cannot be written nothing is remembered, and `problem` says so. While the
    /// state file cannot be read it is kept in memory and merged into the file once it can be
    /// read. Entries of workflows that no longer exist are dropped (never by age).
    @discardableResult
    public func markFired(_ fire: ScheduledFire) -> Bool { record(fire, startedBy: .schedule(minute: fire.scheduledMinute)) }

    private enum Starter: Equatable {
        /// The schedule is about to start it, in this minute, and does so only when that is on
        /// the disk.
        case schedule(minute: Int64)
        /// Something else has started it: true whether the disk can say so or not.
        case others
    }

    private func record(_ fire: ScheduledFire, startedBy starter: Starter) -> Bool {
        // Read before taking this scheduler's lock (the library has its own).
        let existing = Set(library.workflows.map(\.id))
        let began = (atMs: clock.nowMs(), savedMs: fire.workflow.updatedMs)
        return guarded.withLock { g -> Bool in
            loadIfNeeded(&g)
            guard var s = g.state else {
                g.pending.mark(fire.workflow.id, minute: fire.scheduledMinute, slot: fire.localSlot)
                if starter == .others { g.began[fire.workflow.id] = began }
                return false
            }
            g.before = (s.fired[fire.workflow.id], s.firedSlot[fire.workflow.id], s.passed.settled[fire.workflow.id], g.began[fire.workflow.id])
            s.mark(fire.workflow.id, minute: fire.scheduledMinute, slot: fire.localSlot)
            if case .schedule(let minute) = starter { s.ownStart[fire.workflow.id] = minute }
            let keep = existing.union([fire.workflow.id])
            s.fired = s.fired.filter { keep.contains($0.key) }
            s.firedSlot = s.firedSlot.filter { keep.contains($0.key) }
            s.ownStart = s.ownStart.filter { keep.contains($0.key) }
            do {
                try persist(s)
            } catch {
                if starter == .others {
                    g.state = s
                    g.behind = true
                    g.began[fire.workflow.id] = began
                    return false
                }
                g.unsaved = "Scheduled workflows are on hold: Jarvis cannot save which of them ran "
                    + "(\(StoredFile.describe(error))), and could run one twice."
                return false
            }
            g.unsaved = nil
            g.behind = false
            g.state = s
            g.began[fire.workflow.id] = began
            return true
        }
    }

    /// An event of `TaskCenter`, which reports every start, whoever asked for it: a workflow
    /// started while its scheduled minute is due is not started again for that minute.
    public func heard(_ event: TaskCenter.Event, at time: @autoclosure () -> LocalTime = LocalTime(date: Date())) {
        switch event {
        case .workflowStarted(let slot):
            let time = time()
            // First what was missed before: the run that begins now says nothing about that.
            lookForMissed(at: time)
            if let fire = candidates(at: time).first(where: { $0.workflow.id == slot.workflowId }), !hasFired(fire) {
                _ = record(fire, startedBy: .others)
            }
            change { $0.passed.missed[slot.workflowId] = nil }
        case .workflowRefused(let slot, let block):
            cameToNothing(slot, block.isLowBattery ? .lowBattery : .notReady, triedAgain: slot.isTriedAgain(after: block), at: time())
        default:
            break
        }
    }

    /// The schedule's own start was refused because something is missing. The minute stays used:
    /// the owner was told, and once is enough. But nothing ran, so an automation may still try,
    /// and with a runner that is only busy (`triedAgain`) so does the schedule: it gets its
    /// minute back.
    private func cameToNothing(_ slot: TaskCenter.WorkflowSlot, _ reason: MissedRun.Reason, triedAgain: Bool, at time: LocalTime) {
        let workflow = library.workflow(id: slot.workflowId)
        guarded.withLock { g in
            guard g.ownRun == slot.runId, var s = g.state, s.ownStart.removeValue(forKey: slot.workflowId) != nil else { return }
            let scheduled = s.firedSlot[slot.workflowId]
            if triedAgain {
                s.fired[slot.workflowId] = g.before.fired
                s.firedSlot[slot.workflowId] = g.before.slot
                s.passed.settled[slot.workflowId] = g.before.settled
                s.passed.held[slot.workflowId] = scheduled.map { PassedTimes.Held(slot: $0, reason: reason) }
                g.began[slot.workflowId] = g.before.began
                g.triedAgain = slot.workflowId
            } else if let scheduled, let workflow {
                s.passed.miss(workflow.id, MissedRun(first: scheduled, last: scheduled, count: 1, reason: reason),
                              saved: time.slot(savedMs: workflow.updatedMs))
            }
            g.state = s
            g.behind = (try? persist(s)) == nil
        }
    }

    private func hasFired(_ fire: ScheduledFire) -> Bool {
        guarded.withLock { $0.state?.fired[fire.workflow.id] == fire.scheduledMinute }
    }

    /// Why a Shortcuts automation does not run `workflow` now: the schedule has just started it,
    /// and an automation set to the same time (as the app recommends) comes seconds after it.
    /// `nil` when it may run, also when something else had that minute's run: a second request
    /// is then the owner's wish.
    public func externalRefusal(_ workflow: Workflow, at time: LocalTime) -> ExternalAnswer? {
        let started = guarded.withLock { g -> Int64? in
            loadIfNeeded(&g)
            return g.state?.ownStart[workflow.id]
        }
        guard let started, (0...Self.sameMomentMinutes).contains(time.epochMinute - started) else { return nil }
        return .startedBySchedule(workflow: workflow.name)
    }

    // MARK: - Times that are over

    /// Changes the record, and has it written when it did change. Not now (a full disk): at the
    /// next check.
    private func change(_ change: (inout State) -> Void) {
        guarded.withLock { g in
            loadIfNeeded(&g)
            guard var s = g.state else { return }
            change(&s)
            guard s.passed != g.state?.passed else { return }
            g.state = s
            if (try? persist(s)) == nil { g.behind = true }
        }
    }

    /// Finds the times that are over and did not start. Always before something is started or
    /// recorded for `time`: from then on the workflow's last time is one that ran.
    private func lookForMissed(at time: LocalTime) {
        // While the workflows cannot be read their list is empty, which says nothing about them.
        guard !library.isWriteBlocked else { return }
        let workflows = library.workflows
        let window = Int64(wallWindow(at: time))
        change { s in
            let (slots, through) = (s.firedSlot, s.firedThrough)
            s.passed.look(at: time, window: window, workflows: workflows, firedSlot: slots, firedThrough: through)
        }
    }

    /// Notes why `fires` do not start now. It is said when their time is over.
    private func hold(_ fires: some Sequence<ScheduledFire>, _ reason: MissedRun.Reason) {
        change { s in
            for fire in fires {
                if let slot = fire.localSlot { s.passed.held[fire.workflow.id] = PassedTimes.Held(slot: slot, reason: reason) }
            }
        }
    }

    /// The workflows whose last scheduled times passed without a run: until they start, are
    /// changed or are switched off.
    public func missedRuns(at time: LocalTime) -> [String: MissedRun] {
        let missed = guarded.withLock { $0.state?.passed.missed ?? [:] }
        guard !missed.isEmpty else { return [:] }
        return library.workflows.reduce(into: [:]) { runs, workflow in
            guard workflow.enabled, case .schedule = workflow.trigger, let run = missed[workflow.id],
                  // (Later than now: the clock was ahead when it was noted.)
                  (time.slot(savedMs: workflow.updatedMs)...max(time.localMinute, time.slot(savedMs: workflow.updatedMs))).contains(run.last)
            else { return }
            runs[workflow.id] = run
        }
    }

    /// Writes what Activity does not say yet, away from the main thread: it is a whole file.
    @MainActor
    private func tellMissed(at time: LocalTime, ledger: TaskLedger, then told: (@MainActor @Sendable () -> Void)?) {
        let untold = guarded.withLock { g -> [String: MissedRun] in
            guard !g.isTelling, let untold = g.state?.passed.untold, !untold.isEmpty else { return [:] }
            g.isTelling = true
            return untold
        }
        guard !untold.isEmpty else { return }
        // (2:30 in the night that skips it is a moment later than the look that finds it over.)
        let now = Date(timeIntervalSince1970: Double(time.epochMinute) * 60)
        let entries = library.workflows.compactMap { workflow in
            untold[workflow.id].map { TaskRecord.missed($0, workflow: workflow.id, name: workflow.name, at: min(time.date(ofSlot: $0.last), now)) }
        }.sorted { $0.finishedAt < $1.finishedAt }
        Task.detached { [weak self] in
            ledger.add(entries)
            self?.wereTold(untold)
            await told?()
        }
    }

    /// A record in which each workflow last ran at its slot in `ran`, for the example data.
    static func exampleRecord(ran: [String: Int64], from minute: Int64) throws -> Data {
        var state = State()
        state.passed.settled = ran
        state.passed.from = minute
        return try JSONEncoder().encode(state)
    }

    /// Whether lines about missed times are still on their way to Activity (tests).
    var isTelling: Bool { guarded.withLock { $0.isTelling } }

    private func wereTold(_ told: [String: MissedRun]) {
        // (One that was missed again meanwhile has more to say.)
        change { s in for (id, run) in told where s.passed.untold[id] == run { s.passed.untold[id] = nil } }
        guarded.withLock { $0.isTelling = false }
    }

    private func persist(_ state: State) throws {
        guard let stateURL else { return }
        // Sorted: the same state is the same file.
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        try StoredFile.write(encoder.encode(state), to: stateURL, files: files)
    }

    /// Starts the first due workflow that can start now. A workflow that cannot start because
    /// something else runs, the rules cannot be used, no model can run its tasks or its run
    /// cannot be recorded is tried again at the next check, and so is one whose runner was only
    /// busy (`cameToNothing`). One that cannot run at all (removed, invalid), or whose start comes
    /// to nothing because something else is missing, is not: its minute is marked. Returns the
    /// id started, if any.
    ///
    /// Before that it looks for the times that are over and did not start, which Activity then
    /// lists; `told` is called when it does.
    @MainActor
    @discardableResult
    public func tick(at time: LocalTime, runner: WorkflowRunner, told: (@MainActor @Sendable () -> Void)? = nil) -> String? {
        lookForMissed(at: time)
        defer { tellMissed(at: time, ledger: runner.center.coordinator.ledger, then: told) }
        let again = guarded.withLock { $0.triedAgain }
        let due = due(at: time)
        let waiting = due.filter { $0.workflow.id != again } + due.filter { $0.workflow.id == again }
        for (place, fire) in waiting.enumerated() {
            // Tried again at the next check, inside the window. One that waits for a model does
            // not hold up the others.
            if runner.waitsForModel(fire.workflow) {
                hold([fire], .noModel)
                continue
            }
            if let blocked = runner.blocked {
                hold(waiting[place...], blocked.isBusy ? .busy : .notReady)
                return nil
            }
            guard record(fire, startedBy: .schedule(minute: time.epochMinute)) else {
                hold([fire], .notReady)
                return nil
            }
            // Whether the next minute is still inside the window.
            let hasAnotherTry = time.epochMinute + 1 - fire.scheduledMinute < Int64(wallWindow(at: time))
            switch runner.start(id: fire.workflow.id, origin: .owner, unasked: .schedule, hasAnotherTry: hasAnotherTry) {
            case .success:
                let run = runner.progress?.runId
                guarded.withLock { $0.ownRun = run }
                return fire.workflow.id
            case .failure:
                guard let slot = fire.localSlot else { continue }
                change {
                    $0.passed.miss(fire.workflow.id, MissedRun(first: slot, last: slot, count: 1, reason: .notReady),
                                   saved: time.slot(savedMs: fire.workflow.updatedMs))
                }
            }
        }
        return nil
    }
}
