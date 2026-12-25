import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

// Fakes of the model library's ports. The transfer stands in for the system's background
// downloads and the server behind them: a test plays what arrives, what is cut and what drops.

/// A model file for tests: `count` bytes that begin like a GGUF file and repeat nowhere near
/// a piece's length, so a piece in the wrong place changes the file.
func modelBytes(_ count: Int, seed: UInt8 = 1) -> Data {
    var data = Data("GGUF".utf8)
    var x = UInt32(seed) &* 2_654_435_761 | 1
    while data.count < count {
        // xorshift32: any fixed, non-repeating sequence does.
        x ^= x << 13
        x ^= x >> 17
        x ^= x << 5
        data.append(UInt8(truncatingIfNeeded: x))
    }
    return data.prefix(count)
}

/// SplitMix64: the same steps for the same seed, on every computer.
struct SeededLuck: RandomNumberGenerator {
    var state: UInt64

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}

func modelEntry(_ id: String = "small", content: Data, name: String = "Small", sha256: String? = nil) -> LocalModelEntry {
    LocalModelEntry(
        id: id, name: name, note: "A model for tests.",
        url: URL(string: "https://models.example/\(id)/resolve/0123abcd/\(id).gguf"), bytes: Int64(content.count),
        sha256: sha256 ?? SHA256Stream.hex(of: content), licence: "Apache 2.0", licenceURL: nil, template: .chatML,
        contextTokens: 4_096, memoryBytes: 1_000_000
    )
}

final class FakeTransfer: ModelTransferring {
    struct State {
        var running: [ModelPieceID: ModelPieceRequest] = [:]
        /// Every piece asked for, in order (a piece that was running already is not in it).
        var started: [ModelPieceRequest] = []
        /// What has arrived of each running piece.
        var bytes: [ModelPieceID: Int64] = [:]
        /// The runs that were told to stop, in order.
        var stops: [String] = []
        /// The pieces that were stopped alone, in order.
        var takenBack: [ModelPieceID] = []
    }

    let state = Mutex(State())
    /// Runs before `running` answers. The system's own list takes a moment, and meanwhile other
    /// reports arrive.
    let beforeListing = Mutex<(@Sendable () async -> Void)?>(nil)
    private let files: ModelFiles
    private let stream: AsyncStream<ModelTransferEvent>
    private let sink: AsyncStream<ModelTransferEvent>.Continuation
    /// When set, every piece that starts arrives at once, whole, cut out of this.
    private let served: Mutex<Data?>

    init(files: ModelFiles, serving content: Data? = nil) {
        self.files = files
        served = Mutex(content)
        (stream, sink) = AsyncStream.makeStream(of: ModelTransferEvent.self)
    }

    func events() -> AsyncStream<ModelTransferEvent> { stream }
    func running() async -> [ModelPieceID: Int64] {
        await beforeListing.withLock { $0 }?()
        return state.withLock { s in s.running.keys.reduce(into: [:]) { $0[$1] = s.bytes[$1] ?? 0 } }
    }

    func start(_ pieces: [ModelPieceRequest]) async {
        let new = state.withLock { s -> [ModelPieceRequest] in
            let new = pieces.filter { s.running[$0.id] == nil && !files.holds($0) }
            for piece in new { s.running[piece.id] = piece }
            s.started += new
            return new
        }
        guard let content = served.withLock({ $0 }) else { return }
        for piece in new { arrive(piece.id, content) }
    }

    func stop(model: String, run: String) async {
        state.withLock { s in
            s.running = s.running.filter { $0.key.model != model || $0.key.run != run }
            s.bytes = s.bytes.filter { $0.key.model != model || $0.key.run != run }
            s.stops.append(run)
        }
    }

    func stop(_ pieces: Set<ModelPieceID>) async {
        state.withLock { s in
            for piece in pieces.sorted(by: { $0.index < $1.index }) where s.running[piece] != nil {
                s.running[piece] = nil
                s.bytes[piece] = nil
                s.takenBack.append(piece)
            }
        }
    }

    // What the test plays.

    var started: [ModelPieceRequest] { state.withLock { $0.started } }
    var runningIndexes: [Int] { state.withLock { $0.running.keys.map(\.index).sorted() } }
    var stops: [String] { state.withLock { $0.stops } }
    var takenBack: [Int] { state.withLock { $0.takenBack.map(\.index) } }

