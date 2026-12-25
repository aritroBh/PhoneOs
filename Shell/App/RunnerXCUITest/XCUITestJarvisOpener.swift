import XCTest
import JarvisKit

/// Opens Jarvis through XCUITest. XCUITest can give a launched app an environment; an ordinary
/// app on the phone cannot, which is why the key travels that way.
@MainActor
final class XCUITestJarvisOpener: JarvisOpener {
    /// Longest wait for Jarvis to reach the front.
    private static let launchWait: TimeInterval = 30

    private let runner: XCUITestPhoneRunner

    init(runner: XCUITestPhoneRunner) {
        self.runner = runner
    }

    nonisolated func launch(_ bundleId: String, environment: [String: String]) async -> Bool {
        await open(bundleId) { app in
            app.launchEnvironment = environment
            app.launch()
        }
    }

    nonisolated func activate(_ bundleId: String) async -> Bool {
        await open(bundleId) { $0.activate() }
    }

    private func open(_ bundleId: String, _ start: @MainActor @Sendable (XCUIApplication) -> Void) -> Bool {
        let app = XCUIApplication(bundleIdentifier: bundleId)
        XCTestHabits.leaveAlertsAlone(app)
        XCTestHabits.withoutIdleWait { start(app) }
        guard app.wait(for: .runningForeground, timeout: Self.launchWait) else { return false }
        runner.noteActivated(bundleId)
        return true
    }
}
