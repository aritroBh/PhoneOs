import Foundation
import XCTest
import JarvisCore
import JarvisKit

/// Jarvis's own runner: one long-running UI test that serves `XCUITestPhoneRunner` (the typed
/// tree the simulator QA uses) to the Jarvis app over the authenticated loopback protocol,
/// until its process is stopped (docs/JARVIS-RUNNER.md). `RunnerHost` (JarvisKit, tested on
/// Linux) holds the order of things; this file gives it the phone.
///
/// On an iPhone it serves whenever it is started: from Xcode, by `devicectl`, or by its icon.
/// Then no test configuration comes with it, so nothing here may rely on one: the app is named
/// by its bundle id, worked out from this package (`JarvisUnderTest`).
///
/// In the simulator it serves only when `JARVIS_RUNNER_SERVE=1` is in its environment (the
/// JarvisRunner scheme sets it): the QA build compiles this bundle and must never block on it.
final class JarvisRunnerServeTests: XCTestCase {
    override class func setUp() {
        super.setUp()
        // XCTest films a UI test and keeps pictures of its steps by default. This one runs for
        // days, and what is on the screen must not be stored anywhere. XCTest reads these two
        // from the runner app's own defaults (undocumented; the names are WebDriverAgent's).
        UserDefaults.standard.set(true, forKey: "DisableScreenshots")
        UserDefaults.standard.set(true, forKey: "DisableDiagnosticScreenRecordings")
    }

    /// Nobody reads this test's result, and an issue XCTest records for one failed call must not
    /// end the serving or pile up over days. Its text can quote the screen, so only its type is
    /// logged.
    override func record(_ issue: XCTIssue) {
        NSLog("JarvisRunner: XCTest reported an issue (type %ld)", issue.type.rawValue)
    }

    @MainActor
    func testServeUntilStopped() async throws {
        #if targetEnvironment(simulator)
        try XCTSkipUnless(
            ProcessInfo.processInfo.environment["JARVIS_RUNNER_SERVE"] == "1",
            "in the simulator, set JARVIS_RUNNER_SERVE=1 (the JarvisRunner scheme does) to serve"
        )
        #endif
        continueAfterFailure = true
        // Serve for days; the process is stopped from outside.
        executionTimeAllowance = 7 * 24 * 60 * 60

        let runner = XCUITestPhoneRunner()
        let screen = RunnerScreen()
        let host = RunnerHost(
            ids: JarvisUnderTest.ids,
            runningAs: JarvisUnderTest.facts.running,
            runner: runner,
            port: NWRunnerPort(),
            opener: XCUITestJarvisOpener(runner: runner),
            random: SystemRunnerRandom(),
            onState: { state in
                NSLog("JarvisRunner: %@", state.title)
                Task { @MainActor in screen.show(state) }
            },
            onEvent: { event in
                // Kinds and reasons only: never the key, a tree, typed text or a URL.
                NSLog("JarvisRunner: %@", String(describing: event))
            }
        )
        screen.openJarvis = { Task { await host.openJarvis() } }

        // The main actor stays free while this waits, so the runner's XCUITest calls run and
        // the screen answers touches.
        await host.run()
        // It comes back early only when there is nothing it could serve. The screen says why:
        // it stays for as long as the owner leaves the app open.
        while !Task.isCancelled {
            try await Task.sleep(for: .seconds(60))
        }
    }
}
