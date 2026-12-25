import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Attacks on the runner that starts by itself (docs/JARVIS-RUNNER.md, section 4b): another app
// takes the port, connects first, keeps the one connection; one of the two processes starts over
// while the other goes on; a package has ids that only look like Jarvis's; the owner touches
// "Open Jarvis" at a bad moment. The host, the server, the client, the watch, the workflow and
// the core's channels are the real ones. The port, the phone that opens apps, and the time are
// fakes.
//
// `withKnownIssue` marks a fault that is still there; its sentence says what is wrong.

private let built = "org.example.helper"
private let team = "A1B2C3D4E5"

private let ids = JarvisBundleIds(
    JarvisBundleFacts(running: built + ".runner.xctrunner", built: built, team: nil), runningAs: .runner
)!

/// Bounded by its own limit, which only a hang reaches; the conditions hold within milliseconds.
private func soon(_ condition: @Sendable () async -> Bool) async throws {
    try await waitUntil(seconds: 20, condition)
}

// MARK: - One phone

/// Time that passes only when somebody sleeps. Both processes read it, as they read one clock on
/// a phone.
private final class FakeTime: Sendable {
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
    /// The owner does something else for a while.
    func pass(_ duration: Duration) { now.withLock { $0 += duration.wholeMilliseconds } }
}

/// The runner's port of one phone: one program listens at a time, whoever comes first.
private final class PhonePort: RunnerPort, RunnerConnector {
    struct Taken: Error, CustomStringConvertible { var description: String { "address in use" } }
    struct Refused: Error {}
    private struct State {
        var server: RunnerServer?
        /// The listener is a stranger's, so the runner cannot open the port.
        var strange = false
        var ended: (@Sendable (String) -> Void)?
        var opened = 0
        var refused = 0
        /// The system closes this many openings right after they were made.
        var closeAtOnce = 0
    }

    private let state = Mutex(State())
    /// Runs when the runner has just opened the port, before it does anything else.
    let afterOpen = Mutex<(@Sendable () async -> Void)?>(nil)
    /// Another app connects so often that every connection of Jarvis has to make room.
    let crowded = Mutex(false)
    /// The next connections of Jarvis that find nobody.
    let missed = Mutex(0)
    /// The runner's try after its third refusal hangs on it. Its pauses between the tries make the
    /// one clock jump by seconds, and Jarvis's limit for connecting would be over at once.
    let fourthTry = Mutex<Latch?>(nil)

    var server: RunnerServer? { state.withLock { $0.server } }
    var opened: Int { state.withLock { $0.opened } }
    var refused: Int { state.withLock { $0.refused } }

    func open(_ port: UInt16, for server: RunnerServer, ended: @escaping @Sendable (String) -> Void) async throws {
        let (free, close, refusals) = state.withLock { s -> (Bool, Bool, Int) in
            guard s.server == nil else {
                s.refused += 1
                return (false, false, s.refused)
            }
            s.server = server
            s.ended = ended
            s.opened += 1
            defer { s.closeAtOnce = max(0, s.closeAtOnce - 1) }
            return (true, s.closeAtOnce > 0, s.refused)
        }
        guard free else {
            if refusals > 3, let latch = fourthTry.withLock({ $0 }) { await latch.hang() }
            throw Taken()
        }
        if close { ended("closed by the system") }
        if let hook = afterOpen.withLock({ $0 }) { await hook() }
    }

    func close() async {
        state.withLock { s in
            guard !s.strange else { return }
            s.server = nil
            s.ended = nil
        }
    }

    func closeAtOnce(_ times: Int) { state.withLock { $0.closeAtOnce = times } }

    /// The system closes the runner's port, and a stranger has it before the runner is back.
    func lose(to stranger: RunnerServer) {
        state.withLock { s in
            s.server = stranger
            s.strange = true
            defer { s.ended = nil }
            return s.ended
        }?("closed by the system")
    }

    func strangerLeaves() {
        state.withLock { s in
            s.server = nil
            s.strange = false
        }
    }

    /// Jarvis connects.
    func connect() async throws -> any RunnerByteStream {
        let miss = missed.withLock { n -> Bool in
            defer { n = max(0, n - 1) }
            return n > 0
        }
        if miss { throw Refused() }
        let mine = try await raw()
        if crowded.withLock({ $0 }) {
            for _ in 0..<RunnerServer.maxUnproven { _ = try await raw() }
        }
        return mine
    }

    /// A connection as any program on the phone can make one: bytes, no protocol.
    func raw() async throws -> InMemoryRunnerStream {
        guard let server else { throw Refused() }
        let (near, far) = InMemoryRunnerPipe.make()
        await server.accept(far)
        return near
    }
}