    /// The request that is running for piece `index`.
    func request(_ index: Int) -> ModelPieceRequest? {
        state.withLock { s in s.running.values.first { $0.id.index == index } }
    }

    /// Piece `id` has arrived: its range out of `content` (or `answer` in place of it).
    func arrive(_ id: ModelPieceID, _ content: Data, answer: Data? = nil, status: Int? = nil) {
        guard let request = state.withLock({ $0.running[id] }) else { return }
        let part = answer ?? content.subdata(in: Int(request.range.lowerBound)..<Int(request.range.upperBound))
        let location = FileManager.default.temporaryDirectory.appendingPathComponent("transfer-\(UUID().uuidString)")
        // As in the system: the file is in its place before the task is off the list.
        defer {
            state.withLock { s in
                s.running[id] = nil
                s.bytes[id] = nil
            }
        }
        do {
            try part.write(to: location)
            try files.takeIn(location, as: id)
        } catch {
            sink.yield(.stopped(id, .other("\(error)")))
            return
        }
        sink.yield(.finished(id, status: status ?? request.expectedStatus))
    }

    func progress(_ id: ModelPieceID, bytes: Int64) {
        state.withLock { s in if s.running[id] != nil { s.bytes[id] = bytes } }
        sink.yield(.received(id, bytes: bytes))
    }

    /// The same for the running piece `index`.
    func progress(_ index: Int, bytes: Int64) throws {
        guard let request = request(index) else { throw WaitTimeout() }
        progress(request.id, bytes: bytes)
    }

    /// Every running piece ends early.
    func dropAll(_ why: ModelTransferProblem = .connectionLost) {
        let ids = state.withLock { s in
            defer { (s.running, s.bytes) = ([:], [:]) }
            return s.running.keys.sorted { $0.index < $1.index }
        }
        for id in ids { sink.yield(.stopped(id, why)) }
    }

    /// A report the library must ignore or survive: sent as it is.
    func report(_ event: ModelTransferEvent) { sink.yield(event) }
}

final class FakeStorage: ModelStorage {
    let free: Mutex<Int64?>
    init(_ free: Int64? = 1 << 50) { self.free = Mutex(free) }
    func freeBytes(at url: URL) -> Int64? { free.withLock { $0 } }
}

final class FakeNetwork: ModelNetworkReading {
    private let now: Mutex<ModelNetwork>
    private let stream: AsyncStream<ModelNetwork>
    private let sink: AsyncStream<ModelNetwork>.Continuation

    init(_ network: ModelNetwork = .open) {
        now = Mutex(network)
        (stream, sink) = AsyncStream.makeStream(of: ModelNetwork.self)
    }

    func current() async -> ModelNetwork { now.withLock { $0 } }
    func changes() -> AsyncStream<ModelNetwork> { stream }

    func become(_ network: ModelNetwork) {
        now.withLock { $0 = network }
        sink.yield(network)
    }
}

/// A sleep that ends when the test says so, and remembers what it was asked for.
final class ManualSleep: Sendable {
    private struct State {
        var asked: [Duration] = []
        var waiting: [Int: CheckedContinuation<Void, any Error>] = [:]
        var next = 0
    }

    private let state = Mutex(State())

    var asked: [Duration] { state.withLock { $0.asked } }
    var waiting: Int { state.withLock { $0.waiting.count } }

    func sleep(_ duration: Duration) async throws {
        let id = state.withLock { s -> Int in
            s.asked.append(duration)
            s.next += 1
            return s.next
        }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, any Error>) in
                let cancelled = state.withLock { s -> Bool in
                    if Task.isCancelled { return true }
                    s.waiting[id] = continuation
                    return false
                }
                if cancelled { continuation.resume(throwing: CancellationError()) }
            }
        } onCancel: {
            state.withLock { $0.waiting.removeValue(forKey: id) }?.resume(throwing: CancellationError())
        }
    }

    /// Every sleep ends now.
    func wake() {
        let all = state.withLock { s in
            defer { s.waiting = [:] }
            return Array(s.waiting.values)
        }
        all.forEach { $0.resume() }
    }
}

