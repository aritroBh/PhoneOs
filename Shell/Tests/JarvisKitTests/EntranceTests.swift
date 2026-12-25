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
        #expect(try tapStart(h) == .refused(TaskCenter.Refusal.busy.description))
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