/// The demo phone behind a runner that reads the app in front, as the XCUITest runner does.
private final class DemoRunner: PhoneRunner {
    let phone = DemoPhone()
    let calls = Mutex<[String]>([])
    /// Runs after a command was carried out.
    let afterCommand = Mutex<(@Sendable () async -> Void)?>(nil)
    /// When set, reading the app in front hangs on it.
    let frontHang: Latch?

    init(frontHang: Latch? = nil) { self.frontHang = frontHang }

    var count: Int { calls.withLock { $0.count } }
    var verifiesFrontApp: Bool { true }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        calls.withLock { $0.append("snapshot") }
        return try await phone.snapshot(includeScreenshot: includeScreenshot)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await perform(command, expect: nil) }

    func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        if let refusal = FrontAppGuard.refusalNextToGesture(expect, front: DemoPhone.bundleId) { return refusal }
        calls.withLock { $0.append("perform") }
        let result = try await phone.perform(command)
        if let hook = afterCommand.withLock({ $0 }) { await hook() }
        return result
    }

    func lockState() async throws -> DeviceLockState {
        calls.withLock { $0.append("lockState") }
        return try await phone.lockState()
    }

    func frontBundleId() async throws -> String? {
        calls.withLock { $0.append("frontBundleId") }
        if let frontHang { await frontHang.hang() }
        return DemoPhone.bundleId
    }
}

/// Jarvis as `AppModel` wires it: one process at a time, one Keychain. In front it looks for its
/// runner, and goes on looking unless something runs in it (`AppModel.watchRunner`).
private final class JarvisApp: Sendable {
    let keychain = InMemorySecretStore()
    private let port: PhonePort
    private let time: FakeTime
    /// `AppModel.isRunning`.
    let busy = Mutex<@Sendable () async -> Bool>({ false })
    private let process = Mutex<JarvisRunnerClient?>(nil)
    /// Runs once, after the first look since Jarvis came to the front.
    let afterFirstLook = Mutex<(@Sendable () async -> Void)?>(nil)
    /// How often a process was ended in the middle of something.
    let cutOff = Mutex(0)

    init(_ port: PhonePort, _ time: FakeTime) {
        self.port = port
        self.time = time
    }

    var client: JarvisRunnerClient? { process.withLock { $0 } }

    /// A new process, with what its launch environment holds; the one before it is ended.
    func launch(_ environment: [String: String]) async {
        if let old = client {
            if await busy.withLock({ $0 })() { cutOff.withLock { $0 += 1 } }
            await old.disconnect()
        }
        let keys = ProvisionedRunnerKeySource(store: keychain)
        _ = try? keys.adopt(environment: environment)
        let new = JarvisRunnerClient(connector: port, keySource: keys, random: GeneratorRandomSource(), clock: time.clock, sleep: time.sleep)
        process.withLock { $0 = new }
        await comeToFront()
    }

    /// The watch the app starts when it comes to the front: its looks in the time the runner
    /// gives a Jarvis to use it. They are over before the runner's clock goes on, which changes
    /// nothing for the runner: it asks whether it was used since it brought Jarvis to the front.
    func comeToFront() async {
        guard let client else { return }
        let busy = busy.withLock { $0 }
        let afterFirst = afterFirstLook.withLock { hook in
            defer { hook = nil }
            return hook
        }
        let passed = Mutex(Duration.zero)
        await Task {
            await RunnerWatch(probe: { _ = try await client.frontBundleId() }, sleep: { pause in
                let soFar = passed.withLock { t -> Duration in
                    defer { t += pause }
                    return t
                }
                if soFar == .zero { await afterFirst?() }
                if soFar + pause >= RunnerHost.answerWait { withUnsafeCurrentTask { $0?.cancel() } }
            }).run(skip: busy, report: { _ in })
        }.value
    }

    /// "Check connections" in the Apps screen.
    func look() async -> RunnerReadiness {
        guard let client else { return .unknown }
        return await RunnerWatch(probe: { _ = try await client.frontBundleId() }).look()
    }
}

/// The phone's side of opening Jarvis. `launches`: the environment of each.
private final class Springboard: JarvisOpener {
    let app: JarvisApp
    let launches = Mutex<[[String: String]]>([])
    let activations = Mutex(0)
    /// Runs when the port is open and Jarvis is not there yet.
    let beforeLaunch = Mutex<(@Sendable () async -> Void)?>(nil)
    let activateHang = Mutex<Latch?>(nil)

    init(_ app: JarvisApp) { self.app = app }

    func launch(_ bundleId: String, environment: [String: String]) async -> Bool {
        if let hook = beforeLaunch.withLock({ $0 }) { await hook() }
        launches.withLock { $0.append(environment) }
        guard bundleId == built else { return false }
        await app.launch(environment)
        return true
    }

