import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The list over a whole harness, as the app puts it together: one that waits asks for its words
/// as Ask does.
@MainActor
private final class Waiting {
    let h: AppHarness
    let list: WaitingRequests
    /// What every run was started with, in order: its words, and what began it.
    private(set) var started: [String] = []
    private(set) var unasked: [UnaskedRun?] = []

    init(_ h: AppHarness) {
        self.h = h
        let desk = AskDesk(workflows: h.library, center: h.center, runner: h.runner)
        list = WaitingRequests(center: h.center, files: h.files) { words, unasked in
            switch desk.ask(words, unasked: unasked) {
            case .startedTask, .startedWorkflow: true
            case .choose, .askArguments, .refused, .missing: false
            }
        }
        h.center.observe { [weak self] event in
            switch event {
            case .sessionStarted(let session) where session.origin.workflow == nil: self?.note(session.text, session.unasked)
            case .workflowStarted(let slot): self?.note(slot.name, slot.unasked)
            default: break
            }
        }
    }

    private func note(_ words: String, _ why: UnaskedRun?) {
        started.append(words)
        unasked.append(why)
    }

    var texts: [String] { list.state.requests.map(\.text) }

    /// The app's "Go on with the next one".
    func goOn() {
        guard let words = list.takeByTouch() else { return }
        switch AskDesk(workflows: h.library, center: h.center, runner: h.runner).ask(words) {
        case .startedTask, .startedWorkflow: list.hasStarted()
        case .choose, .askArguments, .refused, .missing: list.putBack()
        }
    }

    /// Nothing runs, and what was about to start by itself has had every chance to.
    func settle() async throws {
        try await eventually("the runs to end") { !h.center.isBusy }
        for _ in 0..<50 { await Task.yield() }
        try await eventually("the runs to end") { !h.center.isBusy }
    }

    /// What the file holds.
    var onFile: [String] {
        WaitingRequestStore(fileURL: h.coordinator.paths.waitingRequests, files: DiskFiles()).read().value(or: []).map(\.text)
    }
}

/// GAP-16: "do this next", typed while a task runs. With the real task center, workflow runner and
/// core over the demo phone.
@Suite("Requests that wait for the task before them", .timeLimit(.minutes(1)))
@MainActor
struct WaitingRequestsTests {
    private static let approves = ScriptedOwner.Rules(approve: [.firstUse, .delete])
    private static let nobodyAnswers = ScriptedOwner.Rules(approve: [], decline: [], yes: nil)

    private func question(_ h: AppHarness) async throws -> HumanPrompt {
        try await eventually("the question") { h.owner.broker.pending != nil }
        return try #require(h.owner.broker.pending)
    }

    /// Starts the Wi-Fi task and leaves it at its first question.
    private func running(_ h: AppHarness) async throws -> HumanPrompt {
        _ = try h.center.start("Turn off Wi-Fi").get()
        return try await question(h)
    }

