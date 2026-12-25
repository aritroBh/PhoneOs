import Foundation
import JarvisCore
import Synchronization

/// `PhoneRunner` over Jarvis's own runner protocol: the typed tree the safety gate trusts,
/// from Jarvis's own XCUITest runner process, over an authenticated loopback connection
/// (`docs/JARVIS-RUNNER.md`).
///
/// - **Authentication first.** A connection is used only after the runner proved the
///   shared key (`JarvisRunnerClientChannel`); until then nothing is sent but the hello.
///   A program on the port that cannot prove it (another app holding the port) is treated
///   as no runner at all: `JarvisRunnerError.unauthenticated`, never a screen.
/// - **One request at a time**, in call order; each with a deadline (`JarvisRunnerTiming`:
///   inside the driver's, outside the server's) that covers connecting too and travels
///   with the request as its `not_after_ms`, so the runner never acts on it later. A
///   timeout, a broken connection or a protocol error drops the connection; the next call
///   connects again. A connection idle for `idleRetire` is replaced before use (the server
///   closes idle ones). A call whose connection turns out closed is made once more on a
///   fresh connection when that is safe (`mayRetry`): never a `perform` that may have left.
///   A connection that is closed before the hello was answered is made again every
///   `reconnectPause` for as long as connecting may take: nothing of the call was sent.
/// - **The stale-screen check happens at the runner.** `perform(_:expect:)` sends the
///   command's `expect`; the runner compares it with the app in front next to the gesture
///   (`verifiesFrontApp`).
/// - **Errors keep their meaning.** A command the runner refused (locked, stale, could
///   not) is a `RunnerResult` with its `failure`, as from every runner; a throw is "could
///   not reach or understand the runner". The runner's lock state and front app pass
///   through unchanged.
public final class JarvisRunnerClient: PhoneRunner {
    public struct Configuration: Sendable {
        /// Connect, prove the key both ways and exchange hellos, further tries included (also
        /// bounded by the call's own deadline).
        public var connectTimeout: Duration
        /// A snapshot, lock read, screenshot or front-app read, connecting included: longer
        /// than the server's own deadline (so its error reply arrives first) and shorter
        /// than the driver's (`JarvisRunnerTiming`).
        public var readTimeout: Duration
        /// A command (plus its own duration for `wait`), connecting included; same order.
        public var commandTimeout: Duration
        /// A connection unused this long is replaced before the next call.
        public var idleRetire: Duration

        public init(
            connectTimeout: Duration = .seconds(5),
            readTimeout: Duration = JarvisRunnerTiming.clientRead,
            commandTimeout: Duration = JarvisRunnerTiming.clientCommand,
            idleRetire: Duration = JarvisRunnerTiming.clientIdleRetire
        ) {
            self.connectTimeout = connectTimeout
            self.readTimeout = readTimeout
            self.commandTimeout = commandTimeout
            self.idleRetire = idleRetire
        }
    }

    /// One authenticated connection.
    final class Connection: Sendable {
        let stream: any RunnerByteStream
        let channel: JarvisRunnerClientChannel
        /// When the last exchange ended (the shared uptime clock, ms).
        let lastUsedMs: Mutex<UInt64>
        /// The runner takes Jarvis to be at work (`RunnerServer.silentSinceMs`): `stay_awake` was
        /// the last question about the phone.
        let isAtWork = Mutex(false)

        init(stream: any RunnerByteStream, channel: JarvisRunnerClientChannel, nowMs: UInt64) {
            self.stream = stream
            self.channel = channel
            self.lastUsedMs = Mutex(nowMs)
        }

