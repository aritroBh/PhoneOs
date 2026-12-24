import XCTest
import JarvisKit

/// Runs in playground mode with `-jarvis-background-qa`: the run view and the approval sheet
/// then show in words what keeps Jarvis awake and everything the Live Activity was told, and a
/// button there performs `StopRunIntent`, the intent iOS performs for the activity's Stop.
final class BackgroundUITests: QATestCase {
    /// Starts `task` from Ask.
    @MainActor
    private func ask(_ task: String, in app: XCUIApplication) {
        let inBar = app.tabBars.buttons["Ask"]
        let tab = inBar.waitForExistence(timeout: 10) ? inBar : app.buttons["Ask"].firstMatch
        require(tab, "the Ask tab", in: app)
        tab.tap()
        let composer = app.textFields["ask.composer"]
        require(composer, "the composer", in: app)
        composer.tap()
        composer.typeText(task)
        app.buttons["ask.send"].tap()
    }

    /// Waits until the QA line at `place` ("run" or "sheet") as a whole matches `pattern`, and
    /// returns it.
    @MainActor
    @discardableResult
    private func waitForLine(_ place: String, _ pattern: String, timeout: TimeInterval = 30, in app: XCUIApplication,
                             file: StaticString = #filePath, line: UInt = #line) -> String {
        let text = app.staticTexts["background.qa.\(place)"]
        require(text, "the background QA line (\(place))", timeout: timeout, in: app, file: file, line: line)
        let matching = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label MATCHES %@", pattern), object: text)
        let result = XCTWaiter.wait(for: [matching], timeout: timeout)
        let words = text.exists ? text.label : "(it is gone)"
        print("background QA (\(place)): \(words)")
        XCTAssertEqual(result, .completed, "the QA line did not become \"\(pattern)\" within \(timeout) s: \(words)", file: file, line: line)
        return words
    }

    /// The whole path of a run: awake from its start, "waiting for your OK" on the activity
    /// while the question is open, Stop through the intent, and nothing keeps Jarvis awake
    /// afterwards. Then a second run to its end.
    @MainActor
    func testStopOnTheLiveActivityStopsTheRunAndJarvisMaySleepAgain() {
        let app = launchPlayground(extraArguments: ["-jarvis-background-qa"])
        ask("Turn off Wi-Fi", in: app)
        require(app.buttons["confirm.approve"], "the first-use question", timeout: 30, in: app)
        waitForLine("sheet", "awake=on for=question,run activity=working.* > needsOK 1/40", in: app)

        app.buttons["background.qa.sheet.stop"].tap()
        let status = app.staticTexts["run.status"]
        require(status, "the result of the stopped run", timeout: 30, in: app)
        XCTAssertEqual(status.label, "Stopped")
        XCTAssertFalse(app.buttons["confirm.approve"].exists, "the question outlived its run")
        // The question goes before the run does: "working" may come once more in between.
        let stopped = waitForLine("run", "awake=off for=nothing activity=working.* > needsOK 1/40.* > stopped 1/40", in: app)

        // The button of a run that is over does nothing.
        app.buttons["background.qa.run.stop"].tap()
        waitForLine("run", NSRegularExpression.escapedPattern(for: stopped), in: app)
        XCTAssertEqual(status.label, "Stopped")

        let again = app.buttons["run.runAgain"]
        requireEnabled(again, "Run again", in: app)
        again.tap()
        let approve = app.buttons["confirm.approve"]
        requireEnabled(approve, "the question of the second run", timeout: 30, in: app)
        waitForLine("sheet", "awake=on for=question,run .* > stopped 1/40 > working.* > needsOK 1/40", in: app)
        approve.tap()
        let done = expectation(for: NSPredicate(format: "label == %@", "Done"), evaluatedWith: status)
        wait(for: [done], timeout: 30)
        waitForLine("run", "awake=off for=nothing .* > needsOK 1/40.* > done [0-9]+/40", in: app)
    }

    // MARK: - With the simulator's own Live Activity

    /// The Home Screen's tree as Jarvis's runner reads it.
    @MainActor
    private func homeScreenTree() throws -> String {
        let board = XCUIApplication(bundleIdentifier: TopLayer.springBoard)
        return UiTreeBuilder.dump(UiTreeBuilder.build(SnapshotCopy.copy(try board.snapshot()), screenSize: nil).root)
    }

