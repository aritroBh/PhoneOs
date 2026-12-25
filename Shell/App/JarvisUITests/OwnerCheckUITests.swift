import XCTest

/// iOS does not confirm the owner (`-jarvis-owner-refuses`): what lets Jarvis or another device do
/// more stays as it was. (Without the argument the playground's phone has no passcode, and every
/// other test shows that everything goes on as before.)
final class OwnerCheckUITests: QATestCase {
    @MainActor
    private func launch(_ arguments: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset", "-jarvis-owner-refuses"] + arguments
        app.launch()
        let inBar = app.tabBars.buttons["Control"]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons["Control"].firstMatch).tap()
        return app
    }

    /// Scrolls until the element can be touched.
    @MainActor
    private func reach(_ element: XCUIElement, _ what: String, in app: XCUIApplication, line: UInt = #line) {
        require(element, what, in: app, line: line)
        for _ in 0..<8 where !element.isHittable {
            if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
        }
    }

    /// The switch itself, at the row's end.
    @MainActor
    private func touch(_ toggle: XCUIElement) {
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
    }

    @MainActor
    private func waitFor(_ toggle: XCUIElement, toBe value: String, line: UInt = #line) {
        let expected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", value), object: toggle)
        XCTAssertEqual(XCTWaiter.wait(for: [expected], timeout: 10), .completed, "the switch is \(toggle.value ?? "nothing")", line: line)
    }

    @MainActor
    func testALooserRuleStaysAndAStricterOneCounts() {
        let app = launch()
        let asksFirst = app.switches["rules.firstUse"].firstMatch
        reach(asksFirst, "Ask the first time in an app", in: app)
        XCTAssertEqual(asksFirst.value as? String, "1")
        touch(asksFirst)
        let why = app.descendants(matching: .any)["settings.refused"].firstMatch
        require(why, "why nothing changed", in: app)
        XCTAssertTrue(why.label.contains("iOS did not confirm that it is you"), why.label)
        // The switch goes back, also for the eye.
        waitFor(asksFirst, toBe: "1")

        let neverPays = app.switches["rules.deny.payment"].firstMatch
        reach(neverPays, "Never pay", in: app)
        XCTAssertEqual(neverPays.value as? String, "0")
        touch(neverPays)
        waitFor(neverPays, toBe: "1")
        // Back is looser again.
        touch(neverPays)
        require(why, "why nothing changed", in: app)
        waitFor(neverPays, toBe: "1")
    }

    /// GAP-16, "Face ID before payments, purchases and account changes": on at once, off with the
    /// check only, and a yes that iOS does not confirm answers nothing.
    @MainActor
    func testAnUnconfirmedYesLeavesTheQuestionOpen() {
        let app = launch()
        let check = app.switches["rules.ownerCheck"].firstMatch
        reach(check, "Face ID before payments", in: app)
        XCTAssertEqual(check.value as? String, "0", "it is on by itself")
        touch(check)
        waitFor(check, toBe: "1")
        XCTAssertFalse(app.switches["rules.ask.payment"].firstMatch.isEnabled, "the question that the check needs can be switched off")
        touch(check)
        require(app.descendants(matching: .any)["settings.refused"].firstMatch, "why it stays on", in: app)
        waitFor(check, toBe: "1")

        let inBar = app.tabBars.buttons["Ask"]
        (inBar.exists ? inBar : app.buttons["Ask"].firstMatch).tap()
        let delete = app.buttons["ask.suggestion.1"].firstMatch
        reach(delete, "Delete my account", in: app)
        delete.tap()
        // The first use of an app is no such question.
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the first-use question", timeout: 30, in: app)
        approve.tap()
        let category = app.descendants(matching: .any)["confirm.category"].firstMatch
        let deletes = expectation(for: NSPredicate(format: "exists == true AND label CONTAINS %@", "Delete"), evaluatedWith: category)
        wait(for: [deletes], timeout: 60)
        requireEnabled(approve, "the question about the account", timeout: 20, in: app)
        approve.tap()
        let why = app.descendants(matching: .any)["confirm.refused"].firstMatch
        require(why, "why the yes did not count", in: app)
        XCTAssertTrue(why.label.contains("iOS did not confirm that it is you"), why.label)
        XCTAssertTrue(approve.isEnabled, "it cannot be tried again")
        app.buttons["confirm.decline"].tap()
        XCTAssertTrue(approve.waitForNonExistence(timeout: 10), "a No needs nobody's face")
    }

    @MainActor
    func testADeviceGoesOnWaitingAndCanBeRemoved() {
        let app = launch("-jarvis-seed-remote-device")
        let row = app.buttons["control.remote"].firstMatch
        reach(row, "the Remote control row", in: app)
        row.tap()
        let confirm = app.buttons["remote.pending.0.confirm"].firstMatch
        require(confirm, "the waiting device", timeout: 20, in: app)
        reach(confirm, "Confirm", in: app)
        confirm.tap()
        let why = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", "iOS did not confirm that it is you")).firstMatch
        require(why, "why it was not let in", in: app)
        XCTAssertTrue(confirm.exists && !app.descendants(matching: .any)["remote.device.0"].exists, "the device was let in")
        let remove = app.buttons["remote.pending.0.remove"].firstMatch
        reach(remove, "Remove", in: app)
        remove.tap()
        XCTAssertTrue(confirm.waitForNonExistence(timeout: 10), "removing a device needs nobody")
    }
}
