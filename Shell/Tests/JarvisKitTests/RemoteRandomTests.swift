import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Random runs of remote control: the real service, hub, clients and controllers' models of one
// phone and two devices, with lines that are cut, locks, questions, a workflow, starts that lack
// something, permissions that come and go, a hub that fails, devices that are removed or whose
// Jarvis is opened again. Again and again everything comes to rest, and then what each device
// shows must be what is true on the phone, as far as this device may see it.
//
//   JARVIS_REMOTE_RUNS=5000 JARVIS_REMOTE_SEED=1 swift test --filter RemoteRandom
//   JARVIS_REMOTE_SHRINK=1  also looks for a shorter list of steps that still fails

enum RemoteStep: Equatable, Sendable {
    case ownerStarts(String), ownerStops
    /// The owner's workflow: a task, a question, another task.
    case workflow
    /// The question that is open, answered on the phone.
    case phoneAnswers(Bool)
    case lock(Bool), remote(Bool)
    /// Something a task needs is missing (or no longer); no look for it ends in the next so many
    /// milliseconds.
    case missing(Bool), look(Int)
    /// An internal error: the hub is built again.
    case hubFails
    /// The owner leaves the run view.
    case dismiss
    case device(Int, RemoteDeviceStep)
    /// So many milliseconds pass.
    case breathe(Int)
    /// Everything works again and comes to rest; every device must show the truth.
    case rest
}

enum RemoteDeviceStep: Equatable, Sendable {
    case starts(String), stops, answers(Bool)
    /// It runs the phone's skill, or its workflow.
    case runsSkill, runsWorkflow
    /// Everything gets through, or nothing.
    case line(Bool)
    /// iOS keeps it out of the local network, or no longer does.
    case keptOut(Bool)
    case allow(start: Bool, progress: Bool, text: Bool, approve: Bool)
    case mayWatch(Bool), watches(Bool)
    case disconnect, reconnect, front
    /// Jarvis is closed there and opened again.
    case opensAgain
    /// The owner removes the device, perhaps while nothing reaches it, and pairs it again.
    case removed(away: Bool)
}

/// One device: its line, its controller's model, what it asked for and got back.
@MainActor
private final class RemoteDevice {
    let line: CuttableDialer
    private let r: RemoteHarness
    private let secrets = InMemorySecretStore()
    private(set) var c: RemoteControllerModel
    private(set) var id = ""

    // Since it was paired or its Jarvis opened:
    var sent: Set<String> = []
    private(set) var returned: Set<String> = []
    /// The phone's skills and workflows it asked for, and those that began.
    var runs = (asked: 0, begun: 0)
    /// Tasks that ended.
    var ended = 0
    /// Ends it may be told once more: opened again, it does not know which it has shown.
    private(set) var again = 0

    init(_ r: RemoteHarness) {
        self.r = r
        line = CuttableDialer(r.transport)
        c = Self.model(r, line, secrets)
        listen()
    }

    private static func model(_ r: RemoteHarness, _ line: CuttableDialer, _ secrets: InMemorySecretStore) -> RemoteControllerModel {
        r.controller(secrets: secrets, dialer: line,
                     policy: ControllerReconnectPolicy(initialDelayMs: 5, maxDelayMs: 20, maxAttempts: 6, maxRefusals: 3),
                     heartbeat: RemoteHeartbeat(pingIntervalMs: 40, maxUnansweredPings: 2, answerTimeoutMs: 200, phoneIdleTimeoutMs: 60_000))
    }

    /// Takes back what did not reach the phone, as the composer does.
    private func listen() {
        c.onChange = { [weak self] in
            guard let self, let text = self.c.takeReturnedTask() else { return }
            self.returned.insert(text)
        }
    }

