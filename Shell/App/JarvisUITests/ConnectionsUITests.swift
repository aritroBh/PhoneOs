import XCTest

/// Connections: what Jarvis may do without the screen. In playground mode with a phone in
/// memory (`NativeToolsDemo`): iOS asks nothing, says yes to every group but Contacts, and
/// nothing of the simulator's is read or changed.
final class ConnectionsUITests: QATestCase {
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

    /// Scrolls until `element` can be touched (the screen is about three pages long).
    @MainActor
    private func bringIntoReach(_ element: XCUIElement, in app: XCUIApplication) {
        for _ in 0..<10 where !element.isHittable {
            if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
        }
    }

    @MainActor
    private func tap(_ identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let button = app.buttons[identifier].firstMatch
        require(button, identifier, in: app, line: line)
        bringIntoReach(button, in: app)
        button.tap()
    }

    @MainActor
    private func openConnections(in app: XCUIApplication) {
        openTab("Control", in: app)
        tap("control.connections", in: app)
        require(app.staticTexts["connections.title"], "the Connections screen", in: app)
    }

    /// Touches the switch of `group` and waits until it stands at `wanted` ("1" is on).
    @MainActor
    private func turn(_ group: String, to wanted: String, in app: XCUIApplication, line: UInt = #line) {
        let toggle = app.switches["connections.\(group)"].firstMatch
        require(toggle, "the switch of \(group)", in: app, line: line)
        bringIntoReach(toggle, in: app)
        // The switch stands at the row's right end; a touch on its name does not move it.
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let there = app.switches.matching(NSPredicate(format: "identifier == %@ AND value == %@", "connections.\(group)", wanted)).firstMatch
        require(there, "\(group) at \(wanted)", in: app, line: line)
    }

    @MainActor
    private func ask(_ task: String, in app: XCUIApplication) {
        openTab("Ask", in: app)
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        composer.tap()
        composer.typeText(task)
        app.buttons["ask.send"].tap()
    }

    /// Approves the question whose title contains `text`.
    @MainActor
    private func approve(_ text: String, in app: XCUIApplication, line: UInt = #line) {
        let title = app.staticTexts.matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "confirm.title", text)).firstMatch
        require(title, "the question \"\(text)\"", timeout: 30, in: app, line: line)
        requireEnabled(app.buttons["confirm.approve"], "Approve", in: app, line: line)
        app.buttons["confirm.approve"].tap()
    }

    /// Waits for the end of the run and returns what it says.
    @MainActor
    private func result(in app: XCUIApplication, line: UInt = #line) -> String {
        let result = element("run.result", in: app)
        require(result, "the run's result", timeout: 30, in: app, line: line)
        return result.label
    }

    /// Nothing is on at first. Calendar is turned on, and the task is one call to it: the owner
    /// is asked about the event, then about working in Calendar at all.
    @MainActor
    func testAnEventIsAddedOnceCalendarIsOn() {
        let app = launch()
        openConnections(in: app)
        for group in ["calendar", "reminders", "contacts", "alarms", "music", "location", "device", "shortcuts"] {
            XCTAssertEqual(app.switches["connections.\(group)"].firstMatch.value as? String, "0", "\(group) is on before anyone touched it")
        }
        turn("calendar", to: "1", in: app)

        ask("Add dinner with Sam on Friday at 7", in: app)
        approve("Add this event to your calendar?", in: app)
        approve("Calendar", in: app)
        let said = result(in: app)
        XCTAssertTrue(said.contains("Added to the calendar") && said.contains("Dinner with Sam"), said)
    }

    /// With the group off the same task finds no tool, and nobody is asked anything.
    @MainActor
    func testWithCalendarOffThereIsNoTool() {
        let app = launch()
        ask("Add dinner with Sam on Friday at 7", in: app)
        let said = result(in: app)
        XCTAssertFalse(said.contains("Added to the calendar"), said)
        XCTAssertFalse(app.buttons["confirm.approve"].exists, "a question came up")
    }

    /// iOS says no: the switch goes back, with the reason and the way to Settings.
    @MainActor
    func testARefusedPermissionLeavesTheSwitchOff() {
        let app = launch()
        openConnections(in: app)
        let toggle = app.switches["connections.contacts"].firstMatch
        require(toggle, "the switch of Contacts", in: app)
        bringIntoReach(toggle, in: app)
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let notice = element("connections.contacts.notice", in: app)
        require(notice, "why Contacts stays off", in: app)
        XCTAssertTrue(notice.label.contains("Allow it in Settings"), notice.label)
        XCTAssertEqual(app.switches["connections.contacts"].firstMatch.value as? String, "0")
        require(app.buttons["connections.contacts.settings"], "the way to Settings", in: app)
    }

    /// After some use: a permission taken away in Settings shows although the switch is on, and
    /// one that has run out can be asked for again.
    @MainActor
    func testAPermissionTakenAwayShows() {
        let app = launch(["-jarvis-seed-connections"])
        openConnections(in: app)
        let taken = element("connections.reminders.notice", in: app)
        require(taken, "what is wrong with Reminders", in: app)
        XCTAssertTrue(taken.label.contains("Switched off for Jarvis in Settings"), taken.label)
        XCTAssertEqual(app.switches["connections.reminders"].firstMatch.value as? String, "1")
        XCTAssertFalse(element("connections.calendar.notice", in: app).exists, "Calendar is allowed and says something is wrong")

        tap("connections.location.askAgain", in: app)
        XCTAssertTrue(element("connections.location.notice", in: app).waitForNonExistence(timeout: 10), "Location still says that iOS wants to ask")
    }

    /// A Shortcut is added to the list, tried once, and run by a task after one question. One
    /// that is not on the list does not exist for Jarvis.
    @MainActor
    func testOnlyAListedShortcutRuns() {
        let app = launch()
        openConnections(in: app)
        turn("shortcuts", to: "1", in: app)
        tap("connections.addShortcut", in: app)
        let name = app.textFields["shortcut.edit.name"]
        require(name, "the field for the name", in: app)
        name.tap()
        name.typeText("Log water\n")
        tap("shortcut.test", in: app)
        let tried = element("shortcut.test.result", in: app)
        require(tried, "how the test went", in: app)
        XCTAssertTrue(tried.label.contains("It ran. Its answer: 250 ml"), tried.label)
        app.navigationBars.buttons["Save"].firstMatch.tap()
        let row = app.buttons["connections.shortcut.0"].firstMatch
        require(row, "the Shortcut in the list", in: app)
        XCTAssertTrue(row.label.contains("Log water") && row.label.contains("Asks every time"), row.label)

        ask("Run my Movie night shortcut", in: app)
        let refused = result(in: app)
        XCTAssertFalse(refused.contains("ran"), refused)
        XCTAssertFalse(app.buttons["confirm.approve"].exists, "a Shortcut that is not listed was asked about")
        app.buttons["run.newTask"].tap()

        ask("Run my Log water shortcut", in: app)
        approve("Run the Shortcut “Log water”?", in: app)
        XCTAssertTrue(result(in: app).contains("Its answer: 250 ml"), result(in: app))
    }
}
