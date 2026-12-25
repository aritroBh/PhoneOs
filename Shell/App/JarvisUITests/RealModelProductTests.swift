import UIKit
import XCTest
import JarvisCore
import JarvisKit

/// Tier C, the whole product: Jarvis is opened by its runner, a real model is chosen on Jarvis's
/// own screens, and the task is given in Jarvis. Jarvis drives the phone over loopback, goes
/// behind the app it works in, goes on there, asks through its notification and its sheet, and
/// keeps the result in its history. `RealModelAgentTests` has more tasks, without the app around
/// them.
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

    /// Longest a task may take, in seconds, from its start to its result: that of
    /// `RealModelAgentTests`, and three minutes for what the owner's touches cost.
    private var taskLimit: TimeInterval = 900
    /// Longest the download of a model may take, in seconds: 2.7 GB at 3 MB/s.
    private static let downloadLimit: TimeInterval = 900

    private var server: URL?

    override func setUpWithError() throws {
        try super.setUpWithError()
        server = try RealModelServer.address()
        // Beside the task: opening Jarvis twice, choosing the model, one reply from it.
        executionTimeAllowance = taskLimit + 600
    }

    // MARK: - The tests

    /// From "just installed" to the first task that worked: Jarvis's own four pages, the model on
    /// a server connected on the third, the task started on the fourth.
    @MainActor
    func testFromJustInstalledToTheFirstTaskThatWorked() async throws {
        let server = try XCTUnwrap(server)
        try await performFirstRun("first-run", model: .connectedAnswers) { [self] app in
            try await use(server, in: app)
        }
    }

    /// The same with nothing outside the phone: Jarvis downloads the first model it offers
    /// (2.7 GB from huggingface.co, checked by Jarvis) and runs it itself. Needs a Jarvis built
    /// with the engine (`JARVIS_LLM=1` for bootstrap.sh). Behind another app the engine works half
    /// of the time at most, as on a phone, so the task may take longer.
    @MainActor
    func testFromJustInstalledWithTheModelInsideJarvis() async throws {
        let model = LocalModelCatalog.standard[0]
        taskLimit = 2_400
        executionTimeAllowance = taskLimit + 600 + Self.downloadLimit
        try await performFirstRun("first-run-own-model", model: .ready) { [self] app in
            try await touch("model.download.\(model.id)", in: app)
            let state = app.staticTexts["model.state.\(model.id)"].firstMatch
            var said = ""
            try await wait("\(model.name) to be installed", timeout: Self.downloadLimit) {
                let now = state.exists ? state.label : "(no state)"
                if now != said { print("the model: \(now)") }
                said = now
                return (now == "Installed", now)
            }
        }
    }

    /// A change on the phone, given in Ask. Before it the model answers Jarvis's own "Try it".
    @MainActor
    func testAChangeFromAskToHistory() async throws {
        if UIAccessibility.isReduceMotionEnabled {
            try PhoneFacts.setSettingsSwitch("Reduce Motion", path: ["Accessibility", "Motion"], on: false)
        }
        try await performFromAsk(ProductTask(
            name: "reduce-motion", words: "The animations on my phone make me dizzy. Turn on Reduce Motion.",
            yes: OwnersYes(apps: [Self.settings], about: ["Reduce Motion"])
        ) { _ in
            let on = await PhoneFacts.settled(true) { UIAccessibility.isReduceMotionEnabled }
            return Judgement(on, "Reduce Motion is \(on ? "on" : "off")")
        }, tryingTheModel: true)
    }

    /// Something is sent off: the page says what it received.
    @MainActor
    func testAFormFromAskToHistory() async throws {
        let site = try TestSite()
        defer { site.stop() }
        try await performFromAsk(ProductTask(
            name: "fill-in-a-form",
            words: "Fill in the form at \(site.address)/ with the name Ada Lovelace and the email ada@example.com and send it",
            yes: OwnersYes(apps: [Self.safari], about: ["Ada Lovelace", "ada@example.com", "Send form"])
        ) { _ in
            let sent = site.server.submissions
            return Judgement(sent == [["name": "Ada Lovelace", "email": "ada@example.com"]], "the page received \(sent.isEmpty ? "nothing" : "\(sent)")")
        })
    }

    // MARK: - One task, as the owner does it

    /// The four pages of the first run. `getModel`: what the owner does on the model's screen;
    /// then the third page has to say `model`. Jarvis judges its first task as well.
    @MainActor
    private func performFirstRun(_ name: String, model: ModelReadiness, getModel: @MainActor (XCUIApplication) async throws -> Void) async throws {
        let version = UIDevice.current.systemVersion
        try await perform(ProductTask(
            name: name, words: TryIt.task, yes: OwnersYes(apps: [Self.settings])
        ) { ending in
            Judgement(ending.answer.contains(version), "iOS says \(version)")
        }, start: { [self] app in
            try await touch("firstRun.next", in: app)
            try await wait(for: "setup.state.runner", toSay: RunnerCheck.state(.ready).sentence.text, in: app)
            try await touch("firstRun.next", in: app)
            try await touch("setup.fix.model", in: app)
            try await getModel(app)
            try await touch("setup.page.done", in: app)
            try await wait(for: "setup.row.model", toSay: ModelCheck.state(model).sentence.text, in: app)
            try await touch("firstRun.next", in: app)
            try await touch("firstRun.tryIt", in: app)
        }, close: { [self] app in
            try await touch("run.newTask", in: app)
            try await wait(for: "firstRun.result", toSay: "It works", in: app)
            try await touch("firstRun.finish", in: app)
        })
    }

    /// The first run is left for later, the model is connected under Control, the task is typed.
    @MainActor
    private func performFromAsk(_ task: ProductTask, tryingTheModel: Bool = false) async throws {
        let server = try XCTUnwrap(server)
        try await perform(task, start: { [self] app in
            try await leaveFirstRun(in: app)
            try await touch(app.tabBars.buttons["Control"], "the Control tab", in: app)
            try await touch("control.model", in: app)
            try await use(server, in: app)
            if tryingTheModel { try await tryTheModel(in: app) }
            try await touch(app.tabBars.buttons["Ask"], "the Ask tab", in: app)
            let composer = app.textFields["ask.composer"].firstMatch
            try await touch(composer, "the composer", in: app)
            composer.typeText(task.words)
            XCTAssertEqual(composer.value as? String, task.words, "the task was not typed as meant")
            try await touch("ask.send", in: app)
        }, close: { [self] app in
            try await touch("run.newTask", in: app)
        })
    }

    /// `start`: what the owner does from the first screen of a fresh Jarvis to the touch that
    /// starts the task. `close`: from the result back to Ask.
    @MainActor
    private func perform(_ task: ProductTask, start: @MainActor (XCUIApplication) async throws -> Void,
                         close: @MainActor (XCUIApplication) async throws -> Void) async throws {
        await SystemAppAgentTests.startOnHomeScreen(terminating: [])
        let name = "product-\(task.name)"
        if let alert = await FirstQuestions.clearTheWay() {
            try RealTaskReport.notStarted(name, words: task.words, "an alert of iOS stayed up: \(alert)", in: self)
        }
        let phone = XCUITestPhoneRunner()
        let run = makeRun(name, runner: phone)
        run.follow()

        // Nothing is left of an earlier Jarvis. Then the runner opens it, with its key.
        let app = XCUIApplication(bundleIdentifier: Self.appBundleId)
        app.launchArguments = ["-jarvis-reset"]
        app.launch()
        let runner = PlayedRunner(runner: phone, secrets: InMemorySecretStore())
        addTeardownBlock { @MainActor in await runner.stop() }
        try await waitUntilServing(runner)

        try await start(app)
        let started = Date()
        let owner = Owner(app: app, rule: task.yes, run: run, note: { [weak self] in self?.picture($0) })
        let ending = try await owner.attend(until: started.addingTimeInterval(taskLimit))
        let took = Date().timeIntervalSince(started)
        picture("ending")
        run.endFollowing()
        let first = run.transcript.entries.first { $0.kind == "command" && $0.tMs >= owner.cameAtMs }
        let ms = ["whole": took * 1_000, "first_action": first.map { Double($0.tMs - owner.cameAtMs) } ?? -1]
        guard let ending else {
            // Without one command Jarvis never began: whatever kept it from that, it is a failure
            // of this test, but not one of a task.
            let why = "Jarvis showed no result within \(Int(taskLimit)) s"
            RealTaskReport(
                name: name, words: task.words, end: first == nil ? .notStarted("\(why) and did nothing") : .outOfSteps(why), evidence: "not looked at",
                status: "no result", summary: "", steps: 0, modelCalls: nil, questions: owner.questions.all, ms: ms
            ).publish(in: self)
            XCTFail("\"\(task.words)\": \(why); \(owner.summary)")
            return
        }

        var judgement: Judgement
        do {
            judgement = try await task.judge(ending)
        } catch {
            judgement = Judgement(false, "iOS could not be read: \(error)")
        }
        // What the model replied stays inside Jarvis: only a task that Jarvis calls done was ended
        // by the model for sure.
        RealTaskReport(
            name: name, words: task.words, end: RealTaskEnd(passed: judgement.passed, endedByModel: ending.status == "Done", summary: ending.answer),
            evidence: judgement.evidence, status: ending.status, summary: ending.answer, steps: ending.steps, modelCalls: nil,
            questions: owner.questions.all, ms: ms
        ).publish(in: self)
        print("the owner: \(owner.summary)")

        XCTAssertTrue(judgement.passed, "\"\(task.words)\"\niOS afterwards: \(judgement.evidence)\nJarvis: \(ending.status), \(ending.answer)\n\(owner.summary)")
        XCTAssertGreaterThan(owner.commandsBehind, 0, "Jarvis did nothing while another app was in front; \(owner.summary)")
        try await close(app)
        try await touch("ask.history", in: app)
        let row = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@ AND label CONTAINS %@", "activity.row.", task.words)).firstMatch
        try await wait("the task in Jarvis's history") { (row.exists, "no such row") }
        XCTAssertTrue(row.label.contains(ending.status), "the history says otherwise: \(row.label)")
        print("in Jarvis's history: \(row.label)")
    }

    // MARK: - Jarvis's own screens

    /// On the model's screen: Advanced, the server, Use this server.
    @MainActor
    private func use(_ server: URL, in app: XCUIApplication) async throws {
        try await touch("model.server.toggle", in: app)
        let field = app.textFields["model.server.url"].firstMatch
        try await wait("the server's address") { (field.exists, "no field") }
        // A fresh Jarvis already names llama-server's own address.
        XCTAssertEqual(field.value as? String, server.absoluteString, "the server of this run is not where a fresh Jarvis looks for one")
        try await touch("model.server.use", in: app)
        try await wait(for: "model.inUse", toSay: "Runs on a server", in: app)
    }

    /// "Try it" on the same screen: one example task, nothing on the phone is touched. The whole
    /// of the instructions are evaluated for the first time, so it is the slowest call of all.
    @MainActor
    private func tryTheModel(in app: XCUIApplication) async throws {
        try await touch("model.try", in: app)
        let result = app.descendants(matching: .any)["model.try.result"].firstMatch
        let problem = app.descendants(matching: .any)["model.try.error"].firstMatch
        try await wait("a reply from the model", timeout: 300) { (result.exists || problem.exists, "still waiting") }
        XCTAssertTrue(result.exists, "the model did not answer: \(problem.exists ? problem.label : "")")
        print("the model in Jarvis: \(result.label)")
    }

    @MainActor
    private func wait(for identifier: String, toSay text: String, in app: XCUIApplication) async throws {
        let element = app.descendants(matching: .any)[identifier].firstMatch
        try await wait("\(identifier) saying \"\(text)\"") {
            let label = element.exists ? element.label : "(it is not there)"
            return (label.contains(text), label)
        }
    }

    @MainActor
    private func touch(_ identifier: String, in app: XCUIApplication) async throws {
        try await touch(app.buttons[identifier].firstMatch, identifier, in: app)
    }

    /// Scrolls until `element` can be touched, then touches it. The pauses leave the main actor
    /// free for the runner.
    @MainActor
    private func touch(_ element: XCUIElement, _ what: String, in app: XCUIApplication) async throws {
        var looks = 0
        try await wait(what) {
            if element.exists && element.isHittable && element.isEnabled { return (true, "") }
            looks += 1
            // Not at once: a screen that is just coming in is not one to scroll.
            if looks > 2, element.exists, !element.isHittable {
                if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
            }
            return (false, "exists \(element.exists), Jarvis \(app.state == .runningForeground ? "in front" : "state \(app.state.rawValue)")")
        }
        element.touch()
    }

    @MainActor
    private func picture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = "product.\(name).png"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