        /// Sends `request`, which the runner may act on until `notAfterMs`, and reads until
        /// its reply.
        ///
        /// Throws `RequestNotSent` when the connection was already closed before any byte of
        /// the request left this process (the stream says it is closed, or its write refused
        /// with `RunnerStreamClosed`, which promises nothing was sent).
        func exchange(_ request: RunnerWireRequest, notAfterMs: UInt64) async throws -> RunnerWireReply {
            if stream.isKnownClosed { throw RequestNotSent(underlying: RunnerStreamClosed()) }
            // A command decided before iOS suspended Jarvis stays here (`CommandPermit`).
            if case .perform = request { try CommandPermit.check() }
            let out = try channel.request(request: request, notAfterMs: notAfterMs)
            do {
                try await stream.write(out.bytes)
            } catch let error as RunnerStreamClosed {
                throw RequestNotSent(underlying: error)
            }
            switch request {
            case .stayAwake: isAtWork.withLock { $0 = true }
            case .lockState: isAtWork.withLock { $0 = false }
            case .hello, .snapshot, .perform, .viewerScreenshot, .frontBundleId: break
            }
            while let bytes = try await stream.read() {
                for event in try channel.receive(bytes: bytes) {
                    switch event {
                    case .send(let more):
                        try await stream.write(more)
                    case .keepKey, .authenticated:
                        throw JarvisRunnerError.protocolError("a second handshake")
                    case .reply(let id, let reply):
                        guard id == out.requestId else { throw JarvisRunnerError.protocolError("a reply to another request") }
                        return reply
                    }
                }
            }
            throw JarvisRunnerError.unreachable("the runner closed the connection")
        }
    }

    /// Holds a stream being set up, so a timeout can close it, and so a connect that
    /// completes after the caller gave up closes its own stream instead of holding the
    /// runner's only slot.
    final class PendingStream: Sendable {
        private struct State {
            var stream: (any RunnerByteStream)?
            var abandoned = false
        }

        private let state = Mutex(State())

        /// Keeps `stream`; `false` when the caller already gave up (the caller must close
        /// it and stop).
        func keep(_ stream: any RunnerByteStream) -> Bool {
            state.withLock { s in
                if s.abandoned { return false }
                s.stream = stream
                return true
            }
        }

        /// The caller gives up: returns the stream to close, if one was kept; any stream
        /// that arrives later is refused by `keep`.
        func abandon() -> (any RunnerByteStream)? {
            state.withLock { s in
                s.abandoned = true
                defer { s.stream = nil }
                return s.stream
            }
        }

        /// Does `work` unless the caller gave up, which it cannot do meanwhile. `false` when it
        /// had.
        func unlessAbandoned(_ work: () -> Void) -> Bool {
            state.withLock { s in
                if s.abandoned { return false }
                work()
                return true
            }
        }
    }

    /// Between two connections when the first one was closed before it could be used.
    static let reconnectPause: Duration = .milliseconds(200)

    private let connector: any RunnerConnector
    private let keySource: any RunnerKeySource
    private let random: any RandomSource
    private let configuration: Configuration
    private let clock: @Sendable () -> UInt64
    private let sleep: @Sendable (Duration) async -> Void
    private let gate = RunnerAsyncGate()
    private let current = Mutex<Connection?>(nil)

    /// `clock`: milliseconds of the uptime clock the runner process reads too
    /// (`RunnerUptimeClock.nowMs`; tests pass their own).
    public init(
        connector: any RunnerConnector,
        keySource: any RunnerKeySource,
        random: any RandomSource,
        configuration: Configuration = Configuration(),
        clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs,
        sleep: (@Sendable (Duration) async -> Void)? = nil
    ) {
        self.connector = connector
        self.keySource = keySource
        self.random = random
        self.configuration = configuration
        self.clock = clock
        self.sleep = sleep ?? { try? await Task.sleep(for: $0) }
    }

    /// The runner checks `expect` next to the gesture, and a front-app read that throws
    /// means the channel failed (`FrontAppGuard` then refuses the command).
    public var verifiesFrontApp: Bool { true }

    /// Jarvis's runner activates an app that runs, it never starts it anew (`launchApp` in
    /// `XCUITestPhoneRunner`).
    public var opensAppsAsTheyAre: Bool { true }

    // MARK: - PhoneRunner

