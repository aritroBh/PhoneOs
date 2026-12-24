import XCTest
import JarvisCore
import JarvisKit

/// The harmless part of the phone test (docs/PHONE-TEST.md), once, with two real processes: this
/// one is the runner (`RunnerHost` with the real port and XCUITest), Jarvis runs the test. It shows
/// what no Linux test can: the start in the middle of the test, touches and typing on the real
/// page, the other apps, and the report on the screen. The numbers say nothing about an iPhone.
final class PhoneTestUITests: QATestCase {
    private typealias Values = [String: Any]

    /// Waits for `condition`, bounded. The pauses leave the main actor free: the runner in this
    /// process answers Jarvis on it.
    @MainActor
    private func wait(_ what: String, timeout: TimeInterval, _ condition: @MainActor () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return }
            try await Task.sleep(for: .seconds(1))
        }
        throw QAError.noAnswer("timed out waiting for: \(what)")
    }

    /// The report's part for the reader: every step with its line.
    private func steps(in report: String) throws -> [String: Values] {
        let lines = report.split(separator: "\n").drop { !$0.hasPrefix("----") }.dropFirst()
        var steps: [String: Values] = [:]
        for line in lines {
            let any = try JSONSerialization.jsonObject(with: Data(line.utf8))
            let object = try XCTUnwrap(any as? Values, "not a line of the report: \(line)")
            if let name = object["step"] as? String { steps[name] = object }
        }
        return steps
    }

    @MainActor
    func testTheHarmlessPartOnce() async throws {
        executionTimeAllowance = 900
        let app = XCUIApplication(bundleIdentifier: Self.appBundleId)
        app.launchArguments = ["-jarvis-reset", "-jarvis-phone-test-quick"]
        app.launch()
        let control = app.tabBars.buttons["Control"]
        require(control, "the Control tab", timeout: 30, in: app)
        control.tap()
        let row = app.buttons["control.phoneTest"]
        require(row, "the row Phone test", in: app)
        row.tap()
        let start = app.buttons["phoneTest.start"]
        require(start, "Start", in: app)
        for _ in 0..<8 where !start.isHittable { app.swipeUp() }
        start.tap()

        // Jarvis asks for the runner. It starts Jarvis again with a key, in the middle of the test.
        let title = app.staticTexts["phoneTest.instruction.title"]
        try await wait("the instruction to start the runner", timeout: 120) { title.exists && title.label == "Start the runner" }
        let runner = XCUITestPhoneRunner()
        let host = RunnerHost(
            ids: JarvisUnderTest.ids, runningAs: JarvisUnderTest.facts.running, runner: runner, port: NWRunnerPort(),
            opener: XCUITestJarvisOpener(runner: runner), secrets: nil, random: SystemRunnerRandom(), onState: { _ in },
            startedMs: ProcessorTime.processStartedMs()
        )
        let serving = Task { await host.run() }
        defer { serving.cancel() }

        // Nobody can press the side button here: that step is left out. Then the test goes on
        // alone; the app is only looked at while it is in front, so as not to disturb the runner.
        let leaveOut = app.buttons["phoneTest.leaveOut"], done = app.staticTexts["phoneTest.done.title"]
        try await wait("the end of the test", timeout: 600) {
            guard app.state == .runningForeground else { return false }
            if leaveOut.exists, title.exists, title.label == "Lock and unlock" { leaveOut.tap() }
            return done.exists
        }

        app.buttons["phoneTest.report.all"].tap()
        let report = app.staticTexts["phoneTest.report"].label
        let kept = XCTAttachment(string: report)
        kept.name = "phone-test-report.txt"
        kept.lifetime = .keepAlways
        add(kept)
        XCTAssertTrue(app.buttons["phoneTest.share"].exists, "no way to share the report")

        let steps = try steps(in: report)
        func values(_ step: String) -> Values { steps[step]?["values"] as? Values ?? [:] }
        for step in ["phone", "memory", "chip", "speed_front", "runner_start", "runner_link", "taps", "typing", "settings", "home", "page",
                     "there_and_back", "dark", "speed_behind", "work"] {
            XCTAssertEqual(steps[step]?["state"] as? String, "done", "\(step): \(steps[step] ?? [:])")
        }
        XCTAssertEqual(steps["lock"]?["problem"] as? String, "left_out")
        XCTAssertNil(steps["limit_two"], "nothing risky runs unasked")
        XCTAssertEqual(values("runner_start")["opened_by"] as? String, "runner")
        XCTAssertEqual(values("runner_start")["afresh"] as? Bool, true)
        XCTAssertEqual(values("taps")["landed"] as? Int, 9, "\(values("taps"))")
        XCTAssertLessThanOrEqual(values("taps")["off_max"] as? Double ?? .infinity, 3, "\(values("taps"))")
        XCTAssertEqual(values("typing")["missing"] as? [Int], [0, 0], "\(values("typing"))")
        XCTAssertFalse((values("page")["read_ms"] as? [Double] ?? []).isEmpty)
        for word in [Self.appBundleId, "127.0.0.1", "com.apple"] { XCTAssertFalse(report.contains(word), "\(word) is in the report") }

        app.buttons["phoneTest.close"].tap()
        XCTAssertTrue(app.tabBars.buttons["Control"].waitForExistence(timeout: 10), "the test's screen does not close")
        serving.cancel()
        await serving.value
    }
}
