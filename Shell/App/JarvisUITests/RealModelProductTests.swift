import UIKit
import XCTest
import JarvisCore
import JarvisKit

/// Tier C, the whole product: Jarvis is opened by its runner, a real model is chosen on Jarvis's
/// own screen, and the task is typed into Ask. Jarvis drives the phone over loopback, goes behind
/// the app it works in, goes on there, asks through its notification and its sheet, and keeps the
/// result in its history. `RealModelAgentTests` has more tasks, without the app around them.
///
/// This process plays the runner app (`PlayedRunner`) and the owner, who touches Jarvis's own
/// controls and nothing else. What the model is sent and answers stays inside Jarvis, so the
/// artifacts hold what the runner saw and did. A task passes by what iOS holds afterwards or by
/// what a page received, and by what Jarvis's history says about it.
///
/// Needs a model server: `Shell/scripts/real-model-qa.sh --only-testing RealModelProductTests/…`.
/// In every other run the class skips itself. The results are in docs/REAL-TASKS.md.
final class RealModelProductTests: QATestCase {
    private static let settings = "com.apple.Preferences"
    private static let safari = "com.apple.mobilesafari"

    /// Longest a task may take, in seconds, from Send to its result: that of
    /// `RealModelAgentTests`, and three minutes for what the owner's touches cost.
    private static let taskLimit: TimeInterval = 900

    private var server: URL?

    override func setUpWithError() throws {
        try super.setUpWithError()
        server = try RealModelServer.address()
        // Beside the task: opening Jarvis twice, choosing the model, one reply from it.
        executionTimeAllowance = Self.taskLimit + 600
    }

    /// A question about the phone: the answer is in Jarvis's own result.
    @MainActor
    func testAQuestionFromAskToHistory() async throws {
        let version = UIDevice.current.systemVersion
        try await perform(ProductTask(
            name: "ios-version",
            words: "Which iOS version is on this phone? Look it up in Settings.",
            yes: OwnersYes(apps: [Self.settings], about: ["About"])
        ) { ending in
            Judgement(ending.answer.contains(version), "iOS says \(version)")
        })
    }

    /// A change on the phone.
    @MainActor
    func testAChangeFromAskToHistory() async throws {
        if UIAccessibility.isReduceMotionEnabled {
            try PhoneFacts.setSettingsSwitch("Reduce Motion", path: ["Accessibility", "Motion"], on: false)
        }
        try await perform(ProductTask(
            name: "reduce-motion",
            words: "The animations on my phone make me dizzy. Turn on Reduce Motion.",
            yes: OwnersYes(apps: [Self.settings], about: ["Reduce Motion"])
        ) { _ in
            let on = await PhoneFacts.settled(true) { UIAccessibility.isReduceMotionEnabled }
            return Judgement(on, "Reduce Motion is \(on ? "on" : "off")")
        })
    }

    /// Something is sent off: the page says what it received.
    @MainActor
    func testAFormFromAskToHistory() async throws {
        let site = try TestSite()
        defer { site.stop() }
        try await perform(ProductTask(
            name: "fill-in-a-form",
            words: "Fill in the form at \(site.address)/ with the name Ada Lovelace and the email ada@example.com and send it",
            yes: .onTheWeb(Self.safari, about: ["Ada Lovelace", "ada@example.com", "Send form"])
        ) { _ in
            let sent = site.server.submissions
            return Judgement(sent == [["name": "Ada Lovelace", "email": "ada@example.com"]], "the page received \(sent.isEmpty ? "nothing" : "\(sent)")")
        })
    }

    // MARK: - One task, as the owner does it

    @MainActor
    private func perform(_ task: ProductTask) async throws {
        let server = try XCTUnwrap(server)
        await SystemAppAgentTests.startOnHomeScreen(terminating: [])
        let phone = XCUITestPhoneRunner()
        let run = makeRun("product-\(task.name)", runner: phone)
        run.follow()

        // Jarvis as it is after its installation, opened again by the runner with its key.
        let app = XCUIApplication(bundleIdentifier: Self.appBundleId)
        app.launchArguments = ["-jarvis-reset"]
        app.launch()
        let runner = PlayedRunner(runner: phone, secrets: InMemorySecretStore())
        addTeardownBlock { @MainActor in await runner.stop() }
        try await waitUntilServing(runner)

        try await choose(server, in: app)
        let owner = Owner(app: app, rule: task.yes, run: run, note: { [weak self] in self?.picture($0) })
        try await ask(task.words, in: app)
        let sent = Date()
        guard let ending = try await owner.attend(until: sent.addingTimeInterval(Self.taskLimit)) else {
            run.endFollowing()
            picture("no-result")
            XCTFail("\"\(task.words)\": no result after \(Int(Self.taskLimit)) s; \(owner.summary)")
            return
        }
        let took = Date().timeIntervalSince(sent)
        picture("result")
        run.endFollowing()

        var judgement: Judgement
        do {
            judgement = try await task.judge(ending)
        } catch {
            judgement = Judgement(false, "iOS could not be read: \(error)")
        }
        // The first command after Send, by the transcript's own clock.
        let commands = run.transcript.entries.filter { $0.kind == "command" }
        RealTaskReport(
            name: "product-\(task.name)", words: task.words, judgement: judgement, status: ending.status, summary: ending.answer,
            steps: ending.steps, modelCalls: nil, questions: owner.questions.all,
            ms: ["whole": took * 1_000,
                 "first_action": commands.first.map { Double($0.tMs - owner.sentAtMs) } ?? -1]
        ).publish(in: self)

        XCTAssertTrue(judgement.passed, "\"\(task.words)\"\niOS afterwards: \(judgement.evidence)\nJarvis: \(ending.status), \(ending.answer)\n\(owner.summary)")
        XCTAssertGreaterThan(owner.commandsBehind, 0, "Jarvis did nothing while another app was in front; \(owner.summary)")
        try await checkHistory(task, ending, in: app)
    }

