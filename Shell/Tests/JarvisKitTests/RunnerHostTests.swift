import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Jarvis's own runner from the start of its process (`RunnerHost`), and what the app says about
// it (`RunnerReadiness`, `RunnerWatch`). The port, the app and the time are fakes; the server,
// the client and the core's channels between them are the real ones.

private let ids = JarvisBundleIds(
    JarvisBundleFacts(running: "org.example.helper.runner.xctrunner", built: "org.example.helper", team: nil), runningAs: .runner
)!

/// A runner that only has a lock state to tell.
private final class PlainRunner: PhoneRunner {
    let failure = Mutex<String?>(nil)
    /// iOS took the permission away.
    let missing = Mutex(false)
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw JarvisRunnerError.runnerFailed("no screen here") }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { RunnerResult(ok: true, error: nil) }
    func lockState() async throws -> DeviceLockState { .unlocked }
    func frontBundleId() async throws -> String? {
        if missing.withLock({ $0 }) { throw AutomationPermission.Missing() }
        if let why = failure.withLock({ $0 }) { throw JarvisRunnerError.runnerFailed(why) }
        return "org.example.helper"
    }
}

/// What happened, in order, over the port, the app and the runner's screen.
private final class Journal: Sendable {
    let lines = Mutex<[String]>([])
    func add(_ line: String) { lines.withLock { $0.append(line) } }
    var all: [String] { lines.withLock { $0 } }
    func count(_ line: String) -> Int { all.filter { $0 == line }.count }
}

/// Time that passes only when somebody sleeps.
private final class SleepingClock: Sendable {
    let now = Mutex<UInt64>(5_000_000)
    let slept = Mutex<[UInt64]>([])
    var clock: @Sendable () -> UInt64 { { [self] in now.withLock { $0 } } }
    var sleep: @Sendable (Duration) async -> Void {
        { [self] d in
            slept.withLock { $0.append(d.wholeMilliseconds) }
            now.withLock { $0 += d.wholeMilliseconds }
            await Task.yield()
        }
    }
}

/// The port: refuses the first `refusals` tries, then hands connections to the server.
private final class FakePort: RunnerPort {
    struct Taken: Error, CustomStringConvertible { var description: String { "address in use" } }
    let journal: Journal
    let refusals: Mutex<Int>
    let server = Mutex<RunnerServer?>(nil)
    let ended = Mutex<(@Sendable (String) -> Void)?>(nil)

    init(_ journal: Journal, refusals: Int = 0) {
        self.journal = journal
        self.refusals = Mutex(refusals)
    }

    func open(_ port: UInt16, for server: RunnerServer, ended: @escaping @Sendable (String) -> Void) async throws {
        let refuse = refusals.withLock { n -> Bool in
            defer { n = max(0, n - 1) }
            return n > 0
        }
        if refuse {
            journal.add("port refused")
            throw Taken()
        }
        journal.add("port \(port) open")
        self.server.withLock { $0 = server }
        self.ended.withLock { $0 = ended }
    }

    func close() async {
        if server.withLock({ s in defer { s = nil }; return s }) != nil { journal.add("port closed") }
    }

    /// The system closes the socket.
    func fail(_ why: String) { ended.withLock { e in defer { e = nil }; return e }?(why) }
}

extension FakePort: RunnerConnector {
    struct Refused: Error {}
    func connect() async throws -> any RunnerByteStream {
        guard let server = server.withLock({ $0 }) else { throw Refused() }
        let (a, b) = InMemoryRunnerPipe.make()
        await server.accept(b)
        return a
    }
}

/// The phone's side of opening an app: keeps every launch, and lets `inFront` act as the app.
private final class FakeOpener: JarvisOpener {
    let journal: Journal
    let environments = Mutex<[[String: String]]>([])
    let reachesFront: Mutex<Bool>
    let inFront: @Sendable () async -> Void

    init(_ journal: Journal, reachesFront: Bool = true, inFront: @escaping @Sendable () async -> Void = {}) {
        self.journal = journal
        self.reachesFront = Mutex(reachesFront)
        self.inFront = inFront
    }

    func launch(_ bundleId: String, environment: [String: String]) async -> Bool {
        journal.add("launch \(bundleId)")
        environments.withLock { $0.append(environment) }
        return reachesFront.withLock { $0 }
    }

    func activate(_ bundleId: String) async -> Bool {
        journal.add("activate \(bundleId)")
        guard reachesFront.withLock({ $0 }) else { return false }
        await inFront()
        return true
    }
}

/// The app's end, one process of it: adopts the key from a launch environment, as `AppModel`
/// does, and talks to the port with the real client. `store`: the app's Keychain.
private struct AppSide: Sendable {
    let store: any SecretStore
    let keys: ProvisionedRunnerKeySource

    init(store: any SecretStore = InMemorySecretStore()) {
        self.store = store
        keys = ProvisionedRunnerKeySource(store: store)
    }

    /// Both processes read one clock on the phone, so both ends read the rig's here.
    func client(_ port: any RunnerConnector, _ time: SleepingClock) -> JarvisRunnerClient {
        JarvisRunnerClient(connector: port, keySource: keys, random: GeneratorRandomSource(), clock: time.clock)
    }
}

private struct NoRandom: RandomSource {
    struct Broken: Error, CustomStringConvertible { var description: String { "no random numbers" } }
    func bytes(count: Int) throws -> Data { throw Broken() }
}

private func eventually(_ what: String, _ condition: @Sendable () async -> Bool) async throws {
    // Bounded by the suite's time limit too; the condition normally holds within milliseconds.
    for _ in 0..<1_000 {
        if await condition() { return }
        try await Task.sleep(for: .milliseconds(5))
    }
    Issue.record("timed out waiting for: \(what)")
}

@Suite("Jarvis's own runner by itself", .timeLimit(.minutes(1)))
struct RunnerHostTests {
    private struct Rig {
        let journal = Journal()
        let time = SleepingClock()
        let port: FakePort
        let opener: FakeOpener
        let permission: AutomationPermission
        let host: RunnerHost

        init(
            ids: JarvisBundleIds? = ids, refusals: Int = 0, reachesFront: Bool = true, runner: any PhoneRunner = PlainRunner(),
            secrets: (any SecretStore)? = nil, permission: AutomationPermission = AutomationPermission(),
            random: any RandomSource = GeneratorRandomSource(), startedMs: UInt64? = nil,
            inFront: @escaping @Sendable () async -> Void = {}
        ) {
            self.permission = permission
            port = FakePort(journal, refusals: refusals)
            opener = FakeOpener(journal, reachesFront: reachesFront, inFront: inFront)
            let journal = journal
            host = RunnerHost(
                ids: ids, runningAs: "com.somebody.renamed", runner: runner, port: port, opener: opener, secrets: secrets,
                permission: permission, random: random,
                onState: { journal.add("\($0)") }, clock: time.clock, startedMs: startedMs, processorSeconds: { 1.5 },
                processorLimit: { (percent: 80, seconds: 60) }, freeMemory: { 2_048 * 1_048_576 }, sleep: time.sleep
            )
        }

        func start() async throws -> Task<Void, Never> {
            let host = host
            let task = Task { await host.run() }
            try await eventually("the runner serves") { await host.state == .serving }
            return task
        }
    }

    @Test("at the start: the port first, then the one app with the key in its launch environment and nothing else")
    func start() async throws {
        let rig = Rig()
        let task = try await rig.start()
        #expect(rig.journal.all == ["starting", "port 47831 open", "openingJarvis", "launch org.example.helper", "serving"])
        let environment = try #require(rig.opener.environments.withLock { $0.first })
        #expect(Array(environment.keys) == [ProvisionedRunnerKeySource.environmentVariable])

        // The app adopts that key and is served; an app without it is not.
        let app = AppSide()
        #expect(try app.keys.adopt(environment: environment))
        #expect(try await app.client(rig.port, rig.time).lockState() == .unlocked)
        let stranger = JarvisRunnerClient(connector: rig.port, keySource: FixedRunnerKeySource(Data(repeating: 1, count: 32)),
                                          random: GeneratorRandomSource(), clock: rig.time.clock)
        await #expect(throws: JarvisRunnerError.self) { try await stranger.lockState() }

        task.cancel()
        await task.value
        #expect(await rig.host.state == .stopped)
        #expect(rig.journal.count("port closed") == 1)
        await #expect(throws: JarvisRunnerError.self) { try await app.client(rig.port, rig.time).lockState() }
    }

    @Test("no app that this runner can name: no key is made or handed out, nothing listens")
    func unknownInstallation() async {
        let rig = Rig(ids: nil)
        await rig.host.run()
        #expect(rig.journal.all == ["starting", "unknownInstallation(runningAs: \"com.somebody.renamed\")"])
        #expect(await rig.host.state.explanation.contains("com.somebody.renamed"))
        await rig.host.openJarvis()
        #expect(rig.opener.environments.withLock { $0.isEmpty })
    }

