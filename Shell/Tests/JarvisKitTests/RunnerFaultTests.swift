import Foundation
import JarvisCore
import Synchronization
import Testing
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import JarvisKit

// Whole tasks while the runner fails: the real core and driver, Jarvis's own runner client and
// server over an in-memory pipe that breaks at a chosen chunk, and the text runner over a
// scripted HTTP transport. Checked on what reaches the phone and what the owner reads.

/// One run's phone: the demo phone behind a runner that can check the app in front.
private final class ServedPhone: PhoneRunner {
    let phone = DemoPhone()
    var verifiesFrontApp: Bool { true }
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { try await phone.snapshot(includeScreenshot: includeScreenshot) }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await phone.perform(command) }
    func lockState() async throws -> DeviceLockState { .unlocked }
    func frontBundleId() async throws -> String? { DemoPhone.bundleId }
}

/// How the link breaks, at one chunk of the bytes the app reads from the runner.
private enum LinkFault: String, CaseIterable, Sendable {
    /// The runner's process is gone; it comes back at once (the same key).
    case dies
    /// It is gone for good.
    case diesForGood
    /// It comes back with another key (or something else sits on its port).
    case comesBackWithAnotherKey
    /// Nothing more arrives, the connection stays open.
    case hangs
    /// The chunk arrives twice.
    case answersTwice
    /// An earlier chunk arrives in its place.
    case answersAnOlderOne
    /// One bit of it is wrong.
    case garbles
    /// Only half of it arrives, then the connection closes.
    case cutsOff
}

/// The app's end of a connection, with the fault.
private final class FaultyStream: RunnerByteStream {
    let inner: InMemoryRunnerStream
    let link: FaultyLink
    private let pending = Mutex<[Data]>([])

    init(_ inner: InMemoryRunnerStream, _ link: FaultyLink) {
        self.inner = inner
        self.link = link
    }

    func write(_ bytes: Data) async throws { try await inner.write(bytes) }
    func close() async { await inner.close() }
    var isKnownClosed: Bool { inner.isKnownClosed }

    func read() async throws -> Data? {
        if let queued = pending.withLock({ $0.isEmpty ? nil : $0.removeFirst() }) { return queued }
        guard let bytes = try await inner.read() else { return nil }
        guard let fault = link.faultForNextChunk(bytes) else { return bytes }
        switch fault {
        case .dies, .diesForGood, .comesBackWithAnotherKey:
            await inner.close()
            return nil
        case .hangs:
            // Until this end is closed: what the runner sent is lost.
            while !inner.isClosed { try await Task.sleep(for: .milliseconds(2)) }
            return nil
        case .answersTwice:
            pending.withLock { $0.append(bytes) }
            return bytes
        case .answersAnOlderOne:
            return link.olderChunk ?? bytes
        case .garbles:
            var bad = bytes
            bad[bad.startIndex + bad.count / 2] ^= 0x10
            return bad
        case .cutsOff:
            await inner.close()
            return bytes.prefix(bytes.count / 2)
        }
    }
}

/// Connects the client to a server for `phone`; the fault happens once, at chunk `at`.
private final class FaultyLink: RunnerConnector {
    static let key = Data(repeating: 0x5A, count: 32)
    let runner: ServedPhone
    private let fault: LinkFault?
    private let at: Int
    private struct State {
        var chunks = 0
        var older: Data?
        var struck = false
    }
    private let state = Mutex(State())

    init(_ runner: ServedPhone, _ fault: LinkFault?, at: Int) {
        self.runner = runner
        self.fault = fault
        self.at = at
    }

    var chunks: Int { state.withLock { $0.chunks } }
    var struck: Bool { state.withLock { $0.struck } }
    var olderChunk: Data? { state.withLock { $0.older } }

    func faultForNextChunk(_ bytes: Data) -> LinkFault? {
        state.withLock { s in
            defer { s.chunks += 1 }
            guard s.chunks == at, let fault else {
                if s.older == nil { s.older = bytes }
                return nil
            }
            s.struck = true
            return fault
        }
    }

