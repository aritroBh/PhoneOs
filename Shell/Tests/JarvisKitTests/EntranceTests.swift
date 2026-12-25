import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// The findings of docs/reviews/2026-12-24/entrances.md: the ways into Jarvis from Siri, from
// Shortcuts and by voice. Each test failed before its fix.

private let note = [StepDraft(kind: .notify, text: "x")]
private let everyDay = TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: 7, minute: 30)

// MARK: - ENT-1

@Suite("What a name said to Siri or put into a shortcut may start (ENT-1)", .timeLimit(.minutes(1)))
@MainActor
struct ExternalNameTests {
    @Test("a workflow that starts by hand or with a phrase is not started by its name or its id")
    func byHand() throws {
        let h = AppHarness("by-hand")
        defer { h.cleanUp() }
        let lunch = try h.library.save(WorkflowDraft(name: "Order lunch", steps: [StepDraft(kind: .runTask, text: "Order lunch")]))
        let night = try h.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"), steps: note))
        for name in ["Order lunch", " order LUNCH ", lunch.id] {
            #expect(h.library.find(name) == .startsOtherwise(lunch), "\(name)")
        }
        for name in ["Night", night.id] { #expect(h.library.find(name) == .startsOtherwise(night), "\(name)") }
        // A phrase is said on Ask or with "Ask Jarvis"; here it is no name.
        #expect(h.library.find("goodnight") == .unknown)
    }

    @Test("one with a schedule or a word for Shortcuts starts by its name, as the app tells the owner to use it")
    func byItself() throws {
        let h = AppHarness("by-itself")
        defer { h.cleanUp() }
        let morning = try h.library.save(WorkflowDraft(name: "Morning note", trigger: everyDay, steps: note))
        let home = try h.library.save(WorkflowDraft(name: "Lights on", trigger: TriggerDraft(kind: .external, key: "arrive-home"), steps: note))
        for name in ["morning note", morning.id] { #expect(h.library.find(name) == .starts(morning), "\(name)") }
        for name in ["arrive-home", "Lights on", home.id] { #expect(h.library.find(name) == .starts(home), "\(name)") }
        // One that is off counts as not there.
        try h.library.setEnabled(false, id: home.id)
        #expect(h.library.find("arrive-home") == .unknown && h.library.find("Lights on") == .unknown)
    }

    @Test("of two with one name the one that may start does; a name that may not is not looked up as an id")
    func namesakes() throws {
        let h = AppHarness("namesakes")
        defer { h.cleanUp() }
        try h.library.save(WorkflowDraft(name: "Evening", steps: note))
        let scheduled = try h.library.save(WorkflowDraft(name: "Evening", trigger: everyDay, steps: note))
        #expect(h.library.find("evening") == .starts(scheduled), "the one that starts by hand hides the one that may start")
        // "Lights" keeps its id when it is renamed; the workflow that is called Lights now is meant.
        var renamed = WorkflowDraft(workflow: try h.library.save(WorkflowDraft(name: "Lights", trigger: everyDay, steps: note)))
        renamed.name = "Lights off"
        try h.library.save(renamed)
        let lights = try h.library.save(WorkflowDraft(name: "Lights", steps: note))
        #expect(h.library.find("lights") == .startsOtherwise(lights), "starts a workflow that was once called that")
    }

    @Test("the answer says how it does start; on a locked phone it says nothing of the workflow")
    func answers() throws {
        let h = AppHarness("otherwise")
        defer { h.cleanUp() }
        let lunch = try h.library.save(WorkflowDraft(name: "Order lunch", steps: note))
        let night = try h.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"), steps: note))
        let byHand = ExternalAnswer.startsOtherwise(lunch).text(phoneLocked: false)
        #expect(byHand.contains("\u{201C}Order lunch\u{201D} starts only by hand") && byHand.contains("Run now"), "\(byHand)")
        let byPhrase = ExternalAnswer.startsOtherwise(night).text(phoneLocked: false)
        #expect(byPhrase.contains("\u{201C}Night\u{201D}") && byPhrase.contains("\u{201C}goodnight\u{201D}"), "\(byPhrase)")
        // Whoever holds the locked phone does not learn that there is such a workflow.
        let locked = ExternalAnswer.unknown("Order lunch").text(phoneLocked: true)
        #expect(ExternalAnswer.startsOtherwise(lunch).text(phoneLocked: true) == locked)
        #expect(ExternalAnswer.startsOtherwise(night).text(phoneLocked: true) == locked)
    }
}

// MARK: - ENT-2

@Suite("A phrase said with the microphone on Ask (ENT-2)", .timeLimit(.minutes(1)))
@MainActor
struct SpokenPhraseTests {
    private static let approving = ScriptedOwner.Rules(approve: [.firstUse, .systemSetting], decline: [], yes: true)

    /// Says `words` with the microphone button and waits for the row with Start.
    private func say(_ words: String, _ h: VoiceHarness) async throws {
        await h.service.start()
        h.service.pushToTalk(pressed: true)
        try await eventually("the recogniser runs") { h.recognizer.running != nil && h.service.isSettled }
        h.service.pushToTalk(pressed: false)
        h.recognizer.final(words)
        try await eventually("the row waits for Start") { h.service.transcript?.needsConfirm == true && h.service.isSettled }
    }

    @MainActor
    private final class Sessions {
        var all: [TaskCenter.Session] = []
    }

    /// Every session that begins from now on.
    private func sessions(_ h: VoiceHarness) -> Sessions {
        let sessions = Sessions()
        h.app.center.observe { if case .sessionStarted(let session) = $0 { sessions.all.append(session) } }
        return sessions
    }

    /// Start on the row, as `AppModel.confirmVoiceTranscript` does it. Returns what Ask made of
    /// the words when they took its way.
    private func tapStart(_ h: VoiceHarness) throws -> AskDesk.Answer? {
        let words = try #require(h.service.transcript).text
        let desk = AskDesk(workflows: h.app.library, center: h.app.center, runner: h.app.runner)
        switch desk.route(ofConfirmed: words) {
        case .voice:
            h.service.confirmTranscript(words)
            return nil
        case .ask:
            let answer = desk.ask(words)
            if !answer.keepsWords { h.service.discardTranscript() }
            return answer
        }
    }

    @Test("a workflow's phrase starts the workflow; voice does not wait for a task and says nothing of one")
    func workflow() async throws {
        let h = VoiceHarness("said-workflow", settings: defaultVoiceSettings(), asInTheApp: true)
        defer { h.cleanUp() }
        try h.app.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"), steps: note))
        try await say("Goodnight.", h)
        #expect(try tapStart(h) == .startedWorkflow)
        try await eventually("the workflow's note") { h.app.notifier.posted.withLock { $0 } == ["x"] && h.app.center.workflow == nil }
        try await eventually("the row is gone") { h.service.transcript == nil && h.service.status.phase == .idle && h.service.isSettled }
        // Past the time that voice gives a start it asked for.
        h.pass(11_000)
        try await eventually("settled") { h.service.isSettled }
        #expect(h.specs.isEmpty, "the phrase went to the model as a task: \(h.specs.map(\.text))")
        #expect(h.synth.texts.isEmpty, "\(h.synth.texts)")
    }

    @Test("a skill's phrase runs the skill, which stays inside its apps, and voice speaks for the task")
    func skill() async throws {
        let h = VoiceHarness("said-skill", rules: Self.approving, settings: defaultVoiceSettings(), asInTheApp: true)
        defer { h.cleanUp() }
        // The demo phone's Settings is not one of its apps: under the skill nothing is touched there.
        try h.app.skills.save(SkillDraft(name: "Text Mom", triggers: ["turn off wi-fi"], instructions: "Say good night.",
                                         apps: ["com.apple.MobileSMS"], confineToApps: true))
        let started = sessions(h)
        try await say("Turn off Wi-Fi", h)
        #expect(try tapStart(h) == nil)
        try await eventually("the task started") { h.specs.count == 1 }
        #expect(started.all.first?.skill?.name == "Text Mom", "the words run without the skill")
        #expect(h.specs.first?.voice == false, "confirmed with a touch: the owner's words")
        try await eventually("the end is said") { h.app.center.session == nil && h.synth.texts.count >= 2 && h.service.isSettled }
        #expect(h.synth.texts.first == "On it.", "voice does not speak for the task: \(h.synth.texts)")
        let end = try #require(h.app.history.first)
        #expect(end.status == .blocked && end.summary.contains("works only in its own apps"), "\(end)")
    }

    @Test("a phrase that cannot start now keeps its row, and one that lacks a value asks for it")
    func refusedAndAsked() async throws {
        let h = VoiceHarness("said-refused", settings: defaultVoiceSettings(), asInTheApp: true)
        defer { h.cleanUp() }
        try h.app.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"),
                                             steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")]))
        try h.app.skills.save(SkillDraft(name: "Text someone", triggers: ["text {who} hello", "say hello"]))
        try await say("say hello", h)
        guard case .askArguments? = try tapStart(h) else {
            Issue.record("not asked for the value")
            return
        }
        try await eventually("the sheet has the words") { h.service.transcript == nil && h.service.isSettled }
        h.service.pushToTalk(pressed: true)
        try await eventually("the recogniser runs") { h.recognizer.running != nil && h.service.isSettled }
        h.recognizer.final("goodnight")
        try await eventually("the row waits for Start") { h.service.transcript?.needsConfirm == true && h.service.isSettled }
        // Something else was started meanwhile.
        guard case .success = h.app.center.start("Turn off Bluetooth") else {
            Issue.record("refused")
            return
        }
        #expect(try tapStart(h) == .refused(StandingProblem(TaskCenter.Refusal.busy)))
        try await eventually("settled") { h.service.isSettled }
        #expect(h.service.transcript?.text == "goodnight", "a refused request has to be said again")
    }

    @Test("what is heard without a touch stays plain words, whoever says them")
    func handsFree() async throws {
        let h = VoiceHarness("heard-phrase", rules: Self.approving, settings: wakeOn(), asInTheApp: true)
        defer { h.cleanUp() }
        try h.app.library.save(WorkflowDraft(name: "Night", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight"), steps: note))
        try h.app.skills.save(SkillDraft(name: "Network off", triggers: ["network off"], instructions: "Turn off Wi-Fi."))
        let started = sessions(h)
        await h.service.start()
        for (count, words) in ["goodnight", "network off"].enumerated() {
            try await eventually("the wake word is armed") { h.wake.armed != nil && h.app.center.session == nil && h.service.isSettled }
            h.pass(10_000)
            h.wake.hear("Hey Jarvis, \(words)")
            try await eventually("the task started") { h.specs.count == count + 1 }
            #expect(started.all.last?.text == words && started.all.last?.skill == nil, "\(started.all)")
            #expect(h.specs.last?.voice == true)
            h.app.center.cancelSession()
        }
        #expect(h.app.notifier.posted.withLock { $0 }.isEmpty, "a voice in the room started a workflow")
    }
}

// MARK: - ENT-7

@Suite("A workflow from a shortcut comes to the front when it needs to (ENT-7)", .timeLimit(.minutes(1)))
@MainActor
struct ExternalFrontTests {
    private func desk(_ h: AppHarness, _ scheduler: WorkflowScheduler? = nil, now: LocalTime = LocalTime(date: Date())) -> ExternalDesk {
        ExternalDesk(workflows: h.library, center: h.center, runner: h.runner, scheduler: scheduler ?? WorkflowScheduler(library: h.library),
                     now: { now })
    }

    private func save(_ h: AppHarness, _ name: String, _ trigger: TriggerDraft, task: Bool = true) throws {
        try h.library.save(WorkflowDraft(name: name, trigger: trigger, steps: task ? [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")] : note))
    }

    @Test("with a task in it and another app in front it does; a note or a question disturbs nobody")
    func needsFront() throws {
        let h = AppHarness("front")
        defer { h.cleanUp() }
        let key = TriggerDraft(kind: .external, key: "arrive-home")
        try save(h, "Lights on", key)
        try save(h, "Morning", everyDay)
        try save(h, "Hello", TriggerDraft(kind: .external, key: "hello"), task: false)
        try save(h, "Order lunch", TriggerDraft())
        let desk = desk(h)
        for name in ["arrive-home", "Lights on", "morning"] {
            #expect(desk.needsFront(name, scene: .background, phoneLocked: false), "\(name)")
            #expect(!desk.needsFront(name, scene: .front, phoneLocked: false) && !desk.needsFront(name, scene: .covered, phoneLocked: false))
            #expect(!desk.needsFront(name, scene: .background, phoneLocked: true), "nobody can be shown a locked phone's app")
        }
        for name in ["hello", "Order lunch", "nobody"] {
            #expect(!desk.needsFront(name, scene: .background, phoneLocked: false), "\(name) opens Jarvis for nothing")
        }
    }

    @Test("a start that comes to nothing does not bring Jarvis forward")
    func comesToNothing() throws {
        let h = AppHarness("front-nothing")
        defer { h.cleanUp() }
        try save(h, "Morning", everyDay)
        let scheduler = WorkflowScheduler(library: h.library)
        let time = LocalTime(weekday: .mon, minuteOfDay: 7 * 60 + 30, epochMinute: 29_000_000)
        let workflow = try #require(h.library.workflows.first)
        #expect(desk(h, scheduler, now: time).needsFront("Morning", scene: .background, phoneLocked: false))
        scheduler.markFired(ScheduledFire(workflow: workflow, scheduledMinute: time.epochMinute))
        #expect(!desk(h, scheduler, now: time).needsFront("Morning", scene: .background, phoneLocked: false),
                "its schedule has started it already")
        guard case .success = h.center.start("Turn off Bluetooth") else {
            Issue.record("refused")
            return
        }
        #expect(!desk(h).needsFront("Morning", scene: .background, phoneLocked: false), "something runs already")
    }
}

// MARK: - ENT-3

@Suite("Two workflows with one word for Shortcuts (ENT-3)", .timeLimit(.minutes(1)))
@MainActor
struct SameWordTests {
    private func external(_ name: String, _ key: String, id: String? = nil, enabled: Bool = true) -> WorkflowDraft {
        WorkflowDraft(id: id, name: name, enabled: enabled, trigger: TriggerDraft(kind: .external, key: key), steps: note)
    }

    /// The line as the page and the editor show it.
    private func shown(_ lines: [String]) -> [String] { lines.map { FormProblem.warning($0) { _ in nil } } }

    @Test("both say that only one of them starts, saved or not")
    func sameKey() throws {
        let h = AppHarness("same-key")
        defer { h.cleanUp() }
        let heating = try h.library.save(external("Heating on", "arrive-home"))
        #expect(h.library.warnings(for: heating).isEmpty)
        var lights = external("Lights on", " arrive-home ")
        #expect(shown(h.library.warnings(for: lights)) == ["“Heating on” uses the word “arrive-home” too, and only one of them starts."])
        let saved = try h.library.save(lights)
        #expect(h.library.warnings(for: saved).count == 1)
        #expect(shown(h.library.warnings(for: heating)) == ["“Lights on” uses the word “arrive-home” too, and only one of them starts."])
        // Editing one is no quarrel with itself, and one that is off takes nothing away.
        lights = WorkflowDraft(workflow: saved)
        lights.trigger.key = "leave-home"
        #expect(h.library.warnings(for: lights).isEmpty)
        try h.library.setEnabled(false, id: saved.id)
        #expect(h.library.warnings(for: heating).isEmpty)
        #expect(h.library.warnings(for: external("Off", "arrive-home", enabled: false)).isEmpty)
    }

    @Test("a workflow called Draft is told of a new one with its word, and the new one of it")
    func calledDraft() throws {
        let h = AppHarness("called-draft")
        defer { h.cleanUp() }
        let saved = try h.library.save(external("Draft", "write"))
        #expect(saved.id == "draft")
        #expect(h.library.warnings(for: external("Second", "write")).count == 1, "taken for the workflow being made")
    }

    @Test("the name of one with a schedule is its word: another with that name, or with that key, is said too")
    func sameName() throws {
        let h = AppHarness("same-name")
        defer { h.cleanUp() }
        let first = try h.library.save(WorkflowDraft(name: "Morning", trigger: everyDay, steps: note))
        #expect(h.library.warnings(for: first).isEmpty)
        let second = try h.library.save(WorkflowDraft(name: "morning", trigger: everyDay, steps: note))
        #expect(shown(h.library.warnings(for: second)) == ["Another workflow is called “morning” too. An automation with this name starts only one of them."])
        #expect(h.library.warnings(for: first).count == 1)
        try h.library.setEnabled(false, id: second.id)
        // One that starts by hand is never started by its name.
        try h.library.save(WorkflowDraft(name: "Morning", steps: note))
        #expect(h.library.warnings(for: first).isEmpty)
        try h.library.save(external("Coffee", "morning"))
        #expect(shown(h.library.warnings(for: first)) == ["“Morning” is the word of “Coffee” for Shortcuts. An automation with this name starts that one."])
        #expect(h.library.find("Morning") == .starts(try #require(h.library.workflows.first { $0.name == "Coffee" })))
    }

    @Test("two with words of their own and one name: an automation that uses the name starts only one")
    func sameNameOwnWords() throws {
        let h = AppHarness("same-name-own-words")
        defer { h.cleanUp() }
        let first = try h.library.save(external("Lights", "lights-on"))
        let second = try h.library.save(external("Lights", "lights-off"))
        #expect(h.library.find("Lights") == .starts(first))
        for workflow in [first, second] {
            #expect(shown(h.library.warnings(for: workflow)) == ["Another workflow is called “Lights” too. An automation with this name starts only one of them."])
        }
        // A word that is its own name is no quarrel with itself.
        #expect(h.library.warnings(for: try h.library.save(external("Coffee", "coffee"))).isEmpty)
    }
}

// MARK: - ENT-4, ENT-8, ENT-10

@Suite("What a shortcut gets and what Siri says (ENT-4, ENT-8, ENT-10)", .timeLimit(.minutes(1)))
@MainActor
struct ExternalReplyTests {
    private func desk(_ h: AppHarness) -> ExternalDesk {
        ExternalDesk(workflows: h.library, center: h.center, runner: h.runner, scheduler: WorkflowScheduler(library: h.library))
    }

    @Test("a task that is refused, fails or takes too long is no answer")
    func noAnswer() async throws {
        let h = AppHarness("no-answer", rules: ScriptedOwner.Rules(approve: []))
        defer { h.cleanUp() }
        // The first-use question stays open: longer than any intent may take.
        let still = await desk(h).ask("Turn off Wi-Fi", limit: .milliseconds(50))
        #expect(still == .running(workflow: nil) && still.isProblem)
        let refused = await desk(h).ask("Turn off Bluetooth", limit: .milliseconds(50))
        #expect(refused == .refused(StandingProblem(TaskCenter.Refusal.busy)) && refused.isProblem)
        #expect(h.center.session?.text == "Turn off Wi-Fi", "the task was stopped by the limit")
        let failing = AppHarness("fails", rules: ScriptedOwner.Rules(approve: [], decline: [.firstUse]))
        defer { failing.cleanUp() }
        let failed = await desk(failing).ask("Turn off Wi-Fi", limit: .seconds(60))
        #expect(failed.isProblem, "\(failed)")
    }

    @Test("a task that is done is an answer; its value goes on to the next action")
    func answer() async throws {
        let h = AppHarness("answer", rules: ScriptedOwner.Rules(approve: [.firstUse, .systemSetting]))
        defer { h.cleanUp() }
        let answer = await desk(h).ask("Turn off Wi-Fi", limit: .seconds(60))
        guard case .ended(workflow: nil, let summary, succeeded: true, _) = answer else {
            Issue.record("\(answer)")
            return
        }
        let reply = answer.reply(phoneLocked: false, mayReadAnswers: false)
        #expect(!reply.isProblem && reply.value == summary)
    }

    @Test("a workflow that takes long, stops at its own condition or goes on after a failure is no error; one that fails is")
    func workflows() async throws {
        let h = AppHarness("workflow-ends", rules: ScriptedOwner.Rules(yes: false))
        defer { h.cleanUp() }
        func save(_ name: String, _ steps: [StepDraft], _ onFailure: OnFailure = .stop) throws {
            try h.library.save(WorkflowDraft(name: name, trigger: everyDay, steps: steps, onFailure: onFailure))
        }
        let gone = StepDraft(kind: .runSkill, skillId: "gone")
        try save("Asks", [StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .stopUnless, condition: .ownerSaidYes), note[0]])
        try save("Goes on", [gone, note[0]], .continue)
        try save("Fails", [gone, note[0]])
        for (name, isProblem) in [("Asks", false), ("Goes on", false), ("Fails", true)] {
            let answer = await desk(h).runWorkflow(name, limit: .seconds(60))
            guard case .ended = answer else {
                Issue.record("\(name): \(answer)")
                continue
            }
            #expect(answer.isProblem == isProblem, "\(name): \(answer)")
        }
        let open = AppHarness("workflow-open", rules: ScriptedOwner.Rules(yes: nil))
        defer { open.cleanUp() }
        try open.library.save(WorkflowDraft(name: "Asks", trigger: everyDay, steps: [StepDraft(kind: .askOwner, text: "Go on?")]))
        let still = await desk(open).runWorkflow("Asks", limit: .milliseconds(50))
        #expect(still == .running(workflow: "Asks") && !still.isProblem, "every healthy automation would report a failure")
    }

    @Test("a workflow that does not start is an error, except when its schedule has started it")
    func notStarted() throws {
        let h = AppHarness("not-started")
        defer { h.cleanUp() }
        let lunch = try h.library.save(WorkflowDraft(name: "Order lunch", steps: note))
        for answer in [ExternalAnswer.unknown("x"), .startsOtherwise(lunch), .notReady("Not yet."), .refused(StandingProblem("Why."))] {
            #expect(answer.isProblem, "\(answer)")
            #expect(answer.reply(phoneLocked: false, mayReadAnswers: false).dialog == answer.text(phoneLocked: false))
        }
        #expect(!ExternalAnswer.startedBySchedule(workflow: "Morning").isProblem)
    }

    /// Text from the screen goes to the room only where Jarvis itself would read it aloud.
    @Test("Siri says an answer, or why something failed, only when the owner lets answers be read aloud")
    func spoken() {
        let summary = "The doctor wrote: take two a day."
        for (answer, words) in [
            (ExternalAnswer.ended(workflow: nil, summary: summary, succeeded: true), "Done. The answer is in Jarvis."),
            (.ended(workflow: "Morning", summary: summary, succeeded: true), "Done. The answer is in Jarvis."),
            (.ended(workflow: "Morning", summary: summary, succeeded: false, asSet: true), "Jarvis is done. How it went is in Jarvis."),
            (.ended(workflow: nil, summary: summary, succeeded: false), "Jarvis could not finish it. The reason is in Jarvis."),
        ] {
            let quiet = answer.reply(phoneLocked: false, mayReadAnswers: false)
            #expect(quiet.dialog == words)
            #expect(quiet.value.contains(summary), "the shortcut's next action gets the answer itself")
            #expect(answer.reply(phoneLocked: false, mayReadAnswers: true).dialog.contains(summary))
            // On a locked phone neither holds a word of it, whatever the setting says.
            for may in [true, false] {
                let locked = answer.reply(phoneLocked: true, mayReadAnswers: may)
                #expect(!locked.dialog.contains(summary) && !locked.value.contains(summary))
            }
        }
    }

    @Test("a blank text is nothing to do, not a task that runs")
    func blank() async {
        let h = AppHarness("blank")
        defer { h.cleanUp() }
        #expect(await desk(h).ask(" \n ", limit: .seconds(1)).text(phoneLocked: false) == "There is nothing to do.")
    }
}

// MARK: - ENT-9

@Suite("The red line goes with its reason (ENT-9)", .timeLimit(.minutes(1)))
@MainActor
struct StandingProblemTests {
    private func isOver(_ problem: StandingProblem, busy: Bool = false, model: String? = nil, rules: String? = nil, unsaved: String? = nil) -> Bool {
        problem.isOver(isBusy: busy, model: model, rules: rules, unsaved: unsaved)
    }

    @Test("each refusal stands exactly as long as what it names")
    func causes() {
        for busy in [StandingProblem(TaskCenter.Refusal.busy), StandingProblem(TaskCenter.Refusal.workflowRunning("Morning")),
                     StandingProblem(WorkflowRunner.StartRefusal.alreadyRunning("Morning")),
                     StandingProblem(WorkflowRunner.StartRefusal.busy(TaskCenter.Refusal.busy.description))] {
            #expect(!isOver(busy, busy: true) && isOver(busy), "\(busy)")
        }
        for model in [StandingProblem(TaskCenter.Refusal.modelUnavailable("No model.")),
                      StandingProblem(WorkflowRunner.StartRefusal.modelUnavailable("No model."))] {
            #expect(!isOver(model, model: "No model.") && isOver(model), "\(model)")
        }
        for rules in [StandingProblem(TaskCenter.Refusal.settingsUnavailable("Locked.")),
                      StandingProblem(WorkflowRunner.StartRefusal.settingsUnavailable("Locked."))] {
            #expect(!isOver(rules, rules: "Locked.") && isOver(rules), "\(rules)")
        }
        let unsaved = StandingProblem("Your change could not be saved.", .unsaved)
        #expect(!isOver(unsaved, unsaved: "full") && isOver(unsaved))
        // About the words themselves: true until other words are sent.
        for request in [StandingProblem(TaskCenter.Refusal.taskTooLong(9_000, limit: 4_000)), StandingProblem("Why."),
                        StandingProblem(WorkflowRunner.StartRefusal.notFound("x")), StandingProblem(WorkflowRunner.StartRefusal.core("x"))] {
            #expect(!isOver(request), "\(request)")
        }
    }

    @Test("a second request while a task runs: the refusal is over when the task is")
    func overWithTheTask() async throws {
        let h = AppHarness("problem-over")
        defer { h.cleanUp() }
        let desk = AskDesk(workflows: h.library, center: h.center, runner: h.runner)
        #expect(desk.ask("Turn off Wi-Fi") == .startedTask(note: nil))
        guard case .refused(let problem?) = desk.ask("Turn off Bluetooth") else {
            Issue.record("not refused")
            return
        }
        #expect(!isOver(problem, busy: h.center.isBusy))
        try await eventually("the task to end") { !h.center.isBusy }
        #expect(isOver(problem, busy: h.center.isBusy))
    }
}

// MARK: - ENT-12

@Suite("Started behind another app, voice knows it (ENT-12)", .timeLimit(.minutes(1)))
@MainActor
struct VoiceLaunchTests {
    @Test("the microphone is left alone until Jarvis comes to the front")
    func behind() async throws {
        let h = VoiceHarness("voice-behind", settings: wakeOn())
        defer { h.cleanUp() }
        // As `startBackground` does it, before `start()`.
        h.service.setScene(.background)
        await h.service.start()
        try await eventually("settled") { h.service.isSettled }
        #expect(h.wake.arms.withLock { $0 }.isEmpty && h.audio.activations.withLock { $0 } == 0)
        h.service.setScene(.active)
        try await eventually("the wake word is armed") { h.wake.armed != nil }
    }

    /// The app's side of it compiles on a Mac only.
    @Test("at launch the app tells voice the same as everything else")
    func told() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis/AppModel+Background.swift")
        let source = try String(contentsOf: app, encoding: .utf8)
        let start = try #require(source.range(of: "func startBackground() {"))
        let end = try #require(source[start.upperBound...].range(of: "\n    }\n"))
        let body = source[start.upperBound..<end.lowerBound]
        #expect(body.contains("backgroundSceneChanged(phase)") && body.contains("voiceSceneChanged(phase)"))
    }
}