    func activate(_ bundleId: String) async -> Bool {
        activations.withLock { $0 += 1 }
        if let latch = activateHang.withLock({ $0 }) { await latch.hang() }
        await app.comeToFront()
        return true
    }
}

/// One phone with Jarvis on it, and one life of its runner.
private struct Phone {
    /// The runner app's own Keychain.
    let kept: InMemorySecretStore
    let time: FakeTime
    let port: PhonePort
    let app: JarvisApp
    let springboard: Springboard
    let runner: DemoRunner
    let host: RunnerHost
    /// Everything the runner says: its states with their words, its events.
    let said: SaidLog

    final class SaidLog: Sendable {
        let lines = Mutex<[String]>([])
        let states = Mutex<[RunnerHost.State]>([])
        func add(_ line: String) { lines.withLock { $0.append(line) } }
    }

    /// `after`: the same phone, with a runner that is started again. `byXcode`: a runner that
    /// Xcode started keeps no key (`JarvisRunnerServeTests.secrets`).
    init(after earlier: Phone? = nil, byXcode: Bool = false, runner: DemoRunner = DemoRunner()) {
        kept = earlier?.kept ?? InMemorySecretStore()
        time = earlier?.time ?? FakeTime()
        port = earlier?.port ?? PhonePort()
        app = earlier?.app ?? JarvisApp(port, time)
        springboard = Springboard(app)
        self.runner = runner
        let said = SaidLog()
        self.said = said
        host = RunnerHost(
            ids: ids, runningAs: ids.runner, runner: runner, port: port, opener: springboard, secrets: byXcode ? nil : kept,
            random: GeneratorRandomSource(),
            onState: { state in
                said.states.withLock { $0.append(state) }
                said.add("\(state) \(state.title) \(state.explanation)")
            },
            onEvent: { said.add("\($0)") }, clock: time.clock, sleep: time.sleep
        )
    }

    /// Starts the runner and waits until it serves.
    func start() async throws -> Task<Void, Never> {
        let host = host
        let life = Task { await host.run() }
        try await soon { await host.state == .serving }
        return life
    }

    var launches: Int { springboard.launches.withLock { $0.count } }
}

private func stop(_ life: Task<Void, Never>) async {
    life.cancel()
    await life.value
}

/// A program with its own key and its own idea of the screen, speaking the protocol correctly.
private func stranger(_ runner: DemoRunner) -> RunnerServer {
    RunnerServer(runner: runner, key: Redacted(Data(repeating: 0xEE, count: 32)), random: GeneratorRandomSource())
}

/// A program that takes the runner's one connection and says nothing. The runner lets it go after
/// the time a client has to prove the key; then it takes the connection again.
private func holdTheConnection(_ port: PhonePort) async throws -> Task<Void, Never> {
    let holder = Task {
        while !Task.isCancelled, let silent = try? await port.raw() {
            await withTaskCancellationHandler { _ = try? await silent.read() } onCancel: { Task { await silent.close() } }
        }
    }
    try await soon { await port.server?.isServing == true }
    return holder
}

private func client(_ port: PhonePort, _ time: FakeTime, launchedWith environment: [String: String]) throws -> JarvisRunnerClient {
    let keys = ProvisionedRunnerKeySource(store: InMemorySecretStore())
    try keys.adopt(environment: environment)
    return JarvisRunnerClient(connector: port, keySource: keys, random: GeneratorRandomSource(), clock: time.clock, sleep: time.sleep)
}

// MARK: - The key

