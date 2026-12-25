import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Random runs of the whole shell: tasks, workflows, schedules, voice, a paired device, locks,
// scenes, kills, a failing runner, model and disk, in random order. Each run is a list of steps
// made from a seed; a failure prints the seed and the steps.
//
//   JARVIS_SHELL_RUNS=20000 JARVIS_SHELL_SEED=1 swift test --filter ShellRandom
//   JARVIS_SHELL_SHRINK=1  also looks for a shorter list of steps that still fails

/// One step of a run.
enum ShellStep: Equatable, Sendable {
    enum OwnerAnswer: Equatable, Sendable { case yes, no, text(String), yesToAnOldQuestion }
    enum Disk: Equatable, Sendable { case full, ioError }

    case start(String), stop
    /// "Do this next" while something runs, taking the first one off again, and going on by a touch.
    case next(String), removeNext, goOn
    case owner(OwnerAnswer)
    /// The owner waits for a question (a few hundredths of a second) and answers it.
    case whenAsked(OwnerAnswer)
    case workflow(Int), stopWorkflow
    /// The wall clock moves by so many minutes (back too), then the schedule is checked.
    case clock(Int)
    case lock(Bool)
    case runner(Chaos.Trouble, Int), model(Chaos.Trouble, Int)
    /// The next file calls fail.
    case disk(Disk, Int)
    /// Something a task needs is missing (or no longer); the look for it takes a moment.
    case missing(Bool), slowLook
    /// The process ends now, or at one of its next file calls; then Jarvis is opened again.
    case kill, killAtFileCall(Int)
    case talk(Bool), hear(String, final: Bool), wake(String), transcript(start: Bool), interruption(Bool)
    case scene(VoiceScene), voiceTime(UInt64), voiceOff
    case remote(Bool), pair, remoteStart(String), remoteStop, remoteAnswer(Bool), remoteDrop, remoteReturn
    /// Lets things go on for a few milliseconds.
    case breathe(Int)
}

extension [ShellStep] {
    /// As it can be pasted into a test.
    var source: String {
        "[" + map { step in
            var text = "\(step)"
            for prefix in ["JarvisKitTests.ShellStep.OwnerAnswer", "JarvisKitTests.ShellStep.Disk", "JarvisKitTests.ShellStep", "JarvisKitTests.Chaos.Trouble",
                           "JarvisCore.VoiceScene"] { text = text.replacingOccurrences(of: prefix, with: "") }
            return text.hasPrefix(".") ? text : "." + text
        }.joined(separator: ", ") + "]"
    }
}

/// Runs a list of steps and collects what was wrong.
@MainActor
final class ShellRun {
    /// What is kept of a life that is over.
    private struct Life {
        var ended: [String]
        var acted: Set<String>
        var hadDiskTrouble: Bool
    }

    private let name: String
    private var world: ShellWorld
    private var past: [Life] = []
    private var diskTrouble = false
    private var killAt: Int?
    private var problems: [String] = []
    /// Ten minutes before the daily workflows of the runs are due (2026-11-18, 7:20).
    private var wall = Date(timeIntervalSince1970: 1_794_986_400)
    private var prompts: Set<Int> = []
    /// The scheduled minutes that ran, with the workflow they ran for.
    private var fired: [String: Int64] = [:]
    /// Workflow id → when this life of the app last started it for its schedule (real time), and
    /// when it had been saved last by then.
    private var began: [String: (atMs: UInt64, savedMs: UInt64)] = [:]
    private var credentials: Redacted<String>?
    private var calendar = Calendar(identifier: .gregorian)
    private var workflows: [String] = []
    private var step = "the start"

