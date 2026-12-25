import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The demo phone, which the owner can lock, and on which they can open another app. Notes what
/// was tapped while that other app was in front.
private final class BorrowedPhone: PhoneRunner {
    private struct State {
        var locked = false
        var elsewhere = false
        var tapsElsewhere = 0
    }

    private let demo = DemoPhone()
    private let state = Mutex(State())

    var tapsElsewhere: Int { state.withLock { $0.tapsElsewhere } }
    var isDeleted: Bool { demo.page == .deleted }
    func setLocked(_ locked: Bool) { state.withLock { $0.locked = locked } }
    func openAnotherApp(_ open: Bool) { state.withLock { $0.elsewhere = open } }

    func lockState() async throws -> DeviceLockState { state.withLock { $0.locked } ? .locked : .unlocked }
    func frontBundleId() async throws -> String? { state.withLock { $0.elsewhere } ? PhoneWithApps.bank.id : DemoPhone.bundleId }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let now = state.withLock { $0 }
        let whole = Rect(x: 0, y: 0, width: DemoPhone.screenSize.width, height: DemoPhone.screenSize.height)
        if now.locked {
            return RunnerObservation(root: DemoPhone.node(.application, "SpringBoard", whole), appBundleId: "com.apple.springboard",
                                     screenSize: DemoPhone.screenSize, deviceLocked: true, lockState: .locked)
        }
        guard now.elsewhere else { return try await demo.snapshot(includeScreenshot: includeScreenshot) }
        // A button of the same name at the same place, in the other app.
        let page = DemoPhone.node(.application, PhoneWithApps.bank.name, whole, [DemoPhone.node(.button, "Delete account", DemoPhone.deleteButton)])
        return RunnerObservation(root: page, appBundleId: PhoneWithApps.bank.id, appName: PhoneWithApps.bank.name,
                                 screenSize: DemoPhone.screenSize, lockState: .unlocked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        let now = state.withLock { s in
            if s.elsewhere, !s.locked, case .tap = command { s.tapsElsewhere += 1 }
            return s
        }
        if now.locked { return .deviceLocked() }
        return now.elsewhere ? RunnerResult(ok: true, error: nil) : try await demo.perform(command)
    }
}

/// GAP-18: the owner swipes Jarvis's question down to look something up first. With the real task
/// center, broker, workflow runner and core; `question` is what the app's screens go by.
@Suite("A question put aside", .timeLimit(.minutes(1)))
@MainActor
struct AsideQuestionTests {
    enum Kind: String, CaseIterable, Sendable { case approval, words, yesNo }

    private static let limits = DriverConfiguration(unlockPollInterval: .milliseconds(5), lockWatchInterval: .milliseconds(5))
    private static let nobodyAnswers = ScriptedOwner.Rules(approve: [], decline: [], yes: nil)

    /// Starts what asks a question of this kind, and waits for the question.
    private func ask(_ kind: Kind, _ h: AppHarness, _ question: inout OpenQuestion) async throws -> HumanPrompt {
        switch kind {
        case .approval: _ = try h.center.start("Turn off Wi-Fi").get()
        case .words: _ = try h.center.start("Ask me which network to turn off").get()
        case .yesNo:
            let workflow = try h.library.save(WorkflowDraft(name: "Evening", steps: [StepDraft(kind: .askOwner, text: "Go on?")]))
            _ = try h.runner.start(id: workflow.id).get()
        }
        return try await next(h, &question, after: nil)
    }

    /// The next question, as the screens hear of it.
    private func next(_ h: AppHarness, _ question: inout OpenQuestion, after last: HumanPrompt?) async throws -> HumanPrompt {
        try await eventually("the question") { h.owner.broker.pending.map { $0.id != last?.id } ?? false }
        question.follow(h.owner.broker.pending)
        return try #require(question.prompt)
    }

    private func answer(_ prompt: HumanPrompt, _ h: AppHarness) {
        switch prompt {
        case .confirm(let id, _): h.owner.broker.approve(id)
        case .question(let id, _): h.owner.broker.reply(id, "The guest network")
        case .yesNo(let id, _): h.owner.broker.answerYesNo(id, yes: true)
        }
    }