@Suite("Break it: the key of the runner that starts by itself", .timeLimit(.minutes(1)))
struct RunnerKeyBreakItTests {
    @Test("between the open port and Jarvis's start nobody gets an answer, and nobody keeps Jarvis out")
    func beforeJarvis() async throws {
        let phone = Phone()
        let port = phone.port
        let time = phone.time
        let answers = Mutex<[Int]>([])
        phone.springboard.beforeLaunch.withLock {
            $0 = {
                // What a web page can send to the port, however it is dressed up, and an app that
                // knows the protocol and not the key.
                for text in ["GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\n\r\n", "POST / HTTP/1.1\r\nContent-Length: 38\r\n\r\n\u{0}\u{0}\u{0}\u{22}\u{1}JRUN\u{3}",
                             "GET /s HTTP/1.1\r\nUpgrade: websocket\r\n\r\n", "\u{16}\u{3}\u{1}\u{2}\u{0}\u{1}\u{0}\u{1}\u{FC}\u{3}\u{3}"] {
                    guard let page = try? await port.raw() else { return }
                    try? await page.write(Data(text.utf8))
                    var received = 0
                    while let bytes = try? await page.read() { received += bytes.count }
                    answers.withLock { $0.append(received) }
                    try? await soon { await port.server?.isServing == false }
                }
                let guess = [ProvisionedRunnerKeySource.environmentVariable: Data(repeating: 1, count: 32).base64EncodedString()]
                #expect(await whyNotSent {
                    _ = try await client(port, time, launchedWith: guess).perform(.tap(x: 1, y: 1))
                } == .unauthenticated)
                try? await soon { await port.server?.isServing == false }
            }
        }
        let life = try await phone.start()
        #expect(answers.withLock { $0 } == [0, 0, 0, 0], "a request that is not the protocol was answered")
        // Jarvis's one look is all that ever reached the runner.
        #expect(phone.runner.calls.withLock { $0 } == ["frontBundleId"])
        #expect(await phone.app.look() == .ready)
        await stop(life)
    }

    @Test("a stranger that takes the port when the system closed it is never used; the key works again when it is gone")
    func portLostToAStranger() async throws {
        let phone = Phone()
        let life = try await phone.start()
        #expect(await phone.app.look() == .ready)
        let before = phone.runner.count

        let forged = DemoRunner()
        await phone.app.client?.disconnect()
        let looked = Latch()
        phone.port.fourthTry.withLock { $0 = looked }
        phone.port.lose(to: stranger(forged))
        try await soon { looked.entered > 0 }
        #expect(await phone.app.look() == .wrongKey)
        await #expect(throws: JarvisRunnerError.unauthenticated) { try await phone.app.client?.snapshot(includeScreenshot: true) }
        #expect(forged.count == 0 && phone.runner.count == before, "something was asked of the stranger")
        #expect(await phone.host.state == .noPort("address in use"))

        phone.port.strangerLeaves()
        looked.release()
        try await soon { await phone.host.state == .serving }
        #expect(await phone.app.look() == .ready)
        #expect(phone.launches == 1, "Jarvis was started again although its key was good")
        await stop(life)
    }

    @Test("one of the two starts again and the other goes on: Jarvis keeps its key, a runner with a new one replaces it, an old one is refused")
    func oneStartsAgain() async throws {
        let phone = Phone(byXcode: true)
        let first = try await phone.start()
        await phone.app.launch([:]) // by its icon
        #expect(await phone.app.look() == .ready, "the key was not kept")
        await stop(first)
        #expect(await phone.app.look() == .notRunning)

        let again = Phone(after: phone, byXcode: true)
        let second = try await again.start()
        #expect(await phone.app.look() == .ready)
        await phone.app.launch([:])
        #expect(await phone.app.look() == .ready, "the new key was not kept")

        // Jarvis is opened with the environment of the runner that is gone. It goes on with the key
        // it has (that environment took it away while a launch key was the lasting one). Without
        // one, the runner that is there serves nothing for it, and a touch on "Open Jarvis" puts
        // it right.
        await phone.app.launch(phone.springboard.launches.withLock { $0[0] })
        #expect(await phone.app.look() == .ready)
        try phone.app.keychain.delete(ProvisionedRunnerKeySource.secretKey)
        await phone.app.launch(phone.springboard.launches.withLock { $0[0] })
        let served = again.runner.count
        #expect(await phone.app.look() == .wrongKey)
        #expect(again.runner.count == served)
        await again.host.openJarvis()
        #expect(await phone.app.look() == .ready)
        #expect(again.launches == 2)
        await stop(second)
    }

    /// A new launch key each time (before: the kept key itself was handed over again).
    @Test("a run in between by a runner without a Keychain: the one with a kept key starts Jarvis again with a new launch key, and the key of that run opens nothing")
    func runByXcodeInBetween() async throws {
        let phone = Phone()
        await stop(try await phone.start())
        let xcode = Phone(after: phone, byXcode: true)
        await stop(try await xcode.start())
        let recorded = xcode.springboard.launches.withLock { $0[0] }

        let again = Phone(after: phone)
        let life = try await again.start()
        #expect(again.launches == 1)
        // In steps: as one expression the compiler gives up on a slow machine.
        let before: [[String: String]] = phone.springboard.launches.withLock { $0 }
        let after: [[String: String]] = again.springboard.launches.withLock { $0 }
        var keys = Set<String>()
        for launch in before + after + [recorded] { keys.formUnion(launch.values) }
        #expect(keys.count == 3)
        #expect(await phone.app.look() == .ready)
        await phone.app.client?.disconnect()
        try await soon { await phone.port.server?.isServing == false }
        await #expect(throws: JarvisRunnerError.unauthenticated) {
            try await client(phone.port, phone.time, launchedWith: recorded).snapshot(includeScreenshot: true)
        }
        await stop(life)
    }

    @Test("a launch environment that holds no usable key changes nothing", arguments: [
        "", " ", "no key at all", Data(repeating: 7, count: 31).base64EncodedString(), Data(repeating: 7, count: 33).base64EncodedString(),
        Data(repeating: 7, count: 32).base64EncodedString() + "\n", Data(repeating: 7, count: 32).base64EncodedString() + "A",
        Data(repeating: 0xFF, count: 32).base64EncodedString().replacingOccurrences(of: "/", with: "_"),
    ])
    func unusableEnvironment(value: String) async throws {
        let phone = Phone()
        let life = try await phone.start()
        let kept = try phone.app.keychain.read(ProvisionedRunnerKeySource.secretKey)
        await phone.app.launch([ProvisionedRunnerKeySource.environmentVariable: value])
        #expect(try phone.app.keychain.read(ProvisionedRunnerKeySource.secretKey) == kept)
        #expect(await phone.app.look() == .ready)
        await stop(life)
    }

    @Test("nothing the runner or Jarvis says holds the key, whatever goes wrong")
    func saidNowhere() async throws {
        let phone = Phone()
        let life = try await phone.start()
        let key = try #require(Data(base64Encoded: phone.springboard.launches.withLock { $0[0].values.first! }))
        let lasting = try #require(try phone.app.keychain.read(ProvisionedRunnerKeySource.secretKey).flatMap { Data(base64Encoded: $0) })
        var said: [String] = []
        func note(_ status: RunnerReadiness) { said.append("\(status) \(status.title) \(status.explanation)") }
        note(await phone.app.look())
        await phone.app.launch([ProvisionedRunnerKeySource.environmentVariable: key.dropLast().base64EncodedString()])
        do { try ProvisionedRunnerKeySource(store: InMemorySecretStore()).adopt(environment: [ProvisionedRunnerKeySource.environmentVariable: key.dropLast().base64EncodedString()]) } catch {
            said.append("\(error) \(String(reflecting: error))")
        }
        await phone.app.client?.disconnect()
        phone.port.lose(to: stranger(DemoRunner()))
        note(await phone.app.look())
        do { _ = try await phone.app.client?.lockState() } catch { said.append("\(error) \(String(reflecting: error))") }
        phone.port.strangerLeaves()
        await phone.host.openJarvis()
        await stop(life)
        note(await phone.app.look())
        said += phone.said.lines.withLock { $0 }
        said.append(String(reflecting: ProvisionedRunnerKeySource(store: InMemorySecretStore())))

        #expect(said.count > 10)
        for key in [key, lasting] {
            let hex = key.map { String(format: "%02x", $0) }.joined()
            for line in said {
                for form in [key.base64EncodedString().prefix(8), hex.prefix(8), hex.uppercased().prefix(8)] {
                    #expect(!line.contains(form), "\(line)")
                }
            }
        }
    }

    // XCTest writes down every launch with its environment: a result bundle of this project's UI
    // tests (run 185, Xcode 26.6) has lines "Launching <XCUIPlatformApplicationManager> via platform
    // with args: env:{ … }", written by the runner's process for an app opened by its bundle id,
    // which is how `XCUITestJarvisOpener` opens Jarvis. After a run by Xcode they are on the Mac.
    // Whether a runner on its own writes them into the iPhone's log is not known.

    @Test("whoever reads an old launch later cannot use the runner with it")
    func recordedLaunchOpensNothing() async throws {
        let phone = Phone()
        let first = try await phone.start()
        #expect(await phone.app.look() == .ready)
        let recorded = phone.springboard.launches.withLock { $0[0] }
        await stop(first)

        // Days later the runner was opened again, and has its key from then.
        let again = Phone(after: phone)
        let life = try await again.start()
        #expect(again.launches == 0)
        await phone.app.client?.disconnect()
        try await soon { await phone.port.server?.isServing == false }
        let reader = try client(phone.port, phone.time, launchedWith: recorded)
        await #expect(throws: JarvisRunnerError.unauthenticated) { try await reader.snapshot(includeScreenshot: true) }
        #expect(await phone.app.look() == .ready)
        await stop(life)
    }

    @Test("whoever reads the launch of a run by Xcode cannot play the runner to Jarvis afterwards")
    func recordedLaunchFoolsNobody() async throws {
        let phone = Phone(byXcode: true)
        let life = try await phone.start()
        #expect(await phone.app.look() == .ready)
        let recorded = try #require(phone.springboard.launches.withLock { $0.first?.values.first })
        await stop(life)

        // Played as the lasting key and as what it was.
        let forged = DemoRunner()
        let key = Redacted(try #require(Data(base64Encoded: recorded)))
        let server = RunnerServer(runner: forged, key: key, random: GeneratorRandomSource(), clock: phone.time.clock)
        await server.expect(launchKey: key)
        phone.port.lose(to: server)
        for byItsIcon in [false, true] {
            if byItsIcon { await phone.app.launch([:]) }
            await #expect(throws: JarvisRunnerError.unauthenticated) { try await phone.app.client?.snapshot(includeScreenshot: false) }
            #expect(forged.count == 0)
        }
    }
}

