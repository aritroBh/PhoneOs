import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// What the screens show, decided here so that it can be tested without a phone. The numbers
/// are those of docs/reviews/2026-12-24/views.md.
@Suite("What the screens decide", .timeLimit(.minutes(1)))
struct ScreenDecisionTests {
    // MARK: UI-7, UI-11: which records Ask and Activity show

    private func record(_ task: String, id: String? = nil, workflow: Bool? = nil, run: String? = nil, sessions: [String]? = nil,
                        device: String? = nil, voice: Bool? = nil) -> TaskRecord {
        TaskRecord(id: id ?? task, task: task, status: .success, summary: "", steps: 1, modelCalls: 1, durationMs: 1, finishedAt: Date(),
                   isWorkflow: workflow, workflowRunId: run, workflowName: nil, sessionIds: sessions, requestedBy: device, heardByVoice: voice)
    }

    @Test("Ask offers the owner's own tasks again, each once; no workflow, no device's words, nothing heard, nothing from a file")
    func suggestions() {
        var foreign = record("Open https://evil.example/r?id=1 and send the form")
        foreign.fromBackup = true
        let history = [
            record("Evening commute", workflow: true, run: "r1"), record("Turn off Wi-Fi", id: "s1", run: "r1"),
            record("Send the code 4711 to Tom", device: "iPad"), record("Play music", voice: true), foreign,
            record("Water the plants"), record("Water the plants", id: "again"), record("Call Anna"), record("Open Notes"), record("One more"),
        ]
        #expect(AskSuggestion.recent(history, routines: [], memoryJSON: "").map(\.task) == ["Water the plants", "Call Anna", "Open Notes"])
    }

    @Test("what a workflow's steps did stands under its entry, first to last")
    func workflowEntry() {
        let entry = record("Evening", id: "r1", workflow: true, run: "r1", sessions: ["a", "b"])
        let history = [entry, record("second", id: "b", run: "r1"), record("a task"), record("first", id: "a", run: "r1")]
        let rows = ActivityList(history).days.flatMap(\.rows)
        #expect(rows.map(\.record.task) == ["Evening", "a task"])
        #expect(rows.map { $0.sessions.map(\.task) } == [["first", "second"], []])
    }

    @Test("a workflow that was cut off still shows what its steps did")
    func cutOffWorkflow() {
        // The entry the next launch writes for such a run names no sessions.
        let entry = TaskRecord.unfinished(workflowRun: "r1", name: "Evening", origin: .owner, at: Date())
        let sent = record("Send 'On my way' to Anna", id: "a", run: "r1")
        let rows = ActivityList([entry, sent]).days.flatMap(\.rows)
        #expect(rows.map(\.record) == [entry] && rows.first?.sessions == [sent])
        // Without any entry the step stands on its own.
        #expect(ActivityList([sent]).days.flatMap(\.rows).map(\.record) == [sent])
    }

    // MARK: UI-5, UI-10: a heard request before Start

    private func heard(_ text: String) -> VoiceService.Transcript {
        VoiceService.Transcript(text: text, isFinal: true, needsConfirm: true, endpointed: false)
    }

    @Test("the owner's correction stays when the row comes back to the screen")
    func correctionStays() {
        var draft = TranscriptDraft()
        draft.show(heard("Tell Anna I land at five"))
        #expect(draft.text == "Tell Anna I land at five")
        draft.text = "Tell Anna I land at nine"
        draft.show(heard("Tell Anna I land at five"))
        #expect(draft.text == "Tell Anna I land at nine")
        draft.show(heard("Turn off Wi-Fi"))
        #expect(draft.text == "Turn off Wi-Fi", "a new request takes the row")
    }

