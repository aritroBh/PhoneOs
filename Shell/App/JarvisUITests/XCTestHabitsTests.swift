import XCTest
import JarvisCore
import JarvisKit

/// What Apple's test framework does by itself and the runner switches off (`XCTestHabits`): with
/// the real framework, because its private names can change with every Xcode.
final class XCTestHabitsTests: QATestCase {
    /// Touches the element `identifier` where the runner's own look finds it.
    @MainActor
    private func touch(_ identifier: String, _ runner: XCUITestPhoneRunner, file: StaticString = #filePath, line: UInt = #line) async throws {
        for _ in 0..<20 {
            var stack = try await runner.snapshot(includeScreenshot: false).root.map { [$0] } ?? []
            while let node = stack.popLast() {
                if node.identifier == identifier {
                    let middle = RunnerCommand.tap(x: node.frame.x + node.frame.width / 2, y: node.frame.y + node.frame.height / 2)
                    let result = try await runner.perform(middle)
                    XCTAssertTrue(result.ok, result.error ?? "", file: file, line: line)
                    return
                }
                stack += node.children
            }
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no \(identifier) on the screen", file: file, line: line)
    }

    /// Near the lower left corner, where neither page of the playground has anything.
    @MainActor
    private func corner(_ app: XCUIApplication) -> CGVector {
        CGVector(dx: 40, dy: app.frame.height - 80)
    }

    /// Whoever set the alert up meant it for the owner.
    @MainActor
    func testATouchBesideAnAlertDoesNotAnswerIt() async throws {
        executionTimeAllowance = 240
        let app = launchPlayground()
        let runner = XCUITestPhoneRunner()
        runner.noteActivated(Self.appBundleId)

        // An alert of the app in front.
        try await touch("playground.alerts", runner)
        XCTAssertEqual(XCTestHabits.missing, [], "this XCTest has other names for what the runner switches off")
        try await touch("alerts.show", runner)
        let own = app.alerts.firstMatch
        XCTAssertTrue(own.waitForExistence(timeout: 10), "no alert came up")
        let beside = corner(app)
        let result = try await runner.perform(.tap(x: beside.dx, y: beside.dy))
        XCTAssertTrue(result.ok, result.error ?? "")
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(own.exists, "the alert was answered by a touch beside it")
        XCTAssertEqual(app.staticTexts["alerts.status"].label, "No alert yet")
    }

    /// iOS's own question, over an app the touch was meant for: it came up after the runner's
    /// last check, so the touch goes out through the app all the same.
    @MainActor
    func testATouchMeantForTheAppDoesNotAnswerASystemAlert() async throws {
        executionTimeAllowance = 240
        let app = launchPlayground()
        app.resetAuthorizationStatus(for: .contacts)
        // Taking a permission back can end the app.
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 20))
        let runner = XCUITestPhoneRunner()
        runner.noteActivated(Self.appBundleId)
        try await touch("playground.probes3", runner)
        try await touch("probe3.permissions", runner)
        try await touch("probe3.perm.contacts", runner)
        let question = XCUIApplication(bundleIdentifier: TopLayer.springBoard).alerts.firstMatch
        XCTAssertTrue(question.waitForExistence(timeout: 15), "iOS did not ask")

        let target = XCUIApplication(bundleIdentifier: Self.appBundleId)
        XCTestHabits.leaveAlertsAlone(target)
        let start = target.coordinate(withNormalizedOffset: .zero)
        XCTestHabits.withoutIdleWait { start.withOffset(corner(app)).tap() }
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(question.exists, "XCTest answered iOS's question")

        // What XCTest does when it is let, for the log: it shows whether the lines above can fail.
        app.coordinate(withNormalizedOffset: .zero).withOffset(corner(app)).tap()
        print("XCTestHabits: without the switch the question is \(question.exists ? "still there" : "answered by XCTest")")
        if question.exists { question.buttons.firstMatch.tap() }
    }

    /// XCTest waits up to a minute, before and after a touch, for an app that never stands still.
    @MainActor
    func testATouchOnAPageThatNeverStandsStill() async throws {
        executionTimeAllowance = 240
        _ = launchPlayground(extraArguments: ["-jarvis-playground-restless"])
        let runner = XCUITestPhoneRunner()
        runner.noteActivated(Self.appBundleId)
        try await touch("playground.alerts", runner)
        let clock = ContinuousClock()
        let began = clock.now
        try await touch("alerts.show", runner)
        let took = clock.now - began
        print("XCTestHabits: a look and a touch on a page that never stands still took \(took)")
        XCTAssertLessThan(took, .seconds(40))
    }
}