    func connect() async throws -> any RunnerByteStream {
        struct Refused: Error, CustomStringConvertible { var description: String { "nothing answers" } }
        if struck, fault == .diesForGood { throw Refused() }
        let key = struck && fault == .comesBackWithAnotherKey ? Data(repeating: 0xA5, count: 32) : Self.key
        let server = RunnerServer(runner: runner, key: Redacted(key), random: GeneratorRandomSource())
        let (app, far) = InMemoryRunnerPipe.make()
        await server.accept(far)
        return FaultyStream(app, self)
    }
}

/// Words that belong in a log, not in front of the owner.
let notForTheOwner = ["Error Domain", "UserInfo", "Optional(", "JarvisCore.", "JarvisKit.", "Swift.", "0x", "rawValue"]

@Suite("The runner fails in the middle of a task", .timeLimit(.minutes(1)))
struct RunnerFaultTests {
    private struct Run: Sendable {
        var result: RunResult
        var updates: [DriverUpdate]
        var commands: [RunnerCommand]
        var page: DemoPhone.Page
        var chunks: Int
        var struck: Bool

        /// The commands the core gave to the driver.
        var acts: [RunnerCommand] {
            updates.compactMap { if case .effect(.act(let command, _), _) = $0 { command } else { nil } }
        }
    }