/// A model library over fakes, in a folder of its own.
@MainActor
final class LibraryHarness {
    let directory: URL
    let files: ModelFiles
    let content: Data
    let entry: LocalModelEntry
    let transfer: FakeTransfer
    let storage: FakeStorage
    let network: FakeNetwork
    let memory: FakeMemory
    let sleep = ManualSleep()
    private(set) var library: ModelLibrary
    private(set) var installedCalls: [String] = []
    /// Pieces of 1,000 bytes: `content` is four of them, the last one shorter.
    static let pieceBytes: Int64 = 1_000

    init(_ name: String, content: Data = modelBytes(3_500), catalog: [LocalModelEntry]? = nil, serving: Bool = false,
         free: Int64? = 1 << 50, network: ModelNetwork = .open, memoryLimit: Int64? = nil, list: any FileLayer = DiskFiles(),
         directory: URL? = nil) {
        self.directory = directory ?? scratchDirectory(name)
        files = ModelFiles(directory: self.directory.appendingPathComponent("Models", isDirectory: true))
        self.content = content
        entry = catalog?.first ?? modelEntry(content: content)
        transfer = FakeTransfer(files: files, serving: serving ? content : nil)
        storage = FakeStorage(free)
        self.network = FakeNetwork(network)
        memory = FakeMemory(limit: memoryLimit)
        library = ModelLibrary(files: files, catalog: catalog ?? [entry], transfer: transfer, storage: storage, network: self.network,
                               memory: memory, pieceBytes: Self.pieceBytes, list: list,
                               sleep: { [sleep] in try await sleep.sleep($0) })
        library.onInstalled = { [weak self] in self?.installedCalls.append($0) }
    }

    func state(_ id: String? = nil) -> ModelState? { library.items.first { $0.id == id ?? entry.id }?.state }
    func item(_ id: String? = nil) -> ModelItem? { library.items.first { $0.id == id ?? entry.id } }

    var finalFile: URL { files.model(entry.id) }
    var hasFinalFile: Bool { FileManager.default.fileExists(atPath: finalFile.path) }
    var incoming: [String] { ((try? FileManager.default.contentsOfDirectory(atPath: files.incoming.path)) ?? []).sorted() }

    /// Starts the library and the download, and waits until its pieces are asked for.
    func begin() async throws {
        await library.start()
        guard await library.download(entry.id) == .started else { throw WaitTimeout() }
        try await eventually("the pieces to be asked for") { !transfer.runningIndexes.isEmpty }
    }

    /// Piece `index` arrives whole, and the library has taken note of it.
    func arrive(_ index: Int) async throws {
        guard let request = transfer.request(index) else { throw WaitTimeout() }
        transfer.arrive(request.id, content)
    }

    /// Every report the transfer has sent so far has reached the library.
    func allReportsRead() async throws {
        let before = library.catchUps
        transfer.report(.caughtUp)
        try await eventually("the reports to be read") { library.catchUps > before }
    }

    /// Every running piece ends early, and the library has read that of each of them. (In the
    /// app two seconds pass before it tries again; here the test ends that pause.)
    func drop(_ why: ModelTransferProblem = .connectionLost) async throws {
        transfer.dropAll(why)
        try await allReportsRead()
    }

    func waitFor(_ what: String, _ condition: @MainActor (ModelState?) -> Bool) async throws {
        try await eventually(what) { condition(state()) }
    }

    /// Jarvis was closed and opened again: another library over the same folder, with a
    /// transfer in which nothing runs.
    func reopened(catalog: [LocalModelEntry]? = nil) -> LibraryHarness {
        LibraryHarness("", content: content, catalog: catalog ?? [entry], directory: directory)
    }

    func cleanUp() { try? FileManager.default.removeItem(at: directory) }
}

extension ModelState {
    var failure: String? {
        if case .failed(let why) = self { return why }
        return nil
    }
}

// MARK: - The engine

/// An engine without a model: it opens anything (or fails as told) and answers with a
/// function of the test's.
final class FakeEngine: LocalModelEngine {
    typealias Answer = @Sendable (LocalRequest) throws -> String

