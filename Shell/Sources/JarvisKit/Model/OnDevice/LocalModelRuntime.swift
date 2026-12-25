import Foundation
import JarvisCore
import Synchronization

/// Keeps at most one model loaded, on a thread of its own, and lends it to tasks.
///
/// - **One thread.** Checking a file, loading it, every reply and giving the memory back all
///   happen on `worker`, one after the other: never on the main actor, never on Swift's
///   shared pool.
/// - **Checked, then opened.** A file is compared with its record right before it is opened,
///   and must still be the same file right after.
/// - **Kept between tasks.** A loaded model stays for `idleRelease` after the last task, so
///   that the next one starts at once. It goes earlier when no run goes on behind another app
///   (`rest`), when the system is short of memory or when another model was chosen, but never
///   while a task uses it.
/// - **At full speed in front only.** The engine is told whether Jarvis is on the screen
///   (`setInFront`); behind another app it rests in between, longer when the phone is hot or the
///   microphone is open (`ModelPace`). When iOS calls the heat critical nothing is computed.
/// - **A stop reaches the model.** Cancelling the Swift task that waits for a reply (the
///   owner's Stop, the driver's deadline, a lock) returns at once and ends the reply that is
///   being written, and only that one.
public final class LocalModelRuntime: RunningModel {
    /// Five minutes. Chosen, not measured: longer than the pause between two requests of
    /// somebody using Jarvis, short enough that a phone put away has its memory back.
    public static let idleRelease: Duration = .seconds(300)
    /// Ten minutes for one reply, as long as a whole task may take unless the owner allows
    /// more. Behind another app the engine works for at most half a minute in each minute, and
    /// a piece of a prompt that does not fit waits for the next one: here, on a computer, a
    /// step of 916 new tokens took 12 s in front and up to 132 s behind. The three minutes the
    /// driver gives other models would end long steps halfway.
    public static let replyLimit: Duration = .seconds(600)
    /// A pause that ends this much later than asked for was slept through: iOS had suspended
    /// Jarvis. (The same ten seconds as `SuspensionWatch`.)
    private static let suspendedMs: UInt64 = 10_000

    private struct Loaded {
        let entry: LocalModelEntry
        let model: any LoadedModel
    }

    private struct State {
        var loaded: Loaded?
        /// The model that is being opened. Nothing can stop that, so it is there in a moment, also
        /// when nobody wants it any more.
        var opening: String?
        /// Who holds a model, and which.
        var leases: [UUID: String] = [:]
        /// The engine call that is running.
        var running: (call: Call, model: any LoadedModel)?
        var idleTimer: Task<Void, Never>?
        /// The chosen model changed while a task ran: the loaded one goes when the task ends.
        var releaseAtOnce = false
        /// Whether Jarvis is on the screen. Until somebody says so it is not: a model that
        /// rests without need is slow, one that never rests can end Jarvis.
        var inFront = false
        var heat = PhoneHeat.nominal
        var microphoneIsOpen = false

        /// The model that is in memory or will be.
        var present: String? { opening ?? loaded?.entry.id }

        /// Tells the loaded model how much it may work. The engine only takes note, and refuses
        /// nothing `ModelPace` asks for.
        func passOnLimits() { try? loaded?.model.setCpuLimits(limits: ModelPace.limits(heat: heat, microphoneIsOpen: microphoneIsOpen)) }
    }

    /// One engine call, and whether it is still wanted.
    private final class Call: Sendable {
        let stop = StopFlag()
    }

    private let state = Mutex(State())
    private let engine: any LocalModelEngine
    private let memory: any ModelMemoryReading
    private let worker = BlockingWorker(name: LocalModelRuntime.threadName)
    private let beat = ModelBeat()
    private let idle: Duration
    private let clock: any MonotonicClock
    /// An injected pause (tests); nil sleeps on the continuous clock.
    private let sleep: (@Sendable (Duration) async throws -> Void)?

    static let threadName = "jarvis.model"

    public convenience init(engine: any LocalModelEngine, memory: any ModelMemoryReading = UnknownMemory()) {
        self.init(engine: engine, memory: memory, idle: Self.idleRelease, clock: SystemMonotonicClock(), sleep: nil)
    }

    /// `idle`, `clock` and `sleep` are seams for tests.
    init(engine: any LocalModelEngine, memory: any ModelMemoryReading, idle: Duration, clock: any MonotonicClock,
         sleep: (@Sendable (Duration) async throws -> Void)?) {
        self.engine = engine
        self.memory = memory
        self.idle = idle
        self.clock = clock
        self.sleep = sleep
    }