    @Test("no random numbers: nothing is served, and Jarvis is not opened with a poor key")
    func noKey() async {
        let rig = Rig(random: NoRandom())
        await rig.host.run()
        #expect(rig.journal.all == ["starting", "failed(\"no random numbers\")"])
    }

    @Test("a port another app holds is tried again, less and less often; Jarvis opens once the port is there")
    func portTaken() async throws {
        let rig = Rig(refusals: 6)
        let task = try await rig.start()
        #expect(rig.journal.count("port refused") == 6)
        #expect(rig.time.slept.withLock { Array($0.prefix(6)) } == [1_000, 2_000, 4_000, 8_000, 10_000, 10_000])
        // The owner was told, once, and Jarvis was not restarted for nothing.
        #expect(rig.journal.all.filter { $0.hasPrefix("noPort") } == ["noPort(\"address in use\")"])
        #expect(rig.journal.all.suffix(4) == ["port 47831 open", "openingJarvis", "launch org.example.helper", "serving"])
        task.cancel()
        await task.value
    }

    /// The system closes the sockets of an app it suspended, so a runner that was in the
    /// background may come back with a dead port.
    @Test("a port that closes later is opened again; Jarvis is not restarted and its key still works")
    func portLostLater() async throws {
        let rig = Rig()
        let task = try await rig.start()
        let app = AppSide()
        try app.keys.adopt(environment: rig.opener.environments.withLock { $0[0] })
        let client = app.client(rig.port, rig.time)
        #expect(try await client.lockState() == .unlocked)
        await client.disconnect()

        rig.port.fail("the socket was closed by the system")
        try await eventually("the port is open again") { rig.journal.count("port 47831 open") == 2 && rig.journal.all.last == "serving" }
        #expect(rig.journal.all.contains("noPort(\"the socket was closed by the system\")"))
        #expect(rig.journal.count("launch org.example.helper") == 1)
        #expect(try await client.lockState() == .unlocked)
        task.cancel()
        await task.value
    }

    /// The runner app was closed and opened again. Launching Jarvis with a key ends the Jarvis
    /// that runs, with its loaded model and its task, so that must not happen without need.
    @Test("a runner started again keeps its key and leaves a running Jarvis alone")
    func startedAgainWithItsKey() async throws {
        let secrets = InMemorySecretStore()
        let first = Rig(secrets: secrets)
        let firstTask = try await first.start()
        #expect(first.journal.all.contains("launch org.example.helper"), "the first start has to hand the key over")
        let app = AppSide()
        try app.keys.adopt(environment: first.opener.environments.withLock { $0[0] })
        #expect(try await app.client(first.port, first.time).lockState() == .unlocked)
        firstTask.cancel()
        await firstTask.value

        let client = Mutex<JarvisRunnerClient?>(nil)
        let second = Rig(secrets: secrets, inFront: { _ = try? await client.withLock({ $0 })?.frontBundleId() })
        client.withLock { $0 = app.client(second.port, second.time) }
        let secondTask = try await second.start()
        #expect(second.journal.all == ["starting", "port 47831 open", "openingJarvis", "activate org.example.helper", "serving"])
        #expect(second.opener.environments.withLock { $0.isEmpty }, "the key was handed out again without need")
        #expect(try await client.withLock({ $0 })?.lockState() == .unlocked)
        secondTask.cancel()
        await secondTask.value
    }

    /// The rule changed: every start of Jarvis gets a key of its own (before: the same one again,
    /// which was the lasting key and stood in the record of every launch).
    @Test("a runner with a kept key starts a Jarvis that does not have it again, with a new launch key")
    func startedAgainAndJarvisLostTheKey() async throws {
        let secrets = InMemorySecretStore()
        let first = Rig(secrets: secrets)
        let firstTask = try await first.start()
        let app = AppSide()
        try app.keys.adopt(environment: first.opener.environments.withLock { $0[0] })
        #expect(try await app.client(first.port, first.time).lockState() == .unlocked)
        firstTask.cancel()
        await firstTask.value

        let second = Rig(secrets: secrets) // this Jarvis comes to the front and never uses the runner
        let secondTask = try await second.start()
        #expect(second.journal.all.suffix(3) == ["activate org.example.helper", "launch org.example.helper", "serving"])
        #expect(second.opener.environments.withLock { $0[0] } != first.opener.environments.withLock { $0[0] })
        #expect(second.time.slept.withLock { $0.reduce(0, +) } >= RunnerHost.answerWait.wholeMilliseconds)
        secondTask.cancel()
        await secondTask.value
    }

    @Test("a Keychain that refuses, or that holds something that is no key: a new key, and Jarvis gets it")
    func keptKeyUnusable() async throws {
        struct Refusing: SecretStore {
            struct Refused: Error {}
            func read(_ key: String) throws -> String? { throw Refused() }
            func write(_ key: String, _ value: String) throws { throw Refused() }
            func delete(_ key: String) throws { throw Refused() }
        }
        let damaged = InMemorySecretStore([ProvisionedRunnerKeySource.secretKey: "no key"])
        for secrets in [Refusing() as any SecretStore, damaged] {
            let rig = Rig(secrets: secrets)
            let task = try await rig.start()
            #expect(rig.journal.all.suffix(2) == ["launch org.example.helper", "serving"])
            let app = AppSide()
            try app.keys.adopt(environment: rig.opener.environments.withLock { $0[0] })
            #expect(try await app.client(rig.port, rig.time).lockState() == .unlocked)
            task.cancel()
            await task.value
        }
        // What was damaged is replaced, so the next start has a key.
        #expect(ProvisionedRunnerKeySource(store: damaged).runnerKeys()?.lasting != nil)
    }

    /// Without a place to keep it (the Keychain refuses).
    @Test("a runner that keeps no key has a new one at every start: the old one stops working, and the app goes on with the one it is given")
    func startedAgain() async throws {
        let first = Rig()
        let firstTask = try await first.start()
        let app = AppSide()
        try app.keys.adopt(environment: first.opener.environments.withLock { $0[0] })
        #expect(try await app.client(first.port, first.time).lockState() == .unlocked)
        firstTask.cancel()
        await firstTask.value

        let second = Rig()
        let secondTask = try await second.start()
        #expect(first.opener.environments.withLock { $0[0] } != second.opener.environments.withLock { $0[0] })
        let client = app.client(second.port, second.time)
        await #expect(throws: JarvisRunnerError.unauthenticated) { try await client.lockState() }
        // Jarvis is launched with the new key and adopts it; the same client object then works.
        try app.keys.adopt(environment: second.opener.environments.withLock { $0[0] })
        #expect(try await client.lockState() == .unlocked)
        secondTask.cancel()
        await secondTask.value
    }

    @Test("Jarvis that does not come to the front is said, with the id looked for; a touch tries again")
    func jarvisMissing() async throws {
        let rig = Rig(reachesFront: false)
        let host = rig.host
        let task = Task { await host.run() }
        try await eventually("the failure is said") { await host.state == .jarvisDidNotOpen(id: "org.example.helper") }
        #expect(await host.state.explanation.contains("org.example.helper"))
        #expect(await host.state.canOpenJarvis)
        rig.opener.reachesFront.withLock { $0 = true }
        await host.openJarvis()
        #expect(await host.state == .serving)
        #expect(rig.journal.count("launch org.example.helper") == 2)
        task.cancel()
        await task.value
    }

    @Test("a touch on Open Jarvis leaves a Jarvis that has the key as it is")
    func openKeepsJarvis() async throws {
        let app = AppSide()
        let client = Mutex<JarvisRunnerClient?>(nil)
        // In front, Jarvis looks for its runner.
        let rig = Rig(inFront: { _ = try? await client.withLock({ $0 })?.frontBundleId() })
        let task = try await rig.start()
        try app.keys.adopt(environment: rig.opener.environments.withLock { $0[0] })
        client.withLock { $0 = app.client(rig.port, rig.time) }

        await rig.host.openJarvis()
        #expect(rig.journal.count("activate org.example.helper") == 1)
        #expect(rig.journal.count("launch org.example.helper") == 1, "Jarvis was restarted although it had the key")
        #expect(await rig.host.state == .serving)
        task.cancel()
        await task.value
    }

