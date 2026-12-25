import ObjectiveC
import XCTest
import JarvisCore
import JarvisKit

/// The runner's own request for a tree (`DirectTree`, `BoundedReader`) with the real framework:
/// it has to tell what `snapshot()` tells, reach where that one fails, and end in time when an
/// app hangs. The names it uses are XCTest's own and can change with every Xcode.
final class DirectTreeTests: QATestCase {
    private static func lines(_ tree: RawElement) -> [String] {
        UiTreeBuilder.dump(tree).components(separatedBy: "\n")
    }

    private static func find(_ root: UiNode?, _ identifier: String) -> UiNode? {
        var stack = root.map { [$0] } ?? []
        while let node = stack.popLast() {
            if node.identifier == identifier { return node }
            stack += node.children
        }
        return nil
    }

    private static func labels(_ root: UiNode?) -> [String] {
        var found: [String] = []
        var stack = root.map { [$0] } ?? []
        while let node = stack.popLast() {
            if let label = node.label { found.append(label) }
            stack += node.children.reversed()
        }
        return found
    }

    @MainActor
    private func open(_ page: String, answerLimit: Double = XCUITestPhoneRunner.answerLimit) -> (XCUIApplication, XCUITestPhoneRunner) {
        executionTimeAllowance = 300
        let app = launchPlayground(extraArguments: ["-jarvis-playground-reading", page])
        let runner = XCUITestPhoneRunner(configuration: .init(answerLimit: answerLimit))
        runner.noteActivated(Self.appBundleId)
        return (app, runner)
    }

    /// Reads `bundleId` in both ways until two readings with `snapshot()` around the direct one
    /// are the same, so that the screen stood still, and compares them line by line.
    @MainActor
    private func compare(_ bundleId: String, _ runner: XCUITestPhoneRunner, _ what: String,
                         file: StaticString = #filePath, line: UInt = #line) async throws {
        let app = XCUIApplication(bundleIdentifier: bundleId)
        let clock = ContinuousClock()
        for _ in 0..<5 {
            var began = clock.now
            let before = Self.lines(SnapshotCopy.copy(try app.snapshot()))
            let public1 = clock.now - began
            began = clock.now
            let direct = Self.lines(try runner.tree(of: bundleId))
            let took = clock.now - began
            guard before == Self.lines(SnapshotCopy.copy(try app.snapshot())) else {
                try await Task.sleep(for: .seconds(1))
                continue
            }
            print("DirectTree: \(what): \(direct.count) elements, directly in \(took), with snapshot() in \(public1)")
            let differences = direct.difference(from: before).map { change -> String in
                switch change {
                case .remove(let at, let text, _): "only snapshot() \(at): \(text)"
                case .insert(let at, let text, _): "only directly \(at): \(text)"
                }
            }
            XCTAssertEqual(differences.prefix(20).joined(separator: "\n"), "", what, file: file, line: line)
            return
        }
        XCTFail("\(what) never stood still", file: file, line: line)
    }

    /// XCTest's own names for its time limits, for whoever has to look for a new one.
    @MainActor
    private static func namesOfLimits() -> [String] {
        var names: [String] = []
        var type: AnyClass? = PrivateCalls.client().flatMap { object_getClass($0.client) }
        while let now = type, now != NSObject.self {
            var count: UInt32 = 0
            let methods = class_copyMethodList(now, &count)
            defer { free(methods) }
            for i in 0..<Int(count) {
                guard let method = methods?[i] else { continue }
                let name = NSStringFromSelector(method_getName(method))
                guard name.lowercased().contains("timeout") else { continue }
                names.append("\(now) \(name) \(method_getTypeEncoding(method).map { String(cString: $0) } ?? "")")
            }
            type = class_getSuperclass(now)
        }
        let own = PrivateCalls.limit("_XCTAXIPCTimeout", "_XCTSetAXIPCTimeout")
        return names.sorted() + ["_XCTAXIPCTimeout: \(own.map { "\($0.read())" } ?? "missing")"]
    }