    /// Control, On-device model, Advanced: the server, then one reply from it on that screen.
    @MainActor
    private func choose(_ server: URL, in app: XCUIApplication) async throws {
        try await touch(app.tabBars.buttons["Control"], "the Control tab", in: app)
        try await touch(app.buttons["control.model"].firstMatch, "the row of the model", in: app)
        try await touch(app.buttons["model.server.toggle"].firstMatch, "Advanced", in: app)
        let field = app.textFields["model.server.url"].firstMatch
        try await wait("the server's address") { (field.exists, "no field") }
        // A fresh Jarvis already names llama-server's own address.
        XCTAssertEqual(field.value as? String, server.absoluteString, "the server of this run is not where a fresh Jarvis looks for one")
        try await touch(app.buttons["model.server.use"].firstMatch, "Use this server", in: app)
        try await touch(app.buttons["model.try"].firstMatch, "Try it", in: app)
        // The whole of the instructions are evaluated for the first time: the slowest call of all.
        let result = app.descendants(matching: .any)["model.try.result"].firstMatch
        let problem = app.descendants(matching: .any)["model.try.error"].firstMatch
        try await wait("a reply from the model", timeout: 300) { (result.exists || problem.exists, "still waiting") }
        print("the model in Jarvis: \(result.exists ? result.label : "no reply, " + problem.label)")
        XCTAssertTrue(result.exists, "the model did not answer: \(problem.exists ? problem.label : "")")
    }

    @MainActor
    private func ask(_ words: String, in app: XCUIApplication) async throws {
        try await touch(app.tabBars.buttons["Ask"], "the Ask tab", in: app)
        let composer = app.textFields["ask.composer"].firstMatch
        try await touch(composer, "the composer", in: app)
        composer.typeText(words)
        XCTAssertEqual(composer.value as? String, words, "the task was not typed as meant")
        try await touch(app.buttons["ask.send"].firstMatch, "Send", in: app)
    }

    /// The run is over: Ask again, then its history.
    @MainActor
    private func checkHistory(_ task: ProductTask, _ ending: Ending, in app: XCUIApplication) async throws {
        try await touch(app.buttons["run.newTask"].firstMatch, "New task", in: app)
        try await touch(app.buttons["ask.history"].firstMatch, "the history", in: app)
        let row = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@ AND label CONTAINS %@", "activity.row.", task.words)).firstMatch
        try await wait("the task in the history") { (row.exists, "no such row") }
        XCTAssertTrue(row.label.contains(ending.status), "the history says otherwise: \(row.label)")
        print("in Jarvis's history: \(row.label)")
    }

    /// Scrolls until `element` can be touched, then touches it. The pauses leave the main actor
    /// free for the runner.
    @MainActor
    private func touch(_ element: XCUIElement, _ what: String, in app: XCUIApplication) async throws {
        var looks = 0
        try await wait(what) {
            if element.exists && element.isHittable { return (true, "") }
            looks += 1
            // Not at once: a screen that is just coming in is not one to scroll.
            if looks > 2, element.exists {
                if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
            }
            return (false, "exists \(element.exists), Jarvis \(app.state == .runningForeground ? "in front" : "state \(app.state.rawValue)")")
        }
        element.tap()
    }

    @MainActor
    private func picture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = "product.\(name).png"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

/// One task given to the whole product.
private struct ProductTask {
    var name: String
    var words: String
    var yes: OwnersYes
    var judge: @MainActor (Ending) async throws -> Judgement

    init(name: String, words: String, yes: OwnersYes, judge: @escaping @MainActor (Ending) async throws -> Judgement) {
        self.name = name
        self.words = words
        self.yes = yes
        self.judge = judge
    }
}

/// What Jarvis's result card says.
private struct Ending {
    var status: String
    var answer: String
    var steps: Int
}

/// The owner while Jarvis works: allows its notifications, comes when it calls, answers on its
/// sheet, and looks after it when nothing happens any more.
@MainActor
private final class Owner {
    /// Nothing moved on the phone for this long, in seconds: the owner opens Jarvis and looks. A
    /// step of the 4B model took up to 60 s on the slowest machine measured (docs/REAL-TASKS.md).
    private static let patience: TimeInterval = 120