    /// A model on the phone thinks for longer than `answerWait` about one step, so the running
    /// task may have nothing to ask of the runner in that time.
    @Test("a Jarvis in the middle of a task is not started again: it looks once when it comes to the front")
    func openKeepsRunningTask() async throws {
        let app = AppSide()
        let client = Mutex<JarvisRunnerClient?>(nil)
        let rig = Rig(inFront: {
            // As the app does it (`AppModel.watchRunner`), with a task that is running.
            let watch = RunnerWatch(probe: { _ = try await client.withLock({ $0 })?.frontBundleId() })
            let looked = Mutex(false)
            let looking = Task { await watch.run(skip: { true }, report: { _ in looked.withLock { $0 = true } }) }
            try? await eventually("Jarvis looks for its runner") { looked.withLock { $0 } }
            looking.cancel()
            await looking.value
        })
        let task = try await rig.start()
        try app.keys.adopt(environment: rig.opener.environments.withLock { $0[0] })
        client.withLock { $0 = app.client(rig.port, rig.time) }
        await rig.host.openJarvis()
        #expect(rig.journal.count("activate org.example.helper") == 1)
        #expect(rig.journal.count("launch org.example.helper") == 1, "Jarvis was restarted in the middle of a task")
        task.cancel()
        await task.value
    }

    /// The rule changed: a new launch key each time (before: the same key, the lasting one).
    @Test("a touch on Open Jarvis starts a Jarvis without the key again, with a new launch key, after waiting for it to look")
    func openGivesKeyAgain() async throws {
        let rig = Rig()
        let task = try await rig.start()
        await rig.host.openJarvis()
        #expect(rig.journal.count("activate org.example.helper") == 1)
        #expect(rig.journal.count("launch org.example.helper") == 2)
        #expect(rig.opener.environments.withLock { $0.count == 2 && $0[0] != $0[1] })
        // It waited as long as Jarvis needs to look for its runner once, by the fake clock.
        let waited = rig.time.slept.withLock { $0.reduce(0, +) }
        #expect(waited >= RunnerHost.answerWait.wholeMilliseconds && waited < 2 * RunnerHost.answerWait.wholeMilliseconds)
        task.cancel()
        await task.value
    }

    @Test("a touch while the port is closed or Jarvis is being opened does nothing")
    func openRefused() async throws {
        for state in [RunnerHost.State.starting, .noPort("x"), .openingJarvis, .unknownInstallation(runningAs: "a"), .notAllowed, .failed("x"), .stopped] {
            #expect(!state.canOpenJarvis, "\(state)")
        }
        let rig = Rig()
        await rig.host.openJarvis() // not started yet
        #expect(rig.journal.all.isEmpty)
    }

    /// Reads an empty screen.
    private struct ReadingRunner: PhoneRunner {
        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            let whole = Rect(x: 0, y: 0, width: 440, height: 956)
            let root = UiNode(role: .application, label: nil, value: nil, identifier: nil, placeholder: nil, frame: whole, enabled: true,
                              visible: true, hittable: true, focused: false, selected: false, secure: false, children: [])
            return RunnerObservation(root: root, appBundleId: "org.example.helper", screenSize: Size(width: 440, height: 956), notes: ["its own note"])
        }
        func perform(_ command: RunnerCommand) async throws -> RunnerResult { RunnerResult(ok: true, error: nil) }
        func frontBundleId() async throws -> String? { "org.example.helper" }
    }

    @Test("with every screen the runner says when it was started, when it could work, how it opened Jarvis, and what it has computed")
    func saysItsFacts() async throws {
        let app = AppSide()
        let client = Mutex<JarvisRunnerClient?>(nil)
        let rig = Rig(runner: ReadingRunner(), startedMs: 4_990_000, inFront: { _ = try? await client.withLock({ $0 })?.frontBundleId() })
        let task = try await rig.start()
        try app.keys.adopt(environment: rig.opener.environments.withLock { $0[0] })
        client.withLock { $0 = app.client(rig.port, rig.time) }
        func facts() async throws -> RunnerFacts? {
            let seen = try await #require(client.withLock { $0 }).snapshot(includeScreenshot: false)
            #expect(seen.notes.first == "its own note" && seen.notes.count == 2)
            return seen.notes.last.flatMap(RunnerFacts.init(note:))
        }
        #expect(try await facts() == RunnerFacts(startedMs: 4_990_000, begunMs: 5_000_000, openedMs: 5_000_000, openedAfresh: true, processorMs: 1_500,
                                              limit: .init(percent: 80, seconds: 60), freeMB: 2_048))

        // "Open Jarvis" some time later finds a Jarvis that has the key.
        rig.time.now.withLock { $0 += 60_000 }
        await rig.host.openJarvis()
        #expect(try await facts() == RunnerFacts(startedMs: 4_990_000, begunMs: 5_000_000, openedMs: 5_060_000, openedAfresh: false, processorMs: 1_500,
                                              limit: .init(percent: 80, seconds: 60), freeMB: 2_048))
        task.cancel()
        await task.value
    }

    @Test("every state has words for the owner")
    func words() {
        let states: [RunnerHost.State] = [
            .starting, .unknownInstallation(runningAs: "a.b"), .unknownInstallation(runningAs: ""), .noPort("why"), .openingJarvis,
            .jarvisDidNotOpen(id: "a.b"), .jarvisCrowdedOut, .serving, .notAllowed, .failed("why"), .stopped,
        ]
        for state in states {
            #expect(!state.title.isEmpty && !state.explanation.isEmpty, "\(state)")
        }
        #expect(RunnerHost.State.serving.explanation.contains("go back to Jarvis"))
        #expect(RunnerHost.State.notAllowed.explanation.contains("Close this app in the app switcher, then open it again"))
    }

    @Test("the runner's screen says that iOS took the permission away, and no longer when it is back")
    func permissionOnScreen() async throws {
        let rig = Rig()
        rig.permission.heard("Timed out while enabling automation mode.") // nobody entered the passcode
        let task = Task { await rig.host.run() }
        try await eventually("the screen says it") { await rig.host.state == .notAllowed }
        #expect(!rig.journal.all.contains("serving"))
        // The port is open all the same: Jarvis asks there and tells the owner.
        #expect(rig.journal.count("port 47831 open") == 1)
        try rig.permission.checking {}
        try await eventually("the screen says that it runs") { await rig.host.state == .serving }
        rig.permission.heard("Not authorized for performing UI testing actions")
        try await eventually("the screen says it again") { await rig.host.state == .notAllowed }

        task.cancel()
        await task.value
        #expect(await rig.host.state == .stopped)
        // The runner has stopped, and what the permission does no longer matters.
        try rig.permission.checking {}
        for _ in 0..<50 { await Task.yield() }
        #expect(await rig.host.state == .stopped)
    }
}