    @MainActor
    func testItTellsWhatSnapshotTells() async throws {
        executionTimeAllowance = 300
        print("DirectTree: XCTest's time limits: \(Self.namesOfLimits().joined(separator: "; "))")
        let app = launchPlayground()
        let runner = XCUITestPhoneRunner()
        runner.noteActivated(Self.appBundleId)
        try await compare(Self.appBundleId, runner, "a list")
        // The notes say why not, when it is not used.
        let notes = try await runner.snapshot(includeScreenshot: false).notes
        XCTAssertTrue(runner.readsDirectly, "the direct request is not used: \(notes)")
        print("DirectTree: \(String(describing: runner.requestLimit)), notes \(notes)")
        XCTAssertEqual(runner.requestLimit?.holds, true, runner.requestLimit?.note ?? "no limit was set")
        app.buttons["playground.toggles"].firstMatch.tap()
        XCTAssertTrue(app.switches.firstMatch.waitForExistence(timeout: 10))
        try await compare(Self.appBundleId, runner, "switches")
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["playground.login"].firstMatch.tap()
        let name = app.textFields["login.username"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText("ada")
        try await compare(Self.appBundleId, runner, "a field with the focus")
        XCUIDevice.shared.press(.home)
        try await Task.sleep(for: .seconds(2))
        try await compare(XCUITestPhoneRunner.springboard, runner, "the Home Screen")
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.launch()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 60))
        try await compare("com.apple.Preferences", runner, "Settings")
    }

    @MainActor
    func testAButtonInsideNinetyViews() async throws {
        let (app, runner) = open("deep")
        let seen = try await runner.snapshot(includeScreenshot: false)
        XCTAssertFalse(seen.treeCut)
        let button = try XCTUnwrap(Self.find(seen.root, "deep.button"), "not in the tree: \(seen.notes)")
        let tap = RunnerCommand.tap(x: button.frame.x + button.frame.width / 2, y: button.frame.y + button.frame.height / 2)
        let result = try await runner.perform(tap)
        XCTAssertTrue(result.ok, result.error ?? "")
        let after = try await runner.snapshot(includeScreenshot: false)
        XCTAssertEqual(Self.find(after.root, "deep.button")?.label, "Tapped")
        print("DirectTree: ninety views: \(after.notes.filter { $0.contains("requests") }); snapshot(): "
            + ((try? app.snapshot()) == nil ? "fails" : "works too"))
    }

    @MainActor
    func testTheMiddleOfAThousandRows() async throws {
        let (app, runner) = open("rows")
        let clock = ContinuousClock()
        for turn in 1...2 {
            let began = clock.now
            let seen = try await runner.snapshot(includeScreenshot: false)
            print("DirectTree: a thousand rows, look \(turn): \(clock.now - began), \(seen.notes.filter { $0.contains("requests") })")
            let labels = Self.labels(seen.root)
            for row in 497...503 {
                XCTAssertTrue(labels.contains("Row \(row)"), "row \(row) is not in the tree (look \(turn))")
            }
            XCTAssertFalse(seen.treeCut, "look \(turn)")
        }
        let began = clock.now
        let all = try? app.snapshot()
        print("DirectTree: a thousand rows with snapshot(): \(clock.now - began), \(all.map { SnapshotCopy.copy($0).count } ?? 0) elements")
    }

    @MainActor
    func testSevenHundredLines() async throws {
        let (_, runner) = open("lines")
        let seen = try await runner.snapshot(includeScreenshot: false)
        XCTAssertFalse(seen.treeCut)
        let labels = Self.labels(seen.root)
        XCTAssertEqual(labels.filter { $0.hasPrefix("Line ") }.count, 700)
    }

    /// An app that hangs: Jarvis hears so in time, SpringBoard can be read meanwhile, and after
    /// 20 s the runner goes to the Home Screen by itself.
    @MainActor
    func testAnAppThatHangs() async throws {
        let (_, runner) = open("hang", answerLimit: 5)
        let page = try await runner.snapshot(includeScreenshot: false)
        XCTAssertTrue(runner.readsDirectly)
        let button = try XCTUnwrap(Self.find(page.root, "reading.hang")).frame
        let result = try await runner.perform(.tap(x: button.x + button.width / 2, y: button.y + button.height / 2))
        XCTAssertTrue(result.ok, result.error ?? "")
        // The page stops two seconds after the touch.
        try await Task.sleep(for: .seconds(3))

        let clock = ContinuousClock()
        var reports: [String] = []
        var home: RunnerObservation?
        for _ in 0..<6 where home == nil {
            let began = clock.now
            do {
                home = try await runner.snapshot(includeScreenshot: false)
            } catch let report as HungApp.Report {
                reports.append(report.description)
                XCTAssertLessThan(clock.now - began, .seconds(16), "Jarvis has given up on this look")
            }
            print("DirectTree: a look at an app that hangs: \(clock.now - began)")
            let board = clock.now
            XCTAssertGreaterThan(try runner.tree(of: XCUITestPhoneRunner.springboard).count, 1)
            print("DirectTree: SpringBoard meanwhile: \(clock.now - board)")
        }
        XCTAssertFalse(reports.isEmpty, "the app did not hang")
        XCTAssertLessThan(reports.count, 4, "the core ends the task after four looks: \(reports)")
        XCTAssertEqual(home?.appBundleId, XCUITestPhoneRunner.springboard)
        XCTAssertEqual(home?.notes.contains { $0.contains("goes to the Home Screen") }, true, "\(home?.notes ?? [])")
    }

    /// The way out when XCTest itself hangs with the app: from another thread, past XCTest.
    @MainActor
    func testSettingsOpensPastXCTest() async throws {
        executionTimeAllowance = 240
        let app = launchPlayground()
        let runner = XCUITestPhoneRunner()
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.terminate()
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 20))
        await runner.leaveHungApp()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 60), "Settings did not open (\(settings.state.rawValue))")
    }
}
