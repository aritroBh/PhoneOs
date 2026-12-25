import XCTest
import JarvisKit

/// From "just installed" to the first task (docs/QA.md F1, F2, F3): the first run, the Setup
/// page with every state of every check, the notice on Ask, and a start with something missing.
/// The states come from `SetupFixture`; the words expected here are the checks' own.
final class SetupUITests: QATestCase {
    private static let playground = ["-jarvis-playground", "-jarvis-regular-tabs"]

    /// `reset: false` starts over what the launch before it left behind.
    @MainActor
    private func launch(_ fixture: String, reset: Bool = true, extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = Self.playground + (reset ? ["-jarvis-reset"] : []) + ["-jarvis-setup", fixture] + extra
        app.launch()
        return app
    }

    @MainActor
    private func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    @MainActor
    private func openTab(_ title: String, in app: XCUIApplication) {
        let inBar = app.tabBars.buttons[title]
        (inBar.waitForExistence(timeout: 10) ? inBar : app.buttons[title].firstMatch).tap()
    }

    /// Scrolls to a button that is below the screen, then taps it.
    @MainActor
    private func reach(_ identifier: String, in app: XCUIApplication) {
        let button = app.buttons[identifier].firstMatch
        require(button, identifier, in: app)
        for _ in 0..<8 where !button.isHittable { app.swipeUp() }
        button.tap()
    }

    /// Waits until the element says `text`.
    @MainActor
    private func expect(_ identifier: String, says text: String, in app: XCUIApplication, line: UInt = #line) {
        let wanted = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", identifier, text)).firstMatch
        // Its label is only asked for when it is there: XCUITest fails the test otherwise.
        let isThere = wanted.waitForExistence(timeout: 10)
        let other = element(identifier, in: app)
        let said = isThere ? text : other.exists ? other.label : "nothing: it is not there"
        require(wanted, "\(identifier) saying \"\(text)\" (it says \"\(said)\")", timeout: 1, in: app, line: line)
    }

    // MARK: - The first run (F1)

    /// A fresh installation, left in the middle, gone on with, and again after the runner was
    /// started, which starts Jarvis anew.
    @MainActor
    func testFirstRunIsLeftInTheMiddleAndGoesOnThere() {
        let firstRun = ["-jarvis-first-run"]
        var app = launch(SetupFixture.fresh, extra: firstRun)
        require(app.staticTexts["firstRun.title"], "the first run on a fresh installation", in: app)
        XCTAssertEqual(app.staticTexts["firstRun.title"].label, FirstRunCopy.page(.welcome).title.text)
        XCTAssertTrue(element("firstRun.never.0", in: app).label.contains(FirstRunCopy.never[0].text))

        app.buttons["firstRun.next"].tap()
        expect("setup.state.runner", says: "has not been started", in: app)
        XCTAssertTrue(element("setup.guide.1.0", in: app).label.contains(RunnerReadiness.appName), "no word on what to open")

        // Closed in the middle: Ask says what is missing and leads back to the same page.
        app.buttons["firstRun.later"].tap()
        require(app.staticTexts["ask.prompt"], "Ask after leaving the first run", in: app)
        expect("ask.setup.text", says: "the runner and a model", in: app)
        app.buttons["ask.setup.fix"].tap()
        expect("firstRun.step", says: "Step 2 of 4", in: app)

        // The owner starts the runner: it opens Jarvis anew, on the page it was on.
        app.terminate()
        app = launch(SetupFixture.runnerStarted, reset: false, extra: firstRun)
        expect("firstRun.step", says: "Step 2 of 4", in: app)
        expect("setup.state.runner", says: "The runner is running", in: app)
        app.buttons["firstRun.next"].tap()
        expect("setup.row.model", says: "There is no model on this iPhone yet", in: app)
        app.buttons["firstRun.skip"].tap()
        expect("firstRun.missing", says: "There is no model on this iPhone yet", in: app)
        XCTAssertFalse(app.buttons["firstRun.tryIt"].isEnabled, "the first task can be started without a model")
        app.buttons["firstRun.back"].tap()
        expect("firstRun.step", says: "Step 3 of 4", in: app)
        app.buttons["firstRun.later"].tap()

        // Once left, it does not come up by itself any more.
        app.terminate()
        app = launch(SetupFixture.ready, reset: false, extra: firstRun)
        expect("ask.setup.text", says: "One step is left", in: app)
        XCTAssertFalse(app.staticTexts["firstRun.title"].exists)
    }