/// GAP-23. A call, an alarm or another app takes the sound that keeps Jarvis running, and iOS stops
/// it in the middle of a task. The owner had to open it by hand, although the runner goes on.
@Suite("A Jarvis that iOS stopped in the middle of its work is opened by the runner", .timeLimit(.minutes(1)))
struct SuspendedJarvisTests {
    private final class Phone: PhoneRunner {
        struct State {
            var isLocked = false
            var front = "com.apple.MobileSMS"
            var isInCall = false
        }
        let state = Mutex(State())
        let look = Latch()
        func set(_ change: (inout State) -> Void) { state.withLock { change(&$0) } }
        var now: State { state.withLock { $0 } }

        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
            await look.hang()
            throw JarvisRunnerError.runnerFailed("no screen here")
        }
        func perform(_ command: RunnerCommand) async throws -> RunnerResult { RunnerResult(ok: true, error: nil) }
        func lockState() async throws -> DeviceLockState { now.isLocked ? .locked : .unlocked }
        func frontBundleId() async throws -> String? { now.front }
    }

    /// The runner, and a Jarvis that is connected to it.
    private struct Rig {
        let journal = Journal()
        let time = SleepingClock()
        let phone = Phone()
        let port: FakePort
        let host: RunnerHost
        let client: JarvisRunnerClient
        let serving: Task<Void, Never>

        init(knowsOfCalls: Bool = true) async throws {
            port = FakePort(journal)
            let (journal, time, phone) = (journal, time, phone)
            let opener = FakeOpener(journal, inFront: { phone.set { $0.front = "org.example.helper" } })
            let isInCall: @Sendable () async -> Bool = { phone.now.isInCall }
            let host = RunnerHost(
                ids: ids, runningAs: "x", runner: phone, port: port, opener: opener, secrets: nil, random: GeneratorRandomSource(),
                onState: { journal.add("\($0)") }, clock: time.clock, isInCall: knowsOfCalls ? isInCall : nil, sleep: time.sleep
            )
            self.host = host
            serving = Task { await host.run() }
            try await eventually("the runner serves") { await host.state == .serving }
            let app = AppSide()
            try app.keys.adopt(environment: opener.environments.withLock { $0[0] })
            client = app.client(port, time)
        }

        var opened: Int { journal.count("activate org.example.helper") }

        /// So many seconds pass without a word from Jarvis, and the runner looks.
        func silence(_ seconds: UInt64) async {
            time.now.withLock { $0 += seconds * 1_000 }
            await host.bringBackSuspendedJarvis()
        }

        func end() async {
            phone.look.release()
            serving.cancel()
            await serving.value
        }
    }

    @Test("after ten seconds without a word, as it is, and once for each silence")
    func opened() async throws {
        let rig = try await Rig()
        // The model computes for a step: that is what Jarvis asks meanwhile.
        #expect(try await rig.client.stayAwake() == .unlocked)
        await rig.silence(9)
        #expect(rig.opened == 0)
        await rig.silence(1)
        #expect(rig.opened == 1)
        #expect(rig.journal.all.suffix(3) == ["openingJarvis", "activate org.example.helper", "serving"])
        #expect(rig.journal.count("launch org.example.helper") == 1, "started anew, with its task lost")
        // The owner has gone on to something else, and Jarvis still says nothing.
        rig.phone.set { $0.front = "com.apple.MobileSMS" }
        await rig.silence(60)
        #expect(rig.opened == 1, "the owner cannot get away from Jarvis")
        // It is back at work, and is stopped once more.
        _ = try await rig.client.stayAwake()
        await rig.silence(10)
        #expect(rig.opened == 2)
        await rig.end()
    }

    @Test("never during a call, on a locked phone, or over Jarvis itself; but once that is over", arguments: ["call", "lock", "front"])
    func waits(for what: String) async throws {
        let rig = try await Rig()
        _ = try await rig.client.stayAwake()
        rig.phone.set { s in
            switch what {
            case "call": s.isInCall = true
            case "lock": s.isLocked = true
            default: s.front = "org.example.helper"
            }
        }
        await rig.silence(300)
        #expect(rig.opened == 0)
        rig.phone.set { $0 = .init() }
        await rig.silence(2)
        #expect(rig.opened == 1)
        await rig.end()
    }

    @Test("a silence that means nothing: the run has ended or waits for the owner, Jarvis was closed, nothing runs, or it waits for the runner",
          arguments: ["rests", "asks", "closed", "idle", "busy"])
    func meansNothing(why: String) async throws {
        let rig = try await Rig()
        if why != "idle" { _ = try await rig.client.stayAwake() }
        switch why {
        case "rests": await rig.client.jarvisRests()
        case "asks": _ = try await rig.client.lockState()
        case "closed": await rig.client.disconnect()
        case "idle": _ = try await rig.client.frontBundleId()
        default:
            let client = rig.client
            Task { _ = try? await client.snapshot(includeScreenshot: false) }
            try await eventually("the look") { rig.phone.look.entered == 1 }
        }
        if why == "closed" {
            let host = rig.host
            try await eventually("the runner to notice") { await host.silentSinceMs == nil }
        }
        await rig.silence(12)
        #expect(rig.opened == 0)
        await rig.end()
    }

    @Test("a runner that cannot tell whether a call goes on opens nothing")
    func knowsNothingOfCalls() async throws {
        let rig = try await Rig(knowsOfCalls: false)
        _ = try await rig.client.stayAwake()
        await rig.silence(300)
        #expect(rig.opened == 0)
        await rig.end()
    }

    @Test("it looks by itself")
    func byItself() async throws {
        let rig = try await Rig()
        _ = try await rig.client.stayAwake()
        rig.time.now.withLock { $0 += 10_000 }
        try await eventually("Jarvis to be opened") { rig.opened == 1 }
        await rig.end()
    }
}

/// A key handed over in a launch environment may stand in a record of that launch. So it is good
/// for one handshake, and either app may be ended at any moment of it.
@Suite("The key of one start of Jarvis", .timeLimit(.minutes(1)))
struct LaunchKeyTests {
    /// The port of one phone: whichever server listens there now. `between` stands between the two
    /// ends of a new connection.
    private final class Port: RunnerConnector {
        struct Refused: Error {}
        let server = Mutex<RunnerServer?>(nil)
        let between = Mutex<(@Sendable (InMemoryRunnerStream) -> any RunnerByteStream)?>(nil)

        func connect() async throws -> any RunnerByteStream {
            guard let server = server.withLock({ $0 }) else { throw Refused() }
            let (near, far) = InMemoryRunnerPipe.make()
            await server.accept(far)
            return between.withLock { $0 }?(near) ?? near
        }
    }

    /// Jarvis's end of a connection in which something happens at its `n`th write.
    private struct Tripwire: RunnerByteStream {
        let inner: InMemoryRunnerStream
        let writes = Counter()
        let at: Int
        /// `false`: the bytes do not leave, and the connection ends there.
        let goesOn: Bool
        let trip: @Sendable () async -> Void

        final class Counter: Sendable {
            let n = Mutex(0)
            func next() -> Int { n.withLock { $0 += 1; return $0 } }
        }

        func write(_ bytes: Data) async throws {
            guard writes.next() == at else { return try await inner.write(bytes) }
            if goesOn { try await inner.write(bytes) }
            await trip()
            await inner.close()
            throw RunnerStreamClosed()
        }
        func read() async throws -> Data? { try await inner.read() }
        func close() async { await inner.close() }
        var isKnownClosed: Bool { inner.isKnownClosed }
    }

    /// The runner app's process. `keychain`: what the next one finds.
    private static func runner(
        _ port: Port, _ keychain: any SecretStore, _ time: SleepingClock = SleepingClock(), onEvent: @escaping @Sendable (RunnerServer.Event) -> Void = { _ in }
    ) -> RunnerServer {
        let keys = ProvisionedRunnerKeySource(store: keychain)
        let server = RunnerServer(runner: PlainRunner(), key: keys.runnerKeys()?.lasting, random: GeneratorRandomSource(),
                                  onNewKey: { keys.keep($0) }, onEvent: onEvent, clock: time.clock)
        port.server.withLock { $0 = server }
        return server
    }

    /// Starts Jarvis with a launch key, as the runner does.
    private func launch(_ runner: RunnerServer, _ keychain: any SecretStore) async throws -> (AppSide, environment: [String: String]) {
        let environment = ProvisionedRunnerKeySource.environment(for: try RunnerKey.generate(GeneratorRandomSource()))
        await runner.expect(launchKey: try RunnerKey.fromText(environment.values.first!))
        let app = AppSide(store: keychain)
        try app.keys.adopt(environment: environment)
        return (app, environment)
    }

    private func look(_ app: AppSide, _ port: Port, _ time: SleepingClock = SleepingClock()) async -> RunnerReadiness {
        let client = app.client(port, time)
        let status = await RunnerWatch(probe: { _ = try await client.frontBundleId() }).look()
        await client.disconnect()
        return status
    }

    /// A client moved by hand: it has the runner's proof, and its own stays back until `prove`.
    private struct ByHand {
        let near: InMemoryRunnerStream
        let channel: JarvisRunnerClientChannel
        let proof: Data

        init(_ runner: RunnerServer, lasting: String? = nil, launch: [String: String] = [:]) async throws {
            let (near, far) = InMemoryRunnerPipe.make()
            await runner.accept(far)
            channel = try .withKeys(lasting: lasting.flatMap { Data(base64Encoded: $0) }, launch: launch.values.first.flatMap { Data(base64Encoded: $0) },
                                    entropy: GeneratorRandomSource().bytes(count: 32))
            try await near.write(try channel.start())
            var proof = Data()
            for event in try channel.receive(bytes: try #require(try await near.read())) {
                if case .send(let bytes) = event { proof = bytes }
            }
            (self.near, self.proof) = (near, proof)
        }

        /// Sends the proof and a question; whether the runner answers.
        func prove() async throws -> Bool {
            let question = try channel.request(request: .lockState, notAfterMs: .max)
            try await near.write(proof + question.bytes)
            return try await near.read() != nil
        }
    }