    @Test("its sheet goes and nothing else happens: the same question waits, the task goes on with the answer", arguments: Kind.allCases)
    func nothingIsAnswered(kind: Kind) async throws {
        let h = AppHarness("aside-\(kind.rawValue)", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        var prompt = try await ask(kind, h, &question)
        #expect(question.onSheet == prompt && !question.isAside)

        question.putAside(prompt.id)
        #expect(question.isAside && question.onSheet == nil && question.prompt == prompt)
        // Many turns of the driver's lock watch later it is still the same one: the one wait for
        // the owner goes on, with the time it had left.
        for _ in 0..<50 { await Task.yield() }
        question.follow(h.owner.broker.pending)
        #expect(question.isAside && h.owner.broker.pending == prompt)
        #expect(h.center.isBusy, "putting the question aside ended the run")

        question.bringBack()
        #expect(question.onSheet == prompt && !question.isAside)
        while h.center.isBusy {
            answer(prompt, h)
            try await eventually("what comes next") { !h.center.isBusy || h.owner.broker.pending.map { $0.id != prompt.id } ?? false }
            question.follow(h.owner.broker.pending)
            guard let following = question.prompt else { break }
            #expect(question.onSheet == following, "the next question is not shown")
            prompt = following
        }
        #expect(question == OpenQuestion(), "something of the question is left")
        #expect(h.history.first?.status == .success)
    }

    @Test("only No declines, only Stop ends the task; after both nothing is left on the screens", arguments: [true, false])
    func noAndStop(stops: Bool) async throws {
        let h = AppHarness("aside-end", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        let prompt = try await ask(.approval, h, &question)
        question.putAside(prompt.id)
        if stops { h.center.cancelSession() } else { h.owner.broker.decline(prompt.id) }
        try await eventually("the end") { !h.center.isBusy }
        question.follow(h.owner.broker.pending)
        #expect(question == OpenQuestion())
        let end = try #require(h.history.first)
        #expect(end.status == (stops ? .cancelled : .failed) && (stops || end.summary == "the owner declined"), "\(end)")
    }

    @Test("the time to answer goes on: when it is up the task ends and the row is gone")
    func timeIsUp() async throws {
        var limits = Self.limits
        limits.humanTimeout = .milliseconds(200)
        let h = AppHarness("aside-time", rules: Self.nobodyAnswers, configuration: limits)
        defer { h.cleanUp() }
        _ = try h.center.start("Turn off Wi-Fi").get()
        // On a busy machine the time can be up before this test looks: what was asked is on record.
        try await eventually("the question") { h.owner.seen.withLock { !$0.isEmpty } }
        let prompt = try #require(h.owner.seen.withLock { $0.first })
        var question = OpenQuestion()
        question.follow(prompt)
        question.putAside(prompt.id)
        #expect(question.isAside)
        try await eventually("the end") { !h.center.isBusy }
        question.follow(h.owner.broker.pending)
        #expect(question == OpenQuestion())
        #expect(h.history.first?.summary.contains("got no answer") == true, "\(h.history)")
    }

    @Test("the phone locks meanwhile: the question goes, and after the unlock it is asked anew, with its sheet")
    func lock() async throws {
        let phone = BorrowedPhone()
        let h = AppHarness("aside-lock", rules: Self.nobodyAnswers, demoRunner: { _, _ in phone }, configuration: Self.limits)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        let before = try await ask(.approval, h, &question)
        question.putAside(before.id)
        phone.setLocked(true)
        try await eventually("the question to go") { h.owner.broker.pending == nil }
        question.follow(h.owner.broker.pending)
        #expect(question == OpenQuestion(), "a row for a question that nobody waits for")

        phone.setLocked(false)
        let after = try await next(h, &question, after: before)
        #expect(question.onSheet == after && !question.isAside)
        // The old sheet can report late that it has gone, and an old answer counts for nothing.
        question.putAside(before.id)
        #expect(question.onSheet == after)
        #expect(!h.owner.broker.approve(before.id))
        #expect(h.owner.broker.pending == after)
    }

    @Test("a second question comes up with its own sheet, whoever answered the one put aside", arguments: [true, false])
    func secondQuestion(byDevice: Bool) async throws {
        let h = AppHarness("aside-second", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        _ = try h.center.start("Delete my account").get()
        let first = try await next(h, &question, after: nil)
        question.putAside(first.id)
        // A paired device sees no difference between a question put aside and one on its sheet.
        #expect(h.owner.broker.pendingConfirmation?.id == first.id)
        #expect(byDevice ? h.owner.broker.resolveConfirmation(first.id, approved: true) : h.owner.broker.approve(first.id))
        let second = try await next(h, &question, after: first)
        #expect(question.onSheet == second && !question.isAside)
        question.putAside(first.id)
        #expect(question.onSheet == second, "the end of the first sheet put the second question aside")
    }

    @Test("a restart: nothing is asked and no row is there; the history says that the task was interrupted")
    func restart() async throws {
        let h = AppHarness("aside-restart", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        question.putAside(try await ask(.approval, h, &question).id)
        h.kill()
        let again = AppHarness("aside-restart", rules: Self.nobodyAnswers, relaunchOf: h)
        question = OpenQuestion()
        question.follow(again.owner.broker.pending)
        #expect(question == OpenQuestion() && !again.center.isBusy)
        #expect(again.history.map(\.status) == [.interrupted])
    }

    /// The owner looked something up in another app and answers from there: the core looks again
    /// before it acts, as after any answer.
    @Test("a yes given later is held against the screen as it is then: nothing is touched in the app that is open now")
    func anotherAppMeanwhile() async throws {
        let phone = BorrowedPhone()
        let h = AppHarness("aside-elsewhere", rules: Self.nobodyAnswers, demoRunner: { _, _ in phone }, configuration: Self.limits)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        _ = try h.center.start("Delete my account").get()
        let firstUse = try await next(h, &question, after: nil)
        h.owner.broker.approve(firstUse.id)
        let delete = try await next(h, &question, after: firstUse)
        guard case .confirm(_, let request) = delete else { Issue.record("not an approval: \(delete)"); return }
        #expect(request.category == .delete)
        question.putAside(delete.id)
        phone.openAnotherApp(true)
        question.bringBack()
        #expect(h.owner.broker.approve(delete.id))
        // Whatever the core makes of it (it asks again, or gives up), it ends or asks.
        try await eventually("what the core does then") { !h.center.isBusy || h.owner.broker.pending != nil }
        #expect(phone.tapsElsewhere == 0, "the yes for one app was used in another")
        #expect(!phone.isDeleted)
    }

    @Test("behind another app the owner is told as before: one notification, gone with the answer; opening Jarvis answers nothing")
    func theOwnerIsTold() async throws {
        let h = BackgroundHarness("aside-told", rules: Self.nobodyAnswers)
        defer { h.cleanUp() }
        var question = OpenQuestion()
        _ = try h.app.center.start("Turn off Wi-Fi").get()
        let prompt = try await next(h.app, &question, after: nil)
        h.pumpQuestions()
        question.putAside(prompt.id)
        try await h.beat(3)
        #expect(h.screen.now.up?.state.phase == .needsOK, "the Live Activity says something else")
        #expect(h.notices.now.shown.isEmpty)
        h.leave()
        try await eventually("the notification") { h.notices.now.shown == [.needsYourOK] }
        h.open()
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        question.follow(h.app.owner.broker.pending)
        #expect(question.isAside && h.app.owner.broker.pending == prompt)
    }

    /// The sheets compile on a Mac only, so what they do is read from their source: a No, a Yes and
    /// an end of the question come from the buttons, each at one place, and none from a sheet that
    /// goes away.
    @Test("a sheet that goes away answers nothing, and wherever a question can come up the row can too")
    func sheetsAnswerOnlyByTheirButtons() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis")
        let names = try #require(FileManager.default.enumerator(atPath: app.path)).compactMap { $0 as? String }.filter { $0.hasSuffix(".swift") }
        let files = try names.map { (name: $0, text: try String(contentsOf: app.appendingPathComponent($0), encoding: .utf8)) }
        #expect(files.count > 30, "the app's sources were not found under \(app.path)")
        func places(_ call: String) -> [String] {
            files.flatMap { file in Array(repeating: file.name, count: file.text.components(separatedBy: call).count - 1) }
        }
        #expect(places("broker.decline(") == ["AppModel.swift"])
        // A yes goes through the owner's check where they want one.
        #expect(places("broker.approve(").isEmpty && places("checkedYes.approve(") == ["AppModel.swift"])
        #expect(places("broker.answerYesNo(") == ["AppModel.swift"])
        #expect(places("broker.withdraw(").isEmpty && places("broker.cancelAll(").isEmpty)
        #expect(places("model.decline(") == ["Views/OwnerSheets.swift"] && places("model.approve(") == ["Views/OwnerSheets.swift"])
        let asking = Set(places(".ownerPrompts(active:"))
        #expect(asking.count > 3)
        for file in files where asking.contains(file.name) {
            #expect(file.text.contains(".questionWaits()") || file.text.contains("QuestionWaitsRow()"), "\(file.name) shows a question and no row for it")
        }
    }

    @Test("half an answer stays with its question, and only with it")
    func draft() {
        var draft = AnswerDraft()
        draft.keep("The guest", for: 3)
        #expect(draft.words(for: 3) == "The guest")
        #expect(draft.words(for: 4).isEmpty, "what was typed for one question stands under another")
        draft.keep("", for: 4)
        #expect(draft.words(for: 3).isEmpty)
    }
}
