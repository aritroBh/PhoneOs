import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// What another phone offers to run: its list, the form for the values a skill asks for, and what
// becomes of a start that does not come to pass.
// (docs/reviews/2026-12-24/product-gaps.md, number 10.)

@Suite("The skills and workflows of another phone", .timeLimit(.minutes(1)))
@MainActor
struct ControllerCatalogTests {
    private func entries(_ c: RemoteControllerModel) -> [String] { c.state.entries.map(\.text) }

    private func isEnded(_ c: RemoteControllerModel) -> Bool { if case .ended = c.state.activity { true } else { false } }

    /// A phone with a skill that asks for nothing, one that asks for two values, one that is off,
    /// and a workflow.
    private func stock(_ r: RemoteHarness) throws {
        try r.base.skills.save(SkillDraft(name: "Lights out", summary: "Turns Wi-Fi off", triggers: ["turn off wi-fi"]))
        try r.base.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} {what_to_say}"]))
        try r.base.skills.save(SkillDraft(name: "Hidden", triggers: ["hidden"], enabled: false))
        try r.base.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
    }

    /// `r` stocked, and a paired device that has its list.
    private func device(_ r: RemoteHarness, dialer: (any RemoteDialer)? = nil, heartbeat: RemoteHeartbeat = .never,
                        policy: ControllerReconnectPolicy = RemoteHarness.quickReconnects, may: RemotePermissions = .device())
        async throws -> (RemoteControllerModel, String) {
        try stock(r)
        let c = r.controller(dialer: dialer, policy: policy, heartbeat: heartbeat)
        let id = try await r.pair(c)
        if may != .device() { try await r.allow(c, id, may) }
        try await eventually("the list") { c.state.catalog != nil }
        return (c, id)
    }

    // MARK: - The list

    @Test("a device that may start tasks gets the list by itself; it goes with the permission and comes back with it")
    func list() async throws {
        let r = RemoteHarness("list")
        defer { r.cleanUp() }
        let (c, id) = try await device(r, may: .device(text: true))
        let list = try #require(c.state.catalog)
        #expect(list.skills.map(\.name) == ["Lights out", "Text someone"])
        #expect(list.skills.map(\.summary) == ["Turns Wi-Fi off", ""])
        #expect(list.skills.map { $0.params.map(\.title) } == [[], ["Who", "What to say"]])
        #expect(list.workflows.map(\.name) == ["Evening"])

        // Everything else it had, it keeps: only the list and the form belong to this permission.
        try c.runSkill("text-someone")
        #expect(c.state.form != nil)
        try await r.allow(c, id, .device(start: false, text: true))
        #expect(c.state.catalog == nil && c.state.form == nil)
        let held = Mirror(reflecting: c.state).children.map { "\($0.value)" } + c.received.map { "\($0)" }
        #expect(!held.contains { $0.contains("Text someone") || $0.contains("Evening") })
        #expect(throws: RemoteControllerError.self) { try c.runWorkflow("evening") }

        try await r.allow(c, id, .device(text: true))
        try await eventually("the list again") { c.state.catalog == list }
    }

    /// The phone does not say when its list changes, so the device asks when it is looked at.
    @Test("back on the page or in front, a device has the list as it is now")
    func listAsItIsNow() async throws {
        let r = RemoteHarness("list-now")
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        try r.base.skills.save(SkillDraft(name: "Bedtime", triggers: ["bedtime"]))
        r.service.refreshCatalog()
        c.activate()
        try await eventually("the new skill") { c.state.catalog?.skills.contains { $0.name == "Bedtime" } == true }
        try r.base.skills.setEnabled(false, id: "bedtime")
        r.service.refreshCatalog()
        c.cameToFront()
        try await eventually("without it") { c.state.catalog?.skills.contains { $0.name == "Bedtime" } == false }
    }

    // MARK: - Starting

    @Test("a skill that asks for nothing runs at a tap, as this device's task")
    func plainSkill() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("run-skill", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let (c, id) = try await device(r)
        try c.runSkill("lights-out")
        #expect(c.state.statusTitle == "Starting\u{2026}" && c.state.form == nil)
        #expect(entries(c).last == "Asked the phone to run a skill")
        try await eventually("the start") { c.state.isBusy }
        #expect(r.base.center.session?.skill?.id == "lights-out")
        #expect(r.base.center.session?.origin.remoteDeviceId == id)
        #expect(throws: RemoteControllerError.self) { try c.runWorkflow("evening") }
        hold.release()
        try await eventually("the end") { isEnded(c) }
        #expect(c.state.statusTitle == "Ended \u{00B7} Done", "\(entries(c))")
        #expect(r.service.audit.entries.contains { $0.text == "Started a skill: lights-out" })
    }

    @Test("a skill that asks for values shows its form; nothing is sent before they are there")
    func skillWithValues() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("run-values", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        try c.runSkill("text-someone")
        #expect(c.state.form?.skill.name == "Text someone" && c.state.form?.problem == nil)
        c.runForm(["what_to_say": "  "])
        #expect(c.state.form?.problem == "Fill in “Who” and “What to say”.")
        c.runForm(["who": "Mum", "what_to_say": String(repeating: "a", count: 501)])
        #expect(c.state.form?.problem == "“What to say” is too long: at most 500 characters.")
        #expect(!c.state.isSendingTask && !entries(c).contains("Asked the phone to run a skill"))

        c.runForm(["who": "Mum", "what_to_say": "On my way", "left over": "x"])
        #expect(c.state.isSendingTask && c.state.form?.problem == nil, "the form stays until the phone has begun")
        try await eventually("the start") { c.state.isBusy }
        #expect(c.state.form == nil)
        #expect(r.base.center.session?.text == "text Mum On my way")
        #expect(r.base.center.session?.skill?.args == ["who": "Mum", "what_to_say": "On my way"])
    }

    @Test("a workflow: its question can be answered here, and its end is told")
    func workflow() async throws {
        let r = RemoteHarness("run-workflow", rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil))
        defer { r.cleanUp() }
        let (c, _) = try await device(r, may: .device(approve: true))
        try c.runWorkflow("evening")
        #expect(entries(c).last == "Asked the phone to run a workflow")
        try await eventually("its question") { c.state.canAnswer }
        #expect(r.base.center.workflow?.origin.remoteTaskId != nil)
        try c.answer(approved: true, to: c.state.question?.requestId)
        try await eventually("its end") { isEnded(c) }
        #expect(c.state.statusTitle == "Ended \u{00B7} Done", "\(entries(c))")
    }

    @Test("a workflow can be stopped here")
    func stoppedWorkflow() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("stop-workflow", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        try c.runWorkflow("evening")
        try await eventually("the start") { c.state.isBusy }
        try c.stop()
        try await eventually("its end") { isEnded(c) }
        #expect(c.state.statusTitle == "Ended \u{00B7} Stopped", "\(entries(c))")
        #expect(r.base.center.workflow == nil && c.state.canStartTask)
    }

    // MARK: - What does not begin

    @Test("something is missing on the phone: neither a skill nor a workflow stays \u{201C}Starting\u{201D}", arguments: ["skill", "form", "workflow"])
    func couldNotStart(_ what: String) async throws {
        let r = RemoteHarness("no-start-\(what)", gate: StartGate(StartGateTests.runnerMissing))
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        switch what {
        case "skill": try c.runSkill("lights-out")
        case "workflow": try c.runWorkflow("evening")
        default:
            try c.runSkill("text-someone")
            c.runForm(["who": "Mum", "what_to_say": "Hi"])
        }
        try await eventually("the phone's word") { !c.state.isSendingTask }
        #expect((what == "form" ? c.state.form?.problem : c.state.lastRefusal) == "The phone could not start it.", "\(entries(c))")
        #expect(c.state.canStartTask && c.state.returnedTask == nil)
        #expect(r.base.history.isEmpty)
    }

    @Test("the phone is busy with something this device is not told about: the form stays, with the reason")
    func busyPhone() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("busy", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let (c, _) = try await device(r, may: .device(progress: false))
        let task = try r.ownerStarts()
        try await waitUntil { hold.entered > 0 }
        try c.runSkill("text-someone")
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        try await eventually("the refusal") { c.state.form?.problem != nil }
        #expect(c.state.form?.problem == "The phone refused: a task is already running there.")
        hold.release()
        _ = try await value(of: task, "the owner's task")
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        try await eventually("its own task") { r.base.center.session?.text == "text Mum Hi" || r.base.history.contains { $0.task == "text Mum Hi" } }
        try await eventually("the form to close") { c.state.form == nil }
    }

    @Test("a start that did not reach the phone: the form stays with the reason, and nothing is sent again by itself")
    func lostStart() async throws {
        let r = RemoteHarness("lost")
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let (c, _) = try await device(r, dialer: line, heartbeat: RemoteHeartbeat(pingIntervalMs: 3_600_000, maxUnansweredPings: 2,
                                                                                  answerTimeoutMs: 50, phoneIdleTimeoutMs: 60_000),
                                      policy: ControllerReconnectPolicy(initialDelayMs: 3_600_000, maxDelayMs: 3_600_000))
        try c.runSkill("text-someone")
        line.cut()
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        try await eventually("the loss") { !c.state.isConnected }
        #expect(c.state.form?.problem?.hasPrefix("The connection went before the phone said that the task started.") == true)
        // A tap meanwhile says why nothing happens.
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        #expect(c.state.form?.problem == "Not connected to the phone.")
        line.cut(false)
        c.reconnect()
        try await eventually("the phone") { c.state.canStartTask }
        try await eventually("nothing on its way") { c.received.last == .pong }
        #expect(c.state.form != nil && r.base.center.session == nil && r.base.history.isEmpty)
    }

    @Test("a skill changed on the phone while its form was open: the form asks for what it needs now")
    func changedSkill() async throws {
        let r = RemoteHarness("changed")
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        try c.runSkill("text-someone")
        var draft = SkillDraft(skill: try #require(r.base.skills.skills.first { $0.id == "text-someone" }))
        draft.triggers = ["text {who} {what_to_say} {when}"]
        try r.base.skills.save(draft)
        r.service.refreshCatalog()
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        try await eventually("the new form") { c.state.form?.skill.params.count == 3 }
        #expect(c.state.form?.problem == "The phone could not start it." && !c.state.isSendingTask)
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        #expect(c.state.form?.problem == "Fill in “When”.")
    }

    @Test("a skill that is gone from the phone goes from the list, and its form with it")
    func removedSkill() async throws {
        let r = RemoteHarness("removed")
        defer { r.cleanUp() }
        let (c, _) = try await device(r)
        try c.runSkill("text-someone")
        try r.base.skills.remove(id: "text-someone")
        r.service.refreshCatalog()
        c.runForm(["who": "Mum", "what_to_say": "Hi"])
        try await eventually("the form to close") { c.state.form == nil }
        #expect(c.state.lastRefusal == "The phone refused: it does not offer that any more.")
        #expect(c.state.catalog?.skills.map(\.id) == ["lights-out"] && !c.state.isSendingTask)
        #expect(r.base.history.isEmpty)
    }

    // MARK: - The word that it started overtakes the answer to the ping

    /// A request and its ping leave in one piece, and a network may deliver them in two.
    @Test("what began before its ping was read is not handed back when it is over", arguments: [true, false])
    func startBeforeThePing(typed: Bool) async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("parted-start-\(typed)", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let (c, _) = try await device(r, dialer: line)
        try await eventually("nothing on its way") { c.received.last == .pong }
        if !typed { try c.runSkill("text-someone") }
        line.holdLastByte()
        if typed { try c.startTask("Turn off Wi-Fi") } else { c.runForm(["who": "Mum", "what_to_say": "Hi"]) }
        try await eventually("the start") { c.state.isBusy }
        let pongs = c.received.filter { $0 == .pong }.count
        line.holdLastByte(false)
        try await eventually("the answer to the ping") { c.received.filter { $0 == .pong }.count > pongs }
        #expect(c.state.form == nil)
        hold.release()
        try await eventually("the end") { isEnded(c) }
        #expect(c.state.lastRefusal == nil && c.state.returnedTask == nil, "\(entries(c))")
    }

    @Test("a task that could not start before its ping was read is handed back at once")
    func endBeforeThePing() async throws {
        let r = RemoteHarness("parted-end", settingsProblem: { "The rules have to be looked at first." })
        defer { r.cleanUp() }
        let line = CuttableDialer(r.transport)
        let (c, _) = try await device(r, dialer: line)
        try await eventually("nothing on its way") { c.received.last == .pong }
        line.holdLastByte()
        try c.startTask("Turn off Wi-Fi")
        try await eventually("the text back") { c.state.returnedTask != nil }
        #expect(!c.state.isSendingTask)
        line.holdLastByte(false)
    }
}