    init(_ name: String) throws {
        self.name = name
        calendar.timeZone = TimeZone(identifier: "UTC") ?? .current
        world = ShellWorld(name, at: LocalTime(date: wall, calendar: calendar))
        let daily = TriggerDraft(kind: .schedule, days: [.mon, .tue, .wed, .thu, .fri, .sat, .sun], hour: 7, minute: 30)
        for draft in [
            WorkflowDraft(name: "Wi-Fi", trigger: daily, steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "off")]),
            WorkflowDraft(name: "Asks", steps: [StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .notify, text: "went on")]),
            WorkflowDraft(name: "Waits", trigger: daily, steps: [StepDraft(kind: .wait, waitSeconds: 60), StepDraft(kind: .notify, text: "waited")]),
            WorkflowDraft(name: "Deletes", steps: [StepDraft(kind: .runTask, text: "Delete my account"), StepDraft(kind: .runTask, text: "Turn off Wi-Fi")],
                          onFailure: .continue),
        ] { workflows.append(try world.app.library.save(draft).id) }
    }

    /// Everything the steps led to that must not be.
    func play(_ steps: [ShellStep], ownerStays: Bool) async -> [String] {
        await world.voice.start()
        for next in steps {
            step = "\(next)"
            await play(next)
            await breathe(1)
            if world.app.files.isDead { await relaunch() }
            if let id = world.app.center.broker.pending?.id { prompts.insert(id) }
        }
        step = "the end"
        await comeToAnEnd(ownerStays: ownerStays)
        await checkNothingIsLeft()
        return problems
    }

    private func problem(_ text: String) { problems.append("after \(step): \(text)") }

    private func breathe(_ turns: Int) async {
        for _ in 0..<turns { try? await Task.sleep(for: .milliseconds(1)) }
    }

    // MARK: - Steps

    private func play(_ next: ShellStep) async {
        let (app, voice, remote) = (world.app, world.voice, world.remote)
        switch next {
        case .start(let text):
            let busy = app.center.isBusy
            if case .success = app.center.start(text), busy { problem("a second task was let in") }
        case .stop:
            world.chaos.ownerStopped()
            app.center.cancelSession()
        case .next(let text):
            if app.center.isBusy, (try? world.waiting.add(text)) != nil { ShellTally.shared.add("requests typed to wait") }
            if world.waiting.state.requests.count > WaitingRequests.most { problem("\(world.waiting.state.requests.count) requests wait") }
        case .removeNext:
            if let first = world.waiting.state.requests.first { try? world.waiting.remove(first.id) }
        case .goOn: world.goOnWithTheNext()
        case .owner(let answer): owner(answer)
        case .whenAsked(let answer):
            for _ in 0..<40 where world.app.center.broker.pending == nil && !world.isIdle { await breathe(1) }
            owner(answer)
        case .workflow(let n): _ = app.runner.start(id: workflows[n % workflows.count])
        case .stopWorkflow:
            if app.runner.isRunning { world.chaos.ownerStopped() }
            app.runner.cancel()
        case .clock(let minutes): schedule(minutes)
        case .lock(let locked):
            world.chaos.setLocked(locked)
            voice.setLocked(locked)
        case .runner(let trouble, let calls): world.chaos.trouble(runner: trouble, calls)
        case .model(let trouble, let calls): world.chaos.trouble(model: trouble, calls)
        case .disk(let trouble, let calls):
            diskTrouble = true
            let from = app.files.calls.count
            app.files.setFault { n, _ in (from..<(from + calls)).contains(n) ? (trouble == .full ? .full : .ioError) : nil }
        case .missing(let missing):
            world.gate.block = missing ? StartGateTests.runnerMissing : nil
        case .slowLook:
            let (gate, latch) = (world.gate, Latch())
            gate.hang = latch
            Task {
                try? await Task.sleep(for: .milliseconds(15))
                gate.hang = nil
                latch.release()
            }
        case .kill: app.files.kill()
        case .killAtFileCall(let n):
            let at = app.files.calls.count + n
            app.files.setFault { i, _ in i == at ? .killHalfway : nil }
        case .talk(let pressed): voice.pushToTalk(pressed: pressed)
        case .hear(let text, let final): final ? world.recognizer.final(text) : world.recognizer.partial(text)
        case .wake(let text): world.wake.hear(text)
        case .transcript(let start):
            guard let text = voice.transcript?.text else { return }
            start ? voice.confirmTranscript(text) : voice.discardTranscript()
        case .interruption(let begins): begins ? world.audio.interrupt() : world.audio.endInterruption(shouldResume: true)
        case .scene(let scene): voice.setScene(scene)
        case .voiceTime(let ms):
            world.voiceClock.advance(by: .milliseconds(Int64(ms)))
            voice.tick()
        case .voiceOff:
            voice.stop()
            await voice.start()
        case .remote(let on): remote.setEnabled(on)
        case .pair: await pair()
        case .remoteStart(let text): try? world.device?.send(.startTask(text: text))
        case .remoteStop:
            // The hub stops only what a device may stop: count it as a stop when it does.
            try? world.device?.send(.cancel)
        case .remoteAnswer(let yes):
            for _ in 0..<20 where world.app.center.broker.pending == nil && !world.isIdle { await breathe(1) }
            let asked = world.device?.messages.reversed().lazy.compactMap { if case .confirmPending(let id, _, _, _) = $0 { id } else { nil } }.first
            if let asked { try? world.device?.send(.decision(requestId: asked, approved: yes)) }
        case .remoteDrop: world.device?.close()
        case .remoteReturn:
            guard remote.isOn, world.device?.isClosed != false, let credentials else { return }
            world.device = try? await InProcessRemote.connect(credentials: credentials, over: world.transport, timeout: .seconds(2))
        case .breathe(let turns): await breathe(turns)
        }
    }

    private func owner(_ answer: ShellStep.OwnerAnswer) {
        let broker = world.app.center.broker
        if answer == .yesToAnOldQuestion {
            for id in prompts where id != broker.pending?.id {
                if broker.approve(id) || broker.answerYesNo(id, yes: true) { problem("a yes to an old question was taken") }
            }
            return
        }
        switch (broker.pending, answer) {
        case (.confirm(let id, let request)?, .yes):
            ShellTally.shared.add("yes to \(request.category)")
            if request.category == .delete { world.chaos.ownerAllowsDeleting() }
            broker.approve(id)
        case (.confirm(let id, _)?, _): broker.decline(id)
        case (.yesNo(let id, _)?, _): broker.answerYesNo(id, yes: answer == .yes)
        case (.question(let id, _)?, .text(let text)): broker.reply(id, text)
        case (.question(let id, _)?, _): broker.reply(id, "the first one")
        case (nil, _): break
        }
    }

    private func schedule(_ minutes: Int) {
        wall += Double(minutes) * 60
        // Forwards time passes; backwards only the clock is moved.
        world.scheduleClock.advance(by: .seconds(max(0, minutes) * 60))
        let time = LocalTime(date: wall, calendar: calendar)
        // A clock that ran more than an hour ahead was wrong (it was a day before a clock that was
        // ahead by exactly one run lost that run, WF-22): its minutes have not been and may come.
        fired = fired.filter { $0.value <= time.epochMinute + 60 }
        world.time = time
        let due = world.scheduler.due(at: time)
        guard let id = world.scheduler.tick(at: time, runner: world.app.runner) else { return }
        guard let fire = due.first(where: { $0.workflow.id == id }) else { return problem("a workflow started that was not due") }
        if fired.updateValue(fire.scheduledMinute, forKey: "\(id) \(fire.scheduledMinute)") != nil {
            problem("the scheduled minute \(fire.scheduledMinute) of \(id) ran twice")
        }
        let real = world.scheduleClock.nowMs()
        if let last = began[id], last.savedMs == fire.workflow.updatedMs, real - last.atMs < 3_600_000 {
            problem("\(id) was started by its schedule twice within an hour")
        }
        began[id] = (real, fire.workflow.updatedMs)
    }

    private func pair() async {
        world.remote.setEnabled(true)
        guard (try? await eventuallyQuiet(2) { self.world.transport.isListening }) == true,
              let offer = try? world.remote.openPairing(),
              let device = try? await InProcessRemote.pair(code: offer.code, name: "Mac", over: world.transport, timeout: .seconds(2)) else { return }
        world.device?.close()
        world.device = device
        _ = try? await eventuallyQuiet(2) { !self.world.remote.pendingDevices.isEmpty }
        for pending in world.remote.pendingDevices { try? world.remote.confirm(deviceId: pending.device.id) }
        for known in world.remote.devices {
            try? world.remote.setPermissions(deviceId: known.id, RemotePermissions(startTasks: true, seeProgress: true, seeScreenText: true, approve: true))
        }
        credentials = device.credentials ?? credentials
        ShellTally.shared.add("devices paired")
    }

    private func eventuallyQuiet(_ seconds: Double, _ condition: () -> Bool) async throws -> Bool {
        let deadline = ContinuousClock.now + .milliseconds(Int(seconds * 1_000))
        while ContinuousClock.now < deadline {
            if condition() { return true }
            try await Task.sleep(for: .milliseconds(1))
        }
        return condition()
    }

    // MARK: - Checks

    /// Jarvis is opened again over what the dead process left.
    private func relaunch() async {
        began = [:]
        ShellTally.shared.add("kills")
        if !world.isIdle { ShellTally.shared.add("kills in the middle") }
        let waited = diskTrouble ? [] : world.waiting.state.requests
        world.die()
        problems += world.chaos.problems.map { "before \(step): \($0)" }
        past.append(Life(ended: world.ended, acted: world.chaos.actedTasks, hadDiskTrouble: diskTrouble))
        diskTrouble = false
        prompts.removeAll()
        // As the app does at launch, before anything reads or saves.
        let paths = world.app.coordinator.paths
        paths.removeLeftovers()
        world = ShellWorld(name, at: LocalTime(date: wall, calendar: calendar), after: world)
        if world.app.center.isBusy || world.app.runner.isRunning || world.app.center.broker.pending != nil { problem("something runs or asks right after the launch") }
        for (what, names) in [("saves", paths.directory), ("running tasks", paths.running)].map({ ($0.0, hidden(in: $0.1)) }) where !names.isEmpty {
            problem("half-written files of \(what) are left: \(names)")
        }
        await world.voice.start()
        await world.waiting.load()
        for request in waited where !world.waiting.state.requests.contains(request) { problem("\"\(request.text)\" waited and is gone") }
        if !world.waiting.state.requests.isEmpty, !world.waiting.state.needsTouch { problem("requests of the last launch are about to start") }
        await breathe(3)
        if !world.started.isEmpty { problem("a task started by itself after the launch") }
        await checkFiles()
    }

    private func hidden(in directory: URL) -> [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []).filter { $0.hasPrefix(".") }
    }

    /// The history has every task once, and nothing on the disk was damaged.
    private func checkFiles() async {
        let records = world.app.coordinator.ledger.records()
        let ids = records.map(\.id)
        if Set(ids).count != ids.count { problem("a task is in the history twice: \(ids.count) entries, \(Set(ids).count) tasks") }
        for (n, life) in past.enumerated() where !life.hadDiskTrouble {
            for id in life.acted where !ids.contains(id) { problem("a task of life \(n) acted and is not in the history") }
            for id in life.ended {
                guard let record = records.first(where: { $0.id == id }) else { problem("a task that ended in life \(n) is not in the history"); continue }
                if record.closedWhileRunning == true { problem("a task that ended in life \(n) is told as interrupted") }
            }
        }
        for id in world.ended where !ids.contains(id) { problem("a finished task is not in the history") }
        for record in records where record.closedWhileRunning == true && record.status != .interrupted { problem("cut off, but told as \(record.status)") }
        if let names = try? FileManager.default.contentsOfDirectory(atPath: world.app.dir.path), names.contains(where: { $0.contains("corrupt") }) {
            problem("a file was set aside as damaged: \(names.filter { $0.contains("corrupt") })")
        }
        if world.app.library.workflows.count != workflows.count { problem("\(world.app.library.workflows.count) workflows are left of \(workflows.count)") }
        switch await FileMemoryStore(fileURL: world.app.coordinator.memoryURL).read() {
        case .loaded, .missing: break
        case .unreadable, .damaged: problem("the memory file cannot be read")
        }
    }

    /// Everything works again. What runs must end, by the owner's answers or, when nobody is
    /// there, by its own limits; afterwards nothing is left of it.
    private func comeToAnEnd(ownerStays: Bool) async {
        await calmDown(ownerStays: ownerStays)
        // A file call that was under way can still have been the one the process died at.
        if world.app.files.isDead {
            await relaunch()
            await calmDown(ownerStays: ownerStays)
        }
        let (app, chaos) = (world.app, world.chaos)
        if !world.isIdle {
            problem("no end: task \(app.center.session.map { "\($0.text), \($0.origin)" } ?? "none"), workflow \(app.center.workflow?.name ?? "none"), "
                + "question \(app.center.broker.pending.map { "\($0)" } ?? "none")")
        }
        if let pending = app.center.broker.pending { problem("a question is still open: \(pending)") }
        if chaos.openUnlockWaits != 0 { problem("\(chaos.openUnlockWaits) notices to unlock were not taken back") }

        world.voice.stop()
        await world.voice.waitForCleanup()
        if world.recognizer.running != nil { problem("the microphone is still on") }
        if world.wake.armed != nil { problem("the wake word is still armed") }
        if world.audio.order.withLock({ $0.last }) == "activate" { problem("the audio session is still held") }
        world.device?.close()
        world.remote.setEnabled(false)
        if !world.remote.connected.isEmpty || world.remote.isOn { problem("remote control is still connected") }
        chaos.release()
        await checkFiles()
        if let running = try? FileManager.default.contentsOfDirectory(atPath: app.coordinator.paths.running.path), !running.isEmpty, !diskTrouble {
            problem("files of running tasks are left: \(running)")
        }
        problems += chaos.problems
    }

    private func calmDown(ownerStays: Bool) async {
        world.app.files.setFault { _, _ in nil }
        world.chaos.calm()
        world.gate.block = nil
        world.voice.setLocked(false)
        let deadline = ContinuousClock.now + .seconds(30)
        while !world.isIdle, ContinuousClock.now < deadline {
            if ownerStays { owner(.no) }
            await breathe(1)
        }
    }

    /// Nothing keeps the shell alive: no timer, no task, no connection.
    private func checkNothingIsLeft() async {
        let (dir, watch) = (world.app.dir, Remains(world))
        world = ShellWorld("nobody", at: world.time)
        let last = world.app
        if (try? await eventuallyQuiet(10) { watch.names.isEmpty }) != true { problem("still in memory after the end: \(watch.names)") }
        try? FileManager.default.removeItem(at: dir)
        last.cleanUp()
    }

    /// What of a life is still in memory.
    private struct Remains {
        weak var center: TaskCenter?
        weak var runner: WorkflowRunner?
        weak var voice: VoiceService?
        weak var remote: RemoteControlService?
        weak var coordinator: JarvisCoordinator?

        @MainActor init(_ world: ShellWorld) {
            (center, runner, voice, remote, coordinator) = (world.app.center, world.app.runner, world.voice, world.remote, world.app.coordinator)
        }

        var names: [String] {
            [center == nil ? nil : "task center", runner == nil ? nil : "workflow runner", voice == nil ? nil : "voice",
             remote == nil ? nil : "remote control", coordinator == nil ? nil : "coordinator"].compactMap { $0 }
        }
    }
}