// MARK: - What runs in Jarvis

@Suite("Break it: a task while the runner changes", .timeLimit(.minutes(1)))
@MainActor
struct RunnerSwapBreakItTests {
    @Test("a runner replaced in the middle of a task is not used: no look, no command, and the task does not succeed")
    func swappedInTheMiddle() async throws {
        let phone = Phone()
        let life = try await phone.start()
        let client = try #require(phone.app.client)
        // The other runner has the same app in front, so only the key tells them apart.
        let forged = DemoRunner()
        phone.runner.afterCommand.withLock {
            $0 = { [port = phone.port] in
                await client.disconnect()
                port.lose(to: stranger(forged))
            }
        }
        let h = AppHarness("swap", demoRunner: { _, _ in client })
        defer { h.cleanUp() }
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else {
            Issue.record("the task was refused")
            return
        }
        let outcome = try await value(of: task, "the task to end")
        #expect(phone.runner.phone.commands.count == 1, "the task never got to its first command")
        #expect(forged.count == 0, "the task went on with another runner: \(forged.calls.withLock { $0 })")
        #expect(outcome.outcome.status == .failed, "\(outcome.outcome)")
        phone.port.strangerLeaves()
        await stop(life)
    }

    @Test("a command that waited behind a look until its driver gave up is not carried out afterwards")
    func commandBehindALook() async throws {
        let latch = Latch()
        let runner = DemoRunner(frontHang: latch)
        let key = Data(repeating: 3, count: 32)
        let port = PhonePort()
        try await port.open(JarvisRunnerDefaults.port, for: RunnerServer(runner: runner, key: Redacted(key), random: GeneratorRandomSource())) { _ in }
        let client = JarvisRunnerClient(connector: port, keySource: FixedRunnerKeySource(key), random: GeneratorRandomSource())
        let look = Task { await RunnerWatch(probe: { _ = try await client.frontBundleId() }).look() }
        try await soon { latch.entered == 1 }

        await #expect(throws: DriverIOError.self) {
            try await IORace<RunnerResult>().run(kind: .act, timeout: .milliseconds(50)) { try await client.perform(.tap(x: 1, y: 1)) }
        }
        latch.release()
        #expect(await look.value == .ready)
        // Asked after the command, so answered after it: by now the command had its turn.
        #expect(try await client.lockState() == .unlocked)
        #expect(runner.phone.commands.isEmpty, "a command went out after its driver had given it up")
    }

    @Test("a task that waits uses the runner often enough for \"Open Jarvis\" to leave it alone")
    func waitsAreShort() throws {
        let driver = DriverConfiguration()
        #expect(try #require(driver.lockWatchInterval) < RunnerHost.answerWait)
        #expect(driver.unlockPollInterval < RunnerHost.answerWait)
    }

    /// Starts a workflow with one step that uses no runner; Jarvis is busy with it from then on.
    private func workflow(_ step: StepDraft, in app: JarvisApp) throws -> AppHarness {
        let h = AppHarness("open-wf", rules: ScriptedOwner.Rules(yes: nil))
        let center = h.center
        app.busy.withLock { $0 = { await center.isBusy } }
        let workflow = try h.library.save(WorkflowDraft(name: "Evening", trigger: TriggerDraft(), steps: [step], onFailure: .stop))
        _ = try h.runner.start(id: workflow.id).get()
        #expect(center.isBusy)
        return h
    }

    @Test("a touch on Open Jarvis leaves a workflow that waits as it is", arguments: [
        StepDraft(kind: .wait, waitSeconds: 600), StepDraft(kind: .askOwner, text: "Go on?"),
    ])
    func openWhileAWorkflowWaits(step: StepDraft) async throws {
        let phone = Phone()
        let life = try await phone.start()
        let h = try workflow(step, in: phone.app)
        defer { h.cleanUp() }
        phone.time.pass(.seconds(20))

        await phone.host.openJarvis()
        #expect(phone.launches == 1)
        #expect(phone.app.cutOff.withLock { $0 } == 0, "the workflow was cut off")
        await stop(life)
    }

    /// Jarvis looks when it comes to the front, and after a look that found the runner not again
    /// while something runs in it. It was: after any look.
    @Test("one look that fails does not cost a workflow its life", arguments: [false, true])
    func oneMissedLook(busy: Bool) async throws {
        let phone = Phone()
        let life = try await phone.start()
        let h = busy ? try workflow(StepDraft(kind: .wait, waitSeconds: 600), in: phone.app) : nil
        defer { h?.cleanUp() }
        await phone.app.client?.disconnect()
        // The system closed the runner's port, and it is open again before the next look is due.
        phone.port.missed.withLock { $0 = 1 }
        phone.time.pass(.seconds(20))

        await phone.host.openJarvis()
        #expect(phone.port.missed.withLock { $0 } == 0)
        #expect(phone.launches == 1)
        #expect(phone.app.cutOff.withLock { $0 } == 0, "the workflow was cut off")
        await stop(life)
    }

    @Test("a stranger that keeps the one connection cannot turn a touch on Open Jarvis into a restart of Jarvis")
    func openWhileAStrangerHoldsTheConnection() async throws {
        let phone = Phone()
        let life = try await phone.start()
        #expect(await phone.app.look() == .ready)
        // Jarvis was away long enough to have let its connection go.
        await phone.app.client?.disconnect()
        try await soon { await phone.port.server?.isServing == false }
        let stranger = try await holdTheConnection(phone.port)
        phone.time.pass(.seconds(20))

        await phone.host.openJarvis()
        #expect(phone.launches == 1)
        #expect(await phone.host.state == .serving)
        await stop(stranger)
        await stop(life)
    }

    /// The strangest case left: so many connections that Jarvis's own is closed for the next one
    /// before it has proved the key. Nobody can tell then whether Jarvis has the key.
    @Test("an app that crowds Jarvis out cannot have it started again; the owner can, once the screen has said what it costs")
    func openWhileCrowdedOut() async throws {
        let phone = Phone()
        let life = try await phone.start()
        let h = try workflow(StepDraft(kind: .wait, waitSeconds: 600), in: phone.app)
        defer { h.cleanUp() }
        await phone.app.client?.disconnect()
        phone.port.crowded.withLock { $0 = true }
        phone.time.pass(.seconds(20))

        await phone.host.openJarvis()
        #expect(phone.launches == 1)
        #expect(phone.app.cutOff.withLock { $0 } == 0, "the workflow was cut off")
        #expect(await phone.host.state == .jarvisCrowdedOut)
        #expect(await phone.app.look() == .busy)

        await phone.host.openJarvis()
        #expect(phone.launches == 2)
        #expect(await phone.host.state == .serving)
        // The other app stops, and Jarvis is there again.
        phone.port.crowded.withLock { $0 = false }
        #expect(await phone.app.look() == .ready)
        phone.time.pass(.seconds(20))
        await phone.host.openJarvis()
        #expect(phone.launches == 2)
        #expect(await phone.host.state == .serving)
        await stop(life)
    }

    /// docs/JARVIS-RUNNER.md, 4b: an app that can start the runner (through a URL scheme that a
    /// sideloading tool gave it) "makes Jarvis come to the front, no more".
    @Test("an app that starts the runner and is the first at its port cannot have Jarvis started again")
    func startWhileAStrangerHoldsTheConnection() async throws {
        let phone = Phone()
        await stop(try await phone.start())
        #expect(phone.launches == 1)

        let again = Phone(after: phone)
        let stranger = Mutex<Task<Void, Never>?>(nil)
        phone.port.afterOpen.withLock {
            $0 = { [port = phone.port] in
                let holder = try? await holdTheConnection(port)
                stranger.withLock { $0 = holder }
            }
        }
        let life = try await again.start()
        #expect(again.launches == 0)
        #expect(await phone.app.look() == .ready)
        if let holder = stranger.withLock({ $0 }) { await stop(holder) }
        await stop(life)
    }

    /// It was "Not running", and opening the runner again did not help.
    @Test("a program that connects first does not keep Jarvis from its runner")
    func takenIsNotAbsent() async throws {
        let phone = Phone()
        let life = try await phone.start()
        await phone.app.client?.disconnect()
        try await soon { await phone.port.server?.isServing == false }
        let stranger = try await holdTheConnection(phone.port)
        #expect(await phone.app.look() == .ready)
        await stop(stranger)
        await stop(life)
    }

    @Test("two touches on Open Jarvis at once open it once")
    func twoTouches() async throws {
        let phone = Phone()
        let life = try await phone.start()
        let latch = Latch()
        phone.springboard.activateHang.withLock { $0 = latch }
        let host = phone.host
        let first = Task { await host.openJarvis() }
        try await soon { latch.entered == 1 }
        await host.openJarvis()
        latch.release()
        await first.value
        #expect(phone.springboard.activations.withLock { $0 } == 1)
        #expect(phone.launches == 1)
        await stop(life)
    }

    @Test("a port that closes again and again restarts nothing in Jarvis and is tried less and less often")
    func flappingPort() async throws {
        let phone = Phone()
        phone.port.closeAtOnce(6)
        let host = phone.host
        let life = Task { await host.run() }
        try await soon { phone.port.opened == 7 && phone.said.states.withLock { $0.last } == .serving }
        #expect(phone.launches == 1)
        #expect(phone.time.slept.withLock { Array($0.prefix(6)) } == [1_000, 2_000, 4_000, 8_000, 10_000, 10_000])
        #expect(await phone.app.look() == .ready)
        await stop(life)
    }
}