    public var isBuiltIn: Bool { engine.isBuiltIn }
    public var suitsProcessor: Bool { engine.suitsProcessor }
    /// What the engine says a file needs of the memory. Blocks its thread for up to a second.
    func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64 { try engine.memoryNeed(path: path, options: options) }

    /// Whether a task holds the model `id`.
    public func isInUse(_ id: String) -> Bool { state.withLock { $0.leases.values.contains(id) } }

    /// The model in memory, if any.
    public var loadedID: String? { state.withLock { $0.loaded?.entry.id } }

    /// How many jobs wait for the model's thread (tests look at it).
    var waitingJobs: Int { worker.waiting }

    /// Jarvis is on the screen now, or no longer. It holds for a call that is running, for the
    /// loaded model and for every model loaded from now on.
    public func setInFront(_ inFront: Bool) {
        // Under the lock, so that a model that is being loaded in this moment hears the last
        // word too. The engine only takes note.
        state.withLock { s in
            s.inFront = inFront
            s.loaded?.model.setInFront(inFront: inFront)
        }
    }

    /// iOS says how hot the phone is. At "critical" the reply that is being written ends, and with
    /// it the task: `TooHot.words`.
    public func setHeat(_ heat: PhoneHeat) {
        let unwanted = state.withLock { s -> Call? in
            s.heat = heat
            s.passOnLimits()
            return heat == .critical ? s.running?.call : nil
        }
        if let unwanted { stop(unwanted) }
    }

    /// Whether nothing is computed because of the heat.
    public var isTooHot: Bool { state.withLock { $0.heat == .critical } }

    public func setMicrophoneOpen(_ isOpen: Bool) {
        state.withLock { s in
            guard s.microphoneIsOpen != isOpen else { return }
            s.microphoneIsOpen = isOpen
            s.passOnLimits()
        }
    }

    public var pause: ModelPause? {
        state.withLock { s in
            guard s.running?.model.progress().waitingMs != nil else { return nil }
            return s.heat >= .serious ? .heat : .processorLimit
        }
    }

    // MARK: - Lending

    /// Loads `model` (or takes the loaded one) for one task. The task holds it until
    /// `LocalModelProvider.finish()`.
    ///
    /// Throws `WrongModelFile` when the file is not the recorded one (nothing was opened),
    /// `ModelUnavailable` with the owner's sentence for everything else, and
    /// `CancellationError`.
    public func lend(_ model: UsableModel) async throws -> LocalModelProvider {
        let lease = UUID()
        let entry = model.entry
        let taken = state.withLock { s -> Bool in
            // Two models do not fit into a phone's memory.
            guard s.leases.values.allSatisfy({ $0 == entry.id }) else { return false }
            s.leases[lease] = entry.id
            s.idleTimer?.cancel()
            s.idleTimer = nil
            return true
        }
        guard taken else { throw ModelUnavailable("Another model is working. Wait until it has finished.") }
        do {
            try await worker.run { [self] in try load(model, stop: $0) }
        } catch {
            giveBack(lease)
            switch error {
            case is CancellationError, is WrongModelFile, is ModelUnavailable: throw error
            case let error as LocalModelError: throw ModelUnavailable(error.words(entry.name))
            default: throw ModelUnavailable("\(entry.name) could not be loaded (\(error)).")
            }
        }
        return LocalModelProvider(runtime: self, lease: lease, entry: entry)
    }

    /// On the model's thread.
    private func load(_ model: UsableModel, stop: StopFlag) throws {
        let entry = model.entry
        if let loaded = state.withLock({ $0.loaded?.entry }), loaded.id == entry.id, loaded.sha256 == entry.sha256 { return }
        unload()
        try stop.check()
        if let available = memory.availableBytes(), available < entry.memoryBytes {
            // Said before: iOS ends an app that takes more than it may, without a word. Other
            // apps do not change this number, Jarvis's own use does.
            throw ModelUnavailable("Jarvis has too little memory left for \(entry.name): it needs \(ModelSize.words(entry.memoryBytes)), and iOS leaves \(ModelSize.words(available)). Close Jarvis in the app switcher and open it again, or choose a smaller model in Control, On-device model.")
        }
        state.withLock { $0.opening = entry.id }
        defer { state.withLock { $0.opening = nil } }
        let stamp = try model.check(stop: stop)
        let opened = try engine.open(path: model.file.path, options: entry.engineOptions)
        guard model.isStill(stamp) else { throw WrongModelFile() }
        state.withLock { s in
            s.loaded = Loaded(entry: entry, model: opened)
            opened.setInFront(inFront: s.inFront)
            s.passOnLimits()
        }
        opened.setBeat(beat: beat)
        // Nobody may be waiting any more (stopped while it loaded): then it is idle already.
        if state.withLock({ $0.leases.isEmpty }) { becameIdle() }
    }