    /// The runner has several connections open at a time, each set up with the keys of that
    /// moment, and what one of them proves changes the keys for all.
    @Test("connections side by side: a launch key counts for the first that proves it, a lasting key not after it was replaced, a launch key not after the next start")
    func sideBySide() async throws {
        let (port, inRunner) = (Port(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        func kept() throws -> String { try #require(try inRunner.read(ProvisionedRunnerKeySource.secretKey)) }

        let (_, launched) = try await launch(runner, InMemorySecretStore())
        let (first, second) = (try await ByHand(runner, launch: launched), try await ByHand(runner, launch: launched))
        #expect(try await first.prove())
        let key = try kept()
        #expect(try await !second.prove(), "one launch key opened two connections")
        #expect(try kept() == key)

        let old = try await ByHand(runner, lasting: key)
        let (jarvis, _) = try await launch(runner, InMemorySecretStore())
        #expect(await look(jarvis, port) == .ready)
        #expect(try kept() != key)
        #expect(try await !old.prove(), "a lasting key that was replaced still opens a connection")

        let (_, before) = try await launch(runner, InMemorySecretStore())
        let early = try await ByHand(runner, launch: before)
        let (next, _) = try await launch(runner, InMemorySecretStore())
        #expect(try await !early.prove(), "the key of an earlier start still opens a connection")
        #expect(await look(next, port) == .ready)

        let last = try await ByHand(runner, lasting: kept())
        let (another, _) = try await launch(runner, InMemorySecretStore())
        #expect(try await last.prove())
        #expect(await look(another, port) == .ready, "the Jarvis before it used up the key of the next start")
    }

    @Test("it opens one handshake; the key that comes out of it is another one, the same in both Keychains, and outlives both processes")
    func once() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (jarvis, environment) = try await launch(runner, inJarvis)
        #expect(await look(jarvis, port) == .ready)
        let kept = try #require(try inRunner.read(ProvisionedRunnerKeySource.secretKey))
        #expect(try inJarvis.read(ProvisionedRunnerKeySource.secretKey) == kept)
        #expect(kept != environment.values.first)

        // Whoever has the environment of that start: refused by this runner and by the next one.
        for server in [runner, Self.runner(port, inRunner)] {
            port.server.withLock { $0 = server }
            let reader = AppSide()
            try reader.keys.adopt(environment: environment)
            #expect(await look(reader, port) == .wrongKey)
            #expect(await look(AppSide(store: inJarvis), port) == .ready)
        }
    }

    /// Nothing was sent when Jarvis had stored the key: the runner still waits for the launch key.
    @Test("Jarvis ended after it stored the key and before the runner heard of it: the runner starts it again; a Jarvis that lives on needs nothing")
    func endedBeforeTheRunnerKnew() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (jarvis, _) = try await launch(runner, inJarvis)
        // The first write is the hello, the second the proof that tells the runner.
        port.between.withLock { $0 = { Tripwire(inner: $0, at: 2, goesOn: false, trip: {}) } }
        #expect(await look(jarvis, port) != .ready)
        port.between.withLock { $0 = nil }
        #expect(try inJarvis.read(ProvisionedRunnerKeySource.secretKey) != nil)
        #expect(try inRunner.read(ProvisionedRunnerKeySource.secretKey) == nil)

        // Opened by its icon, Jarvis has a key the runner never got. It says so, and the next
        // start by the runner ("Open Jarvis") puts it right.
        #expect(await look(AppSide(store: inJarvis), port) == .wrongKey)
        // The process that did not end has the launch key still.
        #expect(await look(jarvis, port) == .ready)
        #expect(await look(AppSide(store: inJarvis), port) == .ready)
    }

    @Test("the same, and Jarvis is gone for good: started again by the runner it is connected")
    func startedAgainAfterThat() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (first, _) = try await launch(runner, inJarvis)
        port.between.withLock { $0 = { Tripwire(inner: $0, at: 2, goesOn: false, trip: {}) } }
        #expect(await look(first, port) != .ready)
        port.between.withLock { $0 = nil }
        let (second, _) = try await launch(runner, inJarvis)
        #expect(await look(second, port) == .ready)
        #expect(await look(AppSide(store: inJarvis), port) == .ready)
    }

