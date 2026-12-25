import UIKit
import XCTest
import JarvisCore
import JarvisKit

/// How the runner touches, what it knows about the point under the finger, and the pictures it
/// takes, with the real framework.
final class TouchTests: QATestCase {
    private static func find(_ root: UiNode?, _ identifier: String) -> UiNode? {
        var stack = root.map { [$0] } ?? []
        while let node = stack.popLast() {
            if node.identifier == identifier { return node }
            stack += node.children
        }
        return nil
    }

    private static func middle(_ node: UiNode) -> RunnerCommand {
        .tap(x: node.frame.x + node.frame.width / 2, y: node.frame.y + node.frame.height / 2)
    }

    /// Looks until `identifier` is there.
    @MainActor
    private func look(for identifier: String, _ runner: XCUITestPhoneRunner, file: StaticString = #filePath, line: UInt = #line) async throws -> UiNode {
        for _ in 0..<20 {
            if let node = Self.find(try await runner.snapshot(includeScreenshot: false).root, identifier) { return node }
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no \(identifier) on the screen", file: file, line: line)
        throw XCTSkip("no \(identifier)")
    }

    @MainActor
    private func open(_ page: String) async throws -> (XCUIApplication, XCUITestPhoneRunner) {
        executionTimeAllowance = 300
        let app = launchPlayground()
        let runner = XCUITestPhoneRunner()
        runner.noteActivated(Self.appBundleId)
        let row = try await look(for: page, runner)
        let result = try await runner.perform(Self.middle(row))
        XCTAssertTrue(result.ok, result.error ?? "")
        return (app, runner)
    }

    /// SwiftUI tells of a switch as wide as its row, with the real one inside. The core taps that
    /// one (`jarvis-observe`, compact.rs), so this test does.
    private static func control(_ node: UiNode) -> UiNode {
        node.children.first { $0.role == .switch }.map(control) ?? node
    }

    /// A tap that is too short is missed by some switches.
    @MainActor
    func testTenTapsTurnASwitchTenTimes() async throws {
        let (_, runner) = try await open("playground.toggles")
        var before = try await look(for: "toggles.tips", runner)
        for turn in 1...10 {
            let result = try await runner.perform(Self.middle(Self.control(before)))
            XCTAssertTrue(result.ok, result.error ?? "")
            let after = try await look(for: "toggles.tips", runner)
            XCTAssertNotEqual(after.value, before.value, "tap \(turn) did nothing")
            before = after
        }
    }

    /// The page has to stop where the finger does: the next look reads it, and what ran on past
    /// it is read by nobody.
    @MainActor
    func testADragMovesAListAsFarAsTheFinger() async throws {
        let (_, runner) = try await open("playground.list")
        let row = try await look(for: "list.item.12", runner)
        let result = try await runner.perform(.swipe(from: Point(x: 200, y: row.frame.y), to: Point(x: 200, y: row.frame.y - 300), durationMs: 300))
        XCTAssertTrue(result.ok, result.error ?? "")
        let after = try await look(for: "list.item.12", runner).frame.y
        let moved = row.frame.y - after
        print("TouchTests: a drag of 300 points moved the list by \(moved)")
        // For comparison XCTest's own drag back down, with its rest at the end.
        let ground = XCUIApplication(bundleIdentifier: XCUITestPhoneRunner.springboard).coordinate(withNormalizedOffset: .zero)
        ground.withOffset(CGVector(dx: 200, dy: 400)).press(
            forDuration: Touching.grip, thenDragTo: ground.withOffset(CGVector(dx: 200, dy: 600)), withVelocity: .default, thenHoldForDuration: 0.5)
        let back = try await look(for: "list.item.12", runner).frame.y - after
        print("TouchTests: XCTest's drag of 200 points with a rest of 0.5 s moved it by \(back)")
        // A list keeps the first few points to find out that it is a drag.
        XCTAssertGreaterThan(moved, 270)
        XCTAssertLessThan(moved, 312)
    }

    /// The process of the element at a point: the app's in the app, SpringBoard's on the Home
    /// Screen, whatever state iOS gives the app.
    @MainActor
    func testWhoseElementLiesUnderTheFinger() async throws {
        let (app, runner) = try await open("playground.list")
        let direct = try XCTUnwrap(DirectTree(permission: runner.permission), "this XCTest has no direct request")
        let board = XCUIApplication(bundleIdentifier: XCUITestPhoneRunner.springboard)
        let mine = try XCTUnwrap(direct.place(of: app).flatMap { PrivateCalls.process(of: $0) })
        let system = try XCTUnwrap(direct.place(of: board).flatMap { PrivateCalls.process(of: $0) })
        let size = board.frame.size
        func process(_ x: CGFloat, _ y: CGFloat) -> Int32? { direct.process(atX: Double(size.width * x), y: Double(size.height * y)) }
        let clock = ContinuousClock()
        let began = clock.now
        let hit = process(0.5, 0.5)
        print("TouchTests: XCTest's own question for a point: \(DirectTree.hitReason ?? "works")")
        XCTAssertEqual(hit, mine, "no answer: \(DirectTree.noHit ?? "-")")
        print("TouchTests: whose element it is was answered in \(clock.now - began), \(DirectTree.noHit ?? "with an answer")")
        XCTAssertEqual(process(0.5, 0.75), mine)
        print("TouchTests: app \(mine), SpringBoard \(system), status bar \(String(describing: process(0.1, 0.03))), "
            + "bottom line \(String(describing: process(0.5, 0.995))), active \(direct.activeProcesses)")

        // A touch meant for the app is not sent when the Home Screen is there.
        XCUIDevice.shared.press(.home)
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(process(0.5, 0.5), system)
        runner.noteActivated(Self.appBundleId)
        let late = try await runner.perform(.tap(x: Double(size.width / 2), y: Double(size.height / 2)), expect: CommandExpect(bundleId: Self.appBundleId))
        XCTAssertEqual(late.failure, .stale, "\(late)")
        XCTAssertNotEqual(app.state, .runningForeground)
    }

    /// The picture for the Live view, and one that comes with a look, upright on a phone that
    /// lies on its side.
    @MainActor
    func testPictures() async throws {
        let (_, runner) = try await open("playground.list")
        let live = try await runner.viewerScreenshot()
        let picture = try XCTUnwrap(live, "no picture for the Live view")
        XCTAssertEqual(picture.mimeType, "image/jpeg")
        XCTAssertGreaterThan(picture.pixelHeight, picture.pixelWidth)

        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        safari.launch()
        XCTAssertTrue(safari.wait(for: .runningForeground, timeout: 60))
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        try await Task.sleep(for: .seconds(3))
        let seen = try await runner.snapshot(includeScreenshot: true)
        XCTAssertTrue(seen.isKnownUnlocked, "the runner did not say that the phone is unlocked")
        let shot = try XCTUnwrap(seen.screenshot)
        let image = try XCTUnwrap(UIImage(data: shot.data)?.cgImage)
        print("TouchTests: screen \(String(describing: seen.screenSize)), picture \(image.width) x \(image.height), \(shot.data.count) bytes")
        XCTAssertEqual(UInt32(image.width), shot.pixelWidth)
        XCTAssertEqual(UInt32(image.height), shot.pixelHeight)
        let size = try XCTUnwrap(seen.screenSize)
        XCTAssertEqual(size.width > size.height, image.width > image.height, "the picture lies on its side")
    }

    /// Home leaves the app, and opening an app that is there already does nothing.
    @MainActor
    func testHomeAndAnAppThatIsThere() async throws {
        let (app, runner) = try await open("playground.list")
        let again = try await runner.perform(.launchApp(bundleId: Self.appBundleId))
        XCTAssertTrue(again.ok, again.error ?? "")
        XCTAssertTrue(app.staticTexts["Item 1"].exists, "the page was left")
        let home = try await runner.perform(.pressKey(key: .home))
        XCTAssertTrue(home.ok, home.error ?? "")
        let seen = try await runner.snapshot(includeScreenshot: false)
        XCTAssertEqual(seen.appBundleId, XCUITestPhoneRunner.springboard)
    }
}