    /// The phone's clock runs ten times as fast here (`RemoteWorld`), so on a busy computer it gives a
    /// handshake up after a second and says so in its log. That says nothing about remote control: the
    /// owner taps Pair again.
    func pair() async throws {
        let giveUp = ContinuousClock.now + .seconds(20)
        while true {
            c.forget()
            (sent, returned, runs, ended, again) = ([], [], (0, 0), 0, 0)
            let before = handshakesGivenUp
            do {
                id = try await r.pair(c)
                return
            } catch {
                guard handshakesGivenUp != before, ContinuousClock.now < giveUp else { throw error }
            }
        }
    }

    /// Several of them within a minute are one line with a number.
    private var handshakesGivenUp: [String] {
        r.service.audit.entries.map(\.text).filter { $0.contains(RemoteAuditText.describe(CloseReason.handshakeTimeout)) }
    }

    func openAgain() {
        c.onChange = nil
        c.disconnect()
        c = Self.model(r, line, secrets)
        listen()
        (sent, returned, runs, ended, again) = ([], [], (0, 0), 0, 1)
        c.activate()
    }

    /// The phone has told it that it was removed, or does not accept it any more.
    var isShutOut: Bool {
        guard case .disconnected(let d) = c.state.phase else { return false }
        return d.reason == .refused || d.reason == .notAccepted
    }

    /// Everything it holds, in words.
    var held: [String] {
        Mirror(reflecting: c.state).children.map { "\($0.label ?? ""): \($0.value)" } + c.received.map { "received \($0)" }
            + ["the picture: " + String(decoding: c.live.model.encode() ?? Data(), as: UTF8.self)]
    }
}

/// One phone and two devices, and what went wrong between them.
@MainActor
private final class RemoteWorld {
    /// On the page the phone reads, on its lock screen, and in the model's own words at the end.
    private static let page = "PAGE-SECRET", notice = "LOCK-SECRET", result = "Wi-Fi is off"
    /// What only the list of the phone's skills says.
    private static let listed = "LIST-SECRET"

    private let phone = StagedPhone(words: page, notice: notice)
    private let gate = StartGate()
    private let r: RemoteHarness
    private let devices: [RemoteDevice]
    private let view: FedPhoneViewer
    private let workflow: String?
    /// How long it waits for something to become so.
    private let patience: Duration
    private(set) var problems: [String] = []
    /// What the runs reached: one that never gets anywhere finds nothing.
    private(set) var reached: [String: Int] = [:]

    // What is true on the phone.
    private var waitsForUnlock = false
    private var started: Set<String> = []
    /// The last session, while nothing has happened since that would hide its end from a device.
    private var last: (device: String, status: OutcomeStatus, hub: Int)?
    /// The hub there was when Jarvis began to look at the last start.
    private var hubAtLook = 0