    @Test("Jarvis ended after the runner heard of the key and before its first answer: both have it")
    func endedBeforeTheAnswer() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (jarvis, environment) = try await launch(runner, inJarvis)
        port.between.withLock { $0 = { near in
            Tripwire(inner: near, at: 2, goesOn: true, trip: {
                try? await eventually("the runner stored the key") { (try? inRunner.read(ProvisionedRunnerKeySource.secretKey)) != nil }
            })
        } }
        #expect(await look(jarvis, port) != .ready)
        port.between.withLock { $0 = nil }
        #expect(await look(AppSide(store: inJarvis), port) == .ready)
        // Used up, although Jarvis never had an answer.
        let reader = AppSide()
        try reader.keys.adopt(environment: environment)
        #expect(await look(reader, port) == .wrongKey)
    }

    /// The next try, 200 ms later, has to go on with the key the one before came to.
    @Test("a connection that breaks after the key was exchanged and before the first question: the same look succeeds")
    func breaksBeforeTheFirstQuestion() async throws {
        let (port, inRunner) = (Port(), InMemorySecretStore())
        let (jarvis, _) = try await launch(Self.runner(port, inRunner), InMemorySecretStore())
        let broken = Mutex(false)
        port.between.withLock { $0 = { near in
            guard broken.withLock({ b in defer { b = true }; return !b }) else { return near }
            return Tripwire(inner: near, at: 3, goesOn: false, trip: {
                try? await eventually("the runner stored the key") { (try? inRunner.read(ProvisionedRunnerKeySource.secretKey)) != nil }
            })
        } }
        #expect(await look(jarvis, port) == .ready)
        #expect(broken.withLock { $0 })
    }

    @Test("the runner ended before Jarvis looked: the key of that start is worth nothing for the next runner, and Jarvis goes on with the lasting one")
    func runnerEndedFirst() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let (jarvis, _) = try await launch(Self.runner(port, inRunner), inJarvis)
        _ = Self.runner(port, inRunner)
        #expect(await look(jarvis, port) == .wrongKey)

        // Later, with a key both have: a start by a runner that ended at once changes nothing.
        let (again, _) = try await launch(Self.runner(port, inRunner), inJarvis)
        #expect(await look(again, port) == .ready)
        let (third, _) = try await launch(Self.runner(port, inRunner), inJarvis)
        _ = Self.runner(port, inRunner)
        #expect(await look(third, port) == .ready)
    }

    @Test("two starts in quick succession: the first key is worth nothing once there is a second, also when it is proved at that very moment")
    func twoStarts() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (_, first) = try await launch(runner, inJarvis)
        let (second, _) = try await launch(runner, inJarvis)
        let reader = AppSide()
        try reader.keys.adopt(environment: first)
        #expect(await look(reader, port) == .wrongKey)
        #expect(await look(second, port) == .ready)

        // Jarvis is started again while the process before it proves its key.
        let other = InMemorySecretStore()
        let (third, _) = try await launch(runner, other)
        let started = Mutex<AppSide?>(nil)
        port.between.withLock { $0 = { near in
            Tripwire(inner: near, at: 2, goesOn: false, trip: {
                let (fourth, _) = (try? await launch(runner, other)) ?? (AppSide(), [:])
                started.withLock { $0 = fourth }
            })
        } }
        #expect(await look(third, port) != .ready)
        port.between.withLock { $0 = nil }
        #expect(await look(try #require(started.withLock { $0 }), port) == .ready)
        #expect(await look(third, port) == .wrongKey)
    }

    @Test("an environment of an earlier start comes back: Jarvis goes on with the lasting key")
    func oldEnvironment() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        let (first, old) = try await launch(runner, inJarvis)
        #expect(await look(first, port) == .ready)
        let kept = try inJarvis.read(ProvisionedRunnerKeySource.secretKey)

        let again = AppSide(store: inJarvis)
        try again.keys.adopt(environment: old)
        #expect(await look(again, port) == .ready)
        #expect(try inJarvis.read(ProvisionedRunnerKeySource.secretKey) == kept)
        #expect(again.keys.runnerKeys()?.launch == nil, "the old key is still there for whoever plays the runner")
    }

    /// Jarvis may have the lasting key after all, and did not show it in time.
    @Test("a Jarvis that is started again although it has the lasting key keeps that one, and the launch key is used up all the same")
    func notNeeded() async throws {
        let (port, inRunner, inJarvis) = (Port(), InMemorySecretStore(), InMemorySecretStore())
        let runner = Self.runner(port, inRunner)
        #expect(await look(try await launch(runner, inJarvis).0, port) == .ready)
        let kept = try inJarvis.read(ProvisionedRunnerKeySource.secretKey)

        let (again, environment) = try await launch(runner, inJarvis)
        #expect(await look(again, port) == .ready)
        #expect(try inJarvis.read(ProvisionedRunnerKeySource.secretKey) == kept)
        #expect(try inRunner.read(ProvisionedRunnerKeySource.secretKey) == kept)
        let reader = AppSide()
        try reader.keys.adopt(environment: environment)
        #expect(await look(reader, port) == .wrongKey)
    }

    @Test("a launch key that nobody proved is good for ten minutes, by the runner's clock")
    func runsOut() async throws {
        let (port, time) = (Port(), SleepingClock())
        let runner = Self.runner(port, InMemorySecretStore(), time)
        let (early, _) = try await launch(runner, InMemorySecretStore())
        time.now.withLock { $0 += LaunchKey.lifetime.wholeMilliseconds - 1 }
        #expect(await look(early, port, time) == .ready)
        let (late, _) = try await launch(runner, InMemorySecretStore())
        time.now.withLock { $0 += LaunchKey.lifetime.wholeMilliseconds }
        #expect(await look(late, port, time) == .wrongKey)
    }

    /// It was "Not running" for a runner without any key: opening it again does not help then.
    @Test("a runner that has no key at all answers like one with another key")
    func noKeyAtAll() async throws {
        let port = Port()
        _ = Self.runner(port, InMemorySecretStore())
        #expect(await look(AppSide(store: InMemorySecretStore([ProvisionedRunnerKeySource.secretKey: Data(repeating: 1, count: 32).base64EncodedString()])), port) == .wrongKey)
    }

    /// The order both sides rely on, whichever of them ends.
    @Test("Jarvis stores the key before it proves the launch key, the runner before it answers anything")
    func order() async throws {
        struct Noting: SecretStore {
            let journal: Journal
            let line: String
            func read(_ key: String) throws -> String? { nil }
            func write(_ key: String, _ value: String) throws { journal.add(line) }
            func delete(_ key: String) throws {}
        }
        struct Sending: RunnerByteStream {
            let inner: InMemoryRunnerStream
            let journal: Journal
            func write(_ bytes: Data) async throws {
                journal.add("Jarvis sends")
                try await inner.write(bytes)
            }
            func read() async throws -> Data? {
                let bytes = try await inner.read()
                if bytes != nil { journal.add("Jarvis hears") }
                return bytes
            }
            func close() async { await inner.close() }
            var isKnownClosed: Bool { inner.isKnownClosed }
        }
        let (port, journal) = (Port(), Journal())
        let runner = Self.runner(port, Noting(journal: journal, line: "the runner stores"))
        port.between.withLock { $0 = { Sending(inner: $0, journal: journal) } }
        let (jarvis, _) = try await launch(runner, Noting(journal: journal, line: "Jarvis stores"))
        #expect(await look(jarvis, port) == .ready)
        let lines = journal.all
        // Hello, the runner's proof; then the key; then Jarvis's proof.
        #expect(Array(lines.prefix(4)) == ["Jarvis sends", "Jarvis hears", "Jarvis stores", "Jarvis sends"], "\(lines)")
        let stored = try #require(lines.firstIndex(of: "the runner stores"))
        let answered = try #require(lines.indices.filter { lines[$0] == "Jarvis hears" }.dropFirst().first)
        #expect(stored < answered, "\(lines)")
        #expect(lines.count { $0.hasSuffix("stores") } == 2)
    }

    /// The next attempt may already have made another key with the runner.
    @Test("an attempt to connect that was given up keeps no key, however late the runner's answer comes")
    func givenUp() async throws {
        /// The runner's answer reaches Jarvis only when `release` is called.
        struct Late: RunnerByteStream {
            let inner: InMemoryRunnerStream
            let latch: Latch
            func write(_ bytes: Data) async throws { try await inner.write(bytes) }
            func read() async throws -> Data? {
                let bytes = try await inner.read()
                await latch.hang()
                return bytes
            }
            func close() async {}
        }
        let (port, latch) = (Port(), Latch())
        let runner = Self.runner(port, InMemorySecretStore())
        let (jarvis, _) = try await launch(runner, InMemorySecretStore())
        port.between.withLock { $0 = { Late(inner: $0, latch: latch) } }
        let pending = JarvisRunnerClient.PendingStream()
        let kept = Mutex(0)
        let keys = try #require(jarvis.keys.runnerKeys())
        let attempt = Task {
            _ = try await JarvisRunnerClient.open(
                connector: port, keys: keys, keep: { _ in kept.withLock { $0 += 1 } }, random: GeneratorRandomSource(), pending: pending,
                clock: RunnerUptimeClock.nowMs, helloNotAfterMs: .max
            )
        }
        try await eventually("the runner's answer is on its way") { latch.entered == 1 }
        _ = pending.abandon()
        latch.release()
        await #expect(throws: CancellationError.self) { try await attempt.value }
        #expect(kept.withLock { $0 } == 0)
    }

    @Test("a connection that was let go gives the runner no key, however late its proof is read")
    func lostItsPlace() async throws {
        /// The runner's end of a connection whose second message (Jarvis's proof) is read only when
        /// `latch` is released; the runner knows by then that Jarvis is gone.
        final class Slow: RunnerByteStream {
            let inner: InMemoryRunnerStream
            let latch = Latch()
            let reads = Mutex(0)
            init(_ inner: InMemoryRunnerStream) { self.inner = inner }
            func write(_ bytes: Data) async throws { try await inner.write(bytes) }
            func read() async throws -> Data? {
                let bytes = try await inner.read()
                if reads.withLock({ $0 += 1; return $0 }) == 2 { await latch.hang() }
                return bytes
            }
            func close() async {}
            var isKnownClosed: Bool { latch.entered > 0 }
        }
        let (port, inRunner, journal) = (Port(), InMemorySecretStore(), Journal())
        let runner = Self.runner(port, inRunner, onEvent: { journal.add("\($0)") })
        let (_, environment) = try await launch(runner, InMemorySecretStore())

        let (near, far) = InMemoryRunnerPipe.make()
        let slow = Slow(far)
        await runner.accept(slow)
        let channel = try JarvisRunnerClientChannel.withKeys(
            lasting: nil, launch: Data(base64Encoded: environment.values.first!), entropy: GeneratorRandomSource().bytes(count: 32)
        )
        try await near.write(try channel.start())
        for event in try channel.receive(bytes: try #require(try await near.read())) {
            if case .send(let proof) = event { try await near.write(proof) }
        }
        try await eventually("the proof is there, not read yet") { slow.latch.entered == 1 }

        // Jarvis itself comes next, with the same launch key: nobody has used it.
        let jarvis = AppSide()
        try jarvis.keys.adopt(environment: environment)
        #expect(await look(jarvis, port) == .ready)
        let kept = try #require(try inRunner.read(ProvisionedRunnerKeySource.secretKey))
        slow.latch.release()
        // One connection was let go when the next one came, the other when Jarvis was done.
        try await eventually("both connections are over") { journal.all.filter { $0.hasPrefix("closed") }.count == 2 }
        for _ in 0..<50 { await Task.yield() }
        #expect(try inRunner.read(ProvisionedRunnerKeySource.secretKey) == kept)
        #expect(await look(jarvis, port) == .ready)
    }

    /// It never looked, so a touch on "Open Jarvis" started it again, with whatever ran in it.
    @Test("a Jarvis whose tasks use the other runner shows its own that it has the key, and is not started again")
    func otherRunnerChosen() async throws {
        let app = AppSide()
        let journal = Journal()
        let port = FakePort(journal)
        let time = SleepingClock()
        let client = Mutex<JarvisRunnerClient?>(nil)
        let opener = FakeOpener(journal, inFront: {
            await RunnerWatch(probe: { _ = try await client.withLock { $0 }?.frontBundleId() }, sleep: time.sleep).showItself()
        })
        let host = RunnerHost(ids: ids, runningAs: ids.runner, runner: PlainRunner(), port: port, opener: opener, secrets: InMemorySecretStore(),
                              random: GeneratorRandomSource(), onState: { _ in }, clock: time.clock, sleep: time.sleep)
        let life = Task { await host.run() }
        try await eventually("the runner serves") { await host.state == .serving }
        try app.keys.adopt(environment: opener.environments.withLock { $0[0] })
        client.withLock { $0 = app.client(port, time) }

        await host.openJarvis()
        #expect(journal.count("activate org.example.helper") == 1)
        #expect(journal.count("launch org.example.helper") == 1, "Jarvis was started again although it has the key")
        life.cancel()
        await life.value
    }
}

/// XCTest's own errors and issues, as other projects quote them (docs/JARVIS-RUNNER.md, 4b).
@Suite("iOS takes the runner's permission away", .timeLimit(.minutes(1)))
struct AutomationPermissionTests {
    private static let gone = NSError(
        domain: "XCTDaemonErrorDomain", code: 41,
        userInfo: [NSLocalizedDescriptionKey: "Not authorized for performing UI testing actions."]
    )
    private struct Other: Error, Equatable {}

    @Test("a look that fails with XCTest's sentence means it is gone; any other failure is passed on and means nothing")
    func looks() throws {
        let permission = AutomationPermission()
        #expect(throws: Other()) { try permission.checking { throw Other() } }
        #expect(!permission.isMissing)
        #expect(throws: AutomationPermission.Missing()) { try permission.checking { throw Self.gone } }
        #expect(permission.isMissing)
        #expect(throws: Other()) { try permission.checking { throw Other() } }
        #expect(permission.isMissing)
        #expect(try permission.checking { 7 } == 7)
        #expect(!permission.isMissing)
    }