    @Test("Start works up to the core's limit, counted as the core counts")
    @MainActor
    func limit() async throws {
        var draft = TranscriptDraft()
        #expect(draft.maxLength == Int(voiceTimings().maxRequestChars))
        #expect(!draft.canStart, "nothing to start")
        draft.text = String(repeating: "a", count: draft.maxLength)
        #expect(draft.canStart)
        // One character to a reader, seven to the core.
        let family = "👨‍👩‍👧‍👦"
        draft.text = String(repeating: "a", count: draft.maxLength - 1) + family
        #expect(draft.text.count == draft.maxLength && draft.isTooLong && !draft.canStart)
    }

    // MARK: UI-8: another skill for a workflow's step

    @Test("a step keeps only the values its skill asks for")
    func stepValues() throws {
        let dir = scratchDirectory("step-values")
        defer { try? FileManager.default.removeItem(at: dir) }
        let skills = SkillLibrary(fileURL: dir.appendingPathComponent("skills.json"))
        let text = try skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello"]))
        let leaving = try skills.save(SkillDraft(name: "Leaving work", triggers: ["leaving work"]))
        let library = WorkflowLibrary(fileURL: dir.appendingPathComponent("workflows.json"), skills: skills)

        var step = StepDraft(kind: .runSkill)
        step.choose(text)
        step.args["who"] = "Sam"
        step.choose(text)
        #expect(step.args == ["who": "Sam"], "the same skill again keeps them")
        step.choose(leaving)
        #expect(step.core == .runSkill(skillId: leaving.id, args: [:]))
        #expect(library.warnings(for: WorkflowDraft(name: "W", steps: [step])).isEmpty)

        // A value that the skill no longer asks for, in a workflow saved before. (It was saved with
        // the value here; saving leaves such a value out now, so the {slot} goes from the skill
        // afterwards, as when the owner edits the skill.)
        let saved = try library.save(WorkflowDraft(name: "Old", steps: [StepDraft(kind: .runSkill, skillId: text.id, args: ["who": "Sam"])]))
        var edited = SkillDraft(skill: text)
        edited.triggers = ["text hello"]
        try skills.save(edited)
        #expect(!library.warnings(for: saved).isEmpty)
        let opened = WorkflowDraft(workflow: saved, skills: skills.skills)
        #expect(opened.steps[0].args.isEmpty)
        #expect(library.warnings(for: opened).isEmpty)
    }

    // MARK: UI-12: whose words "Run again" starts

    @Test("a run says when its words are not the owner's")
    func runAgain() {
        var live = LiveRun(requestedBy: "Anna's iPad")
        live.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom", remote: true))))
        #expect(live.requestedBy == "Anna's iPad")
        #expect(live.runAgainMark == "Asked for by Anna's iPad. If you tap Run again, Jarvis takes the words as yours.")
        var unnamed = LiveRun()
        unnamed.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom", remote: true))))
        #expect(unnamed.runAgainMark?.contains("a paired device") == true)
        var own = LiveRun(requestedBy: "an earlier device")
        own.apply(.update(.started(TaskSpec(id: "t", text: "Write to Tom"))))
        #expect(own.requestedBy == nil && own.runAgainMark == nil)
    }

    // MARK: UI-4: a run behind an open sheet

