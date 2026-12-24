import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Whose task runs, and that it stops with its device, whatever happened to remote control
// in between: switched off and on, a Keychain that does not write, a hub built again after
// an internal error. (docs/reviews/2026-12-24/remote.md, REM-3 and REM-14.)

@Suite("A task belongs to the device that asked for it", .timeLimit(.minutes(1)))
@MainActor
struct RemoteTaskOwnershipTests {
    /// Remote control on, `c` paired, and the phone kept at the first look of whatever runs.
    private func held(_ name: String) async throws -> (RemoteHarness, RemoteControllerModel, String, Latch) {
        let hold = Latch()
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness(name, demoRunner: { _, _ in phone })
        let c = r.controller()
        let id = try await r.pair(c)
        return (r, c, id, hold)
    }

    private func outcome(_ r: RemoteHarness) -> TaskRecord.Status? { r.base.history.first?.status }

    // MARK: - REM-3

    @Test("a device removed after remote control was off and on: its task stops")
    func removedAfterOffAndOn() async throws {
        let (r, c, id, hold) = try await held("own-offon")
        defer { r.cleanUp(); hold.release() }
        try c.startTask("Turn off Wi-Fi")
        try await waitUntil { hold.entered > 0 }
        r.service.setEnabled(false)
        #expect(r.base.center.session != nil, "switching remote control off leaves the task alone")
        r.service.setEnabled(true)
        try r.service.revoke(deviceId: id)
        try await eventually("its task to stop") { r.base.center.session == nil }
        #expect(outcome(r) == .cancelled)
    }

    @Test("a device removed while the Keychain does not write: its task stops")
    func removedWithoutAKeychain() async throws {
        let (r, c, id, hold) = try await held("own-keychain")
        defer { r.cleanUp(); hold.release() }
        try c.startTask("Turn off Wi-Fi")
        try await waitUntil { hold.entered > 0 }
        r.secrets.failWrites.withLock { $0 = true }
        try r.service.revoke(deviceId: id)
        try await eventually("its task to stop") { r.base.center.session == nil }
        #expect(outcome(r) == .cancelled)
        #expect(r.service.changesUnsaved)
    }

    @Test("a workflow a removed device started stops, also after remote control was off and on")
    func removedDevicesWorkflow() async throws {
        let (r, c, id, hold) = try await held("own-workflow")
        defer { r.cleanUp(); hold.release() }
        let workflow = try r.base.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        r.service.refreshCatalog()
        try c.sendUnchecked(.runWorkflow(id: workflow.id))
        try await waitUntil { hold.entered > 0 }
        #expect(r.base.center.workflow?.origin.remoteTaskId != nil, "the scenario")
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        try r.service.revoke(deviceId: id)
        try await eventually("the workflow to stop") { r.base.center.workflow == nil && r.base.center.session == nil }
    }

    @Test("removing a device leaves another device's task and the owner's alone", arguments: [true, false])
    func othersTasksGoOn(ownersTask: Bool) async throws {
        let (r, c, _, hold) = try await held("own-others-\(ownersTask)")
        defer { r.cleanUp(); hold.release() }
        let other = r.controller()
        let otherId = try await r.pair(other)
        if ownersTask { try r.ownerStarts() } else { try c.startTask("Turn off Wi-Fi") }
        try await waitUntil { hold.entered > 0 }
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        try r.service.revoke(deviceId: otherId)
        #expect(r.base.center.session != nil)
        hold.release()
        try await eventually("the task's own end") { r.base.center.session == nil }
        #expect(outcome(r) == .success)
    }

    // MARK: - REM-21

    /// The one way there: the call that brings a device's task is also the one in which
    /// another device, never confirmed, runs out of its ten minutes, and the Keychain does not
    /// take that change. So the task comes behind a write that fails.
    @Test("a task that could not start because nothing could be saved does not block the next one")
    func startBehindAFailedWrite() async throws {
        let minute: UInt64 = 60_000
        let now = Mutex<UInt64>(1_000_000)
        let r = RemoteHarness("own-failed-write", clock: { now.withLock { $0 } })
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        r.autoConfirm = false
        let stranger = r.controller()
        try await stranger.pair(code: try r.service.openPairing().code, address: .inProcess)
        try await eventually("the waiting device") { r.service.pendingDevices.count == 1 }
        // Nine and a half minutes, in which the first device keeps its connection. A request
        // goes out with a ping of its own behind it, so this one is answered twice; the clock
        // moves only when nothing is on its way any more.
        for _ in 0..<19 {
            now.withLock { $0 += minute / 2 }
            let pongs = c.received.filter { $0 == .pong }.count
            try c.sendUnchecked(.ping)
            try await eventually("both answers") { c.received.filter { $0 == .pong }.count == pongs + 2 }
        }
        now.withLock { $0 += minute / 2 + 1 }
        r.secrets.failWrites.withLock { $0 = true }
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the loss") { !c.state.isConnected }
        #expect(r.service.changesUnsaved && r.base.history.isEmpty && r.base.center.session == nil, "the scenario")
        #expect(c.state.returnedTask?.text == "Turn off Wi-Fi")

        r.secrets.failWrites.withLock { $0 = false }
        r.service.tick()
        c.reconnect()
        try await eventually("the phone, free") { c.state.canStartTask }
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the task") { !r.base.history.isEmpty || r.base.center.session != nil }
        #expect(c.state.lastRefusal == nil, "\(c.state.entries.map(\.text))")
    }

