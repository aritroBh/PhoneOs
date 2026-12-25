import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Random runs of remote control: the real service, hub, client and controller's model with a
// line that is cut, locks, questions, permissions that come and go, a hub that fails, a device
// that is removed. Again and again everything comes to rest, and then what the device shows
// must be what is true on the phone, as far as this device may see it.
//
//   JARVIS_REMOTE_RUNS=5000 JARVIS_REMOTE_SEED=1 swift test --filter RemoteRandom

enum RemoteStep: Equatable, Sendable {
    case ownerStarts(String), ownerStops
    case deviceStarts(String), deviceStops
    /// The question that is open, answered on the phone or on the device.
    case phoneAnswers(Bool), deviceAnswers(Bool)
    case lock(Bool)
    /// Everything gets through, or nothing.
    case line(Bool)
    case remote(Bool)
    case allow(start: Bool, progress: Bool, text: Bool, approve: Bool)
    case mayWatch(Bool), watches(Bool)
    /// An internal error: the hub is built again.
    case hubFails
    case disconnect, reconnect, front
    /// The owner removes the device and pairs it again.
    case remove
    /// The owner leaves the run view.
    case dismiss
    /// So many milliseconds pass.
    case breathe(Int)
    /// Everything works again and comes to rest; the device must show the truth.
    case rest
}

/// One phone and one device, and what went wrong between them.
@MainActor
private final class RemoteWorld {
    /// On the page the phone reads, on its lock screen, and in the model's own words at the end.
    private static let page = "PAGE-SECRET", notice = "LOCK-SECRET", result = "Wi-Fi is off"

    private let phone = StagedPhone(words: page, notice: notice)
    private let r: RemoteHarness
    private let line: CuttableDialer
    private let c: RemoteControllerModel
    private let view: FedPhoneViewer
    private var id = ""
    private(set) var problems: [String] = []
    /// What the runs reached: one that never gets anywhere finds nothing.
    private(set) var reached: [String: Int] = [:]

    // What is true on the phone.
    private var waitsForUnlock = false
    private var ended = 0
    private var started: Set<String> = []
    /// The last session, while nothing has happened since that would hide its end from a device.
    private var last: (origin: TaskOrigin, status: OutcomeStatus, hub: Int)?

    // What the device asked for and got back.
    private var sent: Set<String> = []
    private var returned: Set<String> = []

