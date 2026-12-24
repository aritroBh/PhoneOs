import XCTest

/// What the screens do when a finger is quick, slips or changes its mind: the findings of the
/// screen review of 2026-12-24 (docs/reviews/2026-12-24/views.md) that need the running app.
/// How the screens look is the gallery's part (`ScreenGalleryUITests`).
final class ScreenBehaviourUITests: QATestCase {
    /// The app as the owner sees it, on the demo phone.
    @MainActor
    private func launch(_ arguments: String...) -> XCUIApplication {
        launchPlayground(extraArguments: ["-jarvis-regular-tabs"] + arguments)
    }

    @MainActor
    private func open(_ title: String, in app: XCUIApplication) {
        let tab = app.tabBars.buttons[title]
        require(tab, "the tab \(title)", in: app)
        tab.tap()
    }

    /// Pulls a sheet down by something at its top, as far as the screen goes.
    @MainActor
    private func pullDown(_ handle: XCUIElement, in app: XCUIApplication) {
        handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
                   withVelocity: .fast, thenHoldForDuration: 0)
    }

    /// UI-2: Stop takes the whole width, and when the run is over New task and Run again stand in
    /// its place. The second tap of a double tap on Stop started the task again.
    @MainActor
    func testTheSecondTapOnStopStartsNothing() {
        let app = launch("-jarvis-demo-slow", "-jarvis-long-tap-guard")
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a task to start", in: app)
        suggestion.tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the first-use question", timeout: 30, in: app)
        approve.tap()
        require(app.descendants(matching: .any)["run.step.1"].firstMatch, "the first step", timeout: 30, in: app)

        // On its right half, where Run again comes up. The two taps are as far apart as the end of
        // the run takes, so that the second always finds the new buttons.
        let stop = app.buttons["run.stop"].frame
        let spot = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0))
            .withOffset(CGVector(dx: stop.minX + stop.width * 0.75, dy: stop.midY))
        spot.tap()
        let again = app.buttons["run.runAgain"]
        require(again, "the end of the stopped run", timeout: 30, in: app)
        XCTAssertFalse(again.isEnabled, "Run again can be used at once")
        spot.tap()
        requireEnabled(again, "Run again, a while after the end", timeout: 30, in: app)
        XCTAssertEqual(app.staticTexts["run.status"].label, "Stopped", "another run took the place of the stopped one")

        // It does work, once it can be used.
        again.tap()
        require(app.buttons["run.stop"], "the run that Run again starts", timeout: 20, in: app)
    }

    /// The question comes up over Stop, with Approve where a finger on its way to Stop lands. It
    /// cannot be used for a moment; Decline can at once.
    @MainActor
    func testApproveWaitsAMomentAndDeclineDoesNot() {
        let app = launch("-jarvis-long-tap-guard")
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a task to start", in: app)
        suggestion.tap()
        let approve = app.buttons["confirm.approve"]
        require(approve, "the first-use question", timeout: 30, in: app)
        XCTAssertFalse(approve.isEnabled, "Approve can be used at once")
        XCTAssertTrue(app.buttons["confirm.decline"].isEnabled, "Decline has to wait")
        approve.tap()
        XCTAssertFalse(approve.waitForNonExistence(timeout: 2), "a tap that came too early approved")

        requireEnabled(approve, "Approve, a while later", timeout: 20, in: app)
        approve.tap()
        let status = app.staticTexts["run.status"]
        require(status, "the end of the approved run", timeout: 30, in: app)
        XCTAssertEqual(status.label, "Done")
    }

    /// UI-6: a swipe down closed the forms and threw away everything typed into them.
    @MainActor
    func testASwipeClosesOnlyAnUntouchedForm() {
        let app = launch()
        for (tab, new, field) in [("Skills", "skills.new", "skill.edit.name"), ("Workflows", "workflows.new", "workflow.edit.name")] {
            open(tab, in: app)
            require(app.buttons[new], "the button \(new)", in: app)
            app.buttons[new].tap()
            let name = app.textFields[field]
            require(name, "the empty form", in: app)
            pullDown(app.navigationBars.firstMatch, in: app)
            XCTAssertTrue(name.waitForNonExistence(timeout: 10), "\(tab): an empty form did not close")

            app.buttons[new].tap()
            require(name, "the form again", in: app)
            name.tap()
            name.typeText("Evening")
            pullDown(app.navigationBars.firstMatch, in: app)
            XCTAssertFalse(name.waitForNonExistence(timeout: 3), "\(tab): the swipe closed a form with changes")
            XCTAssertEqual(name.value as? String, "Evening")
            app.navigationBars.buttons["Cancel"].firstMatch.tap()
            XCTAssertTrue(name.waitForNonExistence(timeout: 10), "\(tab): Cancel did not close the form")
        }
    }

    /// UI-9: Ask took the words out of its field and opened a sheet; when that was closed they
    /// were gone.
    @MainActor
    func testWordsComeBackWhenTheChooserIsClosed() {
        let app = launch("-jarvis-seed-ambiguous-skills")
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        composer.tap()
        composer.typeText("network off")
        app.buttons["ask.send"].tap()
        let title = app.staticTexts["skill.choice.title"]
        require(title, "the chooser", in: app)
        pullDown(title, in: app)
        XCTAssertTrue(title.waitForNonExistence(timeout: 10), "the chooser stayed")
        let back = expectation(for: NSPredicate(format: "value == %@", "network off"), evaluatedWith: composer)
        wait(for: [back], timeout: 10)
        XCTAssertFalse(app.descendants(matching: .any)["run.status"].firstMatch.exists, "something ran")
    }

    /// UI-5 and UI-10: a corrected request was replaced by the misheard one when the owner left
    /// Ask and came back, and one that was too long was thrown away by Start.
    @MainActor
    func testACorrectedRequestStaysUntilItCanStart() {
        let app = launch("-jarvis-voice-scripted-long")
        let mic = app.buttons["ask.mic"]
        require(mic, "the push-to-talk button", timeout: 30, in: app)
        mic.tap()
        let field = app.descendants(matching: .any)["voice.transcript.text"].firstMatch
        require(field, "what was heard", timeout: 30, in: app)
        let start = app.buttons["voice.transcript.start"]
        XCTAssertTrue(start.isEnabled, "the request as heard can start")

        // The scripted request has 251 characters; these 82 more are over the limit of 300.
        field.tap()
        field.typeText(" and tell me when the shop on the corner closes today, because I may be late again")
        let corrected = field.value as? String
        XCTAssertFalse(start.isEnabled, "Start takes more than Jarvis can use")

        open("Skills", in: app)
        require(app.staticTexts["skills.title"], "Skills", in: app)
        open("Ask", in: app)
        require(field, "the request, back on Ask", in: app)
        XCTAssertEqual(field.value as? String, corrected, "the correction is gone")
    }

    /// UI-16: with rules that cannot be used Run now did nothing and said nothing.
    @MainActor
    func testRunNowSaysWhyNothingStarts() {
        let app = launch("-jarvis-seed-examples", "-jarvis-seed-damaged-rules")
        open("Skills", in: app)
        let row = app.buttons["skills.row.leaving-work"]
        require(row, "a skill", in: app)
        row.tap()
        let run = app.buttons["skill.detail.run"]
        require(run, "Run now", in: app)
        for _ in 0..<5 where !run.isHittable { app.swipeUp() }
        run.tap()
        require(app.descendants(matching: .any)["skill.detail.error"].firstMatch, "why it does not start", in: app)
    }

    /// UI-19: the tile went on saying "Connected" about a runner that was no longer the one in use.
    @MainActor
    func testANewAddressIsNotCalledConnected() {
        let app = launch()
        open("Apps", in: app)
        let tile = app.descendants(matching: .any)["apps.runnerStatus"].firstMatch
        require(tile, "the runner's tile", in: app)
        XCTAssertTrue(tile.label.contains("Connected"), "at the start: \(tile.label)")
        let addresses = app.buttons["apps.endpointsToggle"]
        for _ in 0..<8 where !addresses.isHittable { app.swipeUp() }
        addresses.tap()
        let address = app.textFields["apps.runnerURL"]
        require(address, "the runner's address", in: app)
        for _ in 0..<5 where !address.isHittable { app.swipeUp() }
        address.tap()
        address.typeText("1")
        XCTAssertTrue(tile.label.contains("Not checked"), "after another address: \(tile.label)")
    }
}