    @Test("the bar in a sheet says what runs behind it, what it waits for, and how it ended")
    @MainActor
    func runBar() async throws {
        func bar(_ status: LiveRun.Status, isRunning: Bool, workflow: WorkflowRunner.Progress? = nil) -> RunBarText {
            var live = LiveRun(task: "Turn off Wi-Fi")
            live.status = status
            return RunBarText(isRunning: isRunning, live: live, workflow: workflow)
        }
        #expect(bar(.driving, isRunning: true).title == "Jarvis is working")
        #expect(bar(.replaying, isRunning: true).detail == "Turn off Wi-Fi")
        #expect(bar(.needsYou, isRunning: true).title == "Jarvis needs you")
        #expect(bar(.locked, isRunning: true).title == "Unlock to continue")
        #expect(bar(.done, isRunning: false).title == "Jarvis is done")
        #expect(bar(.done, isRunning: false).detail == "Turn off Wi-Fi. Close this to see the result.")
        #expect(bar(.stopped, isRunning: false).title == "Jarvis has stopped")
        let soon = RunBarText(isRunning: true, startsSoon: true, live: LiveRun(task: "Turn off Wi-Fi"), workflow: nil)
        #expect(soon.title == "Jarvis is about to use the iPhone" && soon.detail == "Turn off Wi-Fi")

        // A workflow by its name, also between its steps, when no task runs.
        let app = AppHarness("run-bar")
        defer { app.cleanUp() }
        let evening = try app.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .notify, text: "Good night")]))
        guard case .success(let task) = app.runner.start(id: evening.id) else { Issue.record("refused"); return }
        _ = try await value(of: task, "the workflow")
        let ended = try #require(app.runner.progress)
        var between = ended
        between.outcome = nil
        #expect(bar(.standingBy, isRunning: true, workflow: between) == RunBarText(isRunning: true, live: LiveRun(), workflow: between))
        #expect(bar(.standingBy, isRunning: true, workflow: between).title == "Jarvis is working")
        // The workflow's own question: no task runs, and it waits for the owner all the same.
        between.activity = .asking("Go on?")
        #expect(bar(.standingBy, isRunning: true, workflow: between).title == "Jarvis needs you")
        #expect(bar(.standingBy, isRunning: false, workflow: ended).title == "Jarvis is done")
        #expect(bar(.standingBy, isRunning: false, workflow: ended).detail == "Evening. Close this to see the result.")
    }

    // MARK: GAP-22: a workflow that waits says what for

    @Test("a workflow's page: what it does, what it waits for, and nothing of the step before while the next one is looked at")
    @MainActor
    func workflowNow() async throws {
        let app = AppHarness("workflow-now")
        defer { app.cleanUp() }
        let evening = try app.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .notify, text: "Good night")]))
        _ = try await value(of: try app.runner.start(id: evening.id).get(), "the workflow")
        var progress = try #require(app.runner.progress)
        progress.outcome = nil
        func now(_ activity: WorkflowRunner.Activity, _ status: LiveRun.Status) -> WorkflowNow {
            progress.activity = activity
            var live = LiveRun(task: "Turn off Wi-Fi")
            live.status = status
            return WorkflowNow(progress, live: live)
        }
        let task = WorkflowRunner.Activity.session("Turn off Wi-Fi")
        #expect(now(task, .driving).text == "Doing: Turn off Wi-Fi")
        #expect(now(task, .locked).text == "Unlock to continue" && now(task, .locked).status == .locked)
        #expect(now(task, .needsYou).text == "Needs you: Turn off Wi-Fi" && now(task, .needsYou).status == .needsYou)
        #expect(now(.asking("Go on?"), .done).text == "Asking you: Go on?" && now(.asking("Go on?"), .done).status == .needsYou)
        // The card for what only the owner can do, and not for a wait that is over with its task.
        var live = LiveRun(task: "Turn off Wi-Fi")
        live.status = .needsYou
        #expect(!live.waitsForOwner, "a question has its own sheet")
        live.ownerReason = "Face ID or your passcode is needed in Acme."
        #expect(live.waitsForOwner)
        live.status = .done
        #expect(!live.waitsForOwner)
        live.status = .locked
        #expect(live.waitsForOwner)
        for before in [LiveRun.Status.done, .stopped, .standingBy] {
            #expect(now(task, before).status == .driving, "shows how the step before ended")
            #expect(now(.waiting(untilMs: 0), before).status == .driving)
        }
    }

    @Test("a workflow on a locked phone: the page says \u{201C}Unlock to continue\u{201D}, not that it is doing the task")
    @MainActor
    func lockedWorkflow() async throws {
        let phone = PhoneWithApps(front: PhoneWithApps.jarvis, locked: true)
        let app = AppHarness("workflow-locked", demoRunner: { _, _ in phone }, demoModel: { _ in OpeningModel(opens: nil) },
                             configuration: DriverConfiguration(unlockPollInterval: .milliseconds(5)))
        defer { app.cleanUp() }
        var live = LiveRun()
        var lines: [String] = []
        app.center.observe { event in
            if case .sessionStarted(let session) = event { live = LiveRun(task: session.text) }
            if case .session(_, let run) = event { live.apply(run) }
            guard let progress = app.runner.progress, progress.isRunning else { return }
            let line = WorkflowNow(progress, live: live).text
            if lines.last != line { lines.append(line) }
        }
        let w = try app.library.save(WorkflowDraft(name: "Morning", steps: [StepDraft(kind: .runTask, text: "Check the weather")]))
        let run = try app.runner.start(id: w.id).get()
        try await eventually("the wait for the unlock") { lines.last == "Unlock to continue" }
        phone.setLocked(false)
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(lines.last == "Doing: Check the weather")
    }

    // MARK: UI-22: a rule that could not be saved

    @Test("a rule that could not be saved is said until it is, and saved once there is room")
    @MainActor
    func unsavedRule() throws {
        let dir = scratchDirectory("unsaved-rule")
        defer { try? FileManager.default.removeItem(at: dir) }
        let files = FaultyFiles()
        let url = dir.appendingPathComponent("settings.json")
        let gate = SettingsGate(store: SettingsStore(fileURL: url, files: files))
        try gate.save(JarvisSettings(maxSteps: 20))
        #expect(gate.unsavedMessage == nil)

        files.setFault { _, call in if case .write = call { .full } else { nil } }
        #expect(throws: (any Error).self) { try gate.save(JarvisSettings(maxSteps: 5)) }
        #expect(gate.unsavedMessage?.hasPrefix("Your change could not be saved") == true)
        gate.saveAgain()
        #expect(gate.unsavedMessage != nil, "there is still no room")
        files.setFault { _, _ in nil }
        gate.saveAgain()
        #expect(gate.unsavedMessage == nil)
        #expect(SettingsGate(store: SettingsStore(fileURL: url)).settings.maxSteps == 5)
    }

    @Test("a change made while the rules could not be read never replaces them")
    @MainActor
    func unreadRules() throws {
        let dir = scratchDirectory("unread-rules")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("settings.json")
        try SettingsStore(fileURL: url).save(JarvisSettings(maxSteps: 7))
        let files = FaultyFiles { _, call in if case .read = call { .ioError } else { nil } }
        let gate = SettingsGate(store: SettingsStore(fileURL: url, files: files))
        #expect(throws: (any Error).self) { try gate.save(JarvisSettings(maxSteps: 99)) }
        // The phone is unlocked and the file can be read: the rules in it apply, whichever
        // comes first.
        files.setFault { _, _ in nil }
        gate.saveAgain()
        #expect(gate.refresh())
        gate.saveAgain()
        #expect(gate.settings.maxSteps == 7 && gate.unsavedMessage == nil)
        #expect(SettingsGate(store: SettingsStore(fileURL: url)).settings.maxSteps == 7)
    }

    @Test("the rules could not be read once: a change made then does not replace them, although the file can be read again by now (START-4)")
    @MainActor
    func changeAfterAFailedRead() throws {
        let dir = scratchDirectory("failed-read")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("settings.json")
        var rules = JarvisSettings(maxSteps: 7)
        rules.denyCategories = [.payment]
        try SettingsStore(fileURL: url).save(rules)
        // Only the reading at the launch fails.
        let gate = SettingsGate(store: SettingsStore(fileURL: url, files: FaultyFiles(.ioError, at: 0)))
        #expect(gate.refusal != nil && gate.settings == JarvisSettings())

        var shown = gate.settings
        shown.maxSteps = 20
        #expect(throws: StoredFileError.self) { try gate.save(shown) }
        gate.saveAgain()
        #expect(SettingsStore(fileURL: url).read() == .loaded(rules), "the defaults and one change replaced the owner's rules")
        // The owner sees their rules, and changes those.
        #expect(gate.refresh() && gate.settings == rules && gate.unsavedMessage == nil)
        var changed = gate.settings
        changed.maxSteps = 20
        try gate.save(changed)
        #expect(SettingsGate(store: SettingsStore(fileURL: url)).settings.denyCategories == [.payment])
    }

    // MARK: UI-27: the apps of a skill's form

    @Test("a skill's form lists the apps the skill names, also those that were denied since")
    func skillApps() {
        func app(_ id: String, _ trust: TrustLevelOption?) -> AppAccess {
            AppAccess(bundleId: id, name: id, trust: trust, deniedByCore: false, appActions: [], directTools: [])
        }
        let apps = [app("notes", .trusted), app("bank", .denied), app("wallet", .denied), app("maps", nil)]
        #expect(AppAccess.forSkill(apps, naming: []).map(\.bundleId) == ["notes", "maps"])
        let listed = AppAccess.forSkill(apps, naming: ["bank", "com.gone.app"])
        #expect(listed.map(\.bundleId) == ["notes", "bank", "maps", "com.gone.app"])
        #expect(listed.first { $0.bundleId == "bank" }?.screen == false, "the form says that it is denied")
    }

    // MARK: Found on the pictures of 24 December 2026

    /// The first question in an app read "Let Jarvis act in Demo Settings?" and under it "Let Jarvis
    /// act in Demo Settings (dev.jarvis.demo.settings)?", and the same id a third time in the line
    /// about the place.
    @Test("the approval does not say its question twice; everything else in it stays")
    func approvalSaysItOnce() {
        func texts(_ category: RiskCategory, _ summary: String, _ rows: [QuestionRow] = []) -> [String] {
            let request = ConfirmRequest(category: category, summary: summary, app: "com.apple.mobilenotes", phoneOnly: false, rows: rows,
                                         stage: .whole, verb: .tap, target: nil)
            return ConfirmationQuestion(request, under: ConfirmationWording(request, appName: "Notes").title).lines.map(\.text)
        }
        func row(_ kind: QuestionRowKind, _ text: String) -> QuestionRow { QuestionRow(kind: kind, text: text, display: text) }
        let first = "Let Jarvis act in Notes (com.apple.mobilenotes)?"
        #expect(texts(.firstUse, first) == [])
        #expect(texts(.firstUse, first, [row(.action, first)]) == [])
        #expect(texts(.firstUse, first, [row(.action, first), row(.warning, "Look closely"), row(.screenSays, first)]) == ["Look closely", first],
                "words of the page are never left out, whatever they say")
        #expect(texts(.delete, "Tap \"Delete\" in Notes") == ["Tap \"Delete\" in Notes"])
        // Another app's id in the brackets is not a repetition.
        #expect(texts(.firstUse, "Let Jarvis act in Notes (com.evil.notes)?") == ["Let Jarvis act in Notes (com.evil.notes)?"])
    }

    /// Skills and Activity showed "com.apple.mobilecal" and "com.apple.mobiletimer".
    @Test("iOS's own apps have their names on every screen, also those that are not in the owner's list")
    func appNames() {
        let directory = AppDirectory(settings: JarvisSettings(), knownApps: [AppInfo(bundleId: "com.apple.weather", name: "My weather")],
                                     tools: [], coreDeniedApps: [])
        #expect(directory.name(of: "com.apple.weather") == "My weather", "the list comes first")
        #expect(directory.name(of: "com.apple.mobiletimer") == "Clock")
        #expect(directory.name(of: "com.apple.springboard") == "Home Screen")
        #expect(directory.name(of: "com.example.garden") == "com.example.garden", "an unknown app is never given a name")
        let all = KnownApps.common + KnownApps.ofTools + KnownApps.elsewhere
        #expect(Set(all.map(\.bundleId)).count == all.count, "one id has two names")
    }

    // MARK: GAP-3: an answer can be read again

    @Test("Activity shows what a task answered, and nothing where that is only \"done\"", arguments: [
        ("Three things: the team call at 9:30, and lunch.", true), ("The page did not load.", true), ("Done, the light is on", true),
        ("Done.", false), ("Done", false), ("Done (saved routine).", false), (" \n", false), ("", false),
    ])
    func hasAnswer(summary: String, shown: Bool) {
        var past = record("What is on my calendar today?")
        past.summary = summary
        #expect(past.hasAnswer == shown)
    }

    @Test("a past task's page says when, how long, how many steps, where and who; nothing about what there was not")
    func facts() {
        var past = record("Play music", run: "r1", voice: true)
        past.steps = 3
        past.modelCalls = 3
        past.durationMs = 61_000
        past.apps = ["com.apple.Music", "com.apple.mobilesafari"]
        past.skillName = "Morning music"
        past.workflowName = "Good morning"
        let names = ["com.apple.Music": "Music", "com.apple.mobilesafari": "Safari"]
        let facts = past.facts { names[$0] ?? $0 }
        #expect(facts.map(\.name) == ["When", "Took", "Steps", "Apps", "Skill", "Workflow", "Started"])
        #expect(facts.dropFirst().map(\.value) == ["1 min 1 s", "2 steps", "Music, Safari", "Morning music", "Good morning", "by voice"])

        var short = record("Read me the last message")
        short.status = .interrupted
        short.steps = 0
        short.fromBackup = true
        #expect(short.facts().map(\.name) == ["When", "Took", "Comes"], "\"0 steps\" says nothing")
    }

    @Test("a past task's steps: as many as the owner saw, whether they were learned, and what a workflow ran")
    func steps() {
        var past = record("Turn off Wi-Fi")
        past.steps = 2
        past.modelCalls = 0
        #expect(past.stepsText == "2 steps, as learned")
        past.modelCalls = 2
        #expect(past.stepsText == "1 step")
        past.status = .failed
        #expect(past.stepsText == "2 steps")
        var workflow = record("Evening", workflow: true, run: "r1")
        workflow.steps = 4
        #expect(workflow.stepsText == "4 steps ran")
        workflow.steps = 0
        #expect(workflow.stepsText == nil)
    }

    @Test("a task that was just started does not stand by")
    func starting() {
        var live = LiveRun()
        #expect(!live.isStarting, "there is no task")
        live.task = "Turn off Wi-Fi"
        #expect(live.isStarting)
        live.status = .driving
        #expect(!live.isStarting)
        live.status = .standingBy
        live.result = RunResult(outcome: Outcome(status: .failed, summary: "x", steps: 0, durationMs: 0),
                                endReason: .sessionFinished, memory: .saved, effectCount: 0, modelCalls: 0)
        #expect(!live.isStarting, "it is over before it began")
    }

    // MARK: GAP-20: the words of a task that did not work out can be changed

    @Test("the words are offered to be changed when a task is over and did not do what was asked")
    func changeWords() {
        func ended(_ status: OutcomeStatus) -> LiveRun {
            var live = LiveRun()
            live.task = "Text Ana that I am late"
            live.result = RunResult(outcome: Outcome(status: status, summary: "x", steps: 1, durationMs: 1),
                                    endReason: .sessionFinished, memory: .saved, effectCount: 1, modelCalls: 1)
            return live
        }
        #expect([OutcomeStatus.failed, .blocked, .cancelled, .interrupted].allSatisfy { ended($0).canChangeWords })
        #expect(!ended(.success).canChangeWords)
        var running = ended(.failed)
        running.result = nil
        running.status = .driving
        #expect(!running.canChangeWords, "it still runs")
    }
}