    /// Runs "Turn off Wi-Fi" to its end. Only a link that hangs is given a short deadline: with
    /// one, a busy machine adds failures of its own.
    private static func run(_ fault: LinkFault?, at: Int) async throws -> Run {
        let runner = ServedPhone()
        let link = FaultyLink(runner, fault, at: at)
        let limit: Duration = fault == .hangs ? .milliseconds(150) : .seconds(20)
        let client = JarvisRunnerClient(
            connector: link, keySource: FixedRunnerKeySource(FaultyLink.key), random: GeneratorRandomSource(),
            configuration: .init(connectTimeout: limit, readTimeout: limit, commandTimeout: limit)
        )
        let model = ScriptedModel(steps: DemoPhone.wifiOffScript)
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, knownApps: DemoPhone.knownApps,
                                                   adjustPolicy: { $0.firstUseApproval = false })
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "t", text: "Turn off Wi-Fi"), memoryJSON: "",
            dependencies: DriverDependencies(runner: client, model: model, tools: ToolRegistry(), human: FakeGate(),
                                             memory: RecordingMemory(), screenshots: ScreenshotStore()),
            configuration: DriverConfiguration(observeTimeout: limit * 3, observeRetryDelay: .milliseconds(2),
                                               actTimeout: limit * 3, lockWatchInterval: nil)
        )
        let collector = Task { () -> [DriverUpdate] in
            var all: [DriverUpdate] = []
            for await update in driver.updates { all.append(update) }
            return all
        }
        let result = await driver.run()
        await client.disconnect()
        return Run(result: result, updates: await collector.value, commands: runner.phone.commands, page: runner.phone.page,
                   chunks: link.chunks, struck: link.struck)
    }

    @Test("at every chunk, in every way: the task ends, no command reaches the phone twice, and the end is one plain sentence")
    func everyChunk() async throws {
        let healthy = try await Self.run(nil, at: -1)
        #expect(healthy.result.outcome.status == .success && healthy.page == .wifi(on: false))
        // The handshake, three looks with their front-app checks and two taps.
        #expect(healthy.chunks >= 8, "\(healthy.chunks) chunks")

        let cases = LinkFault.allCases.flatMap { fault in (0..<healthy.chunks).map { (fault, $0) } }
        try await withThrowingTaskGroup(of: (LinkFault, Int, Run).self) { group in
            var next = cases.makeIterator()
            for _ in 0..<12 { if let (fault, at) = next.next() { group.addTask { (fault, at, try await Self.run(fault, at: at)) } } }
            while let (fault, at, run) = try await group.next() {
                if let (fault, at) = next.next() { group.addTask { (fault, at, try await Self.run(fault, at: at)) } }
                let name = "\(fault) at chunk \(at)"
                #expect(run.struck, "\(name) did not happen")
                #expect(run.commands.count <= run.acts.count, "\(name): \(run.commands.count) commands reached the phone, the core gave \(run.acts.count)")
                // The switch is tapped at most once: a second tap would turn Wi-Fi on again.
                #expect(run.page != .wifi(on: true) || run.result.outcome.status != .success, "\(name): done, with Wi-Fi on")
                if run.result.outcome.status == .success { #expect(run.page == .wifi(on: false), "\(name)") }
                if fault == .diesForGood || fault == .comesBackWithAnotherKey {
                    #expect(run.result.outcome.status == .failed, "\(name): \(run.result.outcome)")
                }
                let summary = run.result.outcome.summary
                #expect(!summary.isEmpty && summary.count <= 300)
                for word in notForTheOwner { #expect(!summary.contains(word), "\(name): \(summary)") }
            }
        }
    }

    @Test("a runner that hangs: the task ends after one look per try, not three")
    func hangingRunner() async throws {
        var h = Harness()
        let latch = Latch()
        h.phone = FakePhone(snapshotHang: latch)
        h.configuration.observeTimeout = .milliseconds(30)
        let (result, updates) = try await h.run()
        latch.release()
        let budget = Int(try defaultPolicy().maxConsecutiveFailures)
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("Could not read the screen"), "\(result.outcome.summary)")
        // Each look costs the whole deadline (20 s in the app).
        #expect(latch.entered == budget, "\(latch.entered) looks of 20 s each before the owner hears of it")
        #expect(updates.filter(\.isIOFailure).count == budget)
    }

    @Test("a command without an answer may have happened: the model is told to look, not that it failed")
    func unansweredCommand() async throws {
        var h = Harness()
        let latch = Latch()
        h.phone = FakePhone(commandHang: latch)
        h.configuration.actTimeout = .milliseconds(50)
        h.model = FakeModel { request, call in
            if call == 1 { return try await wifiOffScript(request, call) }
            #expect(request.user.contains("it may or may not have happened, check the screen"), "\(request.user)")
            #expect(!request.user.contains("failed"), "\(request.user)")
            return #"{"thought":"stop","action":"fail","reason":"runner stuck"}"#
        }
        let (result, _) = try await h.run()
        latch.release()
        #expect(result.outcome.summary == "runner stuck")
        // The runner's own "I could not do it" is an answer: nothing of the kind is said.
        var refused = Harness()
        refused.model = FakeModel { request, call in
            if call == 1 { return tapJSON(99) }
            #expect(!request.user.contains("may not have happened"))
            return #"{"thought":"stop","action":"fail","reason":"no"}"#
        }
        _ = try await refused.run()
    }
}

// MARK: - A lock right after a command

/// "Add a glass": every tap on the button counts one more. The phone locks as the first tap
/// ends, and is unlocked again after a few polls.
private final class WaterPhone: PhoneRunner {
    private struct State {
        var glasses = 3
        var taps = 0
        var locked = false
        var polls = 0
    }
    private let state = Mutex(State())

    var glasses: Int { state.withLock { $0.glasses } }
    var taps: Int { state.withLock { $0.taps } }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let (glasses, locked) = state.withLock { ($0.glasses, $0.locked) }
        return RunnerObservation(source: locked ? "" : """
        Application, label: 'Water', {{0, 0}, {393, 852}}
          Window, {{0, 0}, {393, 852}}
            StaticText, label: '\(glasses) glasses', {{16, 100}, {200, 40}}
            Button, label: 'Add a glass', {{16, 300}, {361, 50}}
        """, appBundleId: "com.example.water", appName: "Water", screenSize: Size(width: 393, height: 852),
           deviceLocked: locked, lockState: locked ? .locked : .unlocked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        state.withLock { s in
            guard case .tap = command else { return }
            s.taps += 1
            s.glasses += 1
            if s.taps == 1 { s.locked = true }
        }
        return RunnerResult(ok: true, error: nil)
    }

