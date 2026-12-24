import Synchronization
import UIKit
import XCTest
import JarvisCore
import JarvisKit

/// The start the owner will see, with two real processes: this one plays the runner app
/// (`RunnerHost` with the real port and XCUITest), Jarvis is the app it launches. It shows what
/// no Linux test can: the key reaches Jarvis in its launch environment, Jarvis finds the runner
/// by itself, notices when it goes, is left alone by a runner that comes back with its key, and
/// goes on with another key when it gets one.
final class RunnerHandoverTests: QATestCase {
    /// One life of a runner: started by `init`, ended by `stop()`.
    @MainActor
    private final class Life {
        let host: RunnerHost
        let log = StateLog()
        private let serving: Task<Void, Never>

        init(runner: XCUITestPhoneRunner, secrets: any SecretStore) {
            let log = log
            let host = RunnerHost(
                ids: JarvisUnderTest.ids, runningAs: JarvisUnderTest.facts.running, runner: runner, port: NWRunnerPort(),
                opener: XCUITestJarvisOpener(runner: runner), secrets: secrets, random: SystemRunnerRandom(),
                onState: { log.add($0) }
            )
            self.host = host
            serving = Task { await host.run() }
        }

        func stop() async {
            serving.cancel()
            await serving.value
        }
    }

    private final class StateLog: Sendable {
        private let states = Mutex<[RunnerHost.State]>([])
        func add(_ state: RunnerHost.State) { states.withLock { $0.append(state) } }
        var all: [RunnerHost.State] { states.withLock { $0 } }
    }

    /// Waits for `condition`, bounded. The pauses leave the main actor free: the runner in this
    /// process answers Jarvis on it.
    @MainActor
    private func wait(_ what: String, timeout: TimeInterval = 60, _ condition: @MainActor () async -> (Bool, String)) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        var last = ""
        while Date() < deadline {
            let (holds, seen) = await condition()
            if holds { return }
            last = seen
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("timed out waiting for: \(what); last seen: \(last)")
    }

    @MainActor
    private func waitUntilServing(_ life: Life) async throws {
        try await wait("the runner serves", timeout: 90) {
            let state = await life.host.state
            return (state == .serving, "\(life.log.all)")
        }
    }

    /// Opens Jarvis's Apps screen, where the runner's tile is.
    @MainActor
    private func openApps(in app: XCUIApplication) async throws {
        let tab = app.tabBars.buttons["Apps"]
        try await wait("the Apps tab") { (tab.exists && tab.isHittable, app.state == .runningForeground ? "Jarvis in front" : "state \(app.state.rawValue)") }
        tab.tap()
    }

    @MainActor
    private func tile(in app: XCUIApplication, says word: String) async throws {
        try await wait("the Runner tile to say \"\(word)\"") {
            let tile = app.descendants(matching: .any)["apps.runnerStatus"].firstMatch
            let label = tile.exists ? tile.label : "(no tile)"
            return (label.contains(word), label)
        }
    }