    @Test("XCTest's sentence is found inside a longer issue; an issue about something else is not one", arguments: [
        ("Failed to synthesize event: Not authorized for performing UI testing actions.", true),
        ("Failed to initialize for UI testing: Timed out while enabling automation mode.", true),
        ("Failed to synthesize event: Timed out while synthesizing event.", false),
        ("", false),
    ])
    func issues(text: String, gone: Bool) {
        let permission = AutomationPermission()
        permission.heard(text)
        #expect(permission.isMissing == gone)
    }

    @Test("a change is told once, and nothing is told when nothing changes")
    func changes() throws {
        let permission = AutomationPermission()
        let told = Mutex<[Bool]>([])
        permission.onChange { told.withLock { $0.append(permission.isMissing) } }
        try permission.checking {}
        permission.heard("Not authorized for performing UI testing actions")
        permission.heard("Not authorized for performing UI testing actions")
        try permission.checking {}
        #expect(told.withLock { $0 } == [true, false])
    }

    /// Asked before every tap too: a tree each time would make every step slower.
    @Test("outside a task every question makes a look; during one none does, and what the task met is told")
    func proof() throws {
        let time = SleepingClock()
        let permission = AutomationPermission(clock: time.clock)
        var looks = 0
        for _ in 0..<2 {
            try permission.prove { looks += 1 }
            time.now.withLock { $0 += 15_000 }
        }
        #expect(looks == 2)

        permission.working()
        time.now.withLock { $0 += AutomationPermission.taskPause.wholeMilliseconds - 1 }
        try permission.prove { looks += 1 }
        #expect(looks == 2)
        permission.heard("Not authorized for performing UI testing actions")
        #expect(throws: AutomationPermission.Missing()) { try permission.prove { looks += 1 } }
        #expect(looks == 2)

        // The task is over: a look again, and it decides.
        time.now.withLock { $0 += 1 }
        try permission.prove { looks += 1 }
        #expect(looks == 3 && !permission.isMissing)
        #expect(throws: AutomationPermission.Missing()) { try permission.prove { throw Self.gone } }
    }

    @Test("a task reads the lock state often enough to count as one")
    func pause() {
        let driver = DriverConfiguration()
        #expect(AutomationPermission.taskPause > (driver.lockWatchInterval ?? .zero) * 2)
        #expect(AutomationPermission.taskPause > driver.unlockPollInterval * 2)
        // Shorter than the time between two looks at a runner that is there: each of them is a real one.
        #expect(AutomationPermission.taskPause < RunnerWatch.whileReady)
    }
}

@Suite("Where the runner stands, for the owner", .timeLimit(.minutes(1)))
struct RunnerReadinessTests {
    private static let key = Data(repeating: 0x33, count: 32)

    /// Accepts and never says a word.
    private struct MuteConnector: RunnerConnector {
        func connect() async throws -> any RunnerByteStream { InMemoryRunnerPipe.make().0 }
    }
    /// Accepts and closes at once.
    private struct HangsUp: RunnerConnector {
        func connect() async throws -> any RunnerByteStream {
            let (near, far) = InMemoryRunnerPipe.make()
            await far.close()
            return near
        }
    }
    private struct Nobody: RunnerConnector {
        struct Refused: Error {}
        func connect() async throws -> any RunnerByteStream { throw Refused() }
    }
    private struct ServerConnector: RunnerConnector {
        let server: RunnerServer
        func connect() async throws -> any RunnerByteStream {
            let (a, b) = InMemoryRunnerPipe.make()
            await server.accept(b)
            return a
        }
    }

    /// A Keychain that refuses, as that of an app signed without the right to one does.
    private struct Refusing: SecretStore {
        struct Refused: Error {}
        func read(_ key: String) throws -> String? { throw Refused() }
        func write(_ key: String, _ value: String) throws { throw Refused() }
        func delete(_ key: String) throws { throw Refused() }
    }

    private func look(
        _ connector: any RunnerConnector, key: Data? = key, store: any SecretStore = InMemorySecretStore(), connectTimeout: Duration = .seconds(5)
    ) async -> RunnerReadiness {
        if let key { try? store.write(ProvisionedRunnerKeySource.secretKey, key.base64EncodedString()) }
        let client = JarvisRunnerClient(
            connector: connector, keySource: ProvisionedRunnerKeySource(store: store), random: GeneratorRandomSource(),
            configuration: JarvisRunnerClient.Configuration(connectTimeout: connectTimeout)
        )
        return await RunnerWatch(probe: { _ = try await client.frontBundleId() }).look()
    }

    private func server(_ runner: any PhoneRunner = PlainRunner(), key: Data = key) -> ServerConnector {
        ServerConnector(server: RunnerServer(runner: runner, key: Redacted(key), random: GeneratorRandomSource()))
    }

    @Test("each way a look can end has its own case, through the real client")
    func cases() async {
        #expect(await look(server()) == .ready)
        #expect(await look(server(), key: nil) == .neverStarted)
        // It was "Not running" (the first run on iOS 27): the runner may well run, it has to give
        // Jarvis a key.
        #expect(await look(server(), store: Refusing()) == .neverStarted)
        #expect(await look(Nobody()) == .notRunning)
        #expect(await look(MuteConnector(), connectTimeout: .milliseconds(100)) == .silent)
        #expect(await look(HangsUp(), connectTimeout: .milliseconds(100)) == .busy)
        #expect(await look(server(key: Data(repeating: 9, count: 32))) == .wrongKey)
        let broken = PlainRunner()
        broken.failure.withLock { $0 = "the test session ended" }
        guard case .failing(let why) = await look(server(broken)) else {
            Issue.record("a runner that fails is not told apart")
            return
        }
        #expect(why.contains("the test session ended"))
    }

    /// It was "Connected": the question Jarvis asks was answered without the permission.
    @Test("a runner iOS no longer lets work is not connected, and Jarvis says what helps")
    func notAllowed() async {
        let runner = PlainRunner()
        runner.missing.withLock { $0 = true }
        let status = await look(server(runner))
        #expect(status == .notAllowed)
        #expect(status.explanation.contains("both volume buttons"))
        #expect(status.explanation.contains("close JarvisRunner-Runner in the app switcher, then open it again"))
    }

    /// A case of its own (it was `.wrongKey`): opening the runner again does not help, both
    /// apps have to be installed again.
    @Test("protocol trouble after the key was proved means two different builds")
    func otherBuild() {
        #expect(RunnerReadiness(JarvisRunnerError.protocolError("another version")) == .otherBuild)
    }

    @Test("a status that is not ready says how to start the runner in one sentence, for both ways of installing")
    func words() {
        let missing: [RunnerReadiness] = [.neverStarted, .notRunning]
        for status in missing {
            #expect(status.explanation.contains(RunnerReadiness.appName))
            // (Before, both commands stood here, one of them without its folder. Setup has them in
            // full, held against docs/INSTALL.md, and names the passcode as well: HOUR-2, HOUR-7.)
            #expect(status.explanation.contains("passcode") && status.explanation.contains("Control > Setup"))
        }
        // After an update of iOS opening it is the first thing to try as well.
        let updated = RunnerReadiness.iOSUpdated.explanation
        #expect(updated.hasPrefix("Open the app \(RunnerReadiness.appName)") && updated.contains("iOS was updated") && updated.contains("installed again"))
        #expect(updated.contains("Control > Setup > \(RunnerCheck.state(.iOSUpdated).action?.label.text ?? "")"))
        for status in missing + [.unknown, .ready, .silent, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .iOSUpdated, .failing("x")] {
            #expect(!status.title.isEmpty)
            // One sentence: a full stop at the end and none before a space.
            #expect(status.explanation.hasSuffix(".") && !status.explanation.dropLast().contains(". "), "\(status.explanation)")
            #expect(status.isReady == (status == .ready))
        }
    }