    /// The task that held `lease` has ended (a second call does nothing).
    func giveBack(_ lease: UUID) {
        let (last, unwanted) = state.withLock { s -> (Bool, Call?) in
            guard s.leases.removeValue(forKey: lease) != nil, s.leases.isEmpty else { return (false, nil) }
            return (true, s.running?.call)
        }
        // What still runs (a warm-up) is for nobody now.
        if let unwanted { stop(unwanted) }
        if last { becameIdle() }
    }

    private func becameIdle() {
        if state.withLock({ $0.releaseAtOnce }) {
            releaseIfIdle()
            return
        }
        let (idle, clock, sleep) = (idle, clock, sleep)
        let since = clock.nowMs()
        let timer = Task { [weak self] in
            do {
                if let sleep { try await sleep(idle) } else { try await Task.sleep(for: idle) }
            } catch {
                return // a task took the model again
            }
            if clock.nowMs() - since > idle.wholeMilliseconds + Self.suspendedMs {
                // Jarvis was suspended behind another app and runs again, most likely because
                // the owner is back with the next task: the five minutes begin now.
                self?.becameIdle()
            } else {
                self?.releaseIfIdle()
            }
        }
        let previous = state.withLock { s -> Task<Void, Never>? in
            guard s.leases.isEmpty else { return timer } // a task was quicker
            defer { s.idleTimer = timer }
            return s.idleTimer
        }
        previous?.cancel()
    }

    // MARK: - Giving memory back

    /// The system is short of memory: a model nobody uses goes.
    public func memoryWarning() { releaseIfIdle() }

    /// The run is over behind another app. iOS suspends Jarvis there as soon as the sound stops that
    /// kept it awake, and ends the sooner a suspended app that holds much. The next task loads the
    /// model again.
    public func rest() {
        guard state.withLock({ $0.present }) != nil else { return }
        releaseIfIdle()
    }

    /// The owner chose `id` (or another way to run tasks: nil): any other loaded model goes,
    /// at the latest when the task that uses it has ended.
    public func chosen(_ id: String?) {
        let other = state.withLock { s -> Bool in
            let other = s.present.map { $0 != id } ?? false
            s.releaseAtOnce = other && !s.leases.isEmpty
            return other
        }
        if other { releaseIfIdle() }
    }

    /// Gives the model `id` back if it is loaded, or about to be, and nobody uses it, and waits
    /// until that is done.
    public func letGo(_ id: String) async {
        guard state.withLock({ $0.present }) == id else { return }
        try? await worker.run { [self] _ in if state.withLock({ $0.leases.isEmpty }) { unload() } }
    }

    private func releaseIfIdle() {
        guard state.withLock({ $0.leases.isEmpty }) else { return }
        // On the model's thread, after whatever it still does; a task may have come meanwhile.
        worker.add { [weak self] in
            guard let self, self.state.withLock({ $0.leases.isEmpty }) else { return }
            self.unload()
        }
    }

    /// On the model's thread: the last reference goes here.
    private func unload() {
        let loaded = state.withLock { s -> Loaded? in
            defer { s.loaded = nil }
            s.releaseAtOnce = false
            return s.loaded
        }
        _ = consume loaded
    }

    // MARK: - Calls

    /// Runs one engine call for the holder of `lease` on the model's thread. The caller gets
    /// `CancellationError` at once when its task is cancelled; the call is then skipped or
    /// ended.
    func call<T: Sendable>(_ lease: UUID, _ body: @escaping @Sendable (any LoadedModel) throws -> T) async throws -> T {
        let call = Call()
        let answer = FirstAnswer<T>()
        // From now on, not from when its turn has come: what the model does before is what the
        // caller waits for too (the warm-up).
        let ear = beat.listen(WorkBeat.current)
        defer { beat.stopListening(ear) }
        return try await withTaskCancellationHandler {
            worker.add { [self] in
                if isTooHot, !call.stop.isSet {
                    answer.give(.failure(TooHot()))
                    return
                }
                let model = state.withLock { s -> (any LoadedModel)? in
                    guard !call.stop.isSet, s.leases[lease] != nil, let model = s.loaded?.model else { return nil }
                    s.running = (call, model)
                    return model
                }
                guard let model else {
                    answer.give(.failure(call.stop.isSet ? CancellationError() : LocalModelError.Failed(reason: "it is not loaded")))
                    return
                }
                let result = Result { try body(model) }
                state.withLock { $0.running = nil }
                answer.give(result)
            }
            return try await answer.wait()
        } onCancel: {
            answer.give(.failure(CancellationError()))
            stop(call)
        }
    }

