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
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw JarvisRunnerError.runnerFailed("no screen here") }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { RunnerResult(ok: true, error: nil) }
    func lockState() async throws -> DeviceLockState { .unlocked }
    func frontBundleId() async throws -> String? {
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

/// The app's end: adopts the key from a launch environment, as `AppModel` does, and talks to
/// the port with the real client.
private struct AppSide: Sendable {
    let store = InMemorySecretStore()
    var keys: ProvisionedRunnerKeySource { ProvisionedRunnerKeySource(store: store) }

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
        let host: RunnerHost

        init(
            ids: JarvisBundleIds? = ids, refusals: Int = 0, reachesFront: Bool = true, runner: any PhoneRunner = PlainRunner(),
            random: any RandomSource = GeneratorRandomSource(), inFront: @escaping @Sendable () async -> Void = {}
        ) {
            port = FakePort(journal, refusals: refusals)
            opener = FakeOpener(journal, reachesFront: reachesFront, inFront: inFront)
            let journal = journal
            host = RunnerHost(
                ids: ids, runningAs: "com.somebody.renamed", runner: runner, port: port, opener: opener, random: random,
                onState: { journal.add("\($0)") }, clock: time.clock, sleep: time.sleep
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

    /// The runner app was closed and opened again, or started a second time over the first.
    @Test("a runner started again has a new key: the old one stops working, and the app goes on with the one it is given")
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

    @Test("a touch on Open Jarvis starts a Jarvis without the key again, with the same key, after waiting for it to look")
    func openGivesKeyAgain() async throws {
        let rig = Rig()
        let task = try await rig.start()
        await rig.host.openJarvis()
        #expect(rig.journal.count("activate org.example.helper") == 1)
        #expect(rig.journal.count("launch org.example.helper") == 2)
        #expect(rig.opener.environments.withLock { $0.count == 2 && $0[0] == $0[1] })
        // It waited as long as Jarvis needs to look for its runner once, by the fake clock.
        let waited = rig.time.slept.withLock { $0.reduce(0, +) }
        #expect(waited >= RunnerHost.answerWait.wholeMilliseconds && waited < 2 * RunnerHost.answerWait.wholeMilliseconds)
        task.cancel()
        await task.value
    }

    @Test("a touch while the port is closed or Jarvis is being opened does nothing")
    func openRefused() async throws {
        for state in [RunnerHost.State.starting, .noPort("x"), .openingJarvis, .unknownInstallation(runningAs: "a"), .failed("x"), .stopped] {
            #expect(!state.canOpenJarvis, "\(state)")
        }
        let rig = Rig()
        await rig.host.openJarvis() // not started yet
        #expect(rig.journal.all.isEmpty)
    }

    @Test("every state has words for the owner")
    func words() {
        let states: [RunnerHost.State] = [
            .starting, .unknownInstallation(runningAs: "a.b"), .unknownInstallation(runningAs: ""), .noPort("why"), .openingJarvis,
            .jarvisDidNotOpen(id: "a.b"), .serving, .failed("why"), .stopped,
        ]
        for state in states {
            #expect(!state.title.isEmpty && !state.explanation.isEmpty, "\(state)")
        }
        #expect(RunnerHost.State.serving.explanation.contains("go back to Jarvis"))
    }
}

@Suite("Where the runner stands, for the owner", .timeLimit(.minutes(1)))
struct RunnerReadinessTests {
    private static let key = Data(repeating: 0x33, count: 32)

    /// Accepts and never says a word.
    private struct MuteConnector: RunnerConnector {
        func connect() async throws -> any RunnerByteStream { InMemoryRunnerPipe.make().0 }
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

    private func look(_ connector: any RunnerConnector, key: Data? = key, connectTimeout: Duration = .seconds(5)) async -> RunnerReadiness {
        let store = InMemorySecretStore()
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
        #expect(await look(Nobody()) == .notRunning)
        #expect(await look(MuteConnector(), connectTimeout: .milliseconds(100)) == .silent)
        #expect(await look(server(key: Data(repeating: 9, count: 32))) == .wrongKey)
        let broken = PlainRunner()
        broken.failure.withLock { $0 = "the test session ended" }
        guard case .failing(let why) = await look(server(broken)) else {
            Issue.record("a runner that fails is not told apart")
            return
        }
        #expect(why.contains("the test session ended"))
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
            #expect(status.explanation.contains("install-on-iphone.sh --start"))
            #expect(status.explanation.contains("without one, mount the developer disk image"))
        }
        for status in missing + [.unknown, .ready, .silent, .wrongKey, .otherBuild, .failing("x")] {
            #expect(!status.title.isEmpty)
            // One sentence: a full stop at the end and none before a space.
            #expect(status.explanation.hasSuffix(".") && !status.explanation.dropLast().contains(". "), "\(status.explanation)")
            #expect(status.isReady == (status == .ready))
        }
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

    @Test("no look while a task uses the runner; the last status stays")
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
        #expect(seen.looks.withLock { $0 } == 2)
        #expect(seen.statuses.withLock { $0 } == [.ready, .ready])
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