    struct State {
        var opens: [(path: String, options: LocalModelOptions)] = []
        var openError: LocalModelError?
        /// What `memoryNeed` answers, and the files it was asked about.
        var need: Result<Int64, LocalModelError> = .success(1_000_000)
        var asked: [(path: String, options: LocalModelOptions)] = []
        /// What the loaded models were told about Jarvis being in front, in order.
        var inFront: [Bool] = []
        /// What every reply says about the engine's rests.
        var waitedMs: UInt64 = 0
        /// The limits on processor time the loaded models were given, in order.
        var limits: [[LocalCpuLimit]] = []
        /// The running call rests, for this long still.
        var waitingMs: UInt64?
        /// Runs while a file is being opened (on the model's thread).
        var duringOpen: (@Sendable () -> Void)?
        /// Models alive now, and the most there ever were at once.
        var alive = 0
        var mostAlive = 0
        /// The thread of every call that must not run on the main thread or in the pool.
        var threads: Set<String> = []
        var requests: [LocalRequest] = []
        var warmUps: [String] = []
        /// Stops that reached a call that was running.
        var stops = 0
        /// Calls that began and calls that ended.
        var began = 0
        var ended = 0
    }

    let state = Mutex(State())
    let isBuiltIn: Bool
    let suitsProcessor: Bool
    private let answer: Answer
    /// While closed, every reply is held (it ends when opened or stopped).
    let gate = Gate()
    /// Replies that never come: such a call ends only by being stopped.
    fileprivate let isEndless: @Sendable (LocalRequest) -> Bool

    init(isBuiltIn: Bool = true, suitsProcessor: Bool = true, answer: @escaping Answer = { _ in #"{"action":"look"}"# },
         endless: @escaping @Sendable (LocalRequest) -> Bool = { _ in false }) {
        isEndless = endless
        self.isBuiltIn = isBuiltIn
        self.suitsProcessor = suitsProcessor
        self.answer = answer
    }

    var opens: Int { state.withLock { $0.opens.count } }
    var alive: Int { state.withLock { $0.alive } }
    var requests: [LocalRequest] { state.withLock { $0.requests } }
    var threads: Set<String> { state.withLock { $0.threads } }

    fileprivate func noteThread() {
        let name = Thread.isMainThread ? "the main thread" : Thread.current.name ?? "a thread without a name"
        state.withLock { _ = $0.threads.insert(name) }
    }

    func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64 {
        try state.withLock { s in
            s.asked.append((path, options))
            return try s.need.get()
        }
    }

    func open(path: String, options: LocalModelOptions) throws -> any LoadedModel {
        noteThread()
        let (error, during) = state.withLock { s in
            s.opens.append((path, options))
            return (s.openError, s.duringOpen)
        }
        during?()
        if let error { throw error }
        return FakeLoadedModel(self)
    }

    fileprivate func reply(to request: LocalRequest) throws -> String { try answer(request) }

    /// The beat of the model that is open.
    fileprivate let beat = Mutex<(any LocalModelBeat)?>(nil)
    /// The call that runs says that it goes on.
    func sayThatItWorks() { beat.withLock { $0 }?.beat() }

    /// Holds calls like a model that is thinking.
    final class Gate: Sendable {
        private let condition = NSCondition()
        private let closed = Mutex(false)

        func close() { closed.withLock { $0 = true } }
        func open() {
            closed.withLock { $0 = false }
            wake()
        }

        fileprivate func wake() {
            condition.lock()
            condition.broadcast()
            condition.unlock()
        }

        /// Waits while the gate is closed, or for ever; false when `stopped` said to end first.
        fileprivate func pass(never: Bool, unless stopped: () -> Bool) -> Bool {
            condition.lock()
            defer { condition.unlock() }
            while never || closed.withLock({ $0 }) {
                if stopped() { return false }
                _ = condition.wait(until: Date(timeIntervalSinceNow: 0.01))
            }
            return !stopped()
        }
    }
}

/// Behaves like the core's `LocalModel`: one call at a time, and a stop ends the call that is
/// running but is not remembered for a later one.
private final class FakeLoadedModel: LoadedModel {
    private let engine: FakeEngine
    /// nil: no call is running. Otherwise whether it was told to stop.
    private let call = Mutex<Bool?>(nil)

    init(_ engine: FakeEngine) {
        self.engine = engine
        engine.state.withLock { s in
            s.alive += 1
            s.mostAlive = max(s.mostAlive, s.alive)
        }
    }

    deinit {
        engine.noteThread()
        engine.state.withLock { $0.alive -= 1 }
    }

    func setBeat(beat: (any LocalModelBeat)?) { engine.beat.withLock { $0 = beat } }

