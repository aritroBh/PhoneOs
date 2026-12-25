import CoreLocation
import XCTest

/// The native tools on the simulator's own calendar, reminders, alarms, contacts, location and
/// Shortcuts, through the adapters a phone uses (`-jarvis-real-connections`). What this measures
/// is iOS: that its question comes up when a switch is turned and at no other time, and that what
/// a task saves is really there afterwards. (`ConnectionsUITests` checks Jarvis itself, with a
/// phone in memory.)
final class RealToolsProbeTests: ConnectionsTestCase {
    private static let springboardId = "com.apple.springboard"
    private static let shortcutsId = "com.apple.shortcuts"

    /// On a slow Mac with iOS 27 the calendar's eleven tasks were not through after three minutes.
    override func setUpWithError() throws {
        try super.setUpWithError()
        executionTimeAllowance = 480
    }

    /// `resource`: its permission is forgotten first, so that iOS has to ask.
    @MainActor
    private func launchReal(forgetting resource: XCUIProtectedResource? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        if let resource { app.resetAuthorizationStatus(for: resource) }
        return launch(["-jarvis-real-connections"])
    }

    /// Turns `group` on and answers iOS's question, if there is one, with yes. Before the touch
    /// there must be no question.
    @MainActor
    private func allow(_ group: String, in app: XCUIApplication, line: UInt = #line) {
        openConnections(in: app, line: line)
        let springboard = XCUIApplication(bundleIdentifier: Self.springboardId)
        XCTAssertFalse(springboard.alerts.firstMatch.exists, "iOS asks before the switch was touched", line: line)
        touchSwitch(group, in: app, line: line)
        // The words of the button that allows, by framework and iOS version.
        let yes = springboard.buttons.matching(NSPredicate(
            format: "label IN {'Allow Full Access', 'Allow While Using App', 'Allow', 'Continue', 'OK'}"
        )).firstMatch
        if yes.waitForExistence(timeout: 15) {
            let question = springboard.alerts.firstMatch.label
            record("question-\(group)", question + "\n\n" + springboard.debugDescription)
            yes.tap()
            // Contacts asks a second time: which ones.
            let all = XCUIApplication(bundleIdentifier: "com.apple.ContactsUI.LimitedAccessPromptView")
                .buttons.matching(NSPredicate(format: "label BEGINSWITH 'Share All' OR label BEGINSWITH 'Allow Full'")).firstMatch
            if group == "contacts", all.waitForExistence(timeout: 15) { all.tap() }
        } else if app.buttons["connections.\(group).settings"].firstMatch.exists {
            allowInSettings(group, in: app, line: line)
        }
        waitForSwitch(group, at: "1", in: app, line: line)
    }

    /// iOS said no without asking. The iOS 27 simulator does that with alarms (run 51694659042;
    /// others report the same, developer.apple.com/forums/thread/849449). The way Jarvis shows then
    /// leads through Settings; iOS may end the app when a permission changes there.
    @MainActor
    private func allowInSettings(_ group: String, in app: XCUIApplication, line: UInt) {
        tap("connections.\(group).settings", in: app, line: line)
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        // "Alarms", or whatever iOS adds to it.
        let toggle = settings.switches.matching(NSPredicate(format: "label CONTAINS[c] %@", String(group.dropLast()))).firstMatch
        let isThere = toggle.waitForExistence(timeout: 20)
        record("settings-\(group)", settings.debugDescription)
        XCTAssertTrue(isThere, "Settings has no switch for \(group)", line: line)
        // The switch stands at the row's right end.
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        app.launch()
        openConnections(in: app, line: line)
        touchSwitch(group, in: app, line: line)
    }

    /// Keeps what iOS showed, for whoever reads the run.
    @MainActor
    private func record(_ name: String, _ text: String) {
        let note = XCTAttachment(string: text)
        note.name = "real-tools-\(name).txt"
        note.lifetime = .keepAlways
        add(note)
    }

