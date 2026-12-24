import Synchronization
import XCTest
import JarvisKit

/// One life of the runner app, played by the test process: `RunnerHost` with the real port and
/// XCUITest. It is started by `init`, opens Jarvis with its key, and serves until `stop()`.
@MainActor
final class PlayedRunner {
    final class StateLog: Sendable {
        private let states = Mutex<[RunnerHost.State]>([])
        func add(_ state: RunnerHost.State) { states.withLock { $0.append(state) } }
        var all: [RunnerHost.State] { states.withLock { $0 } }
    }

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

extension QATestCase {
    /// Waits for `condition`, bounded. The pauses leave the main actor free: the runner in this
    /// process answers Jarvis on it.
    @MainActor
    func wait(_ what: String, timeout: TimeInterval = 60, _ condition: @MainActor () async -> (Bool, String)) async throws {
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

    /// On a new phone the runner opens Jarvis at the first run, over the tabs. The owner does it
    /// later; it does not come up by itself again.
    @MainActor
    func leaveFirstRun(in app: XCUIApplication) async throws {
        let later = app.buttons["firstRun.later"].firstMatch
        try await wait("the first run") {
            (later.exists && later.isHittable, app.state == .runningForeground ? "Jarvis in front, no first run" : "state \(app.state.rawValue)")
        }
        later.tap()
    }

    @MainActor
    func waitUntilServing(_ life: PlayedRunner) async throws {
        try await wait("the runner serves", timeout: 90) {
            let state = await life.host.state
            return (state == .serving, "\(life.log.all)")
        }
    }
}
