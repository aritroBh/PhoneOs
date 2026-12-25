import XCTest

/// The steps that the tests of Connections share: the ones with a phone in memory
/// (`ConnectionsUITests`) and those on the simulator's own data (`RealToolsProbeTests`).
class ConnectionsTestCase: QATestCase {
    @MainActor
    func launch(_ arguments: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset"] + arguments
        app.launch()
        return app
    }

    @MainActor
    func openTab(_ title: String, in app: XCUIApplication) {
        let inBar = app.tabBars.buttons[title]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons[title].firstMatch).tap()
    }

    @MainActor
    func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    /// Scrolls until `element` can be touched (the screen is about four pages long). A row that
    /// ends under the tab bar counts as hittable, but the touch goes to the bar (run 51686808243).
    @MainActor
    func bringIntoReach(_ element: XCUIElement, in app: XCUIApplication) {
        let bar = app.tabBars.firstMatch
        func isFree() -> Bool {
            guard element.isHittable else { return false }
            // Behind a sheet the bar takes no touch.
            return !bar.exists || !bar.isHittable || element.frame.midY < bar.frame.minY - 12
        }
        for _ in 0..<12 where !isFree() {
            if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
        }
    }

    @MainActor
    func tap(_ identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let button = app.buttons[identifier].firstMatch
        require(button, identifier, in: app, line: line)
        bringIntoReach(button, in: app)
        button.tap()
    }

    /// Opens the screen anew, at its top.
    @MainActor
    func openConnections(in app: XCUIApplication, line: UInt = #line) {
        openTab("Control", in: app)
        // A second touch on the tab goes back to its first screen.
        if app.staticTexts["connections.title"].exists { openTab("Control", in: app) }
        tap("control.connections", in: app, line: line)
        require(app.staticTexts["connections.title"], "the Connections screen", in: app, line: line)
    }

    @MainActor
    func switchOf(_ group: String, in app: XCUIApplication) -> XCUIElement { app.switches["connections.\(group)"].firstMatch }

    @MainActor
    func touchSwitch(_ group: String, in app: XCUIApplication, line: UInt = #line) {
        let toggle = switchOf(group, in: app)
        require(toggle, "the switch of \(group)", in: app, line: line)
        bringIntoReach(toggle, in: app)
        // The switch stands at the row's right end; a touch on its name does not move it.
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
    }

    /// Waits until the switch of `group` stands at `wanted` ("1" is on).
    @MainActor
    func waitForSwitch(_ group: String, at wanted: String, in app: XCUIApplication, line: UInt = #line) {
        let there = app.switches.matching(NSPredicate(format: "identifier == %@ AND value == %@", "connections.\(group)", wanted)).firstMatch
        require(there, "\(group) at \(wanted)", in: app, line: line)
    }

    /// Asks for `task`, approves whatever comes up, and returns how the run ended and the
    /// questions there were. Goes back to Ask afterwards.
    @MainActor
    func run(_ task: String, in app: XCUIApplication, line: UInt = #line) -> (said: String, asked: [String]) {
        openTab("Ask", in: app)
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app, line: line)
        composer.tap()
        composer.typeText(task)
        app.buttons["ask.send"].tap()

        var asked: [String] = []
        let end = element("run.result", in: app)
        let approve = app.buttons["confirm.approve"].firstMatch
        // A demo run takes seconds; the rest is a slow simulator.
        let deadline = Date().addingTimeInterval(120)
        while !end.exists, Date() < deadline {
            guard approve.waitForExistence(timeout: 1) else { continue }
            let title = app.staticTexts["confirm.title"].firstMatch.label
            asked.append(title)
            requireEnabled(approve, "Approve", in: app, line: line)
            approve.tap()
            // Another question may follow at once: this one has to be gone first.
            _ = app.staticTexts.matching(NSPredicate(format: "identifier == %@ AND label == %@", "confirm.title", title)).firstMatch
                .waitForNonExistence(timeout: 10)
        }
        require(end, "the end of \"\(task)\"", in: app, line: line)
        let said = end.label
        requireEnabled(app.buttons["run.newTask"].firstMatch, "New task", in: app, line: line)
        app.buttons["run.newTask"].firstMatch.tap()
        return (said, asked)
    }
}