    /// The first real task: one question, the cursor in the Live view, and an answer Jarvis can
    /// judge itself.
    @MainActor
    func testFirstTaskShowsTheCursorAndItsResult() {
        let app = launch(SetupFixture.ready, extra: ["-jarvis-first-run"])
        for _ in 0..<3 {
            let next = app.buttons["firstRun.next"]
            require(next, "the button to the next page", in: app)
            next.tap()
        }
        let start = app.buttons["firstRun.tryIt"]
        require(start, "the first task's button", in: app)
        start.tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the first-use question", timeout: 20, in: app)
        approve.tap()
        require(app.staticTexts["run.status"], "the result of the first task", timeout: 30, in: app)
        XCTAssertEqual(app.staticTexts["run.status"].label, "Done")
        XCTAssertTrue(element("run.live", in: app).exists, "no Live view to watch the cursor in")
        requireEnabled(app.buttons["run.newTask"], "New task", in: app)
        app.buttons["run.newTask"].tap()

        expect("firstRun.result", says: "It works", in: app)
        expect("firstRun.result", says: DemoPhone.version, in: app)
        app.buttons["firstRun.finish"].tap()
        XCTAssertTrue(app.staticTexts["firstRun.title"].waitForNonExistence(timeout: 10), "the first run stayed")
        require(app.staticTexts["ask.prompt"], "Ask after the first run", in: app)
        // iOS says a moment later that the first run's cover is gone: that is not "left".
        XCTAssertFalse(element("ask.setup", in: app).waitForExistence(timeout: 3), "a notice although everything is done")
    }