    @Test("they run in their order, each after the one before, as the owner's own typed tasks; then the list is empty")
    func inOrder() async throws {
        let h = AppHarness("next-order", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let w = Waiting(h)
        let first = try await running(h)
        try w.list.add("  Delete my account ")
        try w.list.add("turn OFF wi-fi")
        #expect(w.texts == ["Delete my account", "turn OFF wi-fi"] && w.onFile == w.texts)
        #expect(!w.list.state.needsTouch && w.started == ["Turn off Wi-Fi"], "it started beside the task that runs")

        h.owner.rules.withLock { $0 = Self.approves }
        h.owner.broker.approve(first.id)
        try await eventually("the last one to end") { h.history.count == 3 }
        try await w.settle()
        #expect(w.started == ["Turn off Wi-Fi", "Delete my account", "turn OFF wi-fi"])
        // With Jarvis in front nobody is told (`BeforeRunTests.nextInFront`).
        #expect(w.unasked == [nil, .next, .next])
        #expect(h.history.map(\.status) == [.success, .success, .success])
        // Nothing about them is less strict: the delete was asked about.
        #expect(h.owner.confirmCategories.contains(.delete))
        #expect(w.list.state == WaitingRequests.State() && w.onFile.isEmpty)
    }

    @Test("at most three; nothing empty and nothing that is too long; each can be removed")
    func theList() async throws {
        let h = AppHarness("next-list", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try await running(h)
        for words in ["one", "two", "three"] { try w.list.add(words) }
        #expect(w.list.state.isFull)
        #expect(throws: WaitingRequests.Problem.full) { try w.list.add("four") }
        #expect(throws: WaitingRequests.Problem.words(.emptyTask)) { try w.list.add(" \n") }
        #expect(throws: WaitingRequests.Problem.self) { try w.list.add(String(repeating: "word ", count: 5_000)) }
        #expect(w.texts == ["one", "two", "three"])

        let two = try #require(w.list.state.requests.first { $0.text == "two" })
        try w.list.remove(two.id)
        #expect(w.texts == ["one", "three"] && w.onFile == ["one", "three"])
        try w.list.add("four")
        #expect(w.texts == ["one", "three", "four"])
    }

    enum Bad: String, CaseIterable, Sendable { case failure, no, stop }

    @Test("after a failure, a No or Stop the list stays; a touch goes on with it, and then it goes on by itself", arguments: Bad.allCases)
    func stays(after bad: Bad) async throws {
        let failsFirst = Mutex(bad == .failure)
        let h = AppHarness("next-\(bad.rawValue)", rules: Self.nobodyAnswers, demoModel: { text in
            let fails = failsFirst.withLock { fails in defer { fails = false }; return fails }
            return ScriptedModel(steps: fails ? [.fail(reason: "There is no such page")] : JarvisCoordinator.demoScript(for: text))
        })
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try h.center.start("Turn off Wi-Fi").get()
        try w.list.add("Delete my account")
        try w.list.add("Turn off Wi-Fi")
        switch bad {
        case .failure: break
        case .no: h.owner.broker.decline(try await question(h).id)
        case .stop:
            _ = try await question(h)
            h.center.cancelSession()
        }
        try await w.settle()
        #expect(h.history.first?.status != .success)
        #expect(w.started == ["Turn off Wi-Fi"], "the next one started by itself")
        #expect(w.texts == ["Delete my account", "Turn off Wi-Fi"] && w.list.state.needsTouch)

        // Another task that the owner starts now, and that goes well, does not set it off either.
        h.owner.rules.withLock { $0 = Self.approves }
        _ = try h.center.start("Turn off Wi-Fi").get()
        try await w.settle()
        #expect(h.history.first?.status == .success && w.started.count == 2 && w.texts.count == 2)

        w.goOn()
        try await eventually("both to end") { h.history.count == 4 }
        try await w.settle()
        #expect(Array(w.started.suffix(2)) == ["Delete my account", "Turn off Wi-Fi"])
        #expect(w.texts.isEmpty && w.onFile.isEmpty)
    }

    @Test("Stop when the result is there already: the run ends as done, and the next one still waits for a touch", arguments: [false, true])
    func stoppedInTheLastMoment(aWorkflow: Bool) async throws {
        let h = AppHarness("next-late-stop-\(aWorkflow)", rules: Self.approves)
        defer { h.cleanUp() }
        let w = Waiting(h)
        // Jarvis is on its way to the front with the result, and Stop is on the screen.
        h.center.beforeEnding = { [center = h.center, runner = h.runner] _ in
            if runner.isRunning { runner.cancel() } else { center.cancelSession() }
        }
        if aWorkflow {
            let evening = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
            _ = try h.runner.start(id: evening.id).get()
        } else {
            _ = try h.center.start("Turn off Wi-Fi").get()
        }
        try w.list.add("Delete my account")
        try await w.settle()
        #expect(h.history.first?.status == .success)
        #expect(w.started.count == 1, "the next one started after Stop")
        #expect(w.texts == ["Delete my account"] && w.list.state.needsTouch)

        h.center.beforeEnding = nil
        w.goOn()
        try await w.settle()
        #expect(w.started.last == "Delete my account" && w.texts.isEmpty)
    }

    /// The model finds another way after the No, and the task ends as done all the same.
    @Test("a No counts, however the task ends")
    func noAndDone() async throws {
        let h = AppHarness("next-no-done", rules: .init(approve: [.firstUse], decline: [.delete]), demoModel: { text in
            ScriptedModel(steps: text.contains("account")
                ? [.tap("Delete account", role: "Button"), .tap("Wi-Fi", role: "Cell"), .done("I turned to Wi-Fi instead")]
                : JarvisCoordinator.demoScript(for: text))
        })
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try h.center.start("Delete my account").get()
        try w.list.add("Turn off Wi-Fi")
        try await w.settle()
        #expect(h.owner.confirmCategories.contains(.delete))
        #expect(w.started == ["Delete my account"] && w.list.state.needsTouch, "\(h.history.map(\.summary))")
    }

    @Test("after a restart they are there and none starts by itself, also not after a task that went well; one touch goes on")
    func restart() async throws {
        let h = AppHarness("next-restart", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let before = Waiting(h)
        _ = try await running(h)
        try before.list.add("Delete my account")
        try before.list.add("Turn off Wi-Fi")
        h.kill()

        let again = AppHarness("next-restart", rules: Self.approves, relaunchOf: h)
        let w = Waiting(again)
        #expect(w.texts.isEmpty, "read before anybody asked for it")
        await w.list.load()
        #expect(w.texts == ["Delete my account", "Turn off Wi-Fi"] && w.list.state.needsTouch)
        try await w.settle()
        #expect(w.started.isEmpty)
        _ = try again.center.start("Turn off Wi-Fi").get()
        // One more, typed now: it waits behind the old ones.
        try w.list.add("turn off wi-fi please")
        try await w.settle()
        #expect(again.history.first?.status == .success && w.started.count == 1 && w.texts.count == 3)
        w.goOn()
        try await eventually("all to end") { again.history.filter { $0.status == .success }.count == 4 }
        try await w.settle()
        #expect(w.texts.isEmpty && w.onFile.isEmpty)
    }

    @Test("killed at any file call of the change from one to the next: no request is lost, and nothing starts by itself")
    func killedInBetween() async throws {
        func run(_ files: FaultyFiles, _ name: String) async throws -> (AppHarness, Waiting) {
            let h = AppHarness(name, rules: Self.approves, files: files)
            let w = Waiting(h)
            _ = try h.center.start("Turn off Wi-Fi").get()
            try? w.list.add("Delete my account")
            try await w.settle()
            return (h, w)
        }
        let (whole, _) = try await run(FaultyFiles(), "next-count")
        defer { whole.cleanUp() }
        let calls = whole.files.calls.count
        #expect(calls > 10)
        for step in 0..<calls {
            let (h, w) = try await run(FaultyFiles(.kill, at: step), "next-kill-\(step)")
            defer { h.cleanUp() }
            let again = AppHarness("next-kill", relaunchOf: h)
            let after = Waiting(again)
            await after.list.load()
            try await after.settle()
            #expect(after.started.isEmpty, "call \(step)")
            let ran = again.history.contains { $0.task == "Delete my account" }
            // It is in the list, or it ran, or it was refused when it was typed.
            #expect(ran || after.texts == ["Delete my account"] || !w.started.contains("Delete my account"), "call \(step): lost")
            #expect(after.texts.isEmpty || after.list.state.needsTouch, "call \(step)")
        }
    }

    @Test("what is heard, sent by a device or done by a workflow is refused while a task runs, and waits nowhere")
    func nobodyElse() async throws {
        let h = AppHarness("next-others", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try await running(h)
        let tag = WorkflowRunTag(runId: "r", workflowId: "w", name: "Evening", step: 0)
        for origin in [TaskOrigin.voice, .remote(taskId: 1, deviceId: "d", deviceName: "Mac"), .workflow(tag)] {
            guard case .failure(.busy) = h.center.start("Delete my account", origin: origin) else { Issue.record("\(origin) started"); return }
        }
        let workflow = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .runTask, text: "Delete my account")]))
        guard case .failure = h.runner.start(id: workflow.id) else { Issue.record("the workflow started"); return }
        #expect(w.list.state == WaitingRequests.State())
    }