    init(_ name: String) {
        // Ten times as fast as the wall clock: the hub's limits per second do not stand in the
        // way of a run that asks for a day's worth in a second.
        let began = ContinuousClock.now
        let phone = phone
        r = RemoteHarness(name, rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil), demoRunner: { _, _ in phone },
                          configuration: RemoteHarness.quickLockChecks,
                          clock: { 1_000_000 + UInt64((ContinuousClock.now - began) / .microseconds(100)) })
        line = CuttableDialer(r.transport)
        c = r.controller(dialer: line, policy: ControllerReconnectPolicy(initialDelayMs: 5, maxDelayMs: 20, maxAttempts: 6, maxRefusals: 3),
                         heartbeat: RemoteHeartbeat(pingIntervalMs: 40, maxUnansweredPings: 2, answerTimeoutMs: 200, phoneIdleTimeoutMs: 60_000))
        view = FedPhoneViewer(r)
        r.base.center.observe { [weak self] event in self?.saw(event) }
        c.onChange = { [weak self] in
            // As the composer does.
            guard let self, let text = self.c.takeReturnedTask() else { return }
            self.returned.insert(text)
        }
    }

    func end() { r.cleanUp() }

    private func saw(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session):
            waitsForUnlock = false
            started.insert(session.text)
        case .session(_, .update(.progress(let progress))):
            waitsForUnlock = progress.waitingForUnlock
        case .sessionFinished(let session, let outcome):
            waitsForUnlock = false
            ended += 1
            last = (session.origin, outcome.outcome.status, r.hubsMade)
        default:
            break
        }
    }

    // MARK: - Steps

    func play(_ steps: [RemoteStep]) async {
        do {
            id = try await r.pair(c)
        } catch {
            return problems.append("could not pair: \(error)")
        }
        for (n, step) in steps.enumerated() where problems.isEmpty {
            await play(step)
            if let what = heldWithoutPermission() { problems.append(what) }
            if !problems.isEmpty { problems[problems.count - 1] += " (step \(n + 1), \(step))" }
        }
    }

    private func play(_ step: RemoteStep) async {
        let center = r.base.center
        switch step {
        case .ownerStarts(let text): _ = center.start(text)
        case .ownerStops: center.cancelSession()
        case .deviceStarts(let text): if (try? c.startTask(text)) != nil { sent.insert(text) }
        case .deviceStops: try? c.stop()
        case .phoneAnswers(let yes): phoneAnswers(yes)
        case .deviceAnswers(let yes):
            if (try? c.answer(approved: yes, to: c.state.question?.requestId)) != nil { reached["answered on the device", default: 0] += 1 }
        case .lock(let locked): phone.setLocked(locked)
        case .line(let works): line.cut(!works)
        case .remote(let on): r.service.setEnabled(on)
        case .allow(let start, let progress, let text, let approve):
            last = nil
            try? r.service.setPermissions(deviceId: id, .device(start: start, progress: progress, text: text, approve: approve))
        case .mayWatch(let may): try? r.service.setWatchScreen(deviceId: id, may)
        case .watches(let watches): try? watches ? c.startWatching() : c.stopWatching()
        case .hubFails:
            r.probe?.poisonNext.withLock { $0 = true }
            r.service.tick()
        case .disconnect: c.disconnect()
        case .reconnect: c.reconnect()
        case .front: c.cameToFront()
        case .remove: await removeAndPairAgain()
        case .dismiss: if center.session == nil { view.dismiss() }
        case .breathe(let ms): try? await Task.sleep(for: .milliseconds(ms))
        case .rest: await rest()
        }
    }

    private func phoneAnswers(_ yes: Bool) {
        let broker = r.base.center.broker
        switch broker.pending {
        case .confirm(let id, _)?: _ = yes ? broker.approve(id) : broker.decline(id)
        case .question(let id, _)?: broker.reply(id, "the second")
        case .yesNo(let id, _)?: broker.answerYesNo(id, yes: yes)
        case nil: break
        }
    }

    private func removeAndPairAgain() async {
        guard r.service.isOn else { return }
        let old = id
        do {
            try r.service.revoke(deviceId: old)
            if !(await soon { self.r.base.center.session?.origin.remoteDeviceId != old }) {
                return problems.append("the task of a removed device goes on")
            }
            line.cut(false)
            c.forget()
            (sent, returned, last, ended) = ([], [], nil, 0)
            id = try await r.pair(c)
            reached["paired again", default: 0] += 1
        } catch {
            problems.append("could not pair again: \(error); the device is \(c.state.phase); the phone noted \(r.service.audit.entries.prefix(8).map(\.text)); known \(r.service.devices.map(\.id)), waiting \(r.service.pendingDevices.map(\.device.id)), confirmed \(r.confirmedByOwner)")
        }
    }

    private func soon(_ condition: () -> Bool) async -> Bool {
        let limit = ContinuousClock.now + .seconds(20)
        while !condition() {
            guard ContinuousClock.now < limit else { return false }
            try? await Task.sleep(for: .milliseconds(5))
        }
        return true
    }

    // MARK: - What must be true

    private func rest() async {
        line.cut(false)
        if !r.service.isOn { r.service.setEnabled(true) }
        var difference: String?
        var calm = 0
        let atRest = await soon {
            if case .disconnected(let d) = c.state.phase, !d.retrying { c.reconnect() }
            r.service.tick()
            difference = self.difference()
            calm = difference == nil ? calm + 1 : 0
            return calm == 3
        }
        guard atRest else { return problems.append("at rest, \(difference ?? "nothing stays as it is")") }
        reached["at rest", default: 0] += 1
        if c.state.isBusy { reached["running on the device", default: 0] += 1 }
        if c.state.question != nil { reached["question on the device", default: 0] += 1 }
        if c.state.canAnswer { reached["answerable on the device", default: 0] += 1 }
        if waitsForUnlock, c.state.progress?.waitingForUnlock == true { reached["waiting on the device", default: 0] += 1 }
        if c.state.live == .watching, !c.live.model.timeline.steps.isEmpty { reached["watched steps", default: 0] += 1 }
        if case .ended = c.state.activity { reached["end on the device", default: 0] += 1 }
    }

    /// The first thing the device shows that is not so.
    private func difference() -> String? {
        let s = c.state, center = r.base.center
        guard s.isConnected else { return "the device is not connected: \(s.phase)" }
        guard let known = r.service.devices.first(where: { $0.id == id }) else { return "the phone does not know the device" }
        guard let may = s.permissions, may == known.permissions else {
            return "the device may \(String(describing: s.permissions)), says the device; the phone says \(known.permissions)"
        }
        let running = center.runningOrigin
        // A device that would not hear of a task's end is not told that it runs, and one that may
        // do nothing at all learns nothing.
        let hears = may != .device(start: false, progress: false) && (may.seeProgress || running?.remoteDeviceId == id)
        if s.isBusy != (running != nil && hears) { return "the device shows \(s.activity); on the phone runs \(String(describing: running))" }
        if s.isSendingTask { return "a task is still on its way" }
        if s.stop == .asked || (s.stop != nil && !s.isBusy) { return "a Stop of nothing: \(String(describing: s.stop))" }

        let asked = center.broker.pendingConfirmation?.request
        let mayAnswer = asked.map { !$0.phoneOnly && may.approve && (try? remotelyApprovable(category: $0.category)) == true } ?? false
        if (s.question != nil) != (asked != nil && (may.seeProgress || mayAnswer)) || s.question.map(\.canApprove) ?? false != mayAnswer {
            return "the device shows the question \(String(describing: s.question)); open is \(String(describing: asked?.summary)), answerable \(mayAnswer)"
        }
        if may.seeProgress, running != nil, s.progress?.waitingForUnlock ?? false != waitsForUnlock {
            return "the device shows \(String(describing: s.progress)); the run waits for an unlock: \(waitsForUnlock)"
        }

        let pictures = c.live.model.timeline
        if known.watchScreen {
            if s.watchWanted, s.live != .watching { return "the device wants to watch and may: \(s.live)" }
            if s.live == .watching, pictures.steps.map(\.caption) != view.viewer.timeline.steps.map(\.caption) || pictures.currentScreenId != view.viewer.timeline.currentScreenId {
                return "the device watches \(pictures.steps.map(\.caption)); on the phone \(view.viewer.timeline.steps.map(\.caption))"
            }
        } else if s.live == .watching || pictures != .empty {
            return "a picture without its permission: \(s.live)"
        }

        if let lost = sent.first(where: { !started.contains($0) && !returned.contains($0) }) { return "\u{201C}\(lost)\u{201D} is lost" }
        if let last, last.origin.remoteDeviceId == id, running == nil, last.hub == r.hubsMade, may.seeProgress {
            guard case .ended(let end) = s.activity, end.status == last.status else {
                return "its own task ended \(last.status); the device shows \(s.activity)"
            }
        }
        // A device that does not know whether the phone took its task cannot tell an end it has
        // shown from that task's (the phone repeats one for 15 s).
        let unsure = returned.subtracting(started).count
        let ends = s.entries.filter { $0.kind == .outcome }.count
        if ends > ended + unsure { return "\(ends) ends of \(ended) tasks: \(s.entries.map(\.text))" }
        return nil
    }

    /// What a device may never hold, and what this one may not hold as far as it knows.
    private func heldWithoutPermission() -> String? {
        let state = Mirror(reflecting: c.state).children.map { "\($0.label ?? ""): \($0.value)" }
        let held = state + c.received.map { "received \($0)" }
        let pictures = String(decoding: c.live.model.encode() ?? Data(), as: UTF8.self)
        if pictures.contains(Self.notice) || held.contains(where: { $0.contains(Self.notice) }) { return "the lock screen reached the device" }
        guard let may = c.state.permissions, !may.seeScreenText else { return nil }
        for secret in [Self.page, Self.result] {
            guard let place = held.first(where: { $0.contains(secret) }) else { continue }
            return "\(secret) on a device that may not see screen text, in \(place)"
        }
        return nil
    }
}