    /// The model's page of the first run with a real download behind it (two small files, the
    /// network played): from "there is no model" over the model screen to a first task that may
    /// start.
    @MainActor
    func testTheFirstRunGetsAModel() {
        let app = launch(SetupFixture.runnerStarted, extra: ["-jarvis-first-run", "-jarvis-model-needed"])
        for _ in 0..<2 {
            let next = app.buttons["firstRun.next"]
            require(next, "the button to the next page", in: app)
            next.tap()
        }
        expect("firstRun.step", says: "Step 3 of 4", in: app)
        expect("setup.row.model", says: "There is no model on this iPhone yet", in: app)
        XCTAssertFalse(app.buttons["firstRun.next"].exists, "the page is done without a model")
        reach("setup.fix.model", in: app)
        require(app.staticTexts["model.title"], "the model screen", in: app)
        reach("model.download.test-model-one", in: app)
        let installed = app.staticTexts.matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "model.state.test-model-one", "Installed")).firstMatch
        // A download takes about 2 s; the rest is a slow simulator.
        require(installed, "the installed model", timeout: 45, in: app)
        app.buttons["setup.page.done"].tap()
        expect("setup.row.model", says: "The model is ready", in: app)
        app.buttons["firstRun.next"].tap()
        let start = app.buttons["firstRun.tryIt"]
        require(start, "the first task's button", in: app)
        XCTAssertTrue(start.isEnabled, "the first task cannot be started although everything is there")
    }

    // MARK: - Every state (F1)

    /// The Setup page in every state each check can have: what VoiceOver reads for each line, and
    /// a button exactly where the owner can do something. The page stays open while the states
    /// change, as it does when the owner fixes something.
    @MainActor
    func testEveryStateOfEveryCheck() async throws {
        executionTimeAllowance = 480
        let app = launch(SetupFixture.allColumns)
        openTab("Control", in: app)
        require(app.buttons["control.setup"], "the Setup row in Control", in: app)
        app.buttons["control.setup"].tap()
        require(app.staticTexts["setup.title"], "the Setup page", in: app)
        for column in 0..<SetupFixture.columns {
            let name = "\(SetupFixture.columnPrefix)\(column)"
            if column > 0 { app.buttons["qa.nextStates"].tap() }
            expect("qa.nextStates", says: name, in: app)
            let report = await ReadinessList(checks: SetupFixture.checks(name)).look()
            // One reading of the whole page: it is not lazy, so what is below the screen is in it.
            // The lines follow their checks one by one.
            var found = try labels(in: app)
            let deadline = Date().addingTimeInterval(10)
            while !report.rows.allSatisfy({ found["setup.row.\($0.id)"] == $0.spoken.text }), Date() < deadline { found = try labels(in: app) }
            for row in report.rows {
                XCTAssertEqual(found["setup.row.\(row.id)"], row.spoken.text, "\(name): the line \(row.id)")
                XCTAssertEqual(found["setup.fix.\(row.id)"], row.state.action?.label.text, "\(name): the button of \(row.id)")
            }
        }
    }

    /// What VoiceOver reads for everything that has an identifier.
    @MainActor
    private func labels(in app: XCUIApplication) throws -> [String: String] {
        var found: [String: String] = [:]
        func visit(_ node: any XCUIElementSnapshot) {
            if !node.identifier.isEmpty { found[node.identifier] = node.label }
            node.children.forEach(visit)
        }
        visit(try app.snapshot())
        return found
    }

    /// Every button on the Setup page leads somewhere, and the pages say what to do.
    @MainActor
    func testThePagesBehindTheButtons() {
        let app = launch("\(SetupFixture.columnPrefix)1")
        openTab("Control", in: app)
        require(app.buttons["control.setup"], "the Setup row in Control", in: app)
        app.buttons["control.setup"].tap()
        for (check, title) in [("runner", SetupGuide.runner.title.text), ("room", SetupGuide.room.title.text),
                               ("installation", SetupGuide.installation.title.text), ("calls", SetupGuide.calls.title.text)] {
            reach("setup.fix.\(check)", in: app)
            expect("setup.guide.title", says: title, in: app)
            app.buttons["setup.page.done"].tap()
            XCTAssertTrue(app.staticTexts["setup.guide.title"].waitForNonExistence(timeout: 10), "the page about \(check) stayed")
        }
        reach("setup.fix.connections", in: app)
        require(app.staticTexts["connections.title"], "the page with the connections", in: app)
        app.buttons["setup.page.done"].tap()
        XCTAssertTrue(app.staticTexts["connections.title"].waitForNonExistence(timeout: 10), "the page with the connections stayed")
        // No app can read how calls show, so the owner's word on the page counts.
        reach("setup.fix.calls", in: app)
        reach("setup.calls.done", in: app)
        expect("setup.state.calls", says: CallsCheck.state(areBanners: true).sentence.text, in: app)
        app.buttons["setup.page.done"].tap()
        XCTAssertTrue(app.staticTexts["setup.guide.title"].waitForNonExistence(timeout: 10), "the page about calls stayed")
        reach("setup.fix.away", in: app)
        require(app.staticTexts["setup.away.title"], "the page about Away mode", in: app)
        reach("setup.away.read", in: app)
        XCTAssertFalse(element("away.screen", in: app).exists, "reading about Away mode switched it on")
    }

    // MARK: - A start with something missing (F3)

    @MainActor
    func testATaskWithSomethingMissingSaysSoAndDoesNothing() {
        let app = launch(SetupFixture.fresh)
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        expect("ask.setup.text", says: "Jarvis is not ready yet", in: app)
        composer.tap()
        composer.typeText("Turn off Wi-Fi")
        app.buttons["ask.send"].tap()

        expect("ask.setup.text", says: "Your task did not start. Two things are missing: the runner and a model.", in: app)
        XCTAssertFalse(app.staticTexts["run.title"].exists, "the run view came up")
        XCTAssertFalse(app.buttons["confirm.approve"].exists, "something was asked")
        let back = expectation(for: NSPredicate(format: "value == %@", "Turn off Wi-Fi"), evaluatedWith: composer)
        XCTAssertEqual(XCTWaiter().wait(for: [back], timeout: 10), .completed, "the owner has to type it again: \(composer.value ?? "")")
        // Nothing of it is in the history either.
        app.buttons["ask.history"].tap()
        require(app.staticTexts["activity.empty"], "an empty Activity", in: app)
        app.navigationBars.firstMatch.buttons.element(boundBy: 0).tap()

        // With several things missing the button leads to all of them, each with its own.
        app.buttons["ask.setup.fix"].tap()
        require(app.staticTexts["setup.title"], "the Setup page", in: app)
        reach("setup.fix.runner", in: app)
        expect("setup.guide.title", says: SetupGuide.runner.title.text, in: app)
    }

    /// The Setup page over Ask is a sheet, and the first run covers the screen: iOS brings that up
    /// only when the sheet is gone.
    @MainActor
    func testTheFirstStepsComeUpAgainFromASheet() {
        let app = launch(SetupFixture.fresh)
        expect("ask.setup.text", says: "Jarvis is not ready yet", in: app)
        app.buttons["ask.setup.fix"].tap()
        require(app.staticTexts["setup.title"], "the Setup page", in: app)
        reach("setup.startOver", in: app)
        expect("firstRun.step", says: "Step 1 of 4", in: app)
        app.buttons["firstRun.later"].tap()
        expect("ask.setup.text", says: "Jarvis is not ready yet", in: app)
        XCTAssertTrue(app.staticTexts["firstRun.title"].waitForNonExistence(timeout: 10), "the first run stayed")
    }

    /// The same for a skill started on its own page: the reason and its button are on Ask.
    @MainActor
    func testASkillWithSomethingMissingSaysSo() {
        let app = launch(SetupFixture.fresh, extra: ["-jarvis-seed-examples"])
        openTab("Skills", in: app)
        reach("skills.row.send-the-shopping-list", in: app)
        reach("skill.detail.run", in: app)
        expect("ask.setup.text", says: "Your task did not start. Two things are missing: the runner and a model.", in: app)
        XCTAssertFalse(app.staticTexts["skill.args.title"].exists, "values were asked for a task that cannot start")
    }

    /// At the largest text size a suggested task is far below the card: a start that came to
    /// nothing brings the reason back into view.
    @MainActor
    func testTheReasonComesIntoViewAtTheLargestText() {
        let app = launch(SetupFixture.fresh, extra: ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
        reach("ask.suggestion.1", in: app)
        expect("ask.setup.text", says: "Your task did not start", in: app)
        let window = app.windows.firstMatch.frame
        let card = element("ask.setup.text", in: app)
        let deadline = Date().addingTimeInterval(10)
        while !(card.frame.minY > window.minY && card.frame.minY < window.midY), Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
        XCTAssertTrue(card.frame.minY > window.minY && card.frame.minY < window.midY, "the reason is at \(card.frame), the screen is \(window)")
    }

    /// One thing missing: its own sentence. (A download has nothing to tap but the page.)
    @MainActor
    func testATaskDuringTheDownloadSaysHowFarItIs() {
        let app = launch(SetupFixture.downloading)
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a suggested task", in: app)
        suggestion.tap()
        expect("ask.setup.text", says: "Your task did not start. The model is being downloaded, 42 %.", in: app)
        XCTAssertFalse(app.staticTexts["run.title"].exists)
    }

    @MainActor
    func testASpokenTaskWithSomethingMissingStartsNothing() {
        let app = launch(SetupFixture.fresh, extra: ["-jarvis-voice-scripted"])
        // It is heard about a second after the start, wherever the owner is.
        openTab("Skills", in: app)
        expect("ask.setup.text", says: "Your task did not start", in: app)
        XCTAssertFalse(app.staticTexts["run.title"].exists, "a spoken task ran without a runner")
    }

    @MainActor
    func testTheEndOfTheInstallationIsSaidOnAsk() {
        let app = launch(SetupFixture.ending)
        expect("ask.setup.text", says: "Jarvis stops tomorrow at 18:40", in: app)
        app.buttons["ask.setup.fix"].tap()
        expect("setup.guide.title", says: SetupGuide.installation.title.text, in: app)
        // The backup comes first, and its page opens on top with the way back.
        reach("setup.guide.0.0.action", in: app)
        require(app.staticTexts["backup.title"], "the Backup page", in: app)
        app.buttons["setup.page.done"].tap()
        // It is a notice, not a wall: a task still starts.
        app.buttons["ask.suggestion.0"].tap()
        require(app.buttons["confirm.approve"], "the task that was started", timeout: 20, in: app)
    }

    /// Without notifications a question behind another app goes unseen: Ask says so, and the owner
    /// may leave it at that.
    @MainActor
    func testRefusedNotificationsAreSaidOnAskAndCanBeLeftOff() {
        let app = launch(SetupFixture.quiet)
        expect("ask.setup.text", says: "nothing tells you when Jarvis has a question", in: app)
        XCTAssertEqual(app.buttons["ask.setup.fix"].label, "Open Settings")
        reach("ask.setup.putAway", in: app)
        XCTAssertTrue(element("ask.setup.text", in: app).waitForNonExistence(timeout: 10), "the card stayed")
    }

    // MARK: - Permissions (F2)

    /// The app as the owner gets it (no playground): from the first page to the last and through
    /// Setup, iOS asks nothing. Then the owner taps, says no, and the rest still works.
    @MainActor
    func testNothingIsAskedBeforeATapAndANoLeavesTheRestWorking() {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-reset", "-jarvis-first-run"]
        app.launch()
        let alert = XCUIApplication(bundleIdentifier: "com.apple.springboard").alerts.firstMatch
        for page in SetupProgress.Step.allCases {
            expect("firstRun.step", says: "Step \(page.number) of", in: app)
            XCTAssertFalse(alert.waitForExistence(timeout: 2), "iOS asks on page \(page.number): \(alert.label)")
            let on = page == .tryIt ? app.buttons["firstRun.finish"] : app.buttons["firstRun.next"].exists ? app.buttons["firstRun.next"] : app.buttons["firstRun.skip"]
            on.tap()
        }
        openTab("Control", in: app)
        app.buttons["control.setup"].tap()
        require(app.staticTexts["setup.title"], "the Setup page", in: app)
        XCTAssertFalse(alert.waitForExistence(timeout: 3), "iOS asks on the Setup page: \(alert.label)")

        // Asked only now. On a simulator that has answered before, iOS does not ask again.
        let notifications = app.buttons["setup.fix.notifications"]
        if notifications.exists, notifications.label == "Allow notifications" {
            reach("setup.fix.notifications", in: app)
            XCTAssertTrue(alert.waitForExistence(timeout: 10), "iOS does not ask after the tap")
            // "Don't Allow", whatever its apostrophe: the first of the two buttons.
            alert.buttons.element(boundBy: 0).tap()
            expect("setup.row.notifications", says: "switched off for Jarvis", in: app)
            XCTAssertEqual(app.buttons["setup.fix.notifications"].label, "Open Settings")
        }
        XCTAssertTrue(app.buttons["setup.lookAgain"].exists)

        // On a new phone the Skills page is not empty.
        openTab("Skills", in: app)
        require(app.buttons["skills.row.jarvis--dark-mode"].firstMatch, "a skill Jarvis comes with", in: app)

        // A task still gets as far as it can: here the runner is missing, and it says so.
        openTab("Ask", in: app)
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        composer.tap()
        composer.typeText("Open Settings")
        app.buttons["ask.send"].tap()
        expect("ask.setup.text", says: "Your task did not start", in: app)
        XCTAssertFalse(app.staticTexts["run.title"].exists)
        XCTAssertFalse(alert.exists, "a task that did not start asked for something: \(alert.label)")
    }
}