@Suite("The whole shell, at random", .timeLimit(.minutes(30)))
@MainActor
struct ShellRandomTests {
    private nonisolated static func number(_ name: String, _ standard: Int) -> Int {
        ProcessInfo.processInfo.environment[name].flatMap(Int.init) ?? standard
    }

    private nonisolated static let texts = ["Turn off Wi-Fi", "Turn off Wi-Fi", "Delete my account", "Ask me which network", "", "  \n",
                                            "\u{1F9CA}\u{1F9CA}", String(repeating: "Turn off Wi-Fi ", count: 400)]
    private nonisolated static let heard = ["turn off Wi-Fi", "stop", "yes", "delete my account", "hey Jarvis", "", "no"]

    /// Steps that belong together, so that runs get far enough for something to go wrong.
    private nonisolated static func story(_ r: inout ShellDice, remote: Bool, kills: Bool) -> [ShellStep] {
        let yes = ShellStep.whenAsked(.yes)
        if r.chance(12) {
            return [.start("Turn off Wi-Fi"), .next("Delete my account"), .next(r.pick(["Turn off Wi-Fi", "Ask me which network"])),
                    .whenAsked(r.chance(80) ? .yes : .no), .breathe(r.below(25)), yes, .breathe(r.below(25)), r.pick([.goOn, .stop, .removeNext]), .goOn, yes]
        }
        switch r.below(remote ? 15 : 11) {
        case 0, 1: return [.start("Turn off Wi-Fi"), yes, .breathe(r.below(20))]
        case 2: return [.start("Delete my account"), yes, yes, .breathe(r.below(20))]
        case 3: return [.start("Ask me which network"), .whenAsked(r.pick([.text("the second"), .yes])), yes, .breathe(r.below(20))]
        case 4: return [.workflow(r.below(4)), yes, yes, .breathe(r.below(25)), yes]
        case 5: return [.clock(r.pick([9, 10, 12, 1_450])), yes, .breathe(r.below(25)), .clock(r.pick([1, 5, 1_440, -1_440])), yes, .breathe(r.below(25)), .clock(1)]
        case 6: return [.talk(true), .breathe(2), .hear("turn off", final: false), .hear("turn off Wi-Fi", final: true), .talk(false),
                        .breathe(2), .transcript(start: true), yes, .breathe(r.below(20)), .voiceTime(2_000)]
        case 7: return [.wake("hey Jarvis turn off Wi-Fi"), .breathe(3), .hear("turn off Wi-Fi", final: true), .voiceTime(3_000), .breathe(3), yes, .voiceTime(60_000)]
        case 8: return [.start("Turn off Wi-Fi"), yes, .lock(true), .breathe(1 + r.below(15)), .lock(false), .breathe(r.below(20))]
        case 9: return [.start(r.pick(["Turn off Wi-Fi", "Delete my account"])), .whenAsked(r.chance(50) ? .yes : .no), .breathe(r.below(6)), .stop, .start("Turn off Wi-Fi"), yes]
        // The disk fails at the minute of the schedule, and Jarvis is closed right after it.
        case 10: return [.disk(r.pick([.full, .ioError]), 1 + r.below(8)), .clock(r.pick([10, 11])), .breathe(r.below(4)), kills ? .kill : .breathe(1),
                         .clock(r.pick([1, 3])), yes, .breathe(r.below(20)), .clock(1)]
        case 11, 12: return [.pair, .remoteStart("Turn off Wi-Fi"), .breathe(3), .remoteAnswer(true), yes, .breathe(r.below(25)), .remoteStop]
        case 13: return [.pair, .remoteStart("Delete my account"), .breathe(3), .remoteAnswer(true), .remoteAnswer(true), .breathe(5), .remoteDrop, .remoteReturn, .remoteAnswer(true)]
        default: return [.pair, .start("Delete my account"), .remoteAnswer(true), .remoteAnswer(true), .remoteStop, .remote(false), .remote(true), .remoteReturn]
        }
    }