    /// The app compiles on a Mac only: who puts something into the list is read from its source.
    @Test("one place puts requests into the list, and only the field on Ask calls it")
    func onePlaceAdds() throws {
        let shell = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let found = try ["App/Jarvis", "Sources/JarvisKit"].flatMap { folder in
            let root = shell.appendingPathComponent(folder)
            let names = try #require(FileManager.default.enumerator(atPath: root.path)).compactMap { $0 as? String }.filter { $0.hasSuffix(".swift") }
            return try names.flatMap { name in
                try String(contentsOf: root.appendingPathComponent(name), encoding: .utf8).components(separatedBy: "\n")
                    .filter { $0.contains("waitingRequests.add(") || $0.contains("model.doNext(") }.map { _ in name }
            }
        }
        #expect(found.sorted() == ["AppModel+Next.swift", "Views/NextRequestsView.swift"])
    }

    @Test("behind another app it is a run that nobody touched the phone for: told first, and it begins on Jarvis's own page")
    func behindAnotherApp() async throws {
        typealias App = PhoneWithApps
        let phone = PhoneWithApps(front: App.jarvis)
        let told = ToldFirst()
        let log = PromptLog()
        let h = AppHarness("next-behind", rules: .init(approve: [.firstUse, .none]), told: told, demoRunner: { _, _ in phone },
                           demoModel: { text in OpeningModel(opens: text.contains("playlist") ? App.music : App.weather, log: log) },
                           configuration: DriverConfiguration(unlockPollInterval: .milliseconds(5), lockWatchInterval: .milliseconds(5)))
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try h.center.start("Check the weather").get()
        try w.list.add("Start my playlist")
        try await eventually("both to end") { h.history.count == 2 }
        try await w.settle()
        #expect(h.history.allSatisfy { $0.status == .success }, "\(h.history.map(\.summary))")
        #expect(w.unasked == [nil, .next] && told.asked == [.next])
        // The weather, which the first one left open, is neither read nor shown to the second.
        #expect(phone.launches == [App.weather.id, App.jarvis.id, App.music.id])
        #expect(log.all.filter { $0.contains(App.weather.words) }.count == 1)
    }

