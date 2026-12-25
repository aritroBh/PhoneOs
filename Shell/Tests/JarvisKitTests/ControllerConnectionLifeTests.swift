import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// How the controller notices that the phone is gone, and what becomes of what it asked for:
// a Stop is confirmed or shown as not confirmed, a typed task reaches the phone or comes
// back to the composer. (docs/reviews/2026-12-24/remote.md, REM-6, REM-10 and REM-12.)

/// Pings and answers fall due within milliseconds; `answers` alone when only the wait for an
/// answer is looked at.
private func quick(pings: Bool = true, answers: Bool = true) -> RemoteHeartbeat {
    RemoteHeartbeat(pingIntervalMs: pings ? 20 : 3_600_000, maxUnansweredPings: 2,
                    answerTimeoutMs: answers ? 50 : 3_600_000, phoneIdleTimeoutMs: 60_000)
}

@Suite("The controller and a phone that stops answering", .timeLimit(.minutes(1)))
@MainActor
struct ControllerConnectionLifeTests {
    private func entries(_ c: RemoteControllerModel) -> [String] { c.state.entries.map(\.text) }

    /// A phone kept busy with the owner's task, and a controller on a line that can be cut.
    private func busyPhone(_ name: String, heartbeat: RemoteHeartbeat)
        async throws -> (RemoteHarness, RemoteControllerModel, CuttableDialer, Latch) {
        let hold = Latch()
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness(name, demoRunner: { _, _ in phone })
        let line = CuttableDialer(r.transport)
        // One long pause before it tries again, so that a test sees what the loss left.
        let c = r.controller(dialer: line, policy: ControllerReconnectPolicy(initialDelayMs: 3_600_000, maxDelayMs: 3_600_000),
                             heartbeat: heartbeat)
        try await r.pair(c)
        try r.ownerStarts()
        try await eventually("the running task") { c.state.canStop }
        return (r, c, line, hold)
    }

    // MARK: - REM-6