    /// Ends `call`: skipped when it has not begun; when it runs, the model is told, again and
    /// again until it has ended. (The engine does not remember a stop for a call that has not
    /// reached it: one that comes in the moment before would be lost.)
    private func stop(_ call: Call) {
        call.stop.set()
        guard cancelIfRunning(call) else { return }
        Task { [weak self] in
            repeat { try? await Task.sleep(for: .milliseconds(20)) } while self?.cancelIfRunning(call) == true
        }
    }

    /// Under the lock, so that the stop cannot reach the call after this one.
    private func cancelIfRunning(_ call: Call) -> Bool {
        state.withLock { s in
            guard let running = s.running, running.call === call else { return false }
            running.model.cancel()
            return true
        }
    }
}

/// Passes on that the model works to everybody who waits for it. Has a lock of its own, held only
/// for its list: the model calls this in the middle of its work.
private final class ModelBeat: LocalModelBeat {
    private let listeners = Mutex<[UUID: @Sendable () -> Void]>([:])

    func listen(_ listener: (@Sendable () -> Void)?) -> UUID {
        let id = UUID()
        listeners.withLock { $0[id] = listener }
        return id
    }

    func stopListening(_ id: UUID) { listeners.withLock { $0[id] = nil } }

    func beat() {
        for listener in listeners.withLock({ Array($0.values) }) { listener() }
    }
}

/// `ModelProvider` over a model on this phone, for one task. Nothing leaves the phone.
///
/// Capabilities: replies are held to the core's GBNF grammar, there is no vision, and the
/// window is the catalog's.
public final class LocalModelProvider: CountingModel, PromptWarming {
    public let entry: LocalModelEntry
    public let capabilities: ModelCapabilities
    private let runtime: LocalModelRuntime
    private let lease: UUID
    private let warmed = Mutex<Set<String>>([])

    init(runtime: LocalModelRuntime, lease: UUID, entry: LocalModelEntry) {
        self.runtime = runtime
        self.lease = lease
        self.entry = entry
        capabilities = ModelCapabilities(contextTokens: entry.contextTokens, supportsVision: false, constrainedDecoding: .gbnfGrammar)
    }

    deinit { runtime.giveBack(lease) }

    /// The task has ended: the model may be given back.
    public func finish() { runtime.giveBack(lease) }

    public func generate(_ request: ModelRequest) async throws -> String { try await reply(to: request).text }

    public func generateCounted(_ request: ModelRequest) async throws -> (reply: String, cost: ModelCost) {
        let reply = try await reply(to: request)
        return (reply.text, reply.cost)
    }

    /// `generate` with what the engine counted.
    public func reply(to request: ModelRequest) async throws -> LocalReply {
        guard request.image == nil else { throw ModelError.visionUnsupported }
        // Temperature 0, the likeliest token each time: the same screen gives the same action.
        let asked = LocalRequest(system: request.system, user: request.user, grammar: request.grammar,
                                 maxReplyTokens: request.maxTokens, temperature: 0, seed: 0, turns: request.turns)
        do {
            return try await runtime.call(lease) { try $0.generate(request: asked) }
        } catch is TooHot {
            throw ModelError.onDevice(TooHot.words)
        } catch let error as LocalModelError {
            // (A call that the heat ended says "stopped".)
            throw ModelError.onDevice(error == .Cancelled && runtime.isTooHot ? TooHot.words : error.words(entry.name))
        }
    }

    /// Evaluates the fixed prompt ahead of the first step, which then finds it done. The
    /// first request waits behind it: it would have to do the same work itself.
    public func warmUp(system: String, force: Bool) async {
        guard warmed.withLock({ $0.insert(system).inserted }) || force else { return }
        _ = try? await runtime.call(lease) { try $0.warmUp(system: system) }
    }
}

extension LocalReply {
    /// The engine's numbers about this reply.
    public var cost: ModelCost {
        let kept = min(reusedTokens, promptTokens)
        return ModelCost(newTokens: Int(promptTokens - kept), keptTokens: Int(kept), replyTokens: Int(replyTokens),
                         promptMs: Int(clamping: promptMs), replyMs: Int(clamping: replyMs), waitedMs: Int(clamping: waitedMs),
                         pageReads: Int(clamping: pageReads))
    }
}