// MARK: - Which app is Jarvis

@Suite("Break it: Jarvis's bundle ids", .timeLimit(.minutes(1)))
struct BundleIdBreakItTests {
    private func facts(_ running: String, built: String = built, team: String? = team) -> JarvisBundleFacts {
        JarvisBundleFacts(running: running, built: built, team: team)
    }

    /// Every id that is one slip away from a good one: a character left out, put in, changed, in
    /// the other case, two swapped; something added in front, behind or in between.
    private func nearMisses(_ id: String) -> [String] {
        let c = Array(id)
        var out = [".evil", ".", "-", " ", "\n", "\u{0}", "." + team, ".runner.xctrunner", ".xctrunner"].map { id + $0 }
        out += ["evil.", ".", " ", team + "."].map { $0 + id }
        for i in c.indices {
            out.append(String(c[..<i] + c[(i + 1)...]))
            for new: Character in [".", "-", "x", "0", "é"] {
                out.append(String(c[..<i] + [new] + c[(i + 1)...]))
                out.append(String(c[..<i] + [new] + c[i...]))
            }
            out.append(String(c[..<i]) + String(c[i]).uppercased() + String(c[(i + 1)...]))
            out.append(String(c[..<i]) + String(c[i]).lowercased() + String(c[(i + 1)...]))
            if i > 0 { out.append(String(c[..<(i - 1)] + [c[i], c[i - 1]] + c[(i + 1)...])) }
        }
        return out
    }