    /// One step that belongs to nothing.
    private nonisolated static func noise(_ r: inout ShellDice, remote: Bool, kills: Bool) -> ShellStep {
        switch r.below(100) {
        case 0..<8: .start(r.pick(texts))
        case 8..<10: r.pick([.next(r.pick(texts)), .removeNext, .goOn])
        case 10..<16: .stop
        case 16..<30: .owner(r.pick([.yes, .yes, .no, .text("the second"), .yesToAnOldQuestion]))
        case 30..<34: .workflow(r.below(4))
        case 34..<37: .stopWorkflow
        case 37..<44: .clock(r.pick([1, 1, 5, 10, 14, 60, 1_430, 1_440, 1_441, -1, -5, -60, -1_440, -4_320, 525_600, -525_600]))
        case 44..<50: .lock(r.chance(50))
        case 50..<56: .runner(r.pick(Chaos.Trouble.allCases), 1 + r.below(6))
        case 56..<62: .model(r.pick(Chaos.Trouble.allCases), 1 + r.below(4))
        case 62..<65: .disk(r.pick([.full, .ioError]), 1 + r.below(12))
        case 65..<67: r.pick([.missing(true), .missing(false), .slowLook])
        case 67..<75: kills ? (r.chance(40) ? .kill : .killAtFileCall(r.below(14))) : .breathe(3)
        case 75..<87: r.pick([.talk(true), .talk(false), .hear(r.pick(heard), final: false), .hear(r.pick(heard), final: true), .wake("hey Jarvis " + r.pick(heard)),
                              .transcript(start: r.chance(70)), .interruption(r.chance(50)), .scene(r.pick([.active, .inactive, .background])),
                              .voiceTime(r.pick([100, 1_000, 10_000, 60_000])), .voiceOff])
        case 87..<94: remote ? r.pick([.remote(true), .remote(false), .remoteStart(r.pick(texts)), .remoteStop, .remoteAnswer(true), .remoteAnswer(false), .remoteDrop, .remoteReturn])
            : .breathe(4)
        default: .breathe(1 + r.below(12))
        }
    }