    func lockState() async throws -> DeviceLockState {
        state.withLock { s in
            // The reading right after the command and the next look still see the lock.
            if s.locked { s.polls += 1 }
            if s.polls > 3 { s.locked = false }
            return s.locked ? .locked : .unlocked
        }
    }
}

@Suite("The phone locks as a command ends", .timeLimit(.minutes(1)))
struct LockAfterCommandTests {
    private func run(memory: String, phone: WaterPhone, script: @escaping FakeModel.Script) async throws -> (RunResult, String) {
        let model = FakeModel(script: script)
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, knownApps: [AppInfo(bundleId: "com.example.water", name: "Water")],
                                                   adjustPolicy: { $0.firstUseApproval = false })
        let saved = RecordingMemory()
        let deps = DriverDependencies(runner: LockCheckingRunner(phone), model: model, tools: ToolRegistry(), human: FakeGate(),
                                      memory: saved, screenshots: ScreenshotStore(), clock: SteppingClock())
        let driver = try SessionDriver(config: config, task: TaskSpec(id: "w", text: "Add a glass of water"), memoryJSON: memory, dependencies: deps,
                                       configuration: DriverConfiguration(observeRetryDelay: .milliseconds(1), unlockPollInterval: .milliseconds(1),
                                                                          lockWatchInterval: .milliseconds(5)))
        let result = await driver.run()
        return (result, saved.saves.last ?? "")
    }

    @Test("one glass, not two: the tap that landed is not sent again after the unlock")
    func onceOnly() async throws {
        let phone = WaterPhone()
        let (result, _) = try await run(memory: "", phone: phone) { request, call in
            if call == 1 { return tapJSON(try #require(elementIndex(request.user, role: "Button", label: "Add a glass"))) }
            // It is told that the tap ran and could not be checked, not that it was not done.
            #expect(!request.user.contains("not done"), "\(request.user)")
            #expect(request.user.contains("4 glasses"))
            return #"{"thought":"there are 4 now","action":"done","summary":"4 glasses"}"#
        }
        #expect(phone.taps == 1 && phone.glasses == 4, "\(phone.taps) taps, \(phone.glasses) glasses")
        #expect(result.outcome.status == .success, "\(result.outcome)")
    }
}

// MARK: - The text runner (HTTP)

/// How one HTTP exchange with the text runner goes wrong.
private enum HTTPFault: String, CaseIterable, Sendable {
    /// The request never arrives; the next one does.
    case requestLost
    /// The runner did what was asked, then the connection broke.
    case answerLost
    /// No answer, and none later.
    case hangs
    /// The answer comes when nobody waits for it any more.
    case answersLate
    /// The answer to the request before this one.
    case answersAnOlderOne
    case halfAnAnswer
    case invalidUTF8
    case notJSON
    case anArray
    case wrongTypes
    case emptyAnswer
    case serverError
    /// 200 MB: the transport stops reading (its own tests below) and says so.
    case tooLarge
    /// A tree of a million elements.
    case aMillionElements
    /// Frames of NaN, infinity and 1e300 for every element.
    case absurdFrames
    /// A screenshot that says it is 1e300 points wide and 0 pixels high.
    case absurdSizes
}

/// LoopCtrl's JSON-RPC surface over the fake phone, in memory; one request meets the fault.
private final class FaultyLoopCtrl: HTTPTransport {
    let phone = FakePhone()
    private let fault: HTTPFault?
    private let at: Int
    private struct State {
        var requests = 0
        var struck = false
        var previous = Data("{}".utf8)
    }
    private let state = Mutex(State())

    init(_ fault: HTTPFault?, at: Int) {
        self.fault = fault
        self.at = at
    }

    var requests: Int { state.withLock { $0.requests } }
    var struck: Bool { state.withLock { $0.struck } }

    private static let absurdTree = """
    Application, label: 'Settings', {{nan, -inf}, {inf, 1e300}}
      Cell, label: 'Wi-Fi', {{nan, nan}, {nan, nan}}
      Cell, label: 'Wi-Fi', {{-1e300, 1e300}, {1e308, 1e308}}
      Button, label: 'OK', {{0, 0}, {-inf, -5}}
    """
    private static let aMillionLines = "Application, {{0, 0}, {393, 852}}\n"
        + String(repeating: "  Cell, label: 'x', {{16, 200}, {361, 44}}\n", count: 1_000_000)

    private static func reply(_ result: JSONValue) -> Data {
        (try? JSONValue.object(["jsonrpc": "2.0", "id": 1, "result": result]).encoded()) ?? Data()
    }

    private func answer(_ method: String, _ params: JSONValue?, _ fault: HTTPFault?) -> Data {
        switch method {
        case "page_source":
            let source = switch fault {
            case .aMillionElements?: Self.aMillionLines
            case .absurdFrames?: Self.absurdTree
            default: FakePhone.text(for: phone.page)
            }
            return Self.reply(["format": "text", "source": .string(source), "keyboard": ["visible": false]])
        case "device_info":
            return Self.reply(["system": ["foreground_app": .string(settingsBundle)], "orientation": "portrait"])
        case "screenshot":
            var shot: [String: JSONValue] = [
                "format": "jpeg", "data": .string(Data([0xFF, 0xD8, 0xFF]).base64EncodedString()),
                "pixel_width": 786, "pixel_height": 1704, "point_width": 393, "point_height": 852, "scale": 2,
            ]
            if fault == .absurdSizes {
                shot["point_width"] = .number(1e300)
                shot["pixel_height"] = 0
            }
            return Self.reply(.object(shot))
        case "reset":
            return Self.reply(["message": "reset"]) // forgets sizes; nothing on the phone
        case "tap":
            phone.apply(.tap(x: params?["x"]?.numberValue ?? -1, y: params?["y"]?.numberValue ?? -1))
            return Self.reply(["message": "ok"])
        default:
            phone.apply(.wait(ms: 0))
            return Self.reply(["message": "ok"])
        }
    }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let body = try JSONValue(parsing: request.httpBody ?? Data())
        let method = body["method"]?.stringValue ?? ""
        let (strikes, previous) = state.withLock { s -> (Bool, Data) in
            defer { s.requests += 1 }
            if s.requests == at { s.struck = true }
            return (s.requests == at, s.previous)
        }
        let fault = strikes ? fault : nil
        func http(_ data: Data, _ status: Int = 200) throws -> (Data, HTTPURLResponse) {
            guard let url = request.url, let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil) else {
                throw HTTPTransportError.notHTTP
            }
            return (data, response)
        }
        if fault == .requestLost { throw HTTPTransportError.failed("nothing answers at 127.0.0.1:8300") }
        let good = answer(method, body["params"], fault)
        state.withLock { $0.previous = good }
        switch fault {
        case .answerLost?:
            throw HTTPTransportError.failed("the connection to 127.0.0.1:8300 broke off")
        case .hangs?:
            try await Task.sleep(for: .seconds(3_600))
            return try http(good)
        case .answersLate?:
            // Deaf to cancellation, like an answer that is already on its way.
            await Task.detached { try? await Task.sleep(for: .milliseconds(250)) }.value
            return try http(good)
        case .answersAnOlderOne?: return try http(previous)
        case .halfAnAnswer?: return try http(good.prefix(good.count / 2))
        case .invalidUTF8?: return try http(good.prefix(good.count / 2) + Data([0xFF, 0xC0, 0x00]) + good.suffix(good.count - good.count / 2))
        case .notJSON?: return try http(Data("<html><body>It works!</body></html>".utf8))
        case .anArray?: return try http(Data("[1,2,3]".utf8))
        case .wrongTypes?: return try http(Data(#"{"jsonrpc":"2.0","id":1,"result":{"system":{"foreground_app":7},"source":7,"format":7,"data":7,"pixel_width":"x"}}"#.utf8))
        case .emptyAnswer?: return try http(Data())
        case .serverError?: return try http(Data("the runner crashed".utf8), 500)
        case .tooLarge?: throw HTTPTransportError.tooLarge(limit: 32 * 1_048_576)
        default: return try http(good)
        }
    }
}

@Suite("The text runner fails in the middle of a task", .timeLimit(.minutes(1)))
struct TextRunnerFaultTests {
    private struct Run: Sendable {
        var result: RunResult
        var acts: Int
        var commands: [RunnerCommand]
        var page: Page
        var requests: Int
        var struck: Bool
    }

    private static func run(_ fault: HTTPFault?, at: Int) async throws -> Run {
        let http = FaultyLoopCtrl(fault, at: at)
        let runner = LoopCtrlRunner(transport: http)
        // A short deadline only where the deadline is what ends the wait.
        let limit: Duration = fault == .hangs || fault == .answersLate ? .milliseconds(150) : .seconds(20)
        // Says "done" only when it sees the switch off; otherwise it waits for a better screen.
        let model = FakeModel { request, call in
            let screen = PromptScreen(prompt: request.user)
            let off = ElementQuery("Wi-Fi", match: .exact, roles: ["Switch"], isOn: false).find(in: screen) != nil
            let reply = try await wifiOffScript(request, call)
            return reply == doneJSON && !off ? #"{"thought":"not there yet","action":"wait","ms":10}"# : reply
        }
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, knownApps: [AppInfo(bundleId: settingsBundle, name: "Settings")],
                                                   adjustPolicy: { $0.firstUseApproval = false })
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "t", text: "Turn off Wi-Fi"), memoryJSON: "",
            dependencies: DriverDependencies(runner: runner, model: model, tools: ToolRegistry(), human: FakeGate(),
                                             memory: RecordingMemory(), screenshots: ScreenshotStore()),
            configuration: DriverConfiguration(observeTimeout: limit, observeRetryDelay: .milliseconds(2),
                                               actTimeout: limit, lockWatchInterval: nil)
        )
        let collector = Task { () -> Int in
            var acts = 0
            for await update in driver.updates { if case .effect(.act, _) = update { acts += 1 } }
            return acts
        }
        let result = await driver.run()
        return Run(result: result, acts: await collector.value, commands: http.phone.commands, page: http.phone.page,
                   requests: http.requests, struck: http.struck)
    }

    @Test("at every request, in every way: the task ends, no command reaches the phone twice, and the end is one plain sentence")
    func everyRequest() async throws {
        let healthy = try await Self.run(nil, at: -1)
        #expect(healthy.result.outcome.status == .success && healthy.page == .wifiOff, "\(healthy.result.outcome)")
        #expect(healthy.requests >= 8, "\(healthy.requests) requests")

        let cases = HTTPFault.allCases.flatMap { fault in (0..<healthy.requests).map { (fault, $0) } }
        try await withThrowingTaskGroup(of: (HTTPFault, Int, Run).self) { group in
            var next = cases.makeIterator()
            for _ in 0..<8 { if let (fault, at) = next.next() { group.addTask { (fault, at, try await Self.run(fault, at: at)) } } }
            while let (fault, at, run) = try await group.next() {
                if let (fault, at) = next.next() { group.addTask { (fault, at, try await Self.run(fault, at: at)) } }
                let name = "\(fault) at request \(at)"
                #expect(run.struck, "\(name) did not happen")
                #expect(run.commands.count <= run.acts, "\(name): \(run.commands.count) commands reached the phone, the core gave \(run.acts)")
                for case .tap(let x, let y) in run.commands {
                    #expect(x.isFinite && y.isFinite && (0...393).contains(x) && (0...852).contains(y), "\(name): a tap at \(x), \(y)")
                }
                if run.result.outcome.status == .success { #expect(run.page == .wifiOff, "\(name)") }
                let summary = run.result.outcome.summary
                #expect(!summary.isEmpty && summary.count <= 300, "\(name): \(summary)")
                for word in notForTheOwner { #expect(!summary.contains(word), "\(name): \(summary)") }
            }
        }
    }

    @Test("a tree larger than Jarvis's own runner may send is refused before the core gets it")
    func hugeTree() async throws {
        let runner = LoopCtrlRunner(transport: FaultyLoopCtrl(.aMillionElements, at: 2)) // device_info, reset, page_source
        await #expect(throws: LoopCtrlError.unexpectedValue(method: "page_source", field: "source", found: "more than 100000 elements")) {
            _ = try await runner.snapshot(includeScreenshot: false)
        }
    }
}

