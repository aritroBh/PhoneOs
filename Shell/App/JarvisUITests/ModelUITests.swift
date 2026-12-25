import XCTest

/// The on-device model screen, and what happens to a task without a model. In playground mode:
/// two small files that are downloaded, checked, stored and opened like real models, with the
/// network and the engine played (`ScriptedModels`).
final class ModelUITests: QATestCase {
    private let first = "test-model-one"
    private let second = "test-model-two"

    @MainActor
    private func launch(_ arguments: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset"] + arguments
        app.launch()
        return app
    }

    @MainActor
    private func openTab(_ title: String, in app: XCUIApplication) {
        let inBar = app.tabBars.buttons[title]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons[title].firstMatch).tap()
    }

    @MainActor
    private func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    /// Scrolls until the button can be touched (the screen is about three pages long), then
    /// touches it.
    @MainActor
    private func tap(_ identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let button = app.buttons[identifier].firstMatch
        require(button, identifier, in: app, line: line)
        for _ in 0..<8 where !button.isHittable {
            if button.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
        }
        button.tap()
    }

    /// Waits until the state line of `model` contains `text`.
    @MainActor
    private func waitForState(_ text: String, of model: String, in app: XCUIApplication, line: UInt = #line) {
        let state = app.staticTexts.matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "model.state.\(model)", text)).firstMatch
        // A download takes about 2 s; the rest is a slow simulator.
        require(state, "\"\(text)\" for \(model)", timeout: 45, in: app, line: line)
    }

    @MainActor
    private func openModels(in app: XCUIApplication) {
        openTab("Control", in: app)
        tap("control.model", in: app)
        require(app.staticTexts["model.title"], "the model screen", in: app)
    }

    @MainActor
    func testInstallChooseTryAndDelete() {
        let app = launch()
        openModels(in: app)
        XCTAssertTrue(element("model.inUse", in: app).label.contains("Not ready"), element("model.inUse", in: app).label)

        // The first model that is installed is the one in use.
        tap("model.download.\(first)", in: app)
        waitForState("Installed", of: first, in: app)
        require(element("model.chosen.\(first)", in: app), "the first model in use", in: app)
        // The second is not, until it is chosen.
        tap("model.download.\(second)", in: app)
        waitForState("Installed", of: second, in: app)
        XCTAssertFalse(element("model.chosen.\(second)", in: app).exists, "a second model was chosen without a touch")
        tap("model.use.\(second)", in: app)
        require(element("model.chosen.\(second)", in: app), "the second model in use", in: app)
        XCTAssertTrue(element("model.chosen.\(first)", in: app).waitForNonExistence(timeout: 5), "two models are in use")

        tap("model.try", in: app)
        let result = element("model.try.result", in: app)
        require(result, "the reply to Try it", timeout: 20, in: app)
        XCTAssertTrue(result.label.contains("Replied in"), result.label)

        // Deleting asks first; without the model in use nothing can run.
        tap("model.delete.\(second)", in: app)
        let delete = app.buttons["Delete"].firstMatch
        require(delete, "the question before deleting", in: app)
        delete.tap()
        waitForState("Not installed", of: second, in: app)
        require(app.buttons["model.use.\(first)"], "the other model to choose", in: app)
        XCTAssertTrue(element("model.inUse", in: app).label.contains("Not ready"), element("model.inUse", in: app).label)
    }

    @MainActor
    func testPauseContinueAndCancel() {
        // A download of about 30 s, so that it can be stopped on the way.
        let app = launch(["-jarvis-demo-slow"])
        openModels(in: app)
        tap("model.download.\(first)", in: app)
        waitForState("Downloading", of: first, in: app)
        tap("model.pause.\(first)", in: app)
        waitForState("Paused", of: first, in: app)
        tap("model.download.\(first)", in: app) // reads "Continue"
        waitForState("Downloading", of: first, in: app)
        tap("model.cancel.\(first)", in: app)
        waitForState("Not installed", of: first, in: app)
    }

    @MainActor
    func testMobileDataIsAskedForWithTheSize() {
        let app = launch(["-jarvis-model-mobile-data"])
        openModels(in: app)
        tap("model.download.\(first)", in: app)
        let question = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "1 MB to download")).firstMatch
        require(question, "the question with the size", in: app)
        // (Before, this button only closed the question, and the row went on reading "Not
        // installed": nothing waited for the Wi-Fi.)
        app.buttons["Wait for Wi-Fi"].firstMatch.tap()
        waitForState("Waiting for Wi-Fi", of: first, in: app)

        tap("model.download.\(first)", in: app) // reads "Use mobile data"
        require(app.buttons["Download now"].firstMatch, "the question again", in: app)
        app.buttons["Download now"].firstMatch.tap()
        waitForState("Installed", of: first, in: app)
    }

    /// A model that iOS does not give Jarvis the memory for is shown with that reason, not
    /// offered.
    @MainActor
    func testAModelThatDoesNotFitIsNotOffered() {
        let app = launch(["-jarvis-model-little-memory"])
        openModels(in: app)
        let why = element("model.obstacle.\(first)", in: app)
        require(why, "why it cannot run", in: app)
        XCTAssertTrue(why.label.contains("It needs 700 MB of memory, and iOS leaves Jarvis 650 MB for a model."), why.label)
        XCTAssertFalse(app.buttons["model.download.\(first)"].exists, "a model that cannot run is offered")
        let note = element("model.memory", in: app)
        require(note, "how much memory this installation gets", in: app)
        XCTAssertTrue(note.label.contains("at most 1.0 GB of memory as it is installed now"), note.label)
    }

    /// Without a model a task is refused before anything happens, with one sentence and the
    /// button that leads to one; with a model it starts. (Before: "No model is installed yet.
    /// Choose one in Control, On-device model.", without a button. The setup's look says it now,
    /// together with whatever else is missing.)
    @MainActor
    func testATaskWithoutAModelIsRefused() {
        let app = launch(["-jarvis-model-needed"])
        openTab("Ask", in: app)
        tap("ask.suggestion.0", in: app)
        let refusal = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "ask.setup.text", "Your task did not start")).firstMatch
        require(refusal, "the refusal on Ask", in: app)
        XCTAssertTrue(refusal.label.contains("There is no model on this iPhone yet."), refusal.label)
        XCTAssertFalse(app.descendants(matching: .any)["run.status"].exists, "the run view came up")
        XCTAssertFalse(app.buttons["confirm.approve"].exists, "a question came up")

        tap("ask.setup.fix", in: app)
        require(app.staticTexts["model.title"], "the model screen behind the button", in: app)
        tap("model.download.\(first)", in: app)
        waitForState("Installed", of: first, in: app)
        app.buttons["setup.page.done"].tap()
        XCTAssertTrue(element("ask.setup", in: app).waitForNonExistence(timeout: 10), "a notice although nothing is missing")
        tap("ask.suggestion.0", in: app)
        require(app.buttons["confirm.approve"], "the first question of the task", timeout: 20, in: app)
        app.buttons["confirm.decline"].tap()
    }

    /// Apple's model says why it cannot be used; a server is named for what it means.
    @MainActor
    func testAppleModelAndServer() {
        let app = launch()
        openModels(in: app)
        let state = element("model.apple.state", in: app)
        require(state, "the state of Apple's model", in: app)
        XCTAssertTrue(state.label.contains("Apple Intelligence is switched off"), state.label)
        XCTAssertFalse(app.buttons["model.apple.use"].exists, "a model that cannot run is offered")

        XCTAssertFalse(app.textFields["model.server.url"].exists, "the server is shown before it is asked for")
        tap("model.server.toggle", in: app)
        let note = element("model.server.note", in: app)
        require(note, "what a server means", in: app)
        XCTAssertTrue(note.label.contains("leaves this iPhone"), note.label)
        // The address that stands there is this iPhone's own; one in the network is not encrypted.
        let warning = element("model.server.url.warning", in: app)
        XCTAssertFalse(warning.exists, "a warning about this iPhone's own address")
        let address = app.textFields["model.server.url"]
        address.tap()
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 40) + "http://192.168.1.20:8080")
        require(warning, "the word about an address that is not encrypted", in: app)
        XCTAssertTrue(warning.label.contains("not encrypted"), warning.label)
        tap("model.server.use", in: app)
        XCTAssertTrue(app.buttons["model.server.use"].waitForNonExistence(timeout: 5), "the server was not chosen")
        XCTAssertTrue(element("model.inUse", in: app).label.contains("Runs on a server"), element("model.inUse", in: app).label)
        // Now that it is in use, what is typed counts with a button and not key by key.
        let use = app.buttons["model.server.url.use"]
        XCTAssertFalse(use.exists)
        address.tap()
        address.typeText("1")
        tap("model.server.url.use", in: app)
        XCTAssertTrue(use.waitForNonExistence(timeout: 5), "the new address was not taken")
    }
}