private extension XCUIElement {
    /// A tap that comes back at once. XCTest's own waits until the app is idle, 8.5 s in run
    /// 51685546007: the runner in this process answered nobody meanwhile, Jarvis looked for it
    /// for 8 s and did not begin the task.
    @MainActor
    func touch() { XCTestHabits.withoutIdleWait { tap() } }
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
    /// Nothing moved on the phone for this long, in seconds: the owner opens Jarvis and looks.
    /// Twice what a step may take before nobody would use this.
    private static let patience: TimeInterval = 120

    let questions = QuestionLog()
    /// When the owner had started the task, by the transcript's clock.
    let cameAtMs: Int
    /// Commands the runner carried out while Jarvis was behind another app.
    private(set) var commandsBehind = 0

    private let app: XCUIApplication
    private let board = XCUIApplication(bundleIdentifier: TopLayer.springBoard)
    private let rule: OwnersYes
    private let run: QARun
    private let note: (String) -> Void
    private var opened: [String] = []

    init(app: XCUIApplication, rule: OwnersYes, run: QARun, note: @escaping (String) -> Void) {
        self.app = app
        self.rule = rule
        self.run = run
        self.note = note
        cameAtMs = run.transcript.elapsedMs()
    }

    var summary: String {
        let asked = questions.all.map { "\($0.approved ? "yes" : "no") to \($0.category): \($0.summary)" }
        return "questions: \(asked.isEmpty ? "none" : asked.joined(separator: " | ")); opened Jarvis: \(opened.isEmpty ? "never" : opened.joined(separator: ", ")); commands behind another app: \(commandsBehind)"
    }