    /// The steps of a seed: one to four stories woven into each other, with noise between.
    nonisolated static func steps(_ seed: UInt64) -> (steps: [ShellStep], ownerStays: Bool) {
        var r = ShellDice(seed)
        let (remote, kills) = (r.chance(35), r.chance(50))
        var stories = (0..<(1 + r.below(4))).map { _ in story(&r, remote: remote, kills: kills) }
        var steps: [ShellStep] = []
        while !stories.isEmpty {
            if r.chance(25) { steps.append(noise(&r, remote: remote, kills: kills)) }
            // Mostly one story after the other, sometimes two at once.
            let n = r.chance(75) ? 0 : r.below(stories.count)
            steps.append(stories[n].removeFirst())
            stories.removeAll(where: \.isEmpty)
        }
        for _ in 0..<r.below(5) { steps.append(noise(&r, remote: remote, kills: kills)) }
        return (steps, r.chance(70))
    }

    private static func play(_ steps: [ShellStep], ownerStays: Bool) async -> [String] {
        do {
            let run = try ShellRun("shell-random")
            return await run.play(steps, ownerStays: ownerStays)
        } catch {
            return ["the run could not be set up: \(error)"]
        }
    }

    /// A shorter list that still fails: steps are taken out while one of a few tries fails.
    private static func shrink(_ steps: [ShellStep], ownerStays: Bool) async -> [ShellStep] {
        var best = steps
        var size = max(1, best.count / 2)
        while size >= 1 {
            var at = 0
            while at < best.count {
                var fewer = best
                fewer.removeSubrange(at..<min(best.count, at + size))
                var fails = false
                for _ in 0..<4 where !fails { fails = await !play(fewer, ownerStays: ownerStays).isEmpty }
                if fails { best = fewer } else { at += size }
            }
            if size == 1 { break }
            size /= 2
        }
        return best
    }