// MARK: - The HTTP transport

@Suite("The HTTP transport against a server that misbehaves", .timeLimit(.minutes(1)))
struct HTTPTransportFaultTests {
    private static let megabyte = Data(repeating: 0x20, count: 1_048_576)
    /// What an endless answer is made of.
    private static let piece = Data(repeating: 0x20, count: 65_536)

    private func request(_ server: StubHTTPServer, _ path: String = "/x") -> URLRequest {
        URLRequest(url: server.baseURL.appendingPathComponent(path))
    }

    private func failure(_ transport: URLSessionTransport, _ request: URLRequest) async -> HTTPTransportError? {
        do {
            _ = try await transport.send(request)
            return nil
        } catch {
            return error as? HTTPTransportError
        }
    }

    @Test("an answer that never ends is cut off at the limit and the connection is closed")
    func endlessAnswer() async throws {
        let server = try StubHTTPServer { _ in StubHTTPServer.Response(status: 200, body: Self.piece, endless: true) }
        defer { server.stop() }
        let transport = URLSessionTransport(timeout: 30, maxResponseBytes: 2 * 1_048_576)
        #expect(await failure(transport, request(server)) == .tooLarge(limit: 2 * 1_048_576))
        // The server hears of it: the connection is gone, nothing more is read.
        try await waitUntil { server.openConnections == 0 }
        #expect("\(HTTPTransportError.tooLarge(limit: 2 * 1_048_576))" == "the answer is larger than 2 MB")
    }