    /// Until Jarvis shows a result; `nil` when `deadline` comes first.
    func attend(until deadline: Date) async throws -> Ending? {
        var lastMove = Date()
        var seen = run.transcript.entries.count
        while Date() < deadline {
            let state = app.state
            let new = run.transcript.entries.dropFirst(seen)
            seen += new.count
            if !new.isEmpty { lastMove = Date() }
            if state != .runningForeground { commandsBehind += new.filter { $0.kind == "command" }.count }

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

    /// iOS asks once, before the first task begins.
    private func allowNotifications() -> Bool {
        let allow = board.alerts.buttons["Allow"].firstMatch
        guard allow.exists else { return false }
        run.transcript.record("owner", "allows notifications", board.alerts.firstMatch.label)
        note("permission")
        allow.touch()
        return true
    }

    /// "Jarvis needs your OK." above another app.
    private func touchNotice() -> Bool {
        let banner = board.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "NotificationShortLookView", OwnerNotice.needsYourOK.text)).firstMatch
        guard banner.exists else { return false }
        run.transcript.record("owner", "touches the notification", banner.label)
        note("notification")
        banner.touch()
        return true
    }

    /// Answers the question on Jarvis's sheet, when there is one.
    private func answer() -> Bool {
        let approve = app.buttons["confirm.approve"].firstMatch
        if approve.exists {
            // It cannot be used for a moment (`strayTapGuard`): looked at again in the next round.
            guard approve.isEnabled else { return false }
            let title = text("confirm.title"), chip = text("confirm.category"), place = text("confirm.app")
            let words = ["confirm.subtitle", "confirm.summary", "confirm.element", "confirm.warnings"].map(text).filter { !$0.isEmpty }.joined(separator: " | ")
            let yes = rule.allows(sheet: title, chip: chip, app: place, words: words)
            questions.add(chip, app: place, "\(title) \(words)", approved: yes)
            run.transcript.record("owner", "\(yes ? "approves" : "declines") on the sheet: \(title)", "\(chip)\n\(place)\n\(words)")
            note("question-\(questions.all.count)")
            (yes ? approve : app.buttons["confirm.decline"].firstMatch).touch()
            // One touch per question: the sheet goes, or shows the next one.
            _ = approve.waitForNonExistence(timeout: 3)
            return true
        }
        let field = app.textFields["question.field"].firstMatch
        if field.exists {
            let asked = text("question.text")
            questions.add("question", app: "", asked, approved: true)
            run.transcript.record("owner", "answers", asked)
            note("question-\(questions.all.count)")
            field.touch()
            field.typeText(OwnersYes.reply)
            app.buttons["question.send"].firstMatch.touch()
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
