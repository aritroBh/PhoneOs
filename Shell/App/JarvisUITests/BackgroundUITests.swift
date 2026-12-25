import XCTest
import JarvisCore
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
        let stopped = waitForLine("run", "awake=off for=nothing activity=working.* > needsOK 1/40 > stopped 1/40", in: app)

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

    /// Jarvis with ActivityKit, the audio session and the background time of the simulator.
    @MainActor
    private func launchWithThePhonesOwnParts() -> XCUIApplication {
        // What a later step shows is worth having when an earlier one failed.
        continueAfterFailure = true
        // The Home Screen and the lock screen take their time on a busy Mac (480 s is the most
        // that `sim-qa.sh` allows).
        executionTimeAllowance = 480
        let app = launchPlayground(extraArguments: ["-jarvis-background-qa", "-jarvis-real-background"])
        // Whatever happens in the test, no activity stays for the tests after it: a Jarvis with
        // the real parts takes away what is there when it starts.
        addTeardownBlock { @MainActor in
            app.terminate()
            app.launch()
            _ = app.tabBars.buttons["Ask"].waitForExistence(timeout: 10)
            app.terminate()
        }
        return app
    }

    /// iOS's Home Screen, lock screen and island.
    @MainActor
    private var springBoard: XCUIApplication { XCUIApplication(bundleIdentifier: TopLayer.springBoard) }

    /// Their tree as Jarvis's runner reads it.
    @MainActor
    private func springBoardRoot() throws -> UiNode {
        UiTreeBuilder.build(SnapshotCopy.copy(try springBoard.snapshot()), screenSize: nil).root
    }

    /// The same in words.
    @MainActor
    private func springBoardTree() throws -> String { UiTreeBuilder.dump(try springBoardRoot()) }

    /// Keeps `tree` and a picture of the screen with the test's results.
    @MainActor
    private func keep(_ name: String, tree: String? = nil) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = "\(name).png"
        var all = [picture]
        if let tree {
            let text = XCTAttachment(string: tree)
            text.name = "\(name).tree.txt"
            all.append(text)
        }
        for attachment in all {
            attachment.lifetime = .keepAlways
            add(attachment)
        }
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

    /// Whether the extension's views are in the island: visible, and smaller than half of it.
    /// Before the extension has drawn them their places are empty and hidden, and the owner sees
    /// the bare black pill.
    private static func isDrawn(_ island: [String]) -> Bool {
        guard let whole = island.first.flatMap(size) else { return false }
        return island.contains { line in
            guard !line.hasSuffix("[hidden]"), let part = size(line) else { return false }
            return part.height > 8 && part.width > 8 && part.width < whole.width / 2
        }
    }

    /// The size in a line of a tree: "… {{x, y}, {width, height}}".
    private static func size(_ line: String) -> CGSize? {
        guard let start = line.range(of: "}, {", options: .backwards)?.upperBound,
              let end = line[start...].firstIndex(of: "}") else { return nil }
        let numbers = line[start..<end].split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        return numbers.count == 2 ? CGSize(width: numbers[0], height: numbers[1]) : nil
    }

    /// What an approval given on this Home Screen is bound to.
    private static func digest(_ root: UiNode) throws -> String {
        try screenDigestHex(screen: Screen(
            appBundleId: TopLayer.springBoard, appName: nil, size: Size(width: root.frame.width, height: root.frame.height),
            root: root, keyboardVisible: false, orientation: .portrait
        ))
    }

    /// `node` without the island, or `nil` for the island itself.
    private static func withoutIsland(_ node: UiNode) -> UiNode? {
        guard node.identifier?.contains("jindo-container-view") != true else { return nil }
        var left = node
        left.children = node.children.compactMap(withoutIsland)
        return left
    }

    /// Goes to the Home Screen and waits until the island is drawn and stands still there (the
    /// extension starts slowly on a busy Mac). Returns the tree.
    ///
    /// The step counts on between a question and the look after its answer, so an approval given
    /// here must not hang on the island, whatever iOS puts into the tree for it.
    @MainActor
    private func leaveForTheHomeScreen(_ name: String) throws -> String {
        XCUIDevice.shared.press(.home)
        let deadline = Date().addingTimeInterval(60)
        var root = try springBoardRoot()
        var last = UiTreeBuilder.dump(root)
        while Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(1))
            root = try springBoardRoot()
            let tree = UiTreeBuilder.dump(root)
            let island = Self.island(of: tree)
            let standsStill = island == Self.island(of: last)
            last = tree
            if standsStill, Self.isDrawn(island) { break }
        }
        keep("\(name).home-screen", tree: last)
        print("island (\(name)):\n" + Self.island(of: last).joined(separator: "\n"))
        XCTAssertTrue(Self.isDrawn(Self.island(of: last)), "the island shows nothing (\(name))")
        let bare = try XCTUnwrap(Self.withoutIsland(root))
        XCTAssertNotEqual(bare, root)
        XCTAssertEqual(try Self.digest(root), try Self.digest(bare), "an approval on the Home Screen is bound to the island (\(name))")
        return last
    }

    /// Locks the simulator. A press that does not lock it within 6 s is repeated once, as in
    /// `LockedPhoneAgentTests`.
    @MainActor
    private func lock() -> Bool {
        let readings = XCUITestPhoneRunner()
        for _ in 1...2 {
            print("lock: \(SimulatorLock.lock())")
            let deadline = Date().addingTimeInterval(6)
            while Date() < deadline {
                if readings.commandLockState() == .locked { return true }
                RunLoop.current.run(until: Date().addingTimeInterval(0.25))
            }
        }
        return false
    }

    /// With ActivityKit and the audio session of the simulator (`-jarvis-real-background`). iOS
    /// takes the activity and draws the island; no word of the task is on the Home Screen; an
    /// approval given there does not hang on the island, at two different steps; a question left
    /// open there posts its notification; and the activity of a Jarvis that was killed goes at the
    /// next start. (The task asks a question in words at its first step and for an approval at its
    /// second.)
    ///
    /// Before, the island's part of the tree had to be the same at both steps. It never was: iOS
    /// 26.5 puts the step into the tree although the view hides it from accessibility, and keeps
    /// the words of the large island in it once that was opened. What the core binds an approval
    /// to leaves the small island out since digest v7, so that is what counts here.
    @MainActor
    func testTheRealLiveActivityTellsNothingOfTheTaskAndIsNotLeftBehind() throws {
        let app = launchWithThePhonesOwnParts()
        ask("Ask me which network to turn off", in: app)
        let answer = app.textFields["question.field"]
        require(answer, "the question in words", timeout: 30, in: app)
        let first = try leaveForTheHomeScreen("first-question")
        for word in ["network", "tonight", "Ask me", "Demo Settings"] {
            XCTAssertFalse(first.contains(word), "\"\(word)\" is on the Home Screen")
        }
        // The large island, for the eye (a long touch opens it).
        springBoard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.035)).press(forDuration: 1.2)
        print("large island: Stop is there: \(springBoard.buttons["Stop Jarvis"].waitForExistence(timeout: 10))")
        keep("island-large", tree: try springBoardTree())

        app.activate()
        require(answer, "the question again", timeout: 20, in: app)
        answer.tap()
        answer.typeText("The guest network")
        app.buttons["question.send"].tap()
        require(app.buttons["confirm.approve"], "the approval of the second step", timeout: 30, in: app)
        // While the question was open behind the Home Screen, the owner was told of it.
        waitForLine("sheet", "awake=.* activity=working.* > needsOK 1/40.* > needsOK 2/40 up=1 notices=jarvis.needs-your-ok.*", in: app)
        let second = try leaveForTheHomeScreen("second-question")
        for word in ["network", "Demo Settings", "Let Jarvis"] {
            XCTAssertFalse(second.contains(word), "\"\(word)\" is on the Home Screen")
        }

        // Killed in the middle of the run: the activity would stay for hours.
        app.terminate()
        app.launch()
        ask("Delete my account", in: app)
        waitForLine("sheet", "awake=.* activity=working.* > needsOK 1/40 up=1 notices=none", in: app)
        app.buttons["background.qa.sheet.stop"].tap()
        waitForLine("run", "awake=off for=nothing activity=working.* > needsOK 1/40 > stopped 1/40 up=0 notices=none", in: app)
    }

    /// Stop where the owner meets it: on the lock screen, pressed through iOS, with Jarvis in the
    /// background. (A simulator has no passcode; a locked iPhone asks for an unlock before it
    /// runs a button.)
    @MainActor
    func testStopOnTheLockScreenStopsTheRun() throws {
        let app = launchWithThePhonesOwnParts()
        ask("Ask me which network to turn off", in: app)
        require(app.textFields["question.field"], "the question in words", timeout: 30, in: app)
        XCTAssertTrue(lock(), "precondition: the simulator did not lock")
        // A touch wakes the screen; above the activity, which lies in the lower half.
        springBoard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35)).tap()
        let stop = springBoard.buttons["Stop Jarvis"]
        let isThere = stop.waitForExistence(timeout: 60)
        let tree = try springBoardTree()
        keep("lock-screen", tree: tree)
        XCTAssertTrue(isThere, "no Stop on the lock screen:\n\(tree)")
        for word in ["network", "tonight", "Ask me", "Demo Settings"] {
            XCTAssertFalse(tree.contains(word), "\"\(word)\" is on the lock screen")
        }
        // For the eye, and for whether iOS takes updates from behind: it does when this never comes.
        let old = springBoard.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Task started'")).firstMatch
        print("lock screen: only the clock after a while: \(old.waitForExistence(timeout: 20))")
        keep("lock-screen-later")

        if isThere { stop.tap() }
        let ended = springBoard.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Stopped'")).firstMatch
        print("lock screen: says that it stopped: \(ended.waitForExistence(timeout: 15))")
        keep("lock-screen-stopped", tree: try springBoardTree())

        print("unlock: \(SimulatorLock.unlock(returningTo: app))")
        let status = app.staticTexts["run.status"]
        require(status, "the result of the stopped run", timeout: 30, in: app)
        XCTAssertEqual(status.label, "Stopped")
        // The owner was told of the question and of the end, in this order.
        waitForLine("run", "awake=off for=nothing activity=working.* > needsOK 1/40 > stopped 1/40 up=0 notices=jarvis.needs-your-ok.*,jarvis.stopped", in: app)
    }
}