    @Test("an answer announced as larger than the limit is refused; one of exactly the limit is not")
    func announcedLength() async throws {
        let server = try StubHTTPServer { request in
            StubHTTPServer.Response(status: 200, body: Self.megabyte + Data(request.path.hasSuffix("more") ? [0x20] : []))
        }
        defer { server.stop() }
        let transport = URLSessionTransport(timeout: 30, maxResponseBytes: 1_048_576)
        #expect(await failure(transport, request(server, "more")) == .tooLarge(limit: 1_048_576))
        let (data, response) = try await transport.send(request(server, "exact"))
        #expect(data == Self.megabyte && response.statusCode == 200)
        // The transport is as good as new afterwards.
        #expect(try await transport.send(request(server, "exact")).0.count == 1_048_576)
    }

    @Test("what the owner reads: a short sentence with the address, no error codes")
    func sentences() async throws {
        let refusing = try RefusingPort()
        let transport = URLSessionTransport(timeout: 1)
        #expect(await failure(transport, URLRequest(url: refusing.baseURL)) == .failed("nothing answers at 127.0.0.1:\(refusing.port)"))

        let server = try StubHTTPServer { request in
            switch request.path {
            case "/slow": StubHTTPServer.Response(status: 200, body: Data("{}".utf8), delay: 3)
            case "/short": StubHTTPServer.Response(status: 200, body: Self.megabyte, sendOnly: 10)
            default: StubHTTPServer.Response(status: 200, body: Data(), raw: Data())
            }
        }
        defer { server.stop() }
        #expect(await failure(transport, request(server, "slow")) == .failed("no answer from 127.0.0.1:\(server.port) in time"))
        for path in ["short", "closes"] {
            let error = await failure(transport, request(server, path))
            #expect(error != nil, "/\(path) was taken for an answer")
            let text = error.map(\.description) ?? ""
            #expect(!text.isEmpty && text.count < 200, "/\(path): \(text)")
            for word in notForTheOwner { #expect(!text.contains(word), "/\(path): \(text)") }
        }
    }

    /// Apple's URLSession reports such bytes as status 200 (HTTP/0.9), FoundationNetworking as an
    /// error.
    @Test("something that does not speak HTTP is not taken for an answer")
    func notHTTP() async throws {
        let server = try StubHTTPServer { _ in
            StubHTTPServer.Response(status: 200, body: Data(), raw: Data("SSH-2.0-OpenSSH_9.9\r\n\r\n".utf8))
        }
        defer { server.stop() }
        do {
            let (data, response) = try await URLSessionTransport(timeout: 5).send(request(server))
            Issue.record("status \(response.statusCode), headers \(response.allHeaderFields), \(data.count) bytes")
        } catch {
            let text = "\(error)"
            #expect(error is HTTPTransportError && text.count < 200, "\(text)")
            for word in notForTheOwner { #expect(!text.contains(word), "\(text)") }
        }
    }

    @Test("a cancelled request returns at once and lets its connection go")
    func cancelled() async throws {
        let server = try StubHTTPServer { _ in StubHTTPServer.Response(status: 200, body: Self.piece, endless: true) }
        defer { server.stop() }
        // No limit in reach: only the cancellation ends it.
        let transport = URLSessionTransport(timeout: 30, maxResponseBytes: .max)
        let request = request(server)
        let sending = Task { try await transport.send(request) }
        try await waitUntil { server.bytesSent > 0 }
        sending.cancel()
        await #expect(throws: CancellationError.self) { _ = try await sending.value }
        try await waitUntil { server.openConnections == 0 }
        // Cancelled before it was sent: nothing leaves.
        let before = server.requests.count
        let early = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await transport.send(request)
        }
        await #expect(throws: CancellationError.self) { _ = try await early.value }
        #expect(server.requests.count == before)
    }

    @Test("many at once: everyone gets their own answer")
    func parallel() async throws {
        let server = try StubHTTPServer { request in .text(String(repeating: request.path + ";", count: 2_000)) }
        defer { server.stop() }
        let transport = URLSessionTransport(timeout: 30)
        try await withThrowingTaskGroup(of: Void.self) { group in
            for n in 0..<40 {
                let request = request(server, "r\(n)")
                group.addTask {
                    let (data, _) = try await transport.send(request)
                    #expect(String(decoding: data, as: UTF8.self) == String(repeating: "/r\(n);", count: 2_000))
                }
            }
            try await group.waitForAll()
        }
    }

    @Test("an answer nested millions deep is an error, not a crash")
    func deeplyNested() async throws {
        for opening in ["[", #"{"a":"#, #"[{"choices":["#] {
            let deep = Data(String(repeating: opening, count: 3_000_000 / opening.utf8.count).utf8)
            #expect(throws: (any Error).self) { _ = try JSONValue(parsing: deep) }
            #expect(throws: ModelError.self) { _ = try OpenAICompatibleModel.replyText(deep) }
        }
        // Well formed all the way to the bottom.
        let closed = Data((String(repeating: "[", count: 100_000) + String(repeating: "]", count: 100_000)).utf8)
        #expect(throws: (any Error).self) { _ = try JSONValue(parsing: closed) }
    }

    @Test("a model server that never stops writing: the task ends with a sentence, the memory stays")
    func endlessModel() async throws {
        let server = try StubHTTPServer { _ in StubHTTPServer.Response(status: 200, body: Self.piece, endless: true) }
        defer { server.stop() }
        var configuration = OpenAICompatibleModel.Configuration(baseURL: server.baseURL, model: "m")
        configuration.timeout = 30
        let model = OpenAICompatibleModel(configuration: configuration, screenshots: ScreenshotStore())
        await #expect(throws: ModelError.malformedResponse("the answer is larger than 4 MB")) {
            _ = try await model.generate(ModelRequest(system: "s", user: "u", image: nil, marks: [], maxTokens: 10, grammar: nil, jsonSchema: nil, kind: .text))
        }
        try await waitUntil { server.openConnections == 0 }
    }
}