@Suite("Random runs of remote control", .timeLimit(.minutes(20)))
struct RemoteRandomTests {
    private static func number(_ name: String, _ standard: Int) -> Int {
        ProcessInfo.processInfo.environment[name].flatMap(Int.init) ?? standard
    }

    /// Steps that belong together, so that a run gets somewhere.
    private static func story(_ d: inout ShellDice, _ n: inout Int) -> [RemoteStep] {
        n += 1
        let text = d.pick(["Turn off Wi-Fi", "Turn off Wi-Fi", "Delete my account", "Ask me which network"]) + " \(n)"
        let start: RemoteStep = d.chance(60) ? .deviceStarts(text) : .ownerStarts(text)
        let answer: RemoteStep = d.chance(50) ? .deviceAnswers(d.chance(80)) : .phoneAnswers(d.chance(80))
        let wait = RemoteStep.breathe(d.below(40))
        switch d.below(13) {
        case 0, 1: return [start, .breathe(10 + d.below(30)), answer, wait, .phoneAnswers(true), wait]
        case 2: return [start, wait, .line(false), .breathe(d.below(30)), .phoneAnswers(true), .breathe(20 + d.below(150)), .phoneAnswers(true), .line(true)]
        case 3: return [.line(false), start, wait, .line(true)]
        case 4: return [start, d.chance(50) ? wait : .breathe(0), .deviceStops, wait]
        case 5: return [start, wait, .lock(true), d.chance(50) ? .rest : .breathe(30 + d.below(60)), .lock(false), answer]
        case 6: return [.mayWatch(true), .watches(true), start, .breathe(20), .phoneAnswers(true), wait, .phoneAnswers(true), .mayWatch(d.chance(60))]
        case 7: return [start, wait, .remote(false), answer, .remote(true)]
        case 8: return [start, wait, .remove]
        case 9: return [.disconnect, start, d.pick([.front, .reconnect])]
        case 10: return [start, wait, .hubFails, answer]
        case 11: return [start, wait, permissions(&d), answer, permissions(&d)]
        default: return [.dismiss, .watches(d.chance(70)), permissions(&d)]
        }
    }