    public func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        switch try await call(.snapshot(includeScreenshot: includeScreenshot), configuration.readTimeout) {
        case .snapshot(let snapshot): return snapshot.observation
        case let other: throw Self.failure(other, not: "a snapshot")
        }
    }

    public func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        try await perform(command, expect: nil)
    }

    /// Sends `command` with `expect`: the runner refuses it as `stale` (nothing done) when
    /// another app is in front, or none can be read, at the moment of the gesture.
    ///
    /// Throws `CommandNotSent` when no byte of the command left this process (no key, no
    /// connection, a program that could not prove the key), or when the runner says that an
    /// earlier call kept it from the phone. After any other error the runner
    /// may have carried it out: it goes on with what it began when the answer comes too late.
    public func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        var limit = configuration.commandTimeout
        if case .wait(let ms) = command { limit += .milliseconds(Int64(clamping: ms)) }
        switch try await call(.perform(command: command, expect: expect), limit) {
        case .performed(let result): return result
        case .busy(let operation, let app, let ms): throw CommandNotSent(Self.busy(operation, app, ms))
        case let other: throw Self.failure(other, not: "a command result")
        }
    }

    public func lockState() async throws -> DeviceLockState {
        try await lockState(.lockState)
    }

    public func stayAwake() async throws -> DeviceLockState {
        try await lockState(.stayAwake)
    }

    /// The runner takes the plain question about the lock for it (`RunnerServer.silentSinceMs`). A
    /// run whose model always answered at once never said that it is at work: nothing is sent.
    public func jarvisRests() async {
        guard let connection = current.withLock({ $0 }), connection.isAtWork.withLock({ $0 }) else { return }
        _ = try? await lockState()
    }

    private func lockState(_ question: RunnerWireRequest) async throws -> DeviceLockState {
        switch try await call(question, configuration.readTimeout) {
        case .lockState(let state): return state.deviceLockState
        case let other: throw Self.failure(other, not: "a lock state")
        }
    }

    public func viewerScreenshot() async throws -> CapturedScreenshot? {
        switch try await call(.viewerScreenshot, configuration.readTimeout) {
        case .viewerScreenshot(let shot): return shot?.captured
        case let other: throw Self.failure(other, not: "a screenshot")
        }
    }

    public func frontBundleId() async throws -> String? {
        switch try await call(.frontBundleId, configuration.readTimeout) {
        case .frontBundleId(let id): return id
        case let other: throw Self.failure(other, not: "a front app")
        }
    }

    /// What a reply means that is not the `expected` one.
    private static func failure(_ reply: RunnerWireReply, not expected: String) -> JarvisRunnerError {
        switch reply {
        case .error(let message): .runnerFailed(message)
        case .busy(let operation, let app, let ms): busy(operation, app, ms)
        default: .protocolError("not \(expected)")
        }
    }

    private static func busy(_ operation: String, _ app: String?, _ ms: UInt64) -> JarvisRunnerError {
        .busy(operation: operation, app: app, since: .milliseconds(Int64(clamping: ms)))
    }

    /// Whether a connection is up now (for status displays; no I/O).
    public var isConnected: Bool { current.withLock { $0 != nil } }

    /// Drops the connection; the next call connects again.
    public func disconnect() async {
        let old = current.withLock { c -> Connection? in
            defer { c = nil }
            return c
        }
        await old?.stream.close()
    }

    // MARK: - Calls

    private func call(_ request: RunnerWireRequest, _ limit: Duration) async throws -> RunnerWireReply {
        await gate.acquire()
        do {
            let reply = try await callHoldingGate(request, limit)
            await gate.release()
            return reply
        } catch {
            await gate.release()
            throw error
        }
    }

    private func callHoldingGate(_ request: RunnerWireRequest, _ limit: Duration) async throws -> RunnerWireReply {
        // One deadline for the whole call, connecting and one retry included; it is also the
        // request's `not_after_ms`, so the runner never acts on it after this call gave up.
        let startedMs = clock()
        let notAfterMs = startedMs &+ limit.wholeMilliseconds
        var retried = false
        while true {
            let connection: Connection
            do {
                connection = try await self.connection(notAfterMs: notAfterMs)
            } catch {
                throw Self.beforeSending(request, error)
            }
            let remaining = limit - .milliseconds(Int64(clamping: clock() &- startedMs))
            guard remaining > .zero else {
                await drop(connection)
                throw Self.beforeSending(request, JarvisRunnerError.timedOut(operation: request.operationName, after: limit))
            }
            let clock = clock
            do {
                let reply = try await IORace<RunnerWireReply>().run(kind: .act, timeout: remaining) {
                    try await connection.exchange(request, notAfterMs: notAfterMs)
                }
                connection.lastUsedMs.withLock { $0 = clock() }
                return reply
            } catch {
                await drop(connection)
                if error is CancellationError || error is CommandOutdated { throw error }
                if case DriverIOError.timedOut = error {
                    throw JarvisRunnerError.timedOut(operation: request.operationName, after: limit)
                }
                // Once, on a fresh connection (new channel, new entropy).
                if !retried, Self.mayRetry(after: error, request) {
                    retried = true
                    continue
                }
                let mapped = Self.mapped(error, authenticated: true)
                throw error is RequestNotSent ? Self.beforeSending(request, mapped) : mapped
            }
        }
    }

    /// `error`, met before any byte of `request` was sent: for a command that is worth
    /// knowing (`CommandNotSent`: it certainly did not happen).
    private static func beforeSending(_ request: RunnerWireRequest, _ error: any Error) -> any Error {
        guard case .perform = request, !(error is CancellationError), !(error is CommandOutdated) else { return error }
        return CommandNotSent(error)
    }

    /// Whether a call that failed with `error` may be made again on a fresh connection:
    /// - nothing of the request was sent (the peer had closed the connection, e.g. the
    ///   runner's idle cut): any request, `perform` included;
    /// - a read (snapshot, lock state, screenshot, front app) whose connection failed after
    ///   it was written: reads have no effect, so asking again is safe.
    /// A `perform` any byte of which may have left is never sent again (no duplicate
    /// commands); its failure is reported.
    static func mayRetry(after error: any Error, _ request: RunnerWireRequest) -> Bool {
        if error is RequestNotSent { return true }
        switch request {
        case .snapshot, .lockState, .stayAwake, .viewerScreenshot, .frontBundleId:
            if case .unreachable = mapped(error, authenticated: true) { return true }
            return false
        case .hello, .perform:
            return false
        }
    }

    private func drop(_ connection: Connection) async {
        current.withLock { c in
            if c === connection { c = nil }
        }
        await connection.stream.close()
    }

    /// The current connection (unless idle too long), or a new authenticated one whose
    /// hello the runner may act on until `notAfterMs` at the latest.
    private func connection(notAfterMs: UInt64) async throws -> Connection {
        if let existing = current.withLock({ $0 }) {
            let idleMs = clock() &- existing.lastUsedMs.withLock { $0 }
            if Duration.milliseconds(Int64(clamping: idleMs)) < configuration.idleRetire { return existing }
            // The server closes idle connections: start afresh rather than meet a closed one.
            await drop(existing)
        }
        let startedMs = clock()
        let untilMs = min(notAfterMs, startedMs &+ configuration.connectTimeout.wholeMilliseconds)
        let limit = Duration.milliseconds(Int64(clamping: untilMs &- startedMs))
        // Counted as well: a clock can stand still (a test's does).
        var triesLeft = limit / Self.reconnectPause
        while true {
            // Read anew for each try: the one before may have come to another key.
            guard let keys = keySource.runnerKeys() else { throw JarvisRunnerError.notProvisioned }
            do {
                let made = try await connect(keys, untilMs: untilMs, limit: limit)
                keySource.runnerAnswered()
                current.withLock { $0 = made }
                return made
            } catch JarvisRunnerError.turnedAway where triesLeft > 1 && clock() < untilMs {
                triesLeft -= 1
                await sleep(Self.reconnectPause)
                try Task.checkCancellation()
            }
        }
    }

    /// One try at a connection. `limit`: how long all tries together may take, for the error.
    private func connect(_ keys: RunnerKeys, untilMs: UInt64, limit: Duration) async throws -> Connection {
        let pending = PendingStream()
        let connector = connector
        let keySource = keySource
        let random = random
        let clock = clock
        let left = Duration.milliseconds(Int64(clamping: untilMs &- min(untilMs, clock())))
        do {
            return try await IORace<Connection>().run(kind: .observe, timeout: left) {
                try await Self.open(connector: connector, keys: keys, keep: keySource.keep, random: random, pending: pending,
                                    clock: clock, helloNotAfterMs: untilMs)
            }
        } catch {
            // Closes a stream already made; one made later closes itself (`keep` fails).
            await pending.abandon()?.close()
            if error is CancellationError { throw error }
            if case DriverIOError.timedOut = error {
                throw JarvisRunnerError.timedOut(operation: "connect", after: limit)
            }
            throw Self.mapped(error, authenticated: false)
        }
    }

    /// Connects, proves a key both ways and exchanges hellos. `keep`: takes the lasting key when
    /// the two met with a launch key.
    static func open(
        connector: any RunnerConnector,
        keys: RunnerKeys,
        keep: @Sendable (Redacted<Data>) -> Void,
        random: any RandomSource,
        pending: PendingStream,
        clock: @escaping @Sendable () -> UInt64,
        helloNotAfterMs: UInt64
    ) async throws -> Connection {
        // First of all: a key that is none is no connection that broke.
        let channel = try JarvisRunnerClientChannel.withKeys(
            lasting: keys.lasting?.reveal(), launch: keys.launch?.reveal(), entropy: random.bytes(count: 32)
        )
        let stream: any RunnerByteStream
        do {
            stream = try await connector.connect()
        } catch {
            throw JarvisRunnerError.unreachable(String(describing: error))
        }
        // The caller may have given up while the connect was under way: then this stream
        // is nobody's, and it must not keep a place at the runner.
        guard pending.keep(stream) else {
            await stream.close()
            throw CancellationError()
        }
        var authenticated = false
        do {
            try await stream.write(try channel.start())
            while !authenticated {
                guard let bytes = try await stream.read() else { throw RunnerStreamClosed() }
                for event in try channel.receive(bytes: bytes) {
                    switch event {
                    case .keepKey(let key):
                        // An attempt the caller gave up keeps nothing: the next one may already
                        // have kept another key, and the runner knows only that one.
                        guard pending.unlessAbandoned({ keep(Redacted(key)) }) else { throw CancellationError() }
                    case .send(let out): try await stream.write(out)
                    case .authenticated: authenticated = true
                    case .reply: throw JarvisRunnerError.protocolError("a reply before any request")
                    }
                }
            }
            let connection = Connection(stream: stream, channel: channel, nowMs: clock())
            let hello = try await connection.exchange(.hello(protocolVersion: runnerProtocolVersion()), notAfterMs: helloNotAfterMs)
            guard case .hello(let version, _) = hello, version == runnerProtocolVersion() else {
                throw JarvisRunnerError.protocolError("the runner speaks another protocol version")
            }
            return connection
        } catch {
            if error is CancellationError { throw error }
            let meaning = mapped(error, authenticated: authenticated)
            // The connection ended, and nothing that was said on it was wrong.
            if case .unreachable = meaning { throw JarvisRunnerError.turnedAway }
            throw meaning
        }
    }

    /// The client's error for anything thrown while talking to the runner. Before the
    /// runner proved the key, every channel failure means "not our runner".
    static func mapped(_ error: any Error, authenticated: Bool) -> JarvisRunnerError {
        if let error = error as? RequestNotSent { return mapped(error.underlying, authenticated: authenticated) }
        if let error = error as? JarvisRunnerError { return error }
        if case .RunnerChannel(let problem, let message) = error as? JarvisError {
            switch problem {
            case .key: return .notProvisioned
            case .entropy: return .unreachable(message)
            default: break
            }
            if !authenticated { return .unauthenticated }
            switch problem {
            case .authentication: return .unauthenticated
            case .closed: return .unreachable(message)
            default: return .protocolError(message)
            }
        }
        if error is RunnerStreamClosed { return .unreachable(String(describing: error)) }
        return .unreachable(CoreErrorMessage(error).message)
    }
}

/// A request found its connection already closed: no byte of it was sent.
struct RequestNotSent: Error, CustomStringConvertible {
    var underlying: any Error
    var description: String { "not sent: \(underlying)" }
}