    private static let gregorian = Calendar(identifier: .gregorian)

    private static func day(_ date: Date) -> String {
        let parts = gregorian.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    private static func daysAhead(_ days: Int) -> Date { gregorian.date(byAdding: .day, value: days, to: Date()) ?? Date() }

    /// The Friday the demo's scripted model takes: the next one after today.
    private static var friday: String {
        day((1...7).map(daysAhead).first { gregorian.component(.weekday, from: $0) == 6 } ?? Date())
    }

    @MainActor
    func testCalendar() {
        let app = launchReal(forgetting: .calendar)
        allow("calendar", in: app)
        let friday = Self.friday

        let added = run("Add dinner with Sam on Friday at 7", in: app)
        XCTAssertTrue(added.said.contains("Added to the calendar") && added.said.contains("\(friday)T19:00 to 20:00"), added.said)
        // A second look, by another way: the event is found where it was put, and not put twice.
        let twice = run("Add dinner with Sam on Friday at 7", in: app)
        XCTAssertTrue(twice.said.contains("this event is there already"), twice.said)
        let found = run("Call calendar_find: from=\(friday)", in: app)
        XCTAssertTrue(found.said.contains("Dinner with Sam"), found.said)

        // A whole day, which EventKit ends within its last day.
        let day = Self.day(Self.daysAhead(9))
        let whole = run("Call calendar_add: title=Day off; day=\(day)", in: app)
        XCTAssertTrue(whole.said.contains("Added to the calendar") && whole.said.contains("all day"), whole.said)
        let next = run("Call calendar_find: from=\(Self.day(Self.daysAhead(10)))", in: app)
        XCTAssertFalse(next.said.contains("Day off"), "a day off reaches into the next day: \(next.said)")

        for (title, on) in [("Dinner with Sam", friday), ("Day off", day)] {
            let deleted = run("Call calendar_delete: title=\(title); day=\(on)", in: app)
            XCTAssertTrue(deleted.said.contains("Deleted from the calendar"), deleted.said)
            XCTAssertTrue(deleted.asked.contains("Delete this event from your calendar?"), "\(deleted.asked)")
            let gone = run("Call calendar_find: from=\(on)", in: app)
            XCTAssertFalse(gone.said.contains(title), gone.said)
        }
    }

    @MainActor
    func testReminders() {
        let app = launchReal(forgetting: .reminders)
        allow("reminders", in: app)
        let day = Self.day(Self.daysAhead(2))
        for call in ["Call reminders_add: title=Water the plants; day=\(day)", "Call reminders_add: title=Call the plumber; due=\(day)T09:30"] {
            let added = run(call, in: app)
            XCTAssertTrue(added.said.contains("Added: “"), added.said)
        }
        let open = run("Call reminders_find", in: app)
        XCTAssertTrue(open.said.contains("Water the plants") && open.said.contains("\(day)T09:30"), open.said)
        for title in ["Water the plants", "Call the plumber"] {
            let done = run("Call reminders_done: title=\(title)", in: app)
            XCTAssertTrue(done.said.contains("Marked as done"), done.said)
        }
        let left = run("Call reminders_find", in: app)
        XCTAssertFalse(left.said.contains("Water the plants"), left.said)
    }

    /// (A permission for alarms cannot be forgotten: on a simulator that was used before, iOS does
    /// not ask again.)
    @MainActor
    func testAlarms() {
        let app = launchReal()
        allow("alarms", in: app)
        let day = Self.day(Self.daysAhead(1))
        let once = run("Call alarm_set: time=\(day)T07:00; title=Gym", in: app)
        XCTAssertTrue(once.said.contains("Alarm set") && once.said.contains("\(day)T07:00"), once.said)
        // (Weekdays would be refused on a Friday, for the Saturday that follows.)
        let often = run("Call alarm_set: time=\(day)T06:30; title=Work; repeats=daily", in: app)
        XCTAssertTrue(often.said.contains("every day at 06:30"), often.said)
        let timer = run("Call timer_set: length=00:50:00; title=Bread", in: app)
        XCTAssertTrue(timer.said.contains("Timer started"), timer.said)
        // iOS has all three, by its own list.
        let list = run("Call alarms_list", in: app)
        XCTAssertTrue(["Gym", "Work", "Bread"].allSatisfy(list.said.contains), list.said)
        let onlyOne = run("Call alarm_cancel: title=Work", in: app)
        XCTAssertTrue(onlyOne.said.contains("one ring cannot be left out"), onlyOne.said)
        for call in ["title=Gym", "title=Work; repeats=daily", "title=Bread"] {
            let cancelled = run("Call alarm_cancel: \(call)", in: app)
            XCTAssertTrue(cancelled.said.contains("Cancelled"), cancelled.said)
        }
        let none = run("Call alarms_list", in: app)
        XCTAssertTrue(none.said.contains("Jarvis has set no alarms or timers"), none.said)
    }

    /// The simulator comes with six people in its contacts.
    @MainActor
    func testContacts() {
        let app = launchReal(forgetting: .contacts)
        allow("contacts", in: app)
        let kate = run("Call contacts_find: name=Kate Bell", in: app)
        XCTAssertTrue(kate.said.contains("Kate Bell") && kate.said.contains("555"), kate.said)
        let nobody = run("Call contacts_find: name=Zoe Nobody", in: app)
        XCTAssertTrue(nobody.said.contains("Nobody in the contacts is called"), nobody.said)
    }

    /// The place comes from the test. Its name comes from Apple's servers, so only the
    /// coordinates are checked.
    @MainActor
    func testLocationAndDevice() {
        XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: 48.13743, longitude: 11.57549))
        let app = launchReal(forgetting: .location)
        allow("location", in: app)
        let place = run("Call location_now: coordinates=true", in: app)
        XCTAssertTrue(place.said.contains("48.137") && place.said.contains("11.575"), place.said)
        record("place", place.said)