    private static func permissions(_ d: inout ShellDice) -> RemoteStep {
        .allow(start: d.chance(75), progress: d.chance(75), text: d.chance(40), approve: d.chance(50))
    }

    private static func noise(_ d: inout ShellDice) -> RemoteStep {
        switch d.below(14) {
        case 0: .ownerStops
        case 1: .deviceStops
        case 2, 3: .phoneAnswers(d.chance(70))
        case 4: .deviceAnswers(d.chance(70))
        case 5: .lock(d.chance(40))
        case 6: .line(d.chance(50))
        case 7: .remote(d.chance(60))
        case 8: permissions(&d)
        case 9: .mayWatch(d.chance(60))
        case 10: .watches(d.chance(70))
        case 11: d.pick([.hubFails, .disconnect, .reconnect, .front, .dismiss])
        default: .breathe(d.below(60))
        }
    }

    /// The steps of a seed. In the end the phone is locked for a while in every fourth run, the
    /// device answers in every other fourth, and the owner stops what runs.
    static func steps(_ seed: UInt64) -> [RemoteStep] {
        var d = ShellDice(seed), n = 0
        var steps: [RemoteStep] = [permissions(&d)]
        for _ in 0..<(2 + d.below(5)) {
            for step in story(&d, &n) {
                steps.append(step)
                if d.chance(20) { steps.append(noise(&d)) }
            }
            if d.chance(70) { steps.append(.rest) }
        }
        let last = "Turn off Wi-Fi at last"
        switch seed % 4 {
        case 0: steps += [.ownerStarts(last), .lock(true), .rest]
        case 1: steps += [.allow(start: true, progress: true, text: false, approve: true), .lock(false), .rest, .deviceStarts(last), .rest, .deviceAnswers(true), .rest]
        default: break
        }
        return steps + [.lock(false), .rest, .ownerStops, .rest]
    }

    @MainActor
    private static func play(_ steps: [RemoteStep], _ name: String) async -> ([String], [String: Int]) {
        let world = RemoteWorld(name)
        await world.play(steps)
        world.end()
        return (world.problems, world.reached)
    }

    /// Seeds handed out and what came of them, for the runs that go on side by side.
    private final class Tally: Sendable {
        private let next: Mutex<Int>
        private let end: Int
        private let reached = Mutex<[String: Int]>([:])
        private let failures = Mutex(0)

        init(_ seeds: Range<Int>) {
            next = Mutex(seeds.lowerBound)
            end = seeds.upperBound
        }

        /// The next seed; none after so many failures: they say enough.
        func seed() -> Int? {
            guard failures.withLock({ $0 }) < 8 else { return nil }
            let seed = next.withLock { n in defer { n += 1 }; return n }
            return seed < end ? seed : nil
        }

        func add(_ got: [String: Int], failed: Bool) {
            reached.withLock { all in for (what, n) in got { all[what, default: 0] += n } }
            if failed { failures.withLock { $0 += 1 } }
        }

        var all: [String: Int] { reached.withLock { $0 } }
    }

    @Test("whatever happens, at rest a device shows what is true on the phone, as far as it may see it, and nothing it asked for is lost")
    func randomRuns() async {
        let first = Self.number("JARVIS_REMOTE_SEED", 1)
        let tally = Tally(first..<(first + Self.number("JARVIS_REMOTE_RUNS", 60)))
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<Self.number("JARVIS_REMOTE_WIDTH", 8) {
                group.addTask {
                    while let seed = tally.seed() {
                        let steps = Self.steps(UInt64(seed))
                        let (problems, reached) = await Self.play(steps, "remote-random-\(seed)")
                        tally.add(reached, failed: !problems.isEmpty)
                        guard let problem = problems.first else { continue }
                        Issue.record("seed \(seed): \(problem)\n  \(steps.map { "\($0)" }.joined(separator: "\n  "))")
                    }
                }
            }
        }
        let all = tally.all
        print("remote random runs:", all.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))
        for what in ["at rest", "running on the device", "question on the device", "answerable on the device", "answered on the device",
                     "waiting on the device", "watched steps", "end on the device", "paired again"] {
            #expect(all[what, default: 0] > 0, "no run got to: \(what)")
        }
    }
}