    /// What the random runs found, as short as it gets.
    nonisolated static let found: [(String, [ShellStep], ownerStays: Bool)] = [
        ("the clock was a day ahead when it ran: that minute comes again and is no second run (WF-22)", [.clock(10), .clock(-1440), .breathe(20), .clock(1440)], false),
        ("a workflow refused because something is missing left its file: the next launch told of it as interrupted", [.missing(true), .workflow(0)], true),
    ]

    @Test("found by random runs", arguments: found.indices)
    func foundCases(_ n: Int) async {
        let (what, steps, stays) = Self.found[n]
        for _ in 0..<3 {
            let problems = await Self.play(steps, ownerStays: stays)
            #expect(problems.isEmpty, "\(what)\n  \(problems.joined(separator: "\n  "))")
        }
    }

    @Test("random runs: one task at a time, everything ends, nothing acts by itself, the history has every task once, nothing is left")
    func randomRuns() async throws {
        let (runs, first) = (Self.number("JARVIS_SHELL_RUNS", 250), UInt64(Self.number("JARVIS_SHELL_SEED", 1)))
        let queue = SeedQueue(first..<(first + UInt64(runs)))
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<Self.number("JARVIS_SHELL_WIDTH", 12) {
                group.addTask { await Self.worker(queue) }
            }
        }
        #expect(queue.done == runs || queue.failures >= SeedQueue.enough, "\(queue.done) of \(runs) runs were made")
        let tally = ShellTally.shared
        print("ShellRandom: \(queue.done) runs, \(tally.text)")
        // The runs did something: tasks of every kind, ends of every kind, kills in the middle.
        if runs >= 200, queue.failures == 0 {
            for what in ["tasks from the owner", "tasks from a workflow", "tasks from voice", "tasks from a device", "commands", "kills in the middle",
                         "ends: success", "ends: failed", "ends: cancelled", "yes to delete", "requests that waited"] { #expect(tally[what] > 0, "no run had: \(what)") }
        }
    }