    @Test("only the two exact ids of each part name an app; anything a slip away names none", arguments: JarvisBundleIds.Part.allCases)
    func nearMissesNameNoApp(part: JarvisBundleIds.Part) {
        let good = ["", "." + team].map { built + part.ending + $0 }
        for id in good {
            #expect(JarvisBundleIds(facts(id), runningAs: part) != nil, "\(id)")
        }
        var tried = 0
        for id in good.flatMap(nearMisses) where !good.contains(where: { Array($0.utf8) == Array(id.utf8) }) {
            tried += 1
            #expect(JarvisBundleIds(facts(id), runningAs: part) == nil, "\(id.debugDescription)")
            if part == .app { #expect(JarvisOwnBundles.ids(facts(id)) == [id], "\(id.debugDescription)") }
        }
        #expect(tried > 500)
    }

    /// The id in Config/Jarvis.xcconfig can be read by everybody, and anybody can register it for
    /// an app in the store. A tool that leaves ids alone installs the runner under it, whoever
    /// signs; the runner then opens the app that has the id on this iPhone and hands it the key.
    /// Neither way of docs/INSTALL.md ends there: one makes an id of the owner's own, the other
    /// adds the team.
    @Test("a signed runner that kept the id from the source names no app")
    func publicId() throws {
        let shell = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let config = try String(contentsOf: shell.appendingPathComponent("Config/Jarvis.xcconfig"), encoding: .utf8)
        let line = try #require(config.split(separator: "\n").first { $0.hasPrefix("JARVIS_BUNDLE_ID = ") })
        let everybodys = String(line.dropFirst("JARVIS_BUNDLE_ID = ".count))
        #expect(JarvisBundleIds(facts(everybodys + ".runner.xctrunner", built: everybodys), runningAs: .runner) == nil)
        // The two ways of the guide, and the simulator, whose packages nobody signed.
        #expect(JarvisBundleIds(facts(everybodys + ".runner.xctrunner." + team, built: everybodys), runningAs: .runner)?.app == everybodys + "." + team)
        #expect(JarvisBundleIds(facts("dev.jarvis.a1b2c3d4e5.runner.xctrunner", built: "dev.jarvis.a1b2c3d4e5"), runningAs: .runner)?.app == "dev.jarvis.a1b2c3d4e5")
        #expect(JarvisBundleIds(facts(everybodys + ".runner.xctrunner", built: everybodys, team: nil), runningAs: .runner)?.app == everybodys)
    }

    @Test("the guide has a line for every title that asks the owner for something")
    func guideNamesEveryTitle() throws {
        let repo = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let guide = try String(contentsOf: repo.appendingPathComponent("docs/INSTALL.md"), encoding: .utf8)
        let runner: [RunnerHost.State] = [.unknownInstallation(runningAs: "a.b"), .noPort("x"), .jarvisDidNotOpen(id: "a.b"), .jarvisCrowdedOut, .failed("x")]
        let app: [RunnerReadiness] = [.neverStarted, .notRunning, .silent, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .iOSUpdated, .failing("x")]
        let titles = runner.map { $0.title.replacingOccurrences(of: "This runner ", with: "") } + app.map(\.title)
        let missing = titles.filter { guide.range(of: $0, options: .caseInsensitive) == nil }
        #expect(missing.isEmpty, "\(missing)")
    }
}
