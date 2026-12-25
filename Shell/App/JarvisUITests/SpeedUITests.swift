import XCTest
import JarvisKit

/// How quick Jarvis is with years of use in its files (`HeavyUse`: 5,000 past tasks, 200 skills,
/// 200 learned routines, 100 workflows) and, in the lists, the largest text.
///
/// The times are measured, not judged: Macs differ, so no limit is set. They are in the
/// summary of the run ("Measured") and in `metrics.json`. What is checked is counted: a list
/// makes the rows near the screen and not all of them. `ios27.yml` runs this; `ios.yml` leaves it
/// out, one Mac's numbers are enough.
final class SpeedUITests: QATestCase {
    private static let playground = ["-jarvis-playground", "-jarvis-regular-tabs"]

    /// Three measured rounds (XCTest adds one before them that does not count).
    private static var options: XCTMeasureOptions {
        let options = XCTMeasureOptions()
        options.iterationCount = 3
        return options
    }

    /// Four rounds of touches on a slow simulator: more than the 180 s a test has by itself.
    override func setUpWithError() throws {
        try super.setUpWithError()
        executionTimeAllowance = 360
    }

    /// The largest text size there is, as the system itself reads it at a start.
    private static let largestText = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]

    /// Starts Jarvis with the heavy files, written anew.
    @MainActor
    private func launchFilled(_ more: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = Self.playground + ["-jarvis-reset", "-jarvis-seed-heavy"] + more
        app.launch()
        require(app.textFields["ask.composer"], "the composer", timeout: 30, in: app)
        return app
    }

    /// What Jarvis itself computes and holds while something is done, and how long that takes.
    @MainActor
    private static func work(of app: XCUIApplication) -> [any XCTMetric] {
        [XCTCPUMetric(application: app), XCTMemoryMetric(application: app), XCTClockMetric()]
    }

    @MainActor
    private func rows(_ prefix: String, in app: XCUIApplication) -> Int {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH %@", prefix)).count
    }

    /// What a long list looks like: the card of a day with many tasks is made in pieces, which
    /// have to look like one.
    @MainActor
    private func keepPicture(_ name: String, of app: XCUIApplication) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    /// From the touch on the icon to a screen that answers.
    @MainActor
    func testLaunch() {
        let app = launchFilled()
        // The files stay as they are from here on.
        app.launchArguments = Self.playground
        measure(metrics: [XCTApplicationLaunchMetric(waitUntilResponsive: true)], options: Self.options) {
            app.launch()
        }
        require(app.textFields["ask.composer"], "the composer", in: app)
        app.buttons["ask.history"].tap()
        require(app.descendants(matching: .any)["activity.flows.all"].firstMatch, "the learned tasks from the files", timeout: 30, in: app)
        for n in 1...3 {
            app.swipeUp()
            keepPicture("speed-activity-\(n)", of: app)
        }
    }

    /// Opening Activity, a throw through the past tasks, and back.
    @MainActor
    func testActivityWithTheLargestText() {
        let app = launchFilled(Self.largestText)
        measure(metrics: Self.work(of: app), options: Self.options) {
            app.buttons["ask.history"].tap()
            require(app.staticTexts["activity.title"], "Activity", timeout: 30, in: app)
            for _ in 0..<3 { app.swipeUp(velocity: .fast) }
            app.navigationBars.buttons.element(boundBy: 0).tap()
            require(app.staticTexts["ask.prompt"], "Ask", timeout: 30, in: app)
        }
        app.buttons["ask.history"].tap()
        require(app.staticTexts["activity.title"], "Activity", timeout: 30, in: app)
        for _ in 0..<3 { app.swipeUp(velocity: .fast) }
        keepPicture("speed-activity-largest-text", of: app)
        let made = rows("activity.row.", in: app)
        XCTAssertGreaterThan(made, 0, "no past task on the screen")
        XCTAssertLessThan(made, 200, "all of the 5,000 rows are made")
    }

    /// Two hundred skills: a throw through them, then the search, key by key.
    @MainActor
    func testSkillsAndTheirSearch() {
        let app = launchFilled()
        let inBar = app.tabBars.buttons["Skills"]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons["Skills"].firstMatch).tap()
        require(app.staticTexts["skills.title"], "Skills", timeout: 30, in: app)
        XCTAssertLessThan(rows("skills.row.", in: app), 100, "all of the 200 cards are made")
        let search = app.textFields["skills.search"]
        measure(metrics: Self.work(of: app), options: Self.options) {
            for _ in 0..<2 { app.swipeUp(velocity: .fast) }
            for _ in 0..<3 { app.swipeDown(velocity: .fast) }
            search.tap()
            search.typeText("parcel 17")
            // Return, so that the keyboard is not in the way of the next round.
            search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 9) + "\n")
        }
    }

    /// The task field on Ask, key by key.
    @MainActor
    func testTypingATask() {
        let app = launchFilled()
        let composer = app.textFields["ask.composer"]
        composer.tap()
        let task = "Tell Ana when the parcel comes"
        measure(metrics: Self.work(of: app), options: Self.options) {
            composer.typeText(task)
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: task.count))
        }
    }
}