    /// Jarvis was in front when the one before it ended.
    @Test("the owner leaves Jarvis while it looks whether anything is missing: they are told, and the app they are in is not read")
    func leavesDuringTheLook() async throws {
        typealias App = PhoneWithApps
        let phone = PhoneWithApps(front: App.jarvis)
        let (told, log, gate, look) = (ToldFirst(), PromptLog(), StartGate(), Latch())
        gate.onLook = { [unowned gate] in if gate.asked.count == 2 { gate.hang = look } }
        let h = AppHarness("next-left", rules: .init(approve: [.firstUse, .none]), gate: gate, told: told, demoRunner: { _, _ in phone },
                           demoModel: { text in OpeningModel(opens: text.contains("playlist") ? App.music : App.weather, log: log) },
                           configuration: DriverConfiguration(unlockPollInterval: .milliseconds(5), lockWatchInterval: .milliseconds(5)))
        defer { look.release(); h.cleanUp() }
        let w = Waiting(h)
        _ = try h.center.start("Check the weather").get()
        try w.list.add("Start my playlist")
        try await eventually("the look before the next one") { look.entered == 1 }
        phone.open(App.messages)
        look.release()
        try await eventually("both to end") { h.history.count == 2 }
        try await w.settle()
        #expect(told.asked == [.next], "the phone was taken without a word")
        #expect(!log.all.contains { $0.contains(App.messages.words) }, "the model read what the owner is at")
        #expect(phone.launches == [App.weather.id, App.jarvis.id, App.music.id])
    }

    @Test("Stop while the owner is told: that one is over, and the others wait")
    func stoppedWhileTold() async throws {
        let told = ToldFirst(hang: Latch())
        defer { told.hang?.release() }
        let h = AppHarness("next-stop-told", rules: Self.approves, told: told)
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try h.center.start("Turn off Wi-Fi").get()
        try w.list.add("Delete my account")
        try w.list.add("Turn off Wi-Fi")
        try await eventually("the owner to be told") { told.asked == [.next] }
        h.center.cancelSession()
        try await w.settle()
        #expect(w.texts == ["Turn off Wi-Fi"] && w.list.state.needsTouch)
        #expect(!h.owner.confirmCategories.contains(.delete))
        #expect(h.history.first?.task == "Delete my account" && h.history.first?.status == .cancelled)
    }

    @Test("something a task needs is missing: the request is the next one again, and nothing of it ran")
    func missing() async throws {
        let gate = StartGate()
        let h = AppHarness("next-missing", rules: Self.nobodyAnswers, gate: gate)
        defer { h.cleanUp() }
        let w = Waiting(h)
        let first = try await running(h)
        try w.list.add("Delete my account")
        try w.list.add("Turn off Wi-Fi")
        gate.block = StartGateTests.runnerMissing
        h.owner.rules.withLock { $0 = Self.approves }
        h.owner.broker.approve(first.id)
        try await eventually("the refusal") { w.list.state.needsTouch }
        try await w.settle()
        #expect(w.texts == ["Delete my account", "Turn off Wi-Fi"] && w.onFile == w.texts)
        #expect(w.started == ["Turn off Wi-Fi"] && h.history.count == 1)

        gate.block = nil
        w.goOn()
        try await eventually("both to end") { h.history.count == 3 }
        try await w.settle()
        #expect(w.texts.isEmpty)
    }