    @Test("a phone that says nothing any more is not shown as connected; back again, the device finds it")
    func silentPhone() async throws {
        let r = RemoteHarness("life-silent")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, heartbeat: quick())
        try await r.pair(c)
        line.cut()
        try await eventually("the loss") { !c.state.isConnected }
        #expect(entries(c).contains("The phone stopped answering"), "\(entries(c))")
        line.cut(false)
        try await eventually("the phone again") {
            // The retries may have been used up meanwhile.
            if case .disconnected(let d) = c.state.phase, !d.retrying, !d.slowRetry { c.reconnect() }
            return c.state.isConnected
        }
    }

    @Test("a phone that answers stays connected through many pings")
    func answeringPhone() async throws {
        let r = RemoteHarness("life-answers")
        defer { r.cleanUp() }
        let c = r.controller(heartbeat: quick())
        try await r.pair(c)
        let pongs = { c.received.filter { $0 == .pong }.count }
        let before = pongs()
        try await eventually("ten answers") { pongs() >= before + 10 }
        #expect(c.state.isConnected)
        #expect(!entries(c).contains("The phone stopped answering"))
    }

    /// iOS keeps an app still while it is away: no ping falls due, and nothing tells that the
    /// phone has gone.
    @Test("back in front, a device notices within the time for one answer that the phone has gone")
    func backInFront() async throws {
        let r = RemoteHarness("life-front")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, heartbeat: quick(pings: false))
        try await r.pair(c)
        line.cut()
        c.cameToFront()
        try await eventually("the loss") { !c.state.isConnected }
        #expect(entries(c).contains("The phone stopped answering"), "\(entries(c))")
    }

    @Test("back in front, a device tries a phone again that it could not reach; after Disconnect it does not")
    func triesAgainInFront() async throws {
        let r = RemoteHarness("life-front-again")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, heartbeat: quick())
        try await r.pair(c)
        line.cut()
        try await eventually("the retries to run out") {
            if case .disconnected(let d) = c.state.phase { d.reason == .gaveUp } else { false }
        }
        line.cut(false)
        c.cameToFront()
        try await eventually("the phone again") { c.state.isConnected }
        c.disconnect()
        let dials = line.dials
        c.cameToFront()
        #expect(c.state.phase == .disconnected(.init(reason: .byOwner, retrying: false, attempts: 0)))
        #expect(line.dials == dials)
    }

    @Test("a device that waits for the owner's confirmation stays connected through many pings")
    func waitingDevice() async throws {
        let r = RemoteHarness("life-waiting")
        defer { r.cleanUp() }
        r.autoConfirm = false
        let c = r.controller(heartbeat: quick())
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        try await c.pair(code: try r.service.openPairing().code, address: .inProcess)
        try await eventually("the wait") { c.state.awaitingConfirmation != nil }
        let pongs = { c.received.filter { $0 == .pong }.count }
        try await eventually("ten answers") { pongs() >= 10 }
        #expect(c.state.isConnected && c.state.awaitingConfirmation != nil)
    }

    @Test("Stop: the phone's word that it has it, then the end")
    func confirmedStop() async throws {
        let (r, c, _, hold) = try await busyPhone("life-stop", heartbeat: .never)
        defer { r.cleanUp(); hold.release() }
        try c.stop()
        #expect(c.state.stop == .asked)
        #expect(c.state.statusTitle == "Stopping\u{2026}")
        #expect(!c.state.canStop, "one Stop at a time")
        try await eventually("the end") { if case .ended(let e) = c.state.activity { e.status == .cancelled } else { false } }
        #expect(entries(c).contains("The phone is stopping the task"), "\(entries(c))")
        #expect(c.state.stop == nil)
    }

    /// Before a task begins the phone looks whether something is missing, which can take
    /// seconds. The device shows that it starts, not an idle phone, and can take it back.
    @Test("a task can be stopped from the device before the phone has begun it")
    func stopBeforeTheStart() async throws {
        let looking = Latch()
        let r = RemoteHarness("life-stop-early", gate: StartGate(hang: looking))
        defer { r.cleanUp(); looking.release() }
        let c = r.controller()
        try await r.pair(c)
        try c.startTask("Turn off Wi-Fi")
        try await waitUntil { looking.entered == 1 }
        #expect(c.state.statusTitle == "Starting\u{2026}")
        #expect(c.state.canStop)
        try c.stop()
        try await eventually("the phone's word that it has it") { c.state.stop == .confirmed }
        #expect(c.state.statusTitle == "Stopping\u{2026}")
        looking.release()
        try await eventually("the end") { if case .ended = c.state.activity { true } else { false } }
        #expect(c.state.statusTitle == "Ended \u{00B7} Stopped", "\(entries(c))")
        #expect(r.base.history.first?.status == .cancelled)
        #expect(c.state.returnedTask == nil && c.state.canStartTask)
    }

    @Test("Stop on a phone that no longer answers is shown as not confirmed, never as done")
    func lostStop() async throws {
        let (r, c, line, hold) = try await busyPhone("life-lost-stop", heartbeat: quick(pings: false))
        defer { r.cleanUp(); hold.release() }
        line.cut()
        try c.stop()
        try await eventually("the loss") { !c.state.isConnected }
        #expect(c.state.stop == .notConfirmed)
        #expect(entries(c).contains("The phone did not confirm the Stop. The task may still be running there."), "\(entries(c))")
        #expect(r.base.center.session != nil, "the scenario")

        // Back: the task still runs, and Stop is offered again. It is not sent by itself:
        // by then another task could run.
        line.cut(false)
        c.reconnect()
        try await eventually("the task again") { c.state.canStop }
        #expect(c.state.stop == .notConfirmed)
        #expect(r.base.center.session != nil)
        try c.stop()
        try await eventually("the end") { r.base.center.session == nil }
        try await eventually("no Stop left") { c.state.stop == nil }
    }

    @Test("a Stop that crossed the end of the task: refused, and the phone is free")
    func stopAfterTheEnd() async throws {
        let (r, c, _, hold) = try await busyPhone("life-late-stop", heartbeat: .never)
        defer { r.cleanUp(); hold.release() }
        // The task ends on the phone; the device has not heard of it when it asks for the Stop.
        r.base.center.cancelSession()
        try c.stop()
        try await eventually("an answer") { c.state.stop == nil }
        #expect(!c.state.isBusy)
    }

    /// The Stop was for its own task, which the phone refused: it is busy with one this device
    /// is not told about. That one is stopped, and its end is not told here either.
    @Test("a Stop behind a task the phone refused does not stay on a device that is not told what runs")
    func stopBehindARefusedTask() async throws {
        let (r, c, _, hold) = try await busyPhone("life-stop-refused", heartbeat: .never)
        defer { r.cleanUp(); hold.release() }
        try await r.allow(c, try #require(r.service.devices.first?.id), .device(progress: false))
        try await eventually("a device that does not know what runs") { c.state.canStartTask }
        try c.startTask("Turn off Wi-Fi")
        try c.stop()
        try await eventually("the refusal") { c.state.returnedTask != nil }
        try await eventually("the phone's word on the Stop") { entries(c).contains("The phone is stopping the task") }
        #expect(c.state.stop == nil && c.state.canStartTask, "\(c.state.statusTitle)")
        try await eventually("the end on the phone") { r.base.center.session == nil }
    }

    @Test("a task that did not reach the phone comes back to the composer, once")
    func lostTask() async throws {
        let r = RemoteHarness("life-lost-task")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, heartbeat: quick(pings: false))
        try await r.pair(c)
        line.cut()
        try c.startTask("  Turn off Wi-Fi ")
        #expect(c.state.returnedTask == nil)
        try await eventually("the loss") { !c.state.isConnected }
        #expect(c.state.returnedTask?.text == "Turn off Wi-Fi")
        #expect(c.state.returnedTask?.why == "The connection went before the phone said that the task started. It may be running there: look before you send it again.")
        #expect(c.takeReturnedTask() == "Turn off Wi-Fi")
        #expect(c.state.returnedTask == nil && c.takeReturnedTask() == nil)
        // Nothing is sent by itself later: it could run twice.
        line.cut(false)
        c.reconnect()
        try await eventually("the phone") { c.state.canStartTask }
        #expect(r.base.center.session == nil && r.base.history.isEmpty)
    }

    @Test("a task the phone refuses comes back with the phone's reason")
    func refusedTask() async throws {
        let r = RemoteHarness("life-refused-task")
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        // The permission goes while the task is on its way.
        try r.service.setPermissions(deviceId: id, .device(start: false))
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the text back") { c.state.returnedTask != nil }
        #expect(c.state.returnedTask == .init(text: "Turn off Wi-Fi", why: "The phone refused: this device is not allowed to do that."))
        #expect(r.base.history.isEmpty)
    }

    @Test("a task the phone took but could not start comes back too")
    func taskThatCouldNotStart() async throws {
        let r = RemoteHarness("life-no-start", settingsProblem: { "The rules have to be looked at first." })
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the text back") { c.state.returnedTask != nil }
        #expect(c.state.returnedTask == .init(text: "Turn off Wi-Fi", why: "The phone could not start it. The rules have to be looked at first."))
    }

    @Test("a task that started does not come back, also when the connection goes right after")
    func startedTask() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("life-started", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the start") { c.state.isBusy }
        c.dropConnectionForTesting()
        try await eventually("the loss") { !c.state.isConnected }
        try await eventually("the task again") { c.state.canStop }
        #expect(c.state.returnedTask == nil)
    }

    @Test("an answer that did not reach the phone is said to be not confirmed; the question comes back with the phone")
    func lostAnswer() async throws {
        let r = RemoteHarness("life-lost-answer", rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil))
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, heartbeat: quick(pings: false))
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        let task = try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }
        line.cut()
        try c.answer(approved: true, to: c.state.question?.requestId)
        try await eventually("the loss") { !c.state.isConnected }
        #expect(entries(c).contains("The phone did not confirm your answer."), "\(entries(c))")
        #expect(!entries(c).contains("Approved from this device"))
        #expect(r.base.center.broker.pendingConfirmation != nil, "the scenario")
        line.cut(false)
        c.reconnect()
        try await eventually("the question again") { c.state.canAnswer }
        try c.answer(approved: true, to: c.state.question?.requestId)
        _ = try await value(of: task, "the task")
        #expect(entries(c).contains("Approved from this device"), "\(entries(c))")
    }

    // MARK: - REM-15

    /// A device whose own task runs while it is away, and the end of that task on the phone.
    private func endsWhileAway(_ name: String, _ permissions: RemotePermissions, meanwhile: (RemoteHarness, RemoteControllerModel, String) throws -> Void)
        async throws -> (RemoteHarness, RemoteControllerModel) {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness(name, demoRunner: { _, _ in phone })
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line, policy: ControllerReconnectPolicy(initialDelayMs: 3_600_000, maxDelayMs: 3_600_000),
                             heartbeat: quick())
        let id = try await r.pair(c)
        try await r.allow(c, id, permissions)
        try c.startTask("Turn off Wi-Fi")
        try await eventually("its task on the device") { c.state.canStop }
        line.cut()
        try await eventually("the loss") { !c.state.isConnected }
        try meanwhile(r, c, id)
        hold.release()
        try await eventually("the end on the phone") { r.base.center.session == nil }
        line.cut(false)
        try await reconnected(c)
        #expect(!c.state.isBusy)
        return (r, c)
    }

    /// Connects again and waits until the phone has said, after everything else, what is true now.
    private func reconnected(_ c: RemoteControllerModel) async throws {
        c.reconnect()
        try await eventually("the phone's welcome") { c.isWelcomed }
    }

    private func outcomes(_ c: RemoteControllerModel) -> [String] {
        c.state.entries.filter { $0.kind == .outcome }.map(\.text)
    }

    @Test("a device that was away when its own task ended is told how it ended, and shows it once")
    func missedEnd() async throws {
        let (r, c) = try await endsWhileAway("life-missed", .device()) { _, _, _ in }
        defer { r.cleanUp() }
        #expect(r.base.history.first?.status == .success)
        #expect(c.state.statusTitle == "Ended \u{00B7} Done", "\(entries(c))")
        #expect(outcomes(c).count == 1)
        // The phone cannot know yet that it was heard, and says it again on the next connection.
        c.dropConnectionForTesting()
        try await eventually("the loss") { !c.state.isConnected }
        let mark = c.received.count
        try await reconnected(c)
        #expect(c.received.dropFirst(mark).contains { if case .finished = $0 { true } else { false } }, "the scenario")
        #expect(outcomes(c).count == 1, "\(entries(c))")
        #expect(c.state.statusTitle == "Ended \u{00B7} Done")
        // The next task's end is news, also when it ends in the same words.
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the second end") { outcomes(c).count == 2 }
    }

    @Test("an end the device has shown is not shown again as that of the task that runs by the time it is back")
    func shownEnd() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        let r = RemoteHarness("life-shown-end", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        try c.startTask("Turn off Wi-Fi")
        try await eventually("its end") { outcomes(c).count == 1 }
        phone.holdLooks(hold)
        try r.ownerStarts()
        try await eventually("the owner's task") { c.state.canStop }
        c.dropConnectionForTesting()
        try await eventually("the loss") { !c.state.isConnected }
        let mark = c.received.count
        try await reconnected(c)
        #expect(c.received.dropFirst(mark).contains { if case .finished = $0 { true } else { false } }, "the scenario")
        #expect(outcomes(c).count == 1, "\(entries(c))")
        #expect(c.state.statusTitle == "Task running")
    }

    @Test("after Forget nothing the phone said is left on the device")
    func forgotten() async throws {
        let r = RemoteHarness("life-forgotten")
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try c.startTask("Turn off Wi-Fi")
        try await eventually("its end") { outcomes(c).count == 1 }
        #expect(!c.received.isEmpty)
        c.forget()
        #expect(c.received.isEmpty && c.state == RemoteControllerModel.State())
        #expect(c.live.model.timeline == .empty)
    }

    /// The phone may be there and well: another address, another try do not help.
    @Test("a device that iOS keeps out of the network names the switch, asks for no other address, and connects when its owner is back from Settings")
    func refusedNetwork() async throws {
        let r = RemoteHarness("life-refused-network")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        line.refuse()
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        let code = try r.service.openPairing().code
        await #expect(throws: RemoteControllerError.self) { try await c.pair(code: code, address: .inProcess) }
        #expect(c.state.lastError == LocalNetwork.refusedText)

        line.refuse(false)
        try await r.pair(c)
        line.refuse()
        c.reconnect()
        try await eventually("the refusal") { if case .disconnected(let d) = c.state.phase { d.reason == .networkRefused } else { false } }
        guard case .disconnected(let d) = c.state.phase else { return }
        #expect(!d.retrying && d.reason.text == LocalNetwork.refusedText && !c.state.offersNewAddress)
        line.refuse(false)
        c.cameToFront()
        try await eventually("connected again") { c.state.isConnected }
    }

    @Test("a phone that could not be reached is said to be so once")
    func unreachableOnce() async throws {
        let r = RemoteHarness("life-unreachable")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        line.cut()
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        let code = try r.service.openPairing().code
        await #expect(throws: RemoteControllerError.self) { try await c.pair(code: code, address: .inProcess) }
        #expect(c.state.lastError == "The phone could not be reached: no answer")
    }

    @Test("a connection given up before its attempt began is never opened, and is not in the way of a new pairing")
    func givenUpBeforeItBegan() async throws {
        let r = RemoteHarness("life-given-up")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        let old = try await r.pair(c)
        // An attempt begins with a later turn of the main actor: each of these is taken back first.
        c.reconnect()
        c.disconnect()
        c.reconnect()
        try r.service.revoke(deviceId: old)
        c.forget()
        try await r.pair(c)
        #expect(c.state.isConnected && line.dials == 2, "\(line.dials) connections for two pairings")
    }

    /// The end comes before the welcome, so its words are not yet known to be the phone's own.
    @Test("the words of a missed end go with \u{201C}See what Jarvis sees\u{201D}, also when it was given while the device was away")
    func missedEndsWords() async throws {
        let (r, c) = try await endsWhileAway("life-missed-words", .device()) { r, _, id in
            try r.service.setPermissions(deviceId: id, .device(text: true))
        }
        defer { r.cleanUp() }
        guard case .ended(let end) = c.state.activity else {
            Issue.record("\(c.state.activity)")
            return
        }
        #expect(end.summary.contains("Wi-Fi is off"), "the scenario: the phone's own words")
        let id = try #require(r.service.devices.first?.id)
        try await r.allow(c, id, .device())
        #expect(!entries(c).contains { $0.contains(end.summary) }, "\(entries(c))")
        #expect(c.state.activity == .ended(.init(status: .success, summary: "Done")))
    }

    /// Found by random runs: the message stayed in memory, because the device never knew that it
    /// had been allowed the words.
    @Test("words told before a welcome that never came go with the permission, too")
    func missedEndWithoutAWelcome() async throws {
        let words = "Wi-Fi is off"
        var seen = false
        let (r, c) = try await endsWhileAway("life-missed-no-welcome", .device()) { r, c, id in
            try r.service.setPermissions(deviceId: id, .device(text: true))
            c.onChange = {
                guard case .ended(let end) = c.state.activity, end.summary.contains(words) else { return }
                seen = true
                c.onChange = nil
                // The connection goes before the welcome, and the owner takes the words back.
                c.disconnect()
                try? r.service.setPermissions(deviceId: id, .device())
                c.reconnect()
            }
        }
        defer { r.cleanUp() }
        #expect(seen, "the scenario")
        #expect(!c.received.contains { String(describing: $0).contains(words) })
        var kept = ""
        dump(c.state, to: &kept)
        #expect(!kept.contains(words), "\(entries(c)) \(c.state.activity)")
    }

    // MARK: - REM-19, UI-3

    @Test("an answer is given once: a second tap sends nothing, and the phone refuses nothing")
    func answerOnce() async throws {
        let r = RemoteHarness("life-once", rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil))
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        let task = try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }
        let asked = c.state.question?.requestId
        // Cut, so that the phone's word on the first answer is still out at the second tap.
        line.cut()
        try c.answer(approved: true, to: asked)
        #expect(!c.state.canAnswer && c.state.question?.isAnswered == true)
        #expect(throws: RemoteControllerError.notAllowed("You have answered this already.")) { try c.answer(approved: false, to: asked) }
        line.cut(false)
        c.dropConnectionForTesting()
        try await eventually("the question on the next connection") { c.state.canAnswer }
        try c.answer(approved: true, to: asked)
        _ = try await value(of: task, "the task")
        #expect(c.state.lastRefusal == nil, "\(entries(c))")
    }

    @Test("a tap meant for one question never answers the next that took its place")
    func answerToAnEarlierQuestion() async throws {
        let phone = StagedPhone()
        let r = RemoteHarness("life-next-question", rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil),
                              demoRunner: { _, _ in phone }, configuration: RemoteHarness.quickLockChecks)
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }
        let first = c.state.question?.requestId
        // The phone gives it up and asks again: another question for the owner of the device.
        phone.setLocked(true)
        try await eventually("the lock") { c.state.question == nil }
        phone.setLocked(false)
        try await eventually("the next question") { c.state.canAnswer }
        #expect(throws: RemoteControllerError.notAllowed("The phone asks something else now. Read it before you answer.")) {
            try c.answer(approved: true, to: first)
        }
        #expect(c.state.canAnswer)
        #expect(r.base.center.broker.pendingConfirmation != nil, "it was approved unread")
        #expect(throws: RemoteControllerError.self) { try c.answer(approved: true, to: nil) }
    }

    // MARK: - REM-12

    @Test("a task the phone would refuse as too long or empty is not sent, and says why")
    func tooLongTask() async throws {
        let r = RemoteHarness("life-too-long")
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        let mark = entries(c).count
        let long = String(repeating: "a", count: 2_001)
        #expect(throws: RemoteControllerError.notAllowed("That is too long to send: 2001 characters, and the phone takes at most 2000.")) {
            try c.startTask(long)
        }
        // Counted as the phone counts: only invisible characters is nothing.
        #expect(throws: RemoteControllerError.notAllowed("Say what to do.")) { try c.startTask(" \u{200B}\n ") }
        #expect(entries(c).count == mark, "nothing was asked: \(entries(c))")
        #expect(c.state.returnedTask == nil, "it never left the composer")
        try c.startTask(String(repeating: "a", count: 2_000))
        try await eventually("the longest allowed one to be taken") { r.base.history.count == 1 || r.base.center.session != nil }
    }

    // MARK: - REM-10

    @Test("a key that cannot be kept: the pairing fails for that reason, and the phone keeps no device")
    func keyNotKept() async throws {
        let r = RemoteHarness("life-no-key")
        defer { r.cleanUp() }
        r.autoConfirm = false
        let secrets = RecordingSecretStore(log: IOLog())
        secrets.failWrites.withLock { $0 = true }
        let c = r.controller(secrets: secrets)
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        let offer = try r.service.openPairing()
        await #expect(throws: RemoteControllerError.core("The pairing could not be saved on this device (the keychain is unavailable).")) {
            try await c.pair(code: offer.code, address: .inProcess)
        }
        #expect(c.state.phase == .notPaired)
        #expect(c.state.lastError == "The pairing could not be saved on this device (the keychain is unavailable).")
        try await eventually("the connection to go on the phone") { r.service.connected.isEmpty }
        r.service.tick()
        #expect(r.service.pendingDevices.isEmpty && r.service.devices.isEmpty, "a device without a key is listed")
        // With the store back, a new code pairs as usual.
        secrets.failWrites.withLock { $0 = false }
        r.autoConfirm = true
        try await r.pair(c)
    }
}
