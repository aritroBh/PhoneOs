import XCTest

/// Connections: what Jarvis may do without the screen. With a phone in memory
/// (`NativeToolsDemo`): iOS asks nothing, says yes to every group but Contacts, and nothing of
/// the simulator's is read or changed.
final class ConnectionsUITests: ConnectionsTestCase {
    /// Nothing is on at first. With Calendar on the task is one call to it: the owner is asked
    /// about the event, then about working in Calendar at all.
    @MainActor
    func testAnEventIsAddedOnceCalendarIsOn() {
        let app = launch()
        let before = run("Add dinner with Sam on Friday at 7", in: app)
        XCTAssertFalse(before.said.contains("Added to the calendar"), before.said)
        XCTAssertEqual(before.asked, [], "a tool that is off was asked about")

        openConnections(in: app)
        for group in ["calendar", "reminders", "contacts", "alarms", "music", "location", "device", "shortcuts"] {
            XCTAssertEqual(switchOf(group, in: app).value as? String, "0", "\(group) is on before anyone touched it")
        }
        XCTAssertEqual(element("connections.calendar.permission", in: app).label, "iOS asks you when you turn this on.")
        touchSwitch("calendar", in: app)
        waitForSwitch("calendar", at: "1", in: app)
        XCTAssertEqual(element("connections.calendar.permission", in: app).label, "iOS allows this.")

        let after = run("Add dinner with Sam on Friday at 7", in: app)
        XCTAssertTrue(after.said.contains("Added to the calendar") && after.said.contains("Dinner with Sam"), after.said)
        XCTAssertEqual(after.asked, ["Add this event to your calendar?", "Let Jarvis act in Calendar?"])
    }

    /// iOS says no: the switch goes back, with the reason and the way to Settings.
    @MainActor
    func testARefusedPermissionLeavesTheSwitchOff() {
        let app = launch()
        openConnections(in: app)
        touchSwitch("contacts", in: app)
        let notice = element("connections.contacts.notice", in: app)
        require(notice, "why Contacts stays off", in: app)
        XCTAssertTrue(notice.label.contains("Allow it in Settings"), notice.label)
        XCTAssertEqual(switchOf("contacts", in: app).value as? String, "0")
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
        XCTAssertEqual(switchOf("reminders", in: app).value as? String, "1")
        XCTAssertFalse(element("connections.calendar.notice", in: app).exists, "Calendar is allowed and says something is wrong")

        tap("connections.location.askAgain", in: app)
        XCTAssertTrue(element("connections.location.notice", in: app).waitForNonExistence(timeout: 10), "Location still says that iOS wants to ask")
    }

    /// A Shortcut is added to the list, tried once, and run by a task after one question; its
    /// answer comes back through iOS, by the link of that run. One that is not on the list does
    /// not exist for Jarvis.
    @MainActor
    func testOnlyAListedShortcutRuns() {
        let app = launch()
        openConnections(in: app)
        touchSwitch("shortcuts", in: app)
        waitForSwitch("shortcuts", at: "1", in: app)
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

        let refused = run("Run my Movie night shortcut", in: app)
        XCTAssertFalse(refused.said.contains("Its answer"), refused.said)
        XCTAssertEqual(refused.asked, [], "a Shortcut that is not listed was asked about")
        let listed = run("Run my Log water shortcut", in: app)
        XCTAssertTrue(listed.said.contains("Its answer: 250 ml"), listed.said)
        XCTAssertEqual(listed.asked, ["Run the Shortcut “Log water”?"])
    }

    /// iOS does not confirm that it is the owner: the form stays, with the reason and all that was
    /// typed.
    @MainActor
    func testAShortcutThatIsRefusedStaysInItsForm() {
        let app = launch(["-jarvis-owner-refuses"])
        openConnections(in: app)
        touchSwitch("shortcuts", in: app)
        waitForSwitch("shortcuts", at: "1", in: app)
        tap("connections.addShortcut", in: app)
        let name = app.textFields["shortcut.edit.name"]
        require(name, "the field for the name", in: app)
        name.tap()
        name.typeText("Log water\n")
        app.navigationBars.buttons["Save"].firstMatch.tap()
        require(element("settings.refused", in: app), "why the Shortcut is not listed", in: app)
        XCTAssertEqual(name.value as? String, "Log water", "what was typed is gone")
        app.navigationBars.buttons["Cancel"].firstMatch.tap()
        XCTAssertFalse(app.buttons["connections.shortcut.0"].firstMatch.waitForExistence(timeout: 3), "it was listed all the same")
    }

    /// Links that another app could open, in the scheme Jarvis registers: none of them starts
    /// anything.
    @MainActor
    func testALinkFromOutsideDoesNothing() {
        let app = launch()
        openTab("Ask", in: app)
        require(app.textFields["ask.composer"], "the composer", in: app)
        let token = String(repeating: "0123456789abcdef", count: 4)
        for link in ["jarvis-return://shortcut/\(token)/ran?result=done", "jarvis-return://ask?task=Turn%20off%20Wi-Fi", "jarvis-return://type"] {
            openFromOutside(link, in: app)
            XCTAssertFalse(element("run.status", in: app).waitForExistence(timeout: 3), "\(link) started something")
            XCTAssertFalse(app.buttons["confirm.approve"].exists, "\(link) brought a question up")
            XCTAssertTrue(app.textFields["ask.composer"].isHittable, "\(link) changed the screen")
        }
    }

    /// Opens `link` from the Home Screen, as another app would. iOS may ask first whether Jarvis
    /// may open it.
    @MainActor
    private func openFromOutside(_ link: String, in app: XCUIApplication) {
        XCUIDevice.shared.press(.home)
        let left = Date().addingTimeInterval(10)
        while app.state == .runningForeground, Date() < left { RunLoop.current.run(until: Date().addingTimeInterval(0.1)) }
        XCTAssertNotEqual(app.state, .runningForeground, "Jarvis stayed in front")
        XCUIDevice.shared.system.open(URL(string: link)!)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"].firstMatch
        let opened = Date().addingTimeInterval(20)
        while app.state != .runningForeground, Date() < opened {
            if allow.waitForExistence(timeout: 1) { allow.tap() }
        }
        XCTAssertEqual(app.state, .runningForeground, "\(link) did not bring Jarvis to the front")
    }

    /// Alarms Jarvis set are listed under their switch, where the owner can cancel them.
    @MainActor
    func testTheOwnerCancelsAnAlarmOfJarvis() {
        let app = launch()
        openConnections(in: app)
        touchSwitch("alarms", in: app)
        waitForSwitch("alarms", at: "1", in: app)
        let set = run("Call timer_set: length=00:45:00; title=Bread", in: app)
        XCTAssertTrue(set.said.contains("Timer started: 45 minutes"), set.said)

        openConnections(in: app)
        let alarm = element("connections.alarm.0", in: app)
        require(alarm, "the timer in the list", in: app)
        XCTAssertTrue(alarm.label.contains("Bread") && alarm.label.contains("Timer, rings on"), alarm.label)
        tap("connections.alarm.0.cancel", in: app)
        XCTAssertTrue(alarm.waitForNonExistence(timeout: 10), "the timer is still listed")
    }
}