    /// GAP-16: after an update of iOS the runner was only "not running", and opening it did not
    /// help: the update had taken away what it needs.
    @Test("a runner that has not answered since iOS was updated is told as that, until it answers once")
    func afterAnUpdate() {
        var settings = JarvisSettings()
        let before = PhoneVersion([27, 1]), after = PhoneVersion([27, 2])
        let others: [RunnerReadiness] = [.unknown, .neverStarted, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .failing("x")]
        // It has never answered on this iPhone: nothing is known about an update.
        for found in others + [.notRunning, .silent] { #expect(settings.know(found, on: before) == found) }
        #expect(settings.runnerAnsweredOn == nil)

        #expect(settings.know(.ready, on: before) == .ready)
        for found in others + [.notRunning, .silent] { #expect(settings.know(found, on: before) == found) }

        for _ in 0..<2 {
            #expect(settings.know(.notRunning, on: after) == .iOSUpdated)
            #expect(settings.know(.silent, on: after) == .iOSUpdated)
        }
        // Where something else is wrong it did start on the new iOS.
        for found in others { #expect(settings.know(found, on: after) == found) }
        #expect(settings.runnerAnsweredOn == before)

        #expect(settings.know(.ready, on: after) == .ready)
        #expect(settings.know(.notRunning, on: after) == .notRunning)
        #expect(settings.runnerAnsweredOn == after)
    }

    // MARK: - Finding it by itself

    /// Collects the statuses and cancels the watch after `limit` of them.
    private final class Seen: Sendable {
        let statuses = Mutex<[RunnerReadiness]>([])
        let looks = Mutex(0)
    }

    @Test("the watch finds a runner that comes up later without being asked, then looks less often")
    func findsIt() async throws {
        let time = SleepingClock()
        let seen = Seen()
        let watch = RunnerWatch(probe: {
            let n = seen.looks.withLock { l -> Int in l += 1; return l }
            if n <= 3 { throw JarvisRunnerError.unreachable("refused") }
            if n == 6 { throw JarvisRunnerError.unreachable("gone") }
        }, sleep: time.sleep)
        let task = Task { await watch.run { status in seen.statuses.withLock { $0.append(status) } } }
        try await eventually("eight looks") { seen.looks.withLock { $0 } >= 8 }
        task.cancel()
        await task.value
        #expect(seen.statuses.withLock { Array($0.prefix(7)) } == [.notRunning, .notRunning, .notRunning, .ready, .ready, .notRunning, .ready])
        #expect(time.slept.withLock { Array($0.prefix(7)) } == [3_000, 3_000, 3_000, 15_000, 15_000, 3_000, 15_000])
    }

    /// The first look is made without asking (it was asked for like the others): the runner
    /// takes it as the sign that Jarvis has its key.
    @Test("after the first look, none while a task uses the runner; the last status stays")
    func skipsWhileBusy() async throws {
        let time = SleepingClock()
        let seen = Seen()
        let asked = Mutex(0)
        let watch = RunnerWatch(probe: { seen.looks.withLock { $0 += 1 } }, sleep: time.sleep)
        let task = Task {
            await watch.run(skip: { asked.withLock { a -> Bool in a += 1; return a > 2 } },
                            report: { status in seen.statuses.withLock { $0.append(status) } })
        }
        try await eventually("ten rounds") { asked.withLock { $0 } >= 10 }
        task.cancel()
        await task.value
        #expect(seen.looks.withLock { $0 } == 3)
        #expect(seen.statuses.withLock { $0 } == [.ready, .ready, .ready])
    }

    /// Before, only the first look was made without asking. When that one failed, Jarvis had no
    /// runner for as long as the task went on.
    @Test("while a task runs Jarvis looks until it has found the runner, and then no more")
    func looksUntilFound() async throws {
        let time = SleepingClock()
        let seen = Seen()
        let watch = RunnerWatch(probe: {
            let n = seen.looks.withLock { l -> Int in l += 1; return l }
            if n <= 3 { throw JarvisRunnerError.unreachable("refused") }
        }, sleep: time.sleep)
        let task = Task { await watch.run(skip: { true }, report: { status in seen.statuses.withLock { $0.append(status) } }) }
        try await eventually("ten rounds") { time.slept.withLock { $0.count } >= 10 }
        task.cancel()
        await task.value
        #expect(seen.statuses.withLock { $0 } == [.notRunning, .notRunning, .notRunning, .ready])
    }

    @Test("for a Jarvis whose tasks use the other runner: looks until it has found its own, no longer than that waits", arguments: [
        (3, 3), (1, 1), (100, 4),
    ])
    func showsItself(foundAt: Int, looks: Int) async {
        let time = SleepingClock()
        let seen = Seen()
        await RunnerWatch(probe: {
            let n = seen.looks.withLock { l -> Int in l += 1; return l }
            if n < foundAt { throw JarvisRunnerError.unreachable("refused") }
        }, sleep: time.sleep).showItself()
        #expect(seen.looks.withLock { $0 } == looks)
        #expect(time.slept.withLock { $0 } == Array(repeating: 3_000, count: looks - 1))
    }

    @Test("a look cut short by leaving the app reports nothing")
    func cancelledLook() async {
        let seen = Seen()
        let started = AsyncStream.makeStream(of: Void.self)
        let watch = RunnerWatch(probe: {
            started.continuation.yield()
            try await Task.sleep(for: .seconds(60))
        })
        let task = Task { await watch.run { status in seen.statuses.withLock { $0.append(status) } } }
        for await _ in started.stream { break }
        task.cancel()
        await task.value
        #expect(seen.statuses.withLock { $0.isEmpty })
    }

    @Test("the watch's times fit the connection's: the look goes over the open connection")
    func times() {
        #expect(RunnerWatch.whileReady < JarvisRunnerTiming.clientIdleRetire)
        #expect(RunnerWatch.whileReady < JarvisRunnerTiming.serverIdle)
        #expect(RunnerWatch.whileMissing < RunnerWatch.whileReady)
    }
}

@Suite("The runner leaves the front while XCTest starts", .timeLimit(.minutes(1)))
@MainActor
struct RunnerBackgroundingTests {
    /// The app on a phone whose events are written down: from second `at` on it is at `place`.
    @MainActor
    private final class Phone {
        let time = SleepingClock()
        let start: UInt64
        private let events: [(at: Double, place: AppPlace)]
        /// When the app left, in seconds after the start.
        private(set) var left: [Double] = []
        /// Whether leaving works, as it does on every iOS so far.
        var leavingWorks = true
        /// The second in which the test begins, and what it ends.
        var testBegins: Double?
        var leaving: Task<Void, Never>?
        private var gone = false

        init(_ events: [(at: Double, place: AppPlace)]) {
            self.events = events
            start = time.now.withLock { $0 }
        }

        var now: Double { Double(time.now.withLock { $0 } - start) / 1_000 }

        func place() -> AppPlace {
            if let testBegins, now >= testBegins { leaving?.cancel() }
            let current = events.last { $0.at <= now }!
            // An event after the leaving counts again: the owner opened the app once more.
            if gone, current.at > left.last! { gone = false }
            return gone ? .background : current.place
        }

        func leave() {
            left.append(now)
            gone = leavingWorks
        }

        func run() async {
            await RunnerBackgrounding(clock: time.clock, sleep: time.sleep).run(place: { place() }, leave: { leave() })
        }
    }

    @Test("opened by its icon: it leaves once, after two seconds in front")
    func icon() async {
        let phone = Phone([(0, .covered), (0.6, .front)])
        await phone.run()
        #expect(phone.left.count == 1)
        #expect(phone.left[0] >= 2.6 && phone.left[0] < 3.2, "\(phone.left)")
        #expect(phone.now >= 90, "it stopped looking before XCTest was through")
    }

    @Test("the question for the passcode is never cancelled, however long the owner takes")
    func passcode() async {
        // It comes up a second after the start, is answered after 55 s, and the runner is in front again.
        let phone = Phone([(0, .front), (1, .covered), (56, .front)])
        await phone.run()
        #expect(phone.left.count == 1)
        #expect(phone.left[0] >= 58 && phone.left[0] < 58.6, "\(phone.left)")
    }

    @Test("something that covers it for a moment starts the two seconds anew")
    func flicker() async {
        let phone = Phone([(0, .front), (1.5, .covered), (2, .front), (3.5, .covered), (4, .front)])
        await phone.run()
        #expect(phone.left.count == 1)
        #expect(phone.left[0] >= 6, "\(phone.left)")
    }

    @Test("started in the background, by Xcode: nothing to do")
    func alreadyThere() async {
        let phone = Phone([(0, .background)])
        await phone.run()
        #expect(phone.left.isEmpty)
    }

    @Test("opened again by the owner while it still starts: it leaves again")
    func openedAgain() async {
        let phone = Phone([(0, .front), (10, .front)])
        await phone.run()
        #expect(phone.left.count == 2)
        #expect(phone.left[1] >= 12, "\(phone.left)")
    }

    @Test("a leaving that does not work is tried again, and all of it ends")
    func leavingFails() async {
        let phone = Phone([(0, .front)])
        phone.leavingWorks = false
        await phone.run()
        #expect(phone.left.count > 10 && phone.left.count <= 45, "\(phone.left.count) times")
        #expect(phone.now < 91)
    }

    @Test("once the test runs the app stays where the owner puts it")
    func testBegan() async {
        let phone = Phone([(0, .front), (10, .front)])
        phone.testBegins = 5
        let leaving = Task { await phone.run() }
        phone.leaving = leaving
        await leaving.value
        #expect(phone.left.count == 1, "\(phone.left)")
        #expect(phone.now < 6)
    }

    /// XCTest ends a runner that is not in the background after 30 s.
    @Test("it leaves in time for XCTest, also when the passcode took a minute")
    func times() {
        #expect(RunnerBackgrounding.patience < .seconds(30))
        #expect(RunnerBackgrounding.limit >= .seconds(60 + 30))
    }
}