    // MARK: - REM-14

    @Test("after the hub was built again the running task is known: the device sees it and can stop it")
    func rebuiltHubKnowsTheTask() async throws {
        let (r, c, id, hold) = try await held("own-rebuilt")
        defer { r.cleanUp(); hold.release() }
        try r.ownerStarts()
        try await eventually("the task on the device") { c.state.canStop }
        r.probe?.poisonNext.withLock { $0 = true }
        r.service.tick()
        #expect(r.hubsMade == 2, "the scenario")
        try await eventually("the device back") { r.service.isConnected(id) }
        try await eventually("the task on the device again") { c.state.canStop }
        try c.stop()
        try await eventually("the task to stop") { r.base.center.session == nil }
        #expect(outcome(r) == .cancelled)
    }

    @Test("after the hub was built again a device's task still stops with it")
    func rebuiltHubKnowsWhoseTaskItIs() async throws {
        let (r, c, id, hold) = try await held("own-rebuilt-origin")
        defer { r.cleanUp(); hold.release() }
        try await r.allow(c, id, .device(progress: false))
        try c.startTask("Turn off Wi-Fi")
        try await waitUntil { hold.entered > 0 }
        r.probe?.poisonNext.withLock { $0 = true }
        r.service.tick()
        // Without "see progress" a device hears of its own task only.
        try await eventually("its own task on the device") { r.service.isConnected(id) && c.state.canStop }
        try r.service.revoke(deviceId: id)
        try await eventually("its task to stop") { r.base.center.session == nil }
        #expect(outcome(r) == .cancelled)
    }

    @Test("a question open while the hub is built again, or while remote control is switched on, reaches the device")
    func openQuestionIsAnnounced() async throws {
        let r = RemoteHarness("own-question", rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil))
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        let task = try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }

        r.probe?.poisonNext.withLock { $0 = true }
        r.service.tick()
        try await eventually("the loss") { !c.state.isConnected }
        try await eventually("the question from the new hub") { c.state.canAnswer }

        r.service.setEnabled(false)
        try await eventually("the loss") { !c.state.isConnected }
        r.service.setEnabled(true)
        c.reconnect()
        try await eventually("the question after off and on") { c.state.canAnswer }
        // And it is this very prompt that the device answers.
        try c.answer(approved: false, to: c.state.question?.requestId)
        #expect(try await value(of: task, "the declined task").outcome.status != .success)
        #expect(r.service.audit.entries.contains { $0.text.hasPrefix("Declined") })
    }

    /// While Jarvis looks whether something is missing, the start holds the slot, but nothing
    /// runs, and it may come to nothing. A hub told that it runs would hear of no end: the
    /// owner's own start that was refused is not reported to it.
    @Test("a start that is still looked at is not told to a new hub as running", arguments: [true, false])
    func startStillLookedAt(workflow: Bool) async throws {
        let looking = Latch()
        let gate = StartGate(StartGateTests.runnerMissing, hang: looking)
        let r = RemoteHarness("own-looking-\(workflow)", gate: gate)
        defer { r.cleanUp(); looking.release() }
        let c = r.controller()
        try await r.pair(c)
        if workflow {
            let evening = try r.base.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
            _ = try r.base.runner.start(id: evening.id).get()
        } else {
            _ = try r.base.center.start("Turn off Wi-Fi").get()
        }
        try await waitUntil { looking.entered == 1 }
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        c.reconnect()
        try await eventually("the device back") { c.state.isConnected && c.state.permissions != nil }
        #expect(!c.state.canStop, "a start that has not begun shows as running")
        looking.release()
        try await eventually("the refused start") { !r.base.center.isBusy }

        gate.block = nil
        try await eventually("the phone, free") { c.state.canStartTask }
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the device's task") { !r.base.history.isEmpty }
        #expect(c.state.lastRefusal == nil, "\(c.state.entries.map(\.text))")
    }

    @Test("saved state that cannot be loaded again: the listener stops, and later there is only one")
    func reloadFails() async throws {
        let r = RemoteHarness("own-reload")
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        r.secrets.failReads.withLock { $0 = true }
        r.probe?.poisonNext.withLock { $0 = true }
        r.service.tick()
        #expect(!r.service.isOn)
        #expect(!r.transport.isListening, "nobody can switch this listener off")
        if case .storeProblem = r.service.status {} else { Issue.record("status \(r.service.status)") }

        r.service.setEnabled(false)
        r.secrets.failReads.withLock { $0 = false }
        let starts = r.transport.startCount
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        #expect(r.transport.startCount == starts + 1)
        c.reconnect()
        try await eventually("the device back") { c.state.isConnected }
    }
}