    init(_ name: String, patience: Duration) {
        // Ten times as fast as the wall clock: the hub's limits per second do not stand in the
        // way of a run that asks for a day's worth in a second.
        let began = ContinuousClock.now
        let phone = phone
        r = RemoteHarness(name, rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil), gate: gate, demoRunner: { _, _ in phone },
                          configuration: RemoteHarness.quickLockChecks,
                          clock: { 1_000_000 + UInt64((ContinuousClock.now - began) / .microseconds(100)) })
        self.patience = patience
        devices = [RemoteDevice(r), RemoteDevice(r)]
        view = FedPhoneViewer(r)
        workflow = try? r.base.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .askOwner, text: "Go on?"),
            StepDraft(kind: .runTask, text: "Ask me which network"),
        ])).id
        _ = try? r.base.skills.save(SkillDraft(name: "Lights out", summary: Self.listed, triggers: ["turn off wi-fi"]))
        r.base.center.observe { [weak self] event in self?.saw(event) }
        gate.onLook = { [weak self] in if let self { self.hubAtLook = self.r.hubsMade } }
    }

    func end() {
        gate.hang?.release()
        r.cleanUp()
    }

    private func saw(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session):
            waitsForUnlock = false
            if session.skill == nil { started.insert(session.text) } else { began(session.origin) }
        case .workflowStarted(let slot):
            began(slot.origin)
        case .session(_, .update(.progress(let progress))):
            waitsForUnlock = progress.waitingForUnlock
        case .sessionFinished(let session, let outcome):
            waitsForUnlock = false
            if session.origin.workflow == nil { ended(session.origin, outcome.outcome.status) }
        case .sessionRefused(let session, _):
            // The owner's own start that came to nothing is told to nobody.
            guard session.origin.remoteDeviceId != nil else { break }
            ended(session.origin, .failed)
            // A hub made since knows nothing of it; the device has its text back.
            if hubAtLook != r.hubsMade { last = nil }
        case .workflowFinished(let slot, let outcome):
            ended(slot.origin, RemoteControlService.outcome(outcome).status)
        case .workflowRefused(let slot, _):
            guard slot.origin.remoteDeviceId != nil else { break }
            ended(slot.origin, .failed)
            if hubAtLook != r.hubsMade { last = nil }
        default:
            break
        }
    }

    private func began(_ origin: TaskOrigin) {
        devices.first { $0.id == origin.remoteDeviceId }?.runs.begun += 1
    }

    private func ended(_ origin: TaskOrigin, _ status: OutcomeStatus) {
        for d in devices { d.ended += 1 }
        last = origin.remoteDeviceId.map { ($0, status, r.hubsMade) }
    }

    private func reach(_ what: String) { reached[what, default: 0] += 1 }

    // MARK: - Steps

    func play(_ steps: [RemoteStep]) async {
        do {
            for d in devices { try await d.pair() }
        } catch {
            return problems.append("could not pair: \(error); the phone noted \(r.service.audit.entries.prefix(8).map(\.text))")
        }
        for (n, step) in steps.enumerated() where problems.isEmpty {
            await play(step)
            for (i, d) in devices.enumerated() {
                if let what = heldWithoutPermission(d) { problems.append("device \(i): \(what)") }
            }
            if !problems.isEmpty { problems[problems.count - 1] += " (step \(n + 1), \(step))" }
        }
    }

    private func play(_ step: RemoteStep) async {
        let center = r.base.center
        switch step {
        case .ownerStarts(let text): _ = center.start(text)
        case .ownerStops: r.base.runner.isRunning ? r.base.runner.cancel() : center.cancelSession()
        case .workflow: if let workflow { _ = r.base.runner.start(id: workflow) }
        case .phoneAnswers(let yes): phoneAnswers(yes)
        case .lock(let locked): phone.setLocked(locked)
        case .remote(let on): r.service.setEnabled(on)
        case .missing(let missing): gate.block = missing ? StartGateTests.runnerMissing : nil
        case .look(let ms): look(ms)
        case .hubFails:
            r.probe?.poisonNext.withLock { $0 = true }
            r.service.tick()
        case .dismiss: if !center.isBusy { view.dismiss() }
        case .device(let i, let step): await play(step, devices[i])
        case .breathe(let ms): try? await Task.sleep(for: .milliseconds(ms))
        case .rest: await rest()
        }
    }

    private func play(_ step: RemoteDeviceStep, _ d: RemoteDevice) async {
        switch step {
        case .starts(let text): if (try? d.c.startTask(text)) != nil { d.sent.insert(text) }
        case .runsSkill:
            guard (try? d.c.runSkill("lights-out")) != nil else { break }
            d.runs.asked += 1
            reach("skill from a device")
        case .runsWorkflow:
            guard let workflow, (try? d.c.runWorkflow(workflow)) != nil else { break }
            d.runs.asked += 1
            reach("workflow from a device")
        case .stops: try? d.c.stop()
        case .answers(let yes):
            if (try? d.c.answer(approved: yes, to: d.c.state.question?.requestId)) != nil { reach("answered on a device") }
        case .line(let works): d.line.cut(!works)
        case .keptOut(let out): d.line.refuse(out)
        case .allow(let start, let progress, let text, let approve):
            last = nil
            try? r.service.setPermissions(deviceId: d.id, .device(start: start, progress: progress, text: text, approve: approve))
        case .mayWatch(let may): try? r.service.setWatchScreen(deviceId: d.id, may)
        case .watches(let watches): try? watches ? d.c.startWatching() : d.c.stopWatching()
        case .disconnect: d.c.disconnect()
        case .reconnect: d.c.reconnect()
        case .front: d.c.cameToFront()
        case .opensAgain:
            last = nil
            d.openAgain()
            reach("opened again")
        case .removed(let away): await remove(d, away: away)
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

    private func look(_ ms: Int) {
        let latch = Latch()
        gate.hang?.release()
        gate.hang = latch
        Task {
            try? await Task.sleep(for: .milliseconds(ms))
            latch.release()
        }
    }

    private func remove(_ d: RemoteDevice, away: Bool) async {
        guard r.service.isOn else { return }
        let center = r.base.center, old = d.id
        // Of a workflow's task the workflow says who asked for it.
        let asker = { (center.workflow?.origin ?? center.session?.origin)?.remoteDeviceId }
        do {
            if away { d.line.cut() }
            let other = center.session.flatMap { asker() == old || center.isStopping ? nil : $0.id }
            try r.service.revoke(deviceId: old)
            if let other, center.session?.id != other || center.isStopping { return problems.append("removing a device stopped the task of another") }
            guard await soon({ asker() != old }) else { return problems.append("the task of a removed device goes on") }
            d.line.cut(false)
            d.line.refuse(false)
            if away {
                d.c.reconnect()
                guard await soon({ d.isShutOut }) else { return problems.append("a removed device is not shut out: \(d.c.state.phase)") }
                let s = d.c.state
                if s.permissions != nil || s.question != nil || s.progress != nil || s.isBusy || d.c.live.model.timeline != .empty
                    || d.held.contains(where: { $0.contains(Self.page) || $0.contains(Self.result) }) {
                    return problems.append("a removed device still holds \(d.held)")
                }
                reach("shut out")
            }
            last = nil
            try await d.pair()
            reach("paired again")
        } catch {
            problems.append("could not pair again: \(error); the device is \(d.c.state.phase); the phone noted \(r.service.audit.entries.prefix(8).map(\.text))")
        }
    }

    private func soon(_ condition: () -> Bool) async -> Bool {
        let limit = ContinuousClock.now + patience
        while !condition() {
            guard ContinuousClock.now < limit else { return false }
            try? await Task.sleep(for: .milliseconds(5))
        }
        return true
    }

    // MARK: - What must be true

    private func rest() async {
        for d in devices {
            d.line.cut(false)
            d.line.refuse(false)
        }
        if !r.service.isOn { r.service.setEnabled(true) }
        var difference: String?
        var calm = 0
        let atRest = await soon {
            for d in devices { if case .disconnected(let why) = d.c.state.phase, !why.retrying { d.c.reconnect() } }
            r.service.tick()
            difference = self.difference()
            calm = difference == nil ? calm + 1 : 0
            return calm == 3
        }
        guard atRest else { return problems.append("at rest, \(difference ?? "nothing stays as it is")") }
        reach("at rest")
        for d in devices {
            let s = d.c.state
            if s.isBusy { reach(r.base.runner.isRunning ? "workflow on a device" : "running on a device") }
            if s.question != nil { reach("question on a device") }
            if s.canAnswer { reach("answerable on a device") }
            if waitsForUnlock, s.progress?.waitingForUnlock == true { reach("waiting on a device") }
            if s.live == .watching, !d.c.live.model.timeline.steps.isEmpty { reach("watched steps") }
            if case .ended = s.activity { reach("end on a device") }
        }
    }

    /// The first thing a device shows that is not so.
    private func difference() -> String? {
        if r.base.center.isBusy, r.base.center.runningOrigin == nil { return "a start is still looked at" }
        for (i, d) in devices.enumerated() {
            if let what = difference(d) { return "device \(i): \(what)" }
        }
        return nil
    }

    private func difference(_ d: RemoteDevice) -> String? {
        let s = d.c.state, center = r.base.center
        guard s.isConnected else { return "not connected: \(s.phase)" }
        guard let known = r.service.devices.first(where: { $0.id == d.id }) else { return "the phone does not know it" }
        guard let may = s.permissions, may == known.permissions else {
            return "it may \(String(describing: s.permissions)), it says; the phone says \(known.permissions)"
        }
        let running = center.runningOrigin
        // A device that would not hear of a task's end is not told that it runs, and one that may
        // do nothing at all learns nothing.
        let hears = may != .device(start: false, progress: false) && (may.seeProgress || running?.remoteDeviceId == d.id)
        if s.isBusy != (running != nil && hears) { return "it shows \(s.activity); on the phone runs \(String(describing: running))" }
        if s.isSendingTask { return "a task is still on its way" }
        if may.startTasks != (s.catalog?.skills.map(\.summary) == [Self.listed]) { return "it has the list \(String(describing: s.catalog))" }
        if s.stop == .asked || (s.stop != nil && !s.isBusy) { return "a Stop of nothing: \(String(describing: s.stop))" }

        let asked = center.broker.pendingConfirmation?.request
        let mayAnswer = asked.map { !$0.phoneOnly && may.approve && (try? remotelyApprovable(category: $0.category)) == true } ?? false
        if (s.question != nil) != (asked != nil && (may.seeProgress || mayAnswer)) || s.question.map(\.canApprove) ?? false != mayAnswer {
            return "it shows the question \(String(describing: s.question)); open is \(String(describing: asked?.summary)), answerable \(mayAnswer)"
        }
        if may.seeProgress, running != nil, s.progress?.waitingForUnlock ?? false != waitsForUnlock {
            return "it shows \(String(describing: s.progress)); the run waits for an unlock: \(waitsForUnlock)"
        }

        let pictures = d.c.live.model.timeline
        if known.watchScreen {
            if s.watchWanted, s.live != .watching { return "it wants to watch and may: \(s.live)" }
            let there = view.viewer.timeline
            let same = pictures.steps.map(\.number) == there.steps.map(\.number) && pictures.currentScreenId == there.currentScreenId
                && (!may.seeScreenText || pictures.steps.map(\.caption) == there.steps.map(\.caption))
            if s.live == .watching, !same { return "it watches \(pictures.steps.map(\.caption)); on the phone \(there.steps.map(\.caption))" }
        } else if s.live == .watching {
            return "it watches without the permission"
        }
        // Nobody would tell it when the permission goes.
        if s.live != .watching, pictures != .empty { return "a picture stayed: \(s.live)" }

        if let lost = d.sent.first(where: { !started.contains($0) && !d.returned.contains($0) }) { return "\u{201C}\(lost)\u{201D} is lost" }
        if let last, last.device == d.id, running == nil, last.hub == r.hubsMade, may.seeProgress {
            guard case .ended(let end) = s.activity, end.status == last.status else {
                return "its own task ended \(last.status); it shows \(s.activity)"
            }
        }
        // A device that does not know whether the phone took its task cannot tell an end it has
        // shown from that task's (the phone repeats one for 15 s).
        let unsure = d.returned.subtracting(started).count + max(0, d.runs.asked - d.runs.begun) + d.again
        let ends = s.entries.filter { $0.kind == .outcome }.count
        if ends > d.ended + unsure { return "\(ends) ends of \(d.ended) tasks: \(s.entries.map(\.text))" }
        return nil
    }

    /// What a device may never hold, and what this one may not hold as far as it knows. (Before
    /// the phone's welcome it knows only what it was allowed on the last connection.)
    private func heldWithoutPermission(_ d: RemoteDevice) -> String? {
        let held = d.held
        if held.contains(where: { $0.contains(Self.notice) }) { return "the lock screen reached it" }
        guard d.c.isWelcomed, let may = d.c.state.permissions else { return nil }
        if !may.startTasks, let place = held.first(where: { $0.contains(Self.listed) }) {
            return "the list without \u{201C}Start and stop tasks\u{201D}, in \(place)"
        }
        guard !may.seeScreenText else { return nil }
        // A question it may answer names the app; the picture never does without that permission.
        for secret in [Self.page, Self.result, DemoPhone.bundleId] {
            let places = secret == DemoPhone.bundleId ? held.suffix(1) : held[...]
            guard let place = places.first(where: { $0.contains(secret) }) else { continue }
            return "\(secret) without \u{201C}See what Jarvis sees\u{201D}, in \(place)"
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
    private static func story(_ r: inout ShellDice, _ n: inout Int) -> [RemoteStep] {
        n += 1
        let d = r.below(2)
        let text = r.pick(["Turn off Wi-Fi", "Turn off Wi-Fi", "Delete my account", "Ask me which network"]) + " \(n)"
        let start: RemoteStep = switch r.below(13) {
        case 0..<6: .device(d, .starts(text))
        case 6..<9: .ownerStarts(text)
        case 9, 10: .device(d, .runsSkill)
        case 11: .device(d, .runsWorkflow)
        default: .workflow
        }
        let answer: RemoteStep = r.chance(50) ? .device(r.chance(70) ? d : 1 - d, .answers(r.chance(80))) : .phoneAnswers(r.chance(80))
        let wait = RemoteStep.breathe(r.below(40))
        switch r.below(16) {
        case 0, 1: return [start, .breathe(10 + r.below(30)), answer, wait, .phoneAnswers(true), wait]
        case 2: return [start, wait, .device(d, .line(false)), .breathe(r.below(30)), .phoneAnswers(true), .breathe(20 + r.below(150)), .phoneAnswers(true), .device(d, .line(true))]
        case 3: return [.device(d, .line(false)), start, wait, .device(d, .line(true))]
        case 4: return [start, r.chance(50) ? wait : .breathe(0), .device(r.chance(70) ? d : 1 - d, .stops), wait]
        case 5: return [start, wait, .lock(true), r.chance(50) ? .rest : .breathe(30 + r.below(60)), .lock(false), answer]
        case 6: return [.device(d, .mayWatch(true)), .device(d, .watches(true)), start, .breathe(20), .phoneAnswers(true), wait, .phoneAnswers(true), .device(d, .mayWatch(r.chance(60)))]
        case 7: return [start, wait, .remote(false), answer, .remote(true)]
        case 8: return [start, wait, .device(r.chance(70) ? d : 1 - d, .removed(away: r.chance(50)))]
        case 9: return [.device(d, .disconnect), start, .device(d, r.pick([.front, .reconnect]))]
        case 10: return [start, wait, .hubFails, answer]
        case 11: return [start, wait, .device(d, permissions(&r)), answer, .device(d, permissions(&r))]
        case 12: return [start, wait, .device(d, .opensAgain), answer]
        case 13: return [.look(r.below(40)), .missing(r.chance(60)), start, wait, r.pick([.device(d, .stops), .hubFails, answer]), .missing(false)]
        case 14: return [.workflow, .breathe(20), .phoneAnswers(true), .breathe(20), .phoneAnswers(true), .breathe(20), .phoneAnswers(r.chance(80)), wait, .phoneAnswers(true)]
        default: return [.dismiss, .device(d, .watches(r.chance(70))), .device(d, permissions(&r))]
        }
    }

    private static func permissions(_ r: inout ShellDice) -> RemoteDeviceStep {
        .allow(start: r.chance(75), progress: r.chance(75), text: r.chance(40), approve: r.chance(50))
    }

    private static func noise(_ r: inout ShellDice) -> RemoteStep {
        let d = r.below(2)
        return switch r.below(17) {
        case 0: .ownerStops
        case 1: .device(d, .stops)
        case 2, 3: .phoneAnswers(r.chance(70))
        case 4: .device(d, .answers(r.chance(70)))
        case 5: .lock(r.chance(40))
        case 6: .device(d, .line(r.chance(50)))
        case 7: .remote(r.chance(60))
        case 8: .device(d, permissions(&r))
        case 9: .device(d, .mayWatch(r.chance(60)))
        case 10: .device(d, .watches(r.chance(70)))
        case 11: r.pick([.hubFails, .dismiss, .missing(false), .look(10)])
        case 12: .device(d, r.pick([.disconnect, .reconnect, .front, .opensAgain, .keptOut(true), .keptOut(false)]))
        default: .breathe(r.below(60))
        }
    }

    /// The steps of a seed. In the end the phone is locked for a while in every fourth run, a
    /// device answers in every other fourth, and the owner stops what runs.
    static func steps(_ seed: UInt64) -> [RemoteStep] {
        var r = ShellDice(seed), n = 0
        var steps: [RemoteStep] = [.device(0, permissions(&r)), .device(1, permissions(&r))]
        for _ in 0..<(2 + r.below(5)) {
            for step in story(&r, &n) {
                steps.append(step)
                if r.chance(20) { steps.append(noise(&r)) }
            }
            if r.chance(70) { steps.append(.rest) }
        }
        let last = "Turn off Wi-Fi at last"
        switch seed % 4 {
        case 0: steps += [.missing(false), .ownerStarts(last), .lock(true), .rest]
        case 1: steps += [.device(0, .allow(start: true, progress: true, text: false, approve: true)), .missing(false), .lock(false), .rest,
                          .device(0, .starts(last)), .rest, .device(0, .answers(true)), .rest]
        default: break
        }
        return steps + [.lock(false), .rest, .ownerStops, .rest]
    }

    @MainActor
    private static func play(_ steps: [RemoteStep], _ name: String, patience: Duration = .seconds(20)) async -> ([String], [String: Int]) {
        let world = RemoteWorld(name, patience: patience)
        await world.play(steps)
        world.end()
        return (world.problems, world.reached)
    }

    /// A shorter list that still fails: steps are taken out while one of a few tries fails.
    private static func shrink(_ steps: [RemoteStep], _ name: String) async -> [RemoteStep] {
        var best = steps
        var size = max(1, best.count / 2)
        while true {
            var at = 0
            while at < best.count {
                var fewer = best
                fewer.removeSubrange(at..<min(best.count, at + size))
                var fails = false
                for _ in 0..<3 where !fails { fails = await !play(fewer, name, patience: .seconds(1)).0.isEmpty }
                if fails { best = fewer } else { at += size }
            }
            if size == 1 { return best }
            size /= 2
        }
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
                        var steps = Self.steps(UInt64(seed))
                        let name = "remote-random-\(seed)"
                        let (problems, reached) = await Self.play(steps, name)
                        tally.add(reached, failed: !problems.isEmpty)
                        guard let problem = problems.first else { continue }
                        if Self.number("JARVIS_REMOTE_SHRINK", 0) != 0 { steps = await Self.shrink(steps, name) }
                        Issue.record("seed \(seed): \(problem)\n  \(steps.map { "\($0)" }.joined(separator: "\n  "))")
                    }
                }
            }
        }
        let all = tally.all
        print("remote random runs:", all.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))
        // A few runs of one seed, to look at a failure, need not get everywhere.
        guard Self.number("JARVIS_REMOTE_RUNS", 60) >= 60 else { return }
        for what in ["at rest", "running on a device", "workflow on a device", "question on a device", "answerable on a device", "answered on a device",
                     "waiting on a device", "watched steps", "end on a device", "paired again", "shut out", "opened again",
                     "skill from a device", "workflow from a device"] {
            #expect(all[what, default: 0] > 0, "no run got to: \(what)")
        }
    }
}
