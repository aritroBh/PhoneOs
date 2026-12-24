import Foundation
import JarvisCore
import Synchronization

/// The runner's side of Jarvis's own runner protocol, transport-free: serves any
/// `PhoneRunner` (on the phone, `XCUITestPhoneRunner` in the runner's UI-test process) to
/// one authenticated client at a time over any `RunnerByteStream`.
///
/// - One client at a time: the connection that proved the key last. Jarvis has one client, so a
///   second connection with the key is Jarvis started anew, or Jarvis after it gave the first
///   one up. The first one is closed then.
/// - A program without the key keeps nobody out. Connections that have not proved it are open
///   beside the client, each for at most `handshakeDeadline`, `maxUnproven` of them at a time.
///   One more closes the oldest: Jarvis proves the key within milliseconds, a stranger never.
/// - Two keys can open a connection: the lasting one, and the key of Jarvis's latest launch
///   (`expect(launchKey:)`), which the first proof uses up. Out of a proof with a launch key
///   comes the next lasting key.
/// - An authenticated connection that sends no request for `idleTimeout` is closed (the client
///   replaces idle connections itself before that).
/// - A request received after its `not_after_ms` (the client's deadline, in the uptime
///   clock both processes share) is refused by the core channel and closes the connection:
///   nothing held back is carried out late.
/// - Every runner call has a deadline (`JarvisRunnerTiming`, inside the client's); past it
///   the client gets an error reply (the call itself may go on: XCUITest calls cannot be
///   interrupted).
/// - A command's `expect` goes to the runner (`perform(_:expect:)`), which checks it next
///   to the gesture; a runner that cannot (`verifiesFrontApp` false) gets no such command:
///   the reply is `stale`, nothing is done.
/// - A failed or closed connection leaves the server ready for the next one.
/// - The core channel does the cryptography and framing; nothing here parses bytes.
public actor RunnerServer {
    public struct Configuration: Sendable {
        /// Time a connection has to prove the key.
        public var handshakeDeadline: Duration
        /// Longest a snapshot, lock read, screenshot or front-app read may take.
        public var readDeadline: Duration
        /// Longest a command may take, plus its own duration for `wait`.
        public var commandDeadline: Duration
        /// The name sent in the hello.
        public var runnerName: String
        /// An authenticated connection with no request for this long is closed.
        public var idleTimeout: Duration

        public init(
            handshakeDeadline: Duration = .seconds(5),
            readDeadline: Duration = JarvisRunnerTiming.serverRead,
            commandDeadline: Duration = JarvisRunnerTiming.serverCommand,
            runnerName: String = JarvisRunnerDefaults.runnerName,
            idleTimeout: Duration = JarvisRunnerTiming.serverIdle
        ) {
            self.handshakeDeadline = handshakeDeadline
            self.readDeadline = readDeadline
            self.commandDeadline = commandDeadline
            self.runnerName = runnerName
            self.idleTimeout = idleTimeout
        }
    }

    /// What happened, for the runner's log and tests (never the key, never tree content).
    public enum Event: Sendable, Equatable {
        case accepted
        case authenticated
        case request(String)
        case closed(reason: String)
    }

    /// What a client can prove itself with now.
    private struct Keys {
        /// `nil` until a client has proved a launch key.
        var lasting: Redacted<Data>?
        /// `nil` once a client has proved a key.
        var launch: LaunchKey?
    }

    private let runner: any PhoneRunner
    private var keys: Keys
    private let random: any RandomSource
    private let configuration: Configuration
    private let onNewKey: @Sendable (Redacted<Data>) -> Void
    private let onEvent: @Sendable (Event) -> Void
    private let clock: @Sendable () -> UInt64
    /// What this runner says about itself in every snapshot.
    private let facts: (@Sendable () -> RunnerFacts)?
    /// A connection that was accepted and not let go yet. Each gets the next number, so a
    /// serving task that ends late never lets a newer one go.
    private struct Open {
        let number: UInt64
        let stream: any RunnerByteStream
    }

    /// How many connections may wait to prove the key: enough for a few curious programs, few
    /// enough to cost nothing.
    static let maxUnproven = 8

    private var accepted: UInt64 = 0
    /// Connections that have not proved the key yet, the oldest first.
    private var unproven: [Open] = []
    /// The connection that proved the key last.
    private var client: Open?
    private var clientIdle: IdleWatch?
    private var stopped = false
    /// When a connection was last closed to make room before it had proved the key, in the
    /// uptime clock. From then on it is not known whether Jarvis was among them.
    private(set) var crowdedOutMs: UInt64?

    /// `key`: the lasting key, when there is one yet. `onNewKey`: a client proved a launch key,
    /// and this is the lasting key from now on; called before that client gets an answer, so it
    /// must be stored when this returns. `clock`: milliseconds of the uptime clock the app reads
    /// too (`RunnerUptimeClock.nowMs`; tests pass their own). `facts`: added to the notes of every
    /// snapshot.
    public init(
        runner: any PhoneRunner,
        key: Redacted<Data>?,
        random: any RandomSource,
        configuration: Configuration = Configuration(),
        onNewKey: @escaping @Sendable (Redacted<Data>) -> Void = { _ in },
        onEvent: @escaping @Sendable (Event) -> Void = { _ in },
        clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs,
        facts: (@Sendable () -> RunnerFacts)? = nil
    ) {
        self.runner = runner
        self.facts = facts
        keys = Keys(lasting: key)
        self.random = random
        self.configuration = configuration
        self.onNewKey = onNewKey
        self.onEvent = onEvent
        self.clock = clock
    }

    /// Jarvis is about to be started with `key` in its environment. The lasting key goes on
    /// working beside it: that Jarvis may have it after all. An earlier launch key does not.
    public func expect(launchKey key: Redacted<Data>) {
        keys.launch = LaunchKey(key, nowMs: clock())
    }

    /// Whether a connection is open, with or without the key.
    public var isServing: Bool { client != nil || !unproven.isEmpty }

    /// When the connected client last used the runner, in the uptime clock both processes
    /// read: now while a request is carried out, else when the last one ended or the key was
    /// proved. `nil` while no client has proved the key.
    public var lastUsedMs: UInt64? {
        clientIdle?.lastUsedMs(nowMs: clock())
    }

    /// Takes a new connection and returns; it is served in its own task.
    public func accept(_ stream: any RunnerByteStream) async {
        guard !stopped else {
            onEvent(.closed(reason: "the runner has stopped"))
            await stream.close()
            return
        }
        // Some may be over already, and their serving tasks have not come to see it.
        let over = unproven.filter(\.stream.isKnownClosed)
        accepted &+= 1
        let new = Open(number: accepted, stream: stream)
        unproven.append(new)
        onEvent(.accepted)
        Task { await self.serve(new) }
        for connection in over { await finished(connection, reason: "the client closed the connection") }
        while unproven.count > Self.maxUnproven {
            crowdedOutMs = clock()
            await finished(unproven[0], reason: "another connection needed its place")
        }
    }

    /// Closes every connection and refuses all later ones.
    public func stop() async {
        stopped = true
        for connection in unproven + [client].compactMap({ $0 }) { await connection.stream.close() }
    }

    /// Lets a connection go: closes and reports it, once.
    private func finished(_ connection: Open, reason: String) async {
        if client?.number == connection.number {
            client = nil
            clientIdle = nil
        } else if let i = unproven.firstIndex(where: { $0.number == connection.number }) {
            unproven.remove(at: i)
        } else {
            return
        }
        onEvent(.closed(reason: reason))
        await connection.stream.close()
    }

    /// `connection` proved one of `keys`, what the runner had when the connection was set up:
    /// the launch key, out of which came the lasting key `new`, or without `new` the lasting one.
    /// It is the client now, and the one before is closed. `false` when it was let go in the
    /// meantime, or when that key no longer counts.
    private func proved(_ connection: Open, _ idle: IdleWatch, _ keys: Keys, new: Redacted<Data>?) async -> Bool {
        guard let i = unproven.firstIndex(where: { $0.number == connection.number }) else { return false }
        // Another connection may have used the launch key up first, or changed the lasting key.
        guard new == nil ? self.keys.lasting == keys.lasting : self.keys.launch == keys.launch else {
            await finished(connection, reason: "the key it proved no longer counts")
            return false
        }
        if let new {
            self.keys.lasting = new
            onNewKey(new)
        }
        // One that was made since then belongs to a later start of Jarvis.
        if self.keys.launch == keys.launch { self.keys.launch = nil }
        unproven.remove(at: i)
        let before = client
        client = connection
        clientIdle = idle
        onEvent(.authenticated)
        if let before {
            onEvent(.closed(reason: "a newer connection proved the key"))
            await before.stream.close()
        }
        return true
    }

    private func serve(_ connection: Open) async {
        let stream = connection.stream
        let channel: JarvisRunnerServerChannel
        let keys = keys
        var new: Redacted<Data>?
        do {
            // Without a lasting key there is one here that nobody knows. So a client always gets
            // the same kind of answer, and Jarvis learns that this runner does not know it.
            channel = try .withKeys(
                lasting: (keys.lasting ?? RunnerKey.generate(random)).reveal(),
                launch: keys.launch?.value(nowMs: clock())?.reveal(), entropy: random.bytes(count: 32)
            )
        } catch {
            await finished(connection, reason: "could not open a channel: \(CoreErrorMessage(error).message)")
            return
        }
        // The handshake deadline: closing the connection ends the read below.
        let deadline = configuration.handshakeDeadline
        let watchdog = Task {
            try? await Task.sleep(for: deadline)
            guard !Task.isCancelled else { return }
            await stream.close()
        }
        defer { watchdog.cancel() }
        let idle = IdleWatch(nowMs: clock())
        var idleWatchdog: Task<Void, Never>?
        defer { idleWatchdog?.cancel() }
        do {
            // The read that was open while the last request was carried out.
            var ahead: Task<Data?, any Error>?
            serving: while true {
                let next: Data?
                if let reading = ahead {
                    ahead = nil
                    next = try await reading.value
                } else {
                    next = try await stream.read()
                }
                guard let bytes = next else { break }
                for event in try channel.receive(bytes: bytes, nowMs: clock()) {
                    switch event {
                    case .keepKey(let key):
                        new = Redacted(key)
                    case .send(let out):
                        try await stream.write(out)
                    case .authenticated:
                        watchdog.cancel()
                        idle.busy(false, nowMs: clock())
                        guard await proved(connection, idle, keys, new: new) else { return }
                        idleWatchdog = watchIdle(idle)
                    case .request(let id, _, let request): // not_after: checked by the core channel on receipt
                        idle.busy(true, nowMs: clock())
                        onEvent(.request(request.operationName))
                        // One read stays open meanwhile: on the phone a stream learns only from
                        // a read that its peer is gone (the owner pressed Stop, the app was
                        // closed). Then nobody waits for this call, and it is given up.
                        let reading = ahead ?? Task { try await stream.read() }
                        ahead = reading
                        let answering = Task { await self.answer(request) }
                        Task { if (try? await reading.value) == nil { answering.cancel() } }
                        let reply = await answering.value
                        if answering.isCancelled { break serving }
                        try await stream.write(try channel.reply(requestId: id, reply: reply))
                        idle.busy(false, nowMs: clock())
                    }
                }
            }
            let reason = idle.fired ? "no request for \(configuration.idleTimeout)" : "the client closed the connection"
            await finished(connection, reason: reason)
        } catch {
            await finished(connection, reason: CoreErrorMessage(error).message)
        }
    }

    /// Tracks the last request of one authenticated connection, in the server's `clock`.
    final class IdleWatch: Sendable {
        private struct State {
            var busy = false
            var sinceMs: UInt64
            var fired = false
        }

        private let state: Mutex<State>

        init(nowMs: UInt64) {
            state = Mutex(State(sinceMs: nowMs))
        }

        func busy(_ busy: Bool, nowMs: UInt64) {
            state.withLock {
                $0.busy = busy
                $0.sinceMs = nowMs
            }
        }

        /// Milliseconds until the connection counts as idle at `nowMs`; `nil` once it does
        /// (and remembers it). A request being carried out never counts as idle.
        func remainingMs(_ limitMs: UInt64, nowMs: UInt64) -> UInt64? {
            state.withLock { s in
                if s.busy { return limitMs }
                let idleMs = nowMs &- min(nowMs, s.sinceMs)
                if idleMs < limitMs { return limitMs - idleMs }
                s.fired = true
                return nil
            }
        }

        var fired: Bool { state.withLock { $0.fired } }

        /// `nowMs` while a request is carried out, else the time of the last one.
        func lastUsedMs(nowMs: UInt64) -> UInt64 {
            state.withLock { s in s.busy ? nowMs : s.sinceMs }
        }
    }

    /// Closes the client's connection when it has gone `idleTimeout` (by `clock`) without a
    /// request. The watchdog calls it; tests call it after moving their clock.
    func checkIdle() async {
        guard let clientIdle, let client else { return }
        if clientIdle.remainingMs(configuration.idleTimeout.wholeMilliseconds, nowMs: clock()) == nil {
            await client.stream.close()
        }
    }

    /// Sleeps until the connection may have gone idle, then checks (by `clock`).
    private func watchIdle(_ idle: IdleWatch) -> Task<Void, Never> {
        let limitMs = configuration.idleTimeout.wholeMilliseconds
        let clock = clock
        return Task { [weak self] in
            while !Task.isCancelled {
                let waitMs = idle.remainingMs(limitMs, nowMs: clock()) ?? 0
                if waitMs > 0 {
                    try? await Task.sleep(for: .milliseconds(Int64(clamping: waitMs)))
                    continue
                }
                await self?.checkIdle()
                if idle.fired || self == nil { return }
            }
        }
    }

    /// Carries out one request against the runner, within its deadline.
    private func answer(_ request: RunnerWireRequest) async -> RunnerWireReply {
        let (runner, facts) = (runner, facts)
        let name = configuration.runnerName
        switch request {
        case .hello:
            return .hello(protocolVersion: runnerProtocolVersion(), runner: name)
        case .snapshot(let includeScreenshot):
            return await deadlined(.observe, configuration.readDeadline) {
                var observation = try await runner.snapshot(includeScreenshot: includeScreenshot)
                if let facts { observation.notes.append(facts().note) }
                guard let wire = RunnerWireSnapshot(observation) else {
                    return .error(message: "the runner read a text tree; Jarvis's runner serves typed trees only")
                }
                return .snapshot(snapshot: wire)
            }
        case .perform(let command, let expect):
            // A runner that cannot check `expect` next to the gesture never gets a command
            // that carries one.
            if let expect, !runner.verifiesFrontApp {
                return .performed(result: .staleUnreadable(expected: expect.bundleId))
            }
            var limit = configuration.commandDeadline
            if case .wait(let ms) = command { limit += .milliseconds(Int64(clamping: ms)) }
            return await deadlined(.act, limit) {
                .performed(result: try await runner.perform(command, expect: expect))
            }
        case .lockState:
            return await deadlined(.lockState, configuration.readDeadline) {
                .lockState(state: RunnerWireLockState(try await runner.lockState()))
            }
        case .viewerScreenshot:
            return await deadlined(.viewerScreenshot, configuration.readDeadline) {
                .viewerScreenshot(screenshot: try await runner.viewerScreenshot().map(RunnerWireScreenshot.init))
            }
        case .frontBundleId:
            return await deadlined(.observe, configuration.readDeadline) {
                .frontBundleId(bundleId: try await runner.frontBundleId())
            }
        }
    }

    private func deadlined(
        _ kind: IOKind,
        _ limit: Duration,
        _ operation: @escaping @Sendable () async throws -> RunnerWireReply
    ) async -> RunnerWireReply {
        do {
            return try await IORace<RunnerWireReply>().run(kind: kind, timeout: limit, operation)
        } catch {
            return .error(message: String(describing: error))
        }
    }
}