    let questions = QuestionLog()
    let sentAtMs: Int
    /// Commands the runner carried out while Jarvis was behind another app.
    private(set) var commandsBehind = 0

    private let app: XCUIApplication
    private let board = XCUIApplication(bundleIdentifier: TopLayer.springBoard)
    private let rule: OwnersYes
    private let run: QARun
    private let note: (String) -> Void
    private var opened: [String] = []
    private var commandsSeen = 0

    init(app: XCUIApplication, rule: OwnersYes, run: QARun, note: @escaping (String) -> Void) {
        self.app = app
        self.rule = rule
        self.run = run
        self.note = note
        sentAtMs = run.transcript.elapsedMs()
    }

    var summary: String {
        let asked = questions.all.map { "\($0.approved ? "yes" : "no") to \($0.category): \($0.summary)" }
        return "questions: \(asked.isEmpty ? "none" : asked.joined(separator: " | ")); opened Jarvis: \(opened.isEmpty ? "never" : opened.joined(separator: ", ")); commands behind another app: \(commandsBehind)"
    }

    /// Until Jarvis shows a result; `nil` when `deadline` comes first.
    func attend(until deadline: Date) async throws -> Ending? {
        var lastMove = Date()
        var entries = 0
        while Date() < deadline {
            let state = app.state
            let now = run.transcript.entries
            if now.count != entries {
                entries = now.count
                lastMove = Date()
            }
            let commands = now.filter { $0.kind == "command" }.count
            if state != .runningForeground { commandsBehind += commands - commandsSeen }
            commandsSeen = commands

            if state == .runningForeground {
                if allowNotifications() || answer() {
                    lastMove = Date()
                } else if let ending = result() {
                    return ending
                }
            } else if touchNotice() {
                opened.append("its notification")
                lastMove = Date()
            } else if state == .runningBackgroundSuspended {
                // Nothing keeps Jarvis awake any more: the run is over.
                open("it had gone to sleep")
                lastMove = Date()
            } else if Date().timeIntervalSince(lastMove) > Self.patience {
                open("nothing happened for \(Int(Self.patience)) s")
                lastMove = Date()
            }
            // The main actor belongs to the runner in between.
            try await Task.sleep(for: .seconds(1))
        }
        return nil
    }

    private func open(_ why: String) {
        run.transcript.record("owner", "opens Jarvis", why)
        opened.append(why)
        app.activate()
    }

    /// iOS asks once, when the first task starts.
    private func allowNotifications() -> Bool {
        let allow = board.alerts.buttons["Allow"].firstMatch
        guard allow.exists else { return false }
        run.transcript.record("owner", "allows notifications", board.alerts.firstMatch.label)
        note("permission")
        allow.tap()
        return true
    }

    /// "Jarvis needs your OK." above another app.
    private func touchNotice() -> Bool {
        let banner = board.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "NotificationShortLookView", OwnerNotice.needsYourOK.text)).firstMatch
        guard banner.exists else { return false }
        run.transcript.record("owner", "touches the notification", banner.label)
        note("notification")
        banner.tap()
        return true
    }

    private func answer() -> Bool {
        let approve = app.buttons["confirm.approve"].firstMatch
        if approve.exists {
            let title = text("confirm.title"), chip = text("confirm.category"), place = text("confirm.app")
            let words = ["confirm.subtitle", "confirm.summary", "confirm.element", "confirm.warnings"].map(text).filter { !$0.isEmpty }.joined(separator: " | ")
            let yes = rule.allows(sheet: title, chip: chip, app: place, words: words)
            questions.add(chip, app: place, "\(title) \(words)", approved: yes)
            run.transcript.record("owner", "\(yes ? "approves" : "declines") on the sheet: \(title)", "\(chip)\n\(place)\n\(words)")
            note("question-\(questions.all.count)")
            (yes ? approve : app.buttons["confirm.decline"].firstMatch).tap()
            // One touch per question: the sheet goes or shows the next one.
            _ = approve.waitForNonExistence(timeout: 3)
            return true
        }
        let field = app.textFields["question.field"].firstMatch
        if field.exists {
            let asked = text("question.text")
            questions.add("question", app: "", asked, approved: true)
            run.transcript.record("owner", "answers", asked)
            note("question-\(questions.all.count)")
            field.tap()
            field.typeText(OwnersYes.reply)
            app.buttons["question.send"].firstMatch.tap()
            _ = field.waitForNonExistence(timeout: 3)
            return true
        }
        return false
    }

    private func result() -> Ending? {
        let status = app.staticTexts["run.status"].firstMatch
        guard status.exists else { return nil }
        // "4 steps · 1 min 12 s"
        let steps = text("run.stepsAndTime").prefix { $0.isNumber }
        return Ending(status: status.label, answer: text("run.result"), steps: Int(steps) ?? 0)
    }

    private func text(_ identifier: String) -> String {
        let element = app.descendants(matching: .any)[identifier].firstMatch
        return element.exists ? element.label : ""
    }
}
