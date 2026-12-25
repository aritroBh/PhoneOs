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

    /// GAP-20: after a task that did not work out only "New task" and "Run again" were there, and to
    /// change one word everything had to be typed again.
    @MainActor
    func testTheWordsOfATaskThatDidNotWorkOutCanBeChanged() {
        let app = launch()
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a task to start", in: app)
        suggestion.tap()
        let decline = app.buttons["confirm.decline"]
        require(decline, "the first-use question", timeout: 30, in: app)
        decline.tap()
        let title = app.staticTexts["run.title"]
        let change = app.buttons["run.changeWords"]
        requireEnabled(change, "Change the words", timeout: 30, in: app)
        let words = title.label
        XCTAssertFalse(words.isEmpty, "the run has no words")
        change.tap()

        let field = app.textFields["ask.composer"]
        require(field, "Ask's field", in: app)
        let back = expectation(for: NSPredicate(format: "value == %@", words), evaluatedWith: field)
        wait(for: [back], timeout: 10)
        XCTAssertTrue(app.buttons["ask.send"].isEnabled, "the words cannot be sent")
        XCTAssertFalse(app.staticTexts["run.title"].exists, "the run is still in front")
    }

    /// GAP-18: swiping Jarvis's question down, to look something up first, ended the whole task.
    @MainActor
    func testAQuestionSwipedDownWaitsForItsAnswer() {
        let app = launch()
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a task to start", in: app)
        suggestion.tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the first-use question", timeout: 30, in: app)
        XCTAssertTrue(app.pullSheetDown(by: app.staticTexts["confirm.title"]), "the sheet stayed")

        let row = app.buttons["question.waits"]
        require(row, "the row about the question", in: app)
        XCTAssertEqual(row.label, "Jarvis waits for your answer")
        XCTAssertFalse(app.staticTexts["run.status"].waitForExistence(timeout: 3), "the task ended without an answer")
        XCTAssertTrue(app.buttons["run.stop"].isHittable, "there is no Stop")
        row.tap()
        requireEnabled(approve, "the question again", timeout: 20, in: app)
        approve.tap()
        XCTAssertTrue(row.waitForNonExistence(timeout: 10), "the row stayed after the answer")
        let status = app.staticTexts["run.status"]
        require(status, "the end of the task", timeout: 30, in: app)
        XCTAssertEqual(status.label, "Done")
    }

    /// The same for a question in words: half an answer is still there.
    @MainActor
    func testHalfAnAnswerIsThereAgain() {
        let app = launch()
        let composer = app.textFields["ask.composer"]
        require(composer, "Ask's field", in: app)
        composer.tap()
        composer.typeText("Ask me which network to turn off")
        app.buttons["ask.send"].tap()
        let field = app.textFields["question.field"]
        require(field, "the question", timeout: 30, in: app)
        field.tap()
        field.typeText("The guest")
        XCTAssertTrue(app.pullSheetDown(by: app.staticTexts["question.text"]), "the sheet stayed")

        let row = app.buttons["question.waits"]
        require(row, "the row about the question", in: app)
        row.tap()
        require(field, "the question again", timeout: 20, in: app)
        XCTAssertEqual(field.value as? String, "The guest", "what was typed is gone")
        app.buttons["question.stop"].tap()
        let status = app.staticTexts["run.status"]
        require(status, "the end of the task", timeout: 30, in: app)
        XCTAssertEqual(status.label, "Stopped")
        XCTAssertFalse(row.exists, "the row stayed after Stop")
    }

    /// Starts a task and types `words` to be done next, while the task stands still at its first
    /// question. The question is put aside afterwards.
    @MainActor
    private func startAndWant(_ words: String, in app: XCUIApplication) {
        let suggestion = app.buttons["ask.suggestion.0"]
        require(suggestion, "a task to start", in: app)
        suggestion.tap()
        requireEnabled(app.buttons["confirm.approve"], "the first-use question", timeout: 30, in: app)
        XCTAssertTrue(app.pullSheetDown(by: app.staticTexts["confirm.title"]), "the sheet stayed")
        let add = app.buttons["next.add"]
        require(add, "Do this next", in: app)
        add.tap()
        let field = app.textFields["next.field"]
        require(field, "the field for it", in: app)
        field.typeText(words + "\n")
        require(app.buttons["next.remove.0"], "the request in the list", in: app)
        XCTAssertEqual(app.staticTexts["next.row.0"].label, words)
    }

    /// GAP-16: what comes to mind while a task runs could be typed nowhere. It is done next, and asks
    /// like any other task; what the first one found is still there.
    @MainActor
    func testWhatIsTypedWhileATaskRunsIsDoneNext() {
        let app = launch()
        startAndWant("Delete my account", in: app)
        app.buttons["question.waits"].tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the question again", timeout: 20, in: app)
        approve.tap()
        let category = app.descendants(matching: .any)["confirm.category"].firstMatch
        let deletes = expectation(for: NSPredicate(format: "exists == true AND label CONTAINS %@", "Delete"), evaluatedWith: category)
        wait(for: [deletes], timeout: 60)
        app.buttons["confirm.decline"].tap()
        require(app.staticTexts["run.status"], "the end of the second task", timeout: 30, in: app)
        XCTAssertEqual(app.staticTexts["run.title"].label, "Delete my account")
        let before = app.descendants(matching: .any)["run.before.0"].firstMatch
        require(before, "what the first task found", in: app)
        XCTAssertTrue(before.label.contains("Turn off Wi-Fi") && before.label.contains("Wi-Fi is off"), before.label)
        XCTAssertFalse(app.buttons["next.goOn"].exists, "something is left to do")
    }

    /// After Stop, and after a restart, the list stays and nothing of it starts without a touch.
    @MainActor
    func testWhatIsLeftToDoWaitsForATouch() {
        let app = launch()
        startAndWant("Turn off Wi-Fi please", in: app)
        app.buttons["run.stop"].tap()
        requireEnabled(app.buttons["next.goOn"], "Go on with the next one", timeout: 30, in: app)
        app.buttons["run.newTask"].tap()
        require(app.staticTexts["next.row.0"], "the list on Ask", in: app)

        app.terminate()
        app.launchArguments = ["-jarvis-playground", "-jarvis-regular-tabs"]
        app.launch()
        let goOn = app.buttons["next.goOn"]
        requireEnabled(goOn, "Go on with the next one, after a restart", timeout: 30, in: app)
        XCTAssertEqual(app.staticTexts["next.row.0"].label, "Turn off Wi-Fi please")
        XCTAssertFalse(app.staticTexts["run.title"].waitForExistence(timeout: 3), "it started by itself")
        goOn.tap()
        requireEnabled(app.buttons["confirm.approve"], "the question of the task that waited", timeout: 30, in: app)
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

    /// The same for the form of a Shortcut, two pages further down.
    @MainActor
    func testASwipeKeepsAShortcutThatIsBeingTyped() throws {
        let app = try GalleryWalk(test: self).open("shortcut-tried")
        let name = app.textFields["shortcut.edit.name"]
        pullDown(app.navigationBars["New Shortcut"], in: app)
        XCTAssertFalse(name.waitForNonExistence(timeout: 3), "the swipe closed a form with changes")
        app.navigationBars.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "Cancel did not close the form")
    }

    /// UI-4: iOS shows no run view while a sheet is open. A task that a paired device started then
    /// ran unseen, its question waited unseen, and there was no Stop.
    @MainActor
    func testARunBehindAFormCanBeAnsweredAndStopped() {
        let app = launch("-jarvis-seed-remote-device", "-jarvis-remote-starts", "-jarvis-demo-slow")
        open("Skills", in: app)
        require(app.buttons["skills.new"], "New skill", in: app)
        app.buttons["skills.new"].tap()
        let name = app.textFields["skill.edit.name"]
        require(name, "the form", in: app)
        name.tap()
        name.typeText("Evening")

        let start = app.buttons["qa.remoteStarts"]
        require(start, "the paired device", timeout: 30, in: app)
        start.tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the question over the form", timeout: 30, in: app)
        approve.tap()

        let bar = app.descendants(matching: .any)["run.bar"].firstMatch
        require(bar, "the bar about the run", in: app)
        XCTAssertTrue(bar.label.contains("Turn off Wi-Fi"), bar.label)
        let stop = app.buttons["run.bar.stop"]
        require(stop, "Stop", in: app)
        stop.tap()
        let stopped = expectation(for: NSPredicate(format: "label CONTAINS %@", "Jarvis has stopped"), evaluatedWith: bar)
        wait(for: [stopped], timeout: 20)
        XCTAssertEqual(name.value as? String, "Evening", "the form lost what was typed")

        app.navigationBars.buttons["Cancel"].firstMatch.tap()
        let status = app.staticTexts["run.status"]
        require(status, "the run's result, once the form has gone", timeout: 20, in: app)
        XCTAssertEqual(status.label, "Stopped")
    }

    /// UI-30: a second tap on Save, while the form was leaving, made the same skill twice.
    @MainActor
    func testSaveTappedTwiceMakesOneSkill() {
        let app = launch()
        open("Skills", in: app)
        require(app.buttons["skills.new"], "New skill", in: app)
        app.buttons["skills.new"].tap()
        let name = app.textFields["skill.edit.name"]
        require(name, "the form", in: app)
        name.tap()
        name.typeText("Evening")
        let phrase = app.textFields["skill.edit.trigger.0"]
        phrase.tap()
        phrase.typeText("good evening")
        app.navigationBars.buttons["Save"].firstMatch.doubleTap()
        require(app.buttons["skills.row.evening"], "the new skill", in: app)
        XCTAssertFalse(app.buttons["skills.row.evening-2"].waitForExistence(timeout: 2), "the skill was saved twice")
    }

    /// UI-22: a rule that could not be saved stood there as if it were, and the old one was back
    /// at the next launch.
    @MainActor
    func testARuleThatIsNotSavedSaysSo() {
        let app = launch("-jarvis-seed-unreadable-rules")
        open("Control", in: app)
        let rule = app.switches["rules.firstUse"].firstMatch
        require(rule, "a rule", in: app)
        for _ in 0..<5 where !rule.isHittable { app.swipeUp() }
        rule.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        require(app.descendants(matching: .any)["rules.unsaved"].firstMatch, "why it is not saved", in: app)
        open("Apps", in: app)
        require(app.descendants(matching: .any)["rules.unsaved"].firstMatch, "the same beside the other rules", in: app)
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

        // To Activity and back: its button is in reach although the keyboard is up.
        app.buttons["ask.history"].tap()
        require(app.staticTexts["activity.title"], "Activity", in: app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        require(field, "the request, back on Ask", in: app)
        XCTAssertEqual(field.value as? String, corrected, "the correction is gone")
    }

    /// The keyboard covers the tab bar, and Return starts the task: without a way to put it away
    /// the owner was held on Ask.
    @MainActor
    func testADragOnAskPutsTheKeyboardAway() {
        let app = launch()
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        composer.tap()
        let keyboard = app.keyboards.firstMatch
        require(keyboard, "the keyboard", in: app)
        let top = app.staticTexts["ask.prompt"]
        top.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.05, thenDragTo: top.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 4)))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5), "the keyboard stayed")
        XCTAssertTrue(app.tabBars.buttons["Skills"].isHittable, "the tabs are still covered")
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