    /// The island's part of such a tree: its container with everything in it. Without the
    /// address of an object in the container's name, which says nothing about what is shown.
    private static func island(of tree: String) -> [String] {
        var part: [String] = []
        var container: Int?
        for line in tree.components(separatedBy: "\n") {
            let indent = line.prefix { $0 == " " }.count
            if let depth = container, indent <= depth { container = nil }
            if container == nil, line.contains("jindo-container-view") { container = indent }
            if container != nil { part.append(line.replacingOccurrences(of: ":0x[0-9a-f]+", with: "", options: .regularExpression)) }
        }
        return part
    }

    /// Goes to the Home Screen and waits until the island stands still there. Returns the tree.
    @MainActor
    private func leaveForTheHomeScreen(_ name: String) throws -> String {
        XCUIDevice.shared.press(.home)
        let deadline = Date().addingTimeInterval(20)
        var last = ""
        while Date() < deadline {
            let tree = try homeScreenTree()
            let island = Self.island(of: tree)
            if !island.isEmpty, island == Self.island(of: last) { last = tree; break }
            last = tree
            RunLoop.current.run(until: Date().addingTimeInterval(1))
        }
        let attachment = XCTAttachment(string: last)
        attachment.name = "\(name).home-screen.txt"
        attachment.lifetime = .keepAlways
        add(attachment)
        print("island (\(name)):\n" + Self.island(of: last).joined(separator: "\n"))
        return last
    }

    /// With ActivityKit and the audio session of the simulator (`-jarvis-real-background`). iOS
    /// takes the activity; no word of the task is on the Home Screen; the island's part of its
    /// tree is the same at two different steps, because an approval given there is bound to the
    /// exact tree; a question left open there posts its notification; and the activity of a
    /// Jarvis that was killed goes at the next start. (The task asks a question in words at its
    /// first step and for an approval at its second.)
    @MainActor
    func testTheRealLiveActivityTellsNothingOfTheTaskAndIsNotLeftBehind() throws {
        let app = launchPlayground(extraArguments: ["-jarvis-background-qa", "-jarvis-real-background"])
        // Whatever happens below, no activity stays for the tests after this one: a Jarvis with
        // the real parts takes away what is there when it starts.
        addTeardownBlock { @MainActor in
            app.terminate()
            app.launch()
            _ = app.tabBars.buttons["Ask"].waitForExistence(timeout: 10)
            app.terminate()
        }
        ask("Ask me which network to turn off", in: app)
        let answer = app.textFields["question.field"]
        require(answer, "the question in words", timeout: 30, in: app)
        let first = try leaveForTheHomeScreen("first-question")
        XCTAssertFalse(Self.island(of: first).isEmpty, "no island in the Home Screen's tree")
        for word in ["network", "tonight", "Ask me", "Demo Settings"] {
            XCTAssertFalse(first.contains(word), "\"\(word)\" is on the Home Screen")
        }

        app.activate()
        require(answer, "the question again", timeout: 20, in: app)
        answer.tap()
        answer.typeText("The guest network")
        app.buttons["question.send"].tap()
        require(app.buttons["confirm.approve"], "the approval of the second step", timeout: 30, in: app)
        // While the question was open behind the Home Screen, the owner was told of it.
        waitForLine("sheet", "awake=.* activity=working.* > needsOK 1/40.* > needsOK 2/40 up=1 notices=jarvis.needs-your-ok.*", in: app)
        let second = try leaveForTheHomeScreen("second-question")
        XCTAssertEqual(Self.island(of: second), Self.island(of: first), "the island changed the Home Screen's tree between two steps")
        for word in ["network", "Demo Settings", "Let Jarvis"] {
            XCTAssertFalse(second.contains(word), "\"\(word)\" is on the Home Screen")
        }

        // Killed in the middle of the run: the activity would stay for hours.
        app.terminate()
        app.launch()
        ask("Delete my account", in: app)
        waitForLine("sheet", "awake=.* activity=working.* > needsOK 1/40 up=1 notices=none", in: app)
        app.buttons["background.qa.sheet.stop"].tap()
        waitForLine("run", "awake=off for=nothing activity=working.* > needsOK 1/40.* > stopped 1/40 up=0 notices=none", in: app)
    }
}