    private func running<T>(endless: Bool = false, _ body: () throws -> T) throws -> T {
        engine.noteThread()
        engine.state.withLock { $0.began += 1 }
        // The core's model says it at its first look, and then once a second.
        engine.sayThatItWorks()
        call.withLock { $0 = false }
        defer {
            call.withLock { $0 = nil }
            engine.state.withLock { $0.ended += 1 }
        }
        guard engine.gate.pass(never: endless, unless: { call.withLock { $0 == true } }) else { throw LocalModelError.Cancelled }
        return try body()
    }

    func warmUp(system: String) throws -> UInt32 {
        engine.state.withLock { $0.warmUps.append(system) }
        return try running { 600 }
    }

    func generate(request: LocalRequest) throws -> LocalReply {
        engine.state.withLock { $0.requests.append(request) }
        return try running(endless: engine.isEndless(request)) {
            LocalReply(text: try engine.reply(to: request), promptTokens: 700, reusedTokens: 600, replyTokens: 20,
                       promptMs: 1_000, replyMs: 2_000, stop: .endOfReply, waitedMs: engine.state.withLock { $0.waitedMs })
        }
    }

    func setInFront(inFront: Bool) { engine.state.withLock { $0.inFront.append(inFront) } }

    func setCpuLimits(limits: [LocalCpuLimit]) throws { engine.state.withLock { $0.limits.append(limits) } }

    func progress() -> LocalProgress {
        let isRunning = call.withLock { $0 != nil }
        return LocalProgress(phase: isRunning ? .prompt : .idle, promptTokens: 700, promptTokensDone: 100, replyTokens: 0, waitedMs: 0,
                             waitingMs: isRunning ? engine.state.withLock { $0.waitingMs } : nil)
    }

    func cancel() {
        let reached = call.withLock { running -> Bool in
            guard running != nil else { return false }
            running = true
            return true
        }
        if reached { engine.state.withLock { $0.stops += 1 } }
        engine.gate.wake()
    }
}

final class FakeMemory: ModelMemoryReading {
    let available: Mutex<Int64?>
    let limit: Mutex<Int64?>

    init(available: Int64? = nil, limit: Int64? = nil) {
        self.available = Mutex(available)
        self.limit = Mutex(limit)
    }

    func availableBytes() -> Int64? { available.withLock { $0 } }
    func limitBytes() -> Int64? { limit.withLock { $0 } }
}

final class FakeApple: AppleModelSource {
    let now: Mutex<AppleModelAvailability>
    /// One entry for every question: whether it came from the main actor.
    let askedOnMain = Mutex<[Bool]>([])
    /// The requests that reached the model, by their user part.
    let requests = Mutex<[String]>([])
    /// Runs before every reply: throws what the system throws, or takes its time.
    let beforeReply = Mutex<(@Sendable () async throws -> Void)?>(nil)
    init(_ availability: AppleModelAvailability) { now = Mutex(availability) }
    func availability() -> AppleModelAvailability {
        askedOnMain.withLock { $0.append(MainQueue.isCurrent) }
        return now.withLock { $0 }
    }
    func makeProvider() -> any ModelProvider { Answering(apple: self) }

    private struct Answering: ModelProvider {
        let apple: FakeApple
        let capabilities = ModelCapabilities(contextTokens: 4_096, supportsVision: false, constrainedDecoding: .jsonSchema)

        func generate(_ request: ModelRequest) async throws -> String {
            apple.requests.withLock { $0.append(request.user) }
            try await apple.beforeReply.withLock { $0 }?()
            return #"{"action":"look"}"#
        }
    }
}

/// A model for whoever keeps a run going.
final class FakeRunningModel: RunningModel {
    struct State {
        var pause: ModelPause?
        var microphone: [Bool] = []
        var rests = 0
    }

    let state = Mutex(State())
    /// Runs when the model is told to rest.
    let onRest = Mutex<(@Sendable () -> Void)?>(nil)

    var pause: ModelPause? { state.withLock { $0.pause } }
    func setMicrophoneOpen(_ isOpen: Bool) {
        state.withLock { s in if s.microphone.last ?? false != isOpen { s.microphone.append(isOpen) } }
    }
    func rest() {
        state.withLock { $0.rests += 1 }
        onRest.withLock { $0 }?()
    }
}
