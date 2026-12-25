import XCTest

/// Not a test of Jarvis: opens the apps of the tasks with a real model until none asks anything
/// any more, so that the tasks begin on a phone like the owner's (`FirstQuestions`).
/// `Shell/scripts/real-model-qa.sh prepare --part open` runs it once, before the first task, and
/// names the apps; in every other run it is skipped.
final class RealModelFirstOpening: QATestCase {
    /// So long nothing may come up before an app counts as quiet, in seconds. Chosen, not
    /// measured: a question that comes later still is answered before the next task.
    private static let quiet: TimeInterval = 6
    /// More than one: Calendar asked for notifications only when it was opened again.
    private static let openings = 4

    @MainActor
    func testTheAppsAskNothingAnyMore() async throws {
        guard let list = ProcessInfo.processInfo.environment["JARVIS_FIRST_APPS"], !list.isEmpty else {
            throw XCTSkip("no apps named: JARVIS_FIRST_APPS is not set. Only real-model-qa.sh needs this.")
        }
        let apps = list.split(separator: " ").map(String.init)
        executionTimeAllowance = TimeInterval(apps.count * 180)
        var stillAsking: [String] = []
        for id in apps {
            var answered = ["not opened"]
            for opening in 1...Self.openings where !answered.isEmpty {
                let app = XCUIApplication(bundleIdentifier: id)
                // The answers are this test's, not XCTest's.
                XCTestHabits.leaveAlertsAlone(app)
                XCTestHabits.withoutIdleWait { app.launch() }
                answered = await FirstQuestions.answer(in: app, quiet: Self.quiet)
                app.terminate()
                print("first opening of \(id), \(opening): \(answered.isEmpty ? "nothing asked" : answered.joined(separator: " | "))")
            }
            if !answered.isEmpty { stillAsking.append("\(id): \(answered.joined(separator: " | "))") }
        }
        XCUIDevice.shared.press(.home)
        let left = await FirstQuestions.clearTheWay()
        XCTAssertNil(left, "an alert stays over the Home Screen")
        XCTAssertEqual(stillAsking, [], "asked at every opening")
    }
}