        allow("device", in: app)
        let device = run("Call device_status", in: app)
        XCTAssertTrue(device.said.contains("Low Power Mode off") && device.said.contains("GB free"), device.said)
    }

    // MARK: - The Shortcuts app

    /// That the answer of a real Shortcut finds the way back to Jarvis, by a touch on "Run once to
    /// test" and in a task; what comes back for a name Shortcuts does not know; and whether iOS
    /// asks on the way when XCUITest opens the link, as Jarvis's runner does behind another app.
    @MainActor
    func testShortcuts() throws {
        let name = try makeShortcut()
        let app = launchReal()
        allow("shortcuts", in: app)
        let ran = runOnce(name, in: app)
        XCTAssertTrue(ran.contains("It ran"), ran)
        app.navigationBars.buttons["Save"].firstMatch.tap()
        let task = run("Run my \(name) shortcut", in: app)
        XCTAssertTrue(task.said.contains("“\(name)” ran"), task.said)
        XCTAssertEqual(task.asked, ["Run the Shortcut “\(name)”?"])

        // The token is none of Jarvis's: that Jarvis comes to the front is all that may happen.
        let token = String(repeating: "0123456789abcdef", count: 4)
        let link = "shortcuts://x-callback-url/run-shortcut?name=\(name.replacingOccurrences(of: " ", with: "%20"))"
            + "&x-success=jarvis-return%3A%2F%2Fshortcut%2F\(token)%2Fran"
        XCUIDevice.shared.press(.home)
        XCUIDevice.shared.system.open(try XCTUnwrap(URL(string: link)))
        let left = Date().addingTimeInterval(10)
        while app.state == .runningForeground, Date() < left { RunLoop.current.run(until: Date().addingTimeInterval(0.1)) }
        follow("from-behind") { app.state == .runningForeground }
        XCTAssertEqual(app.state, .runningForeground, "the way back did not lead to Jarvis")
        XCTAssertFalse(element("run.status", in: app).waitForExistence(timeout: 3), "the link started something")

        openConnections(in: app)
        let unknown = runOnce("Not in Shortcuts", in: app)
        XCTAssertFalse(unknown.contains("It ran"), unknown)
    }

    /// Makes an empty Shortcut in the Shortcuts app and returns the name Shortcuts gave it.
    @MainActor
    private func makeShortcut() throws -> String {
        let shortcuts = XCUIApplication(bundleIdentifier: Self.shortcutsId)
        shortcuts.launch()
        // The first launch shows what is new.
        let welcome = shortcuts.buttons.matching(NSPredicate(format: "label IN {'Continue', 'Get Started', 'Not Now'}")).firstMatch
        if welcome.waitForExistence(timeout: 10) { welcome.tap() }
        // The button that makes one may be called the same.
        let named = shortcuts.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'New Shortcut'"))
        let before = named.count
        // Apple's own link for it (Shortcuts User Guide, "Create a new shortcut using a URL scheme").
        XCUIDevice.shared.system.open(URL(string: "shortcuts://create-shortcut")!)
        let done = shortcuts.buttons["Done"].firstMatch
        follow("shortcuts-create") { done.exists }
        record("shortcuts-editor", shortcuts.debugDescription)
        guard done.exists else { throw XCTSkip("no new Shortcut opened, so nothing was measured (see the recorded screen)") }
        done.tap()
        let kept = Date().addingTimeInterval(10)
        while done.exists || named.count <= before, Date() < kept { RunLoop.current.run(until: Date().addingTimeInterval(0.5)) }
        record("shortcuts-library", shortcuts.debugDescription)
        guard named.count > before else { throw XCTSkip("the new Shortcut was not kept, so nothing was measured (see the recorded screen)") }
        // Beside its name the library says how many actions it has.
        return named.firstMatch.label.split(whereSeparator: { ",\n".contains($0) }).first.map(String.init) ?? "New Shortcut"
    }

    /// Fills in the form for `name`, touches "Run once to test" and returns how Jarvis says that it
    /// went ("no answer" when it says nothing within a minute).
    @MainActor
    private func runOnce(_ name: String, in app: XCUIApplication, line: UInt = #line) -> String {
        tap("connections.addShortcut", in: app, line: line)
        let field = app.textFields["shortcut.edit.name"]
        require(field, "the field for the name", in: app, line: line)
        field.tap()
        field.typeText(name + "\n")
        tap("shortcut.test", in: app, line: line)
        let result = element("shortcut.test.result", in: app)
        follow(name) { app.state == .runningForeground && result.exists }
        if app.state != .runningForeground { app.activate() }
        let said = result.waitForExistence(timeout: 5) ? result.label : "no answer"
        record("\(name)-result", said)
        return said
    }

    /// Goes on with whatever iOS or Shortcuts asks on the way, until `isDone` or a minute has
    /// passed, and keeps what was asked.
    @MainActor
    private func follow(_ what: String, until isDone: () -> Bool) {
        let shortcuts = XCUIApplication(bundleIdentifier: Self.shortcutsId)
        let alerts = [XCUIApplication(bundleIdentifier: Self.springboardId), shortcuts].map { $0.alerts.firstMatch }
        var asked: [String] = []
        let end = Date().addingTimeInterval(60)
        while !isDone(), Date() < end {
            for alert in alerts where alert.exists {
                asked.append(alert.debugDescription)
                // The one that goes on stands last: "Cancel", "Open".
                let buttons = alert.buttons
                if buttons.count > 0 { buttons.element(boundBy: buttons.count - 1).tap() }
            }
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        }
        if !isDone() { asked.append("not there after a minute; Shortcuts shows:\n" + shortcuts.debugDescription) }
        record("\(what)-asked", asked.isEmpty ? "nothing was asked" : asked.joined(separator: "\n\n"))
    }
}
