import XCTest
import JarvisCore
import JarvisKit

/// The app catalog on a simulator: a launch of an app that is not there, and the Apps
/// screen's search.
final class AppCatalogUITests: QATestCase {
    @MainActor
    func testLaunchingAnAppThatIsNotInstalledSaysSo() async throws {
        executionTimeAllowance = 120
        let runner = XCUITestPhoneRunner()
        // The first command also starts XCTest's accessibility; only the opening is timed.
        _ = try await runner.lockState()
        let clock = ContinuousClock()
        let began = clock.now
        let result = try await runner.perform(.launchApp(bundleId: "dev.jarvis.no-such-app"))
        let took = clock.now - began
        print("AppCatalogUITests: an app that is not installed: \(took)")
        XCTAssertFalse(result.ok)
        XCTAssertEqual(result.failure, .notInstalled, "the runner said: \(result.error ?? "nothing")")
        // It took three minutes, and everything else waited (RUN-25). On a phone it has to be done
        // before Jarvis gives a command up, after 16 s.
        XCTAssertLessThan(took, .seconds(15))
    }

    @MainActor
    func testSearchFindsAnAppByName() {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-reset"]
        app.launch()
        let inBar = app.tabBars.buttons["Apps"]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons["Apps"].firstMatch).tap()
        require(app.staticTexts["apps.title"], "the Apps title", in: app)
        let field = app.textFields["apps.search"]
        for _ in 0..<12 where !field.isHittable { app.swipeUp() }
        require(field, "the search field", in: app)
        field.tap()
        field.typeText("whatsapp")
        require(app.buttons["apps.searchResult.net.whatsapp.WhatsApp"], "the WhatsApp result", in: app)
    }
}
