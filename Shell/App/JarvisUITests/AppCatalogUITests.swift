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
        let result = try await runner.perform(.launchApp(bundleId: "dev.jarvis.no-such-app"))
        XCTAssertFalse(result.ok)
        XCTAssertEqual(result.failure, .notInstalled, "the runner said: \(result.error ?? "nothing")")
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