    @Test("the words of a workflow start it, and the next one waits for its end; words that need a choice wait for the owner")
    func otherWords() async throws {
        let h = AppHarness("next-words", rules: Self.approves)
        defer { h.cleanUp() }
        _ = try h.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"),
                                             steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "Off")]))
        for name in ["Home", "Work"] { _ = try h.skills.save(SkillDraft(name: name, triggers: ["network off"])) }
        let w = Waiting(h)
        _ = try h.center.start("Turn off Wi-Fi").get()
        try w.list.add("goodnight")
        try w.list.add("network off")
        try w.list.add("Delete my account")
        try await eventually("the choice to wait") { w.list.state.needsTouch }
        try await w.settle()
        #expect(w.started == ["Turn off Wi-Fi", "Evening"] && h.notifier.posted.withLock { $0 } == ["Off"])
        #expect(w.texts == ["network off", "Delete my account"] && w.onFile == w.texts)
    }

    @Test("a schedule that takes its turn first: how that ends decides", arguments: [true, false])
    func somethingElseInBetween(endsWell: Bool) async throws {
        let h = AppHarness("next-schedule", rules: .init(approve: [.firstUse, .delete], decline: [], yes: nil))
        defer { h.cleanUp() }
        let workflow = try h.library.save(WorkflowDraft(name: "Asks", steps: [StepDraft(kind: .askOwner, text: "Go on?")]))
        // Before the list hears of the end, as an observer that was there first.
        var hasStarted = false
        h.center.observe { event in
            guard case .sessionFinished = event, !hasStarted else { return }
            hasStarted = true
            if case .failure(let why) = h.runner.start(id: workflow.id, unasked: .schedule) { Issue.record("the schedule was refused: \(why)") }
        }
        let w = Waiting(h)
        _ = try h.center.start("Turn off Wi-Fi").get()
        try w.list.add("Delete my account")
        let asked = try await question(h)
        #expect(w.started == ["Turn off Wi-Fi", "Asks"] && w.texts == ["Delete my account"])
        if endsWell { h.owner.broker.answerYesNo(asked.id, yes: true) } else { h.runner.cancel() }
        try await w.settle()
        #expect(w.texts.isEmpty == endsWell && w.list.state.needsTouch == !endsWell)
        #expect(h.history.contains { $0.task == "Delete my account" } == endsWell)
    }

    @Test("a file that cannot be read is not written over; a damaged one is set aside and said")
    func files() async throws {
        let h = AppHarness("next-files", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let url = h.coordinator.paths.waitingRequests
        // A folder where the file should be: it is there and cannot be read.
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        let w = Waiting(h)
        await w.list.load()
        _ = try await running(h)
        #expect(throws: WaitingRequests.Problem.self) { try w.list.add("Delete my account") }
        #expect(w.texts.isEmpty)
        try FileManager.default.removeItem(at: url)
        try Data("not a list".utf8).write(to: url)
        try w.list.add("Delete my account")
        #expect(w.texts == ["Delete my account"] && w.onFile == w.texts)
        let notices = SetAsideNotices(paths: h.coordinator.paths).unseen()
        #expect(notices.count == 1 && notices.first?.text.contains("what you wanted done next") == true, "\(notices)")
    }

    /// PRIV-1: Jarvis keeps no password, also not in what waits.
    @Test("a request with a password in it waits like the others and is never written to the disk")
    func privateWords() async throws {
        let h = AppHarness("next-private", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try await running(h)
        try w.list.add("Delete my account")
        try w.list.add("Sign in with the password swordfish")
        #expect(w.list.state.requests.map(\.isPrivate) == [false, true] && w.onFile == ["Delete my account"])
        let written = try FileManager.default.subpathsOfDirectory(atPath: h.dir.path).compactMap { path in
            try? String(contentsOf: h.dir.appendingPathComponent(path), encoding: .utf8)
        }
        #expect(!written.isEmpty && !written.contains { $0.contains("swordfish") })
        h.kill()
        let after = Waiting(AppHarness("next-private", rules: Self.nobodyAnswers, relaunchOf: h))
        await after.list.load()
        #expect(after.texts == ["Delete my account"])
    }

    @Test("a full disk: what cannot be saved is not in the list, and the owner hears why")
    func fullDisk() async throws {
        let files = FaultyFiles()
        let h = AppHarness("next-full", rules: Self.nobodyAnswers, files: files)
        defer { h.cleanUp() }
        let w = Waiting(h)
        _ = try await running(h)
        try w.list.add("Delete my account")
        files.setFault { _, _ in .full }
        #expect(throws: WaitingRequests.Problem.self) { try w.list.add("Turn off Wi-Fi") }
        #expect(throws: WaitingRequests.Problem.self) { try w.list.remove(try #require(w.list.state.requests.first).id) }
        #expect(w.texts == ["Delete my account"] && w.onFile == w.texts)
    }
}
