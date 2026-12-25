import CallKit
import Foundation
import XCTest
import JarvisCore
import JarvisKit

/// Jarvis's own runner: one long-running UI test that serves `XCUITestPhoneRunner` (the typed
/// tree the simulator QA uses) to the Jarvis app over the authenticated loopback protocol,
/// until its process is stopped (docs/JARVIS-RUNNER.md). `RunnerHost` (JarvisKit, tested on
/// Linux) holds the order of things; this file gives it the phone. What happens between the
/// start of the process and this test is in `JarvisRunnerStart`.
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
        // Once more, in case XCTest made no object of the principal class.
        JarvisRunnerStart.keepNoPictures()
    }

    /// Nobody reads this test's result, and an issue XCTest records for one failed call must not
    /// end the serving or pile up over days. One thing it can say matters: that iOS took the
    /// permission away. Its text can quote the screen, so only its type is logged.
    override func record(_ issue: XCTIssue) {
        let permission = JarvisRunnerStart.permission
        permission.heard(issue.compactDescription)
        if let details = issue.detailedDescription { permission.heard(details) }
        if let error = issue.associatedError { permission.heard(String(describing: error)) }
        RunnerLog.say("XCTest reported an issue (type \(issue.type.rawValue))\(permission.isMissing ? "; the permission is missing" : "")")
    }

    /// Xcode names its session in the environment; an icon has none.
    private static var startedByXcode: Bool {
        let environment = ProcessInfo.processInfo.environment
        return ["XCTestSessionIdentifier", "XCTestConfigurationFilePath"].contains { !(environment[$0] ?? "").isEmpty }
    }

    /// Whether a call goes on, on the phone, in FaceTime or in an app whose calls iOS shows as its
    /// own. Nothing else about it is asked.
    @MainActor
    private final class Calls {
        private let observer = CXCallObserver()
        var isOneGoingOn: Bool { observer.calls.contains { !$0.hasEnded } }
    }

    @MainActor
    func testServeUntilStopped() async throws {
        try XCTSkipUnless(
            JarvisRunnerStart.serves,
            "in the simulator, set JARVIS_RUNNER_SERVE=1 (the JarvisRunner scheme does) to serve"
        )
        JarvisRunnerStart.testHasBegun()
        continueAfterFailure = true
        // Serve for days; the process is stopped from outside.
        executionTimeAllowance = 7 * 24 * 60 * 60

        let permission = JarvisRunnerStart.permission
        let runner = XCUITestPhoneRunner(permission: permission)
        let screen = JarvisRunnerStart.screen
        let calls = Calls()
        RunnerLog.say("the test has begun, started by \(Self.startedByXcode ? "Xcode" : "itself")")
        let host = RunnerHost(
            ids: JarvisUnderTest.ids,
            runningAs: JarvisUnderTest.facts.running,
            runner: runner,
            port: NWRunnerPort(),
            opener: XCUITestJarvisOpener(runner: runner),
            // This app's own Keychain, whoever started it: what XCTest writes down about a start of
            // Jarvis is a key that is used up by then (`LaunchKey`).
            secrets: KeychainSecretStore(service: KeychainService.runner),
            permission: permission,
            random: SystemRunnerRandom(),
            onState: { state in
                RunnerLog.say(state.title)
                Task { @MainActor in screen.show(state) }
            },
            onEvent: { event in
                // Kinds and reasons only: never the key, a tree, typed text or a URL.
                RunnerLog.say(String(describing: event))
            },
            startedMs: ProcessorTime.processStartedMs(),
            isInCall: { await calls.isOneGoingOn }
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