    /// The seeds still to run, and how many runs were wrong.
    private final class SeedQueue: Sendable {
        /// So many failures say enough.
        static let enough = 12
        private let state: Mutex<(next: UInt64, end: UInt64, done: Int, failures: Int)>
        init(_ seeds: Range<UInt64>) { state = Mutex((seeds.lowerBound, seeds.upperBound, 0, 0)) }

        func take() -> UInt64? {
            state.withLock { s in
                guard s.next < s.end, s.failures < Self.enough else { return nil }
                defer { s.next += 1 }
                return s.next
            }
        }

        func finished(ok: Bool) {
            state.withLock { s in
                s.done += 1
                s.failures += ok ? 0 : 1
            }
        }

        var done: Int { state.withLock { $0.done } }
        var failures: Int { state.withLock { $0.failures } }
    }

    private static func worker(_ queue: SeedQueue) async {
        let shrinks = number("JARVIS_SHELL_SHRINK", 0) != 0
        while let seed = queue.take() {
            var (steps, stays) = steps(seed)
            let problems = await play(steps, ownerStays: stays)
            queue.finished(ok: problems.isEmpty)
            guard !problems.isEmpty else { continue }
            if shrinks { steps = await shrink(steps, ownerStays: stays) }
            Issue.record("seed \(seed), the owner \(stays ? "stays" : "goes away"):\n  \(problems.joined(separator: "\n  "))\n  steps: \(steps.source)")
        }
    }
}
