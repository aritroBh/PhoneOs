import XCTest
import JarvisCore
import JarvisKit

/// The harmless part of the phone test (docs/PHONE-TEST.md), once, with two real processes: this
/// one plays the runner (`PlayedRunner`), Jarvis runs the test. It shows what no Linux test can:
/// the start in the middle of the test, touches and typing on the real page, the other apps, and
/// the report on the screen. The numbers say nothing about an iPhone.
final class PhoneTestUITests: QATestCase {
    private typealias Values = [String: Any]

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

    /// Safari's first start in a new simulator shows its Start Page for longer than the phone test
    /// waits for a page (20 s: iOS 26, run 109; iOS 27.2, run 51694700935). A phone that is in use
    /// has started it before.
    @MainActor
    private func startSafariOnce() async throws {
        let server = try FormCaptureServer()
        defer { server.stop() }
        XCUIDevice.shared.system.open(server.baseURL)
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        try await wait("the first page in Safari", timeout: 180) {
            let page = safari.staticTexts["Contact form"].firstMatch
            return (safari.state == .runningForeground && page.exists, "Safari's state \(safari.state.rawValue), \(server.log)")
        }
    }

    @MainActor
    func testTheHarmlessPartOnce() async throws {
        executionTimeAllowance = 900
        try await startSafariOnce()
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
        /// What the test's screen says now, for the message of a wait that ran out.
        func seen() -> String { title.exists ? title.label : "no instruction" }
        try await wait("the instruction to start the runner", timeout: 120) { (seen() == "Start the runner", seen()) }
        let life = PlayedRunner(runner: XCUITestPhoneRunner(), secrets: InMemorySecretStore())

        /// The test's own elements on the screen, by identifier. One of its pages may be deeper
        /// than XCTest reads (step odd_screens): there a query fails the test, a snapshot throws.
        func shown() -> [String: String] {
            guard let screen = try? app.snapshot() else { return [:] }
            var found: [String: String] = [:], rest: [any XCUIElementSnapshot] = [screen]
            while let element = rest.popLast() {
                if element.identifier.hasPrefix("phoneTest.") { found[element.identifier] = element.label }
                rest += element.children
            }
            return found
        }

        // Nobody can press the side button here: that step is left out. Then the test goes on
        // alone; the app is only looked at while it is in front, so as not to disturb the runner.
        try await wait("the end of the test", timeout: 600) {
            guard app.state == .runningForeground else { return (false, "another app in front") }
            let screen = shown(), instruction = screen["phoneTest.instruction.title"]
            if screen["phoneTest.leaveOut"] != nil, instruction == "Lock and unlock" { app.buttons["phoneTest.leaveOut"].tap() }
            return (screen["phoneTest.done.title"] != nil, instruction ?? "no instruction")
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
        for step in ["phone", "memory", "chip", "speed_front", "runner_start", "runner_link", "taps", "odd_screens", "typing", "settings",
                     "home", "page", "there_and_back", "dark", "speed_behind", "work"] {
            XCTAssertEqual(steps[step]?["state"] as? String, "done", "\(step): \(steps[step] ?? [:])")
        }
        XCTAssertEqual(steps["lock"]?["problem"] as? String, "left_out")
        XCTAssertEqual(steps["reload"]?["problem"] as? String, "no_model")
        XCTAssertNil(steps["limit_two"], "nothing risky runs unasked")
        XCTAssertEqual(values("runner_start")["opened_by"] as? String, "runner")
        XCTAssertEqual(values("runner_start")["afresh"] as? Bool, true)
        XCTAssertEqual(values("taps")["landed"] as? Int, 9, "\(values("taps"))")
        XCTAssertLessThanOrEqual(values("taps")["off_max"] as? Double ?? .infinity, 3, "\(values("taps"))")
        XCTAssertEqual(values("typing")["missing"] as? [Int], [0, 0], "\(values("typing"))")
        XCTAssertFalse((values("page")["read_ms"] as? [Double] ?? []).isEmpty)
        // Who answered the alert and how deep XCTest reads is for the report to say, not here.
        XCTAssertEqual(values("odd_screens")["alerts_shown"] as? Int, 1, "\(values("odd_screens"))")
        XCTAssertNotNil(values("odd_screens")["deep_seen"], "\(values("odd_screens"))")
        XCTAssertEqual(values("odd_screens")["sees_after"] as? Bool, true, "\(values("odd_screens"))")
        for word in [Self.appBundleId, "127.0.0.1", "com.apple"] { XCTAssertFalse(report.contains(word), "\(word) is in the report") }

        app.buttons["phoneTest.close"].tap()
        XCTAssertTrue(app.tabBars.buttons["Control"].waitForExistence(timeout: 10), "the test's screen does not close")
        await life.stop()
    }
}