    @MainActor
    func testJarvisFindsTheRunnerThatStartedIt() async throws {
        executionTimeAllowance = 540
        // Fresh settings: Jarvis's own runner is what a fresh install uses.
        let app = XCUIApplication(bundleIdentifier: Self.appBundleId)
        app.launchArguments = ["-jarvis-reset"]
        app.launch()
        try await openApps(in: app)
        try await tile(in: app, says: "Not started yet")
        let help = app.staticTexts["apps.runnerHelp"]
        XCTAssertTrue(help.exists && help.label.contains(RunnerReadiness.appName), "no word on how to start the runner")

        // The runner starts: it opens Jarvis with the key, and Jarvis finds it by itself.
        let runner = XCUITestPhoneRunner()
        let secrets = InMemorySecretStore()
        let first = Life(runner: runner, secrets: secrets)
        try await waitUntilServing(first)
        XCTAssertEqual(first.log.all, [.starting, .openingJarvis, .serving])
        // The first normal start of this Jarvis: its first run comes up by itself.
        let later = app.buttons["firstRun.later"]
        try await wait("the first run") { (later.exists && later.isHittable, "state \(app.state.rawValue)") }
        later.tap()
        try await openApps(in: app)
        try await tile(in: app, says: "Connected")
        XCTAssertFalse(help.exists, "Jarvis still says how to start a runner it is connected to")

        // The runner goes: Jarvis says so without being asked.
        await first.stop()
        try await tile(in: app, says: "Not running")

        // It is started again with the key it kept: Jarvis comes to the front as it was. The Apps
        // screen is still open; a Jarvis that had been started again would show its first one.
        let second = Life(runner: runner, secrets: secrets)
        try await waitUntilServing(second)
        try await tile(in: app, says: "Connected")
        XCTAssertEqual(second.log.all, [.starting, .openingJarvis, .serving])
        await second.stop()
        try await tile(in: app, says: "Not running")

        // Another key (the runner was installed again): Jarvis is started with it and goes on.
        let third = Life(runner: runner, secrets: InMemorySecretStore())
        try await waitUntilServing(third)
        try await openApps(in: app)
        try await tile(in: app, says: "Connected")

        // Jarvis is closed and opened by its icon. The key is in the Keychain where the app's
        // signature allows one; the unsigned simulator build may have none. Either way a touch
        // on "Open Jarvis" ends connected.
        app.terminate()
        app.launchArguments = []
        app.launch()
        try await openApps(in: app)
        var label = ""
        try await wait("a first look at the runner") {
            label = app.descendants(matching: .any)["apps.runnerStatus"].firstMatch.label
            return (!label.contains("Not checked"), label)
        }
        let note = XCTAttachment(string: "after closing and opening Jarvis: \(label)")
        note.name = "keychain-after-relaunch"
        note.lifetime = .keepAlways
        add(note)
        await third.host.openJarvis()
        let state = await third.host.state
        XCTAssertEqual(state, .serving)
        try await openApps(in: app)
        try await tile(in: app, says: "Connected")
        await third.stop()
    }

    /// With real sockets: while one listener has the port nobody else gets it, and it is free
    /// again after the listener stopped.
    @MainActor
    func testThePortIsNotSharedAndComesBack() async throws {
        let random = SystemRunnerRandom()
        let server = RunnerServer(runner: XCUITestPhoneRunner(), key: try RunnerKey.generate(random), random: random)
        let holder = NWRunnerListener(server: server)
        let taken = try await holder.start(port: 0)
        let port = NWRunnerPort()
        do {
            try await port.open(taken, for: server) { _ in }
            XCTFail("two listeners share port \(taken)")
        } catch {
            // Refused, as it should be.
        }
        holder.stop()
        try await wait("the port to be free again", timeout: 60) {
            do {
                try await port.open(taken, for: server) { _ in }
                return (true, "")
            } catch {
                return (false, "\(error)")
            }
        }
        await port.close()
        await server.stop()
    }

    @MainActor
    func testRunnerScreenSaysWhatToDo() throws {
        let screen = RunnerScreen()
        var touches = 0
        screen.openJarvis = { touches += 1 }

        func find<V: UIView>(_ identifier: String, _ type: V.Type) throws -> V {
            var stack: [UIView] = [screen.view]
            while let view = stack.popLast() {
                if view.accessibilityIdentifier == identifier, let found = view as? V { return found }
                stack.append(contentsOf: view.subviews)
            }
            throw QAError.noAnswer("no view \(identifier) on the runner's screen")
        }
        let title = try find("runner.title", UILabel.self)
        let explanation = try find("runner.explanation", UILabel.self)
        let button = try find("runner.openJarvis", UIButton.self)

        screen.show(.serving)
        XCTAssertEqual(title.text, RunnerHost.State.serving.title)
        XCTAssertEqual(explanation.text, RunnerHost.State.serving.explanation)
        XCTAssertTrue(button.isEnabled)
        button.sendActions(for: .primaryActionTriggered)
        XCTAssertEqual(touches, 1)

        screen.show(.noPort("address in use"))
        XCTAssertEqual(title.text, RunnerHost.State.noPort("").title)
        XCTAssertFalse(button.isEnabled)
    }
}
