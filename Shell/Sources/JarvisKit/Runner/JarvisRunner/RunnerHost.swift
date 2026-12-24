import Foundation

/// Opens the port Jarvis's runner serves on (the runner app: `NWRunnerListener`; tests: a fake).
public protocol RunnerPort: Sendable {
    /// Listens on 127.0.0.1:`port` and hands every connection to `server`. Returns once it
    /// listens, throws when the port cannot be opened. `ended` is called at most once, with the
    /// reason, when a port that was open stops listening by itself (the system closes the
    /// sockets of an app it suspended).
    func open(_ port: UInt16, for server: RunnerServer, ended: @escaping @Sendable (String) -> Void) async throws
    /// Stops listening. Idempotent; `ended` is not called for it.
    func close() async
}

/// Brings the Jarvis app to the front (the runner app: XCUITest; tests: a fake).
public protocol JarvisOpener: Sendable {
    /// Starts the app `bundleId` afresh (ending it first when it runs) with `environment` added
    /// to its launch environment. `false` when it did not reach the front.
    func launch(_ bundleId: String, environment: [String: String]) async -> Bool
    /// Brings the app to the front as it is. `false` when it did not reach the front.
    func activate(_ bundleId: String) async -> Bool
}

/// Jarvis's own runner from the start of its process to the end: takes its key, opens the port,
/// opens Jarvis, and keeps the port open.
///
/// - **The key** is made here and leaves this process one way: in the launch environment of the
///   one app `ids` names. No app named, no key handed out, nothing served. It is kept for the
///   next start in `secrets` (the runner app's own Keychain), because of the third point.
/// - **The port comes before the app**: Jarvis looks for its runner as soon as it is in front.
/// - **Jarvis is started again only when it needs the key.** Handing it over ends a Jarvis that
///   is running, with its model in memory and whatever it was doing. So a runner that has a key
///   from before, and a touch on "Open Jarvis" (the runner's screen), first bring Jarvis to the
///   front as it is; only when it then does not prove the key is it started again with it. Not
///   when other apps crowd the port: Jarvis may have the key and not get through, so that is
///   left to the owner. Bringing the runner app to the front, which another app may be able to
///   do, does nothing to Jarvis.
/// - **It goes on by itself.** A port another app holds, or one the system closed, is tried
///   again for as long as the process lives (`ListenerRestartPolicy`).
public actor RunnerHost {
    public enum State: Sendable, Equatable {
        case starting
        /// This runner app has an id Jarvis cannot explain (`JarvisBundleIds`), so there is no
        /// app to give a key to. It serves nothing.
        case unknownInstallation(runningAs: String)
        /// The port could not be opened, or closed by itself; tried again.
        case noPort(String)
        case openingJarvis
        /// Serving, but the app did not come to the front.
        case jarvisDidNotOpen(id: String)
        /// Serving, and Jarvis is in front, but others called so often that it may not have got
        /// through (`RunnerServer.crowdedOutMs`).
        case jarvisCrowdedOut
        case serving
        /// iOS has taken the permission to see the screen and tap away (`AutomationPermission`).
        /// The port still answers, so that Jarvis can tell the owner.
        case notAllowed
        /// No random key could be made; nothing is served.
        case failed(String)
        case stopped

        public var title: String {
            switch self {
            case .starting: "Starting…"
            case .unknownInstallation: "This runner cannot find its Jarvis"
            case .noPort: "The runner cannot listen"
            case .openingJarvis: "Opening Jarvis…"
            case .jarvisDidNotOpen: "Jarvis did not open"
            case .jarvisCrowdedOut: "The runner is kept busy"
            case .serving: "The runner is running"
            case .notAllowed: "iOS has stopped the runner"
            case .failed: "The runner could not start"
            case .stopped: "The runner has stopped"
            }
        }

        /// What it means and what to do, for the owner.
        public var explanation: String {
            switch self {
            case .starting:
                "This app goes to the background by itself, then Jarvis opens. If your iPhone asks for the passcode, enter it: it allows this app to see the screen and tap for Jarvis."
            case .unknownInstallation(let id):
                "It is installed as \(id.isEmpty ? "an app without an id" : id). Install Jarvis and the runner again with the same tool, and leave both bundle ids as the tool suggests."
            case .noPort(let why):
                "Another app may be using port \(JarvisRunnerDefaults.port) on this iPhone. The runner keeps trying. (\(why))"
            case .openingJarvis:
                "If Jarvis does not have the key for this runner yet, it starts again and gets it."
            case .jarvisDidNotOpen(let id):
                "Is Jarvis installed on this iPhone, as \(id)? Install both apps with the same tool, then tap Open Jarvis."
            case .jarvisCrowdedOut:
                "Another app on this iPhone keeps calling the runner. Close apps you do not know in the app switcher. If Jarvis does not recognise the runner, tap Open Jarvis: Jarvis then starts again with the key, and what runs in it ends."
            case .serving:
                "Tap Open Jarvis to go back to Jarvis. Leave this app open in the background: closing it stops the runner."
            case .notAllowed:
                "It may no longer see the screen or tap. That happens when both volume buttons are held, or when the passcode was not entered in time. Close this app in the app switcher, then open it again."
            case .failed(let why):
                "Close this app and open it again. (\(why))"
            case .stopped:
                "Open this app again to start it."
            }
        }

        /// Whether "Open Jarvis" does something now.
        public var canOpenJarvis: Bool {
            switch self {
            case .serving, .jarvisDidNotOpen, .jarvisCrowdedOut: true
            case .starting, .unknownInstallation, .noPort, .openingJarvis, .notAllowed, .failed, .stopped: false
            }
        }
    }

    /// Waiting between two tries at the port: 1 s, doubled up to 10 s. The upper end is short
    /// because the owner is looking at the screen; after a runner was killed the system keeps
    /// its port for about 30 s, which this reaches in the fifth try.
    static let portRetry = ListenerRestartPolicy(initialDelayMs: 1_000, maxDelayMs: 10_000)

    /// How long Jarvis has, once it is in front, to use the runner before it counts as having
    /// no key: it looks for its runner every `RunnerWatch.whileMissing`, and one try to connect
    /// takes at most the client's connect timeout.
    static var answerWait: Duration { RunnerWatch.whileMissing + JarvisRunnerClient.Configuration().connectTimeout }
    /// How often the runner looks whether Jarvis used it, while it waits for that.
    static let answerPoll: Duration = .milliseconds(250)

    private let ids: JarvisBundleIds?
    private let runningAs: String
    private let runner: any PhoneRunner
    private let port: any RunnerPort
    private let opener: any JarvisOpener
    private let secrets: (any SecretStore)?
    private let permission: AutomationPermission
    private let random: any RandomSource
    private let clock: @Sendable () -> UInt64
    private let startedMs: UInt64?
    private let processorSeconds: @Sendable () -> Double
    private let processorLimit: @Sendable () -> (percent: Int, seconds: Int)?
    private let sleep: @Sendable (Duration) async -> Void
    private let onState: @Sendable (State) -> Void
    private let onEvent: @Sendable (RunnerServer.Event) -> Void

    private var key: Redacted<Data>?
    private var server: RunnerServer?
    private var facts: RunnerFactsBook?
    private var portProblem: String?
    private var opening = false
    private var didNotOpen = false
    private var crowdedOut = false
    /// Between the start and the end of `run`, once there is something to serve.
    private var running = false
    public private(set) var state = State.starting

    /// `ids`: worked out in this process from its own package; `runningAs`: its own id, for the
    /// owner's eyes. `secrets`: where the key is kept between two starts; without one, or when it
    /// does not answer, every start has a new key. `permission`: the one `runner` reports to.
    /// `onState`: every change, in order. `onEvent`: the server's events (kinds only, never a key
    /// or a tree). `startedMs`: when the runner's process was started; with `processorSeconds` and
    /// `processorLimit` it goes into `RunnerFacts`.
    public init(
        ids: JarvisBundleIds?,
        runningAs: String,
        runner: any PhoneRunner,
        port: any RunnerPort,
        opener: any JarvisOpener,
        secrets: (any SecretStore)?,
        permission: AutomationPermission = AutomationPermission(),
        random: any RandomSource,
        onState: @escaping @Sendable (State) -> Void,
        onEvent: @escaping @Sendable (RunnerServer.Event) -> Void = { _ in },
        clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs,
        startedMs: UInt64? = nil,
        processorSeconds: @escaping @Sendable () -> Double = ProcessorTime.used,
        processorLimit: @escaping @Sendable () -> (percent: Int, seconds: Int)? = ProcessorTime.limit,
        sleep: (@Sendable (Duration) async -> Void)? = nil
    ) {
        self.ids = ids
        self.runningAs = runningAs
        self.runner = runner
        self.port = port
        self.opener = opener
        self.secrets = secrets
        self.permission = permission
        self.random = random
        self.onState = onState
        self.onEvent = onEvent
        self.clock = clock
        self.startedMs = startedMs
        self.processorSeconds = processorSeconds
        self.processorLimit = processorLimit
        self.sleep = sleep ?? { try? await Task.sleep(for: $0) }
    }

    /// Serves until the task is cancelled. Without an app to serve, or without a key, it
    /// returns at once and the state says why.
    public func run() async {
        report(.starting)
        guard ids != nil else { return report(.unknownInstallation(runningAs: runningAs)) }
        let key: Redacted<Data>
        // Jarvis can have only a key of an earlier start.
        let jarvisMayHaveIt: Bool
        do {
            if let kept = keptKey() {
                (key, jarvisMayHaveIt) = (kept, true)
            } else {
                (key, jarvisMayHaveIt) = (try newKey(), false)
            }
        } catch {
            return report(.failed(String(describing: error)))
        }
        let facts = RunnerFactsBook(RunnerFacts(startedMs: startedMs, begunMs: clock()), processorSeconds: processorSeconds,
                                     processorLimit: processorLimit)
        let server = RunnerServer(runner: runner, key: key, random: random, onEvent: onEvent, clock: clock, facts: { facts.now })
        self.facts = facts
        self.key = key
        self.server = server
        running = true
        permission.onChange { [weak self] in Task { await self?.refresh() } }

        var retry = Self.portRetry
        var opened = false
        while !Task.isCancelled {
            let (ends, ended) = AsyncStream.makeStream(of: String.self)
            do {
                try await port.open(JarvisRunnerDefaults.port, for: server) { why in
                    ended.yield(why)
                    ended.finish()
                }
            } catch {
                portProblem = String(describing: error)
                refresh()
                await sleep(.milliseconds(Int64(clamping: retry.listenerFailed(nowMs: clock()))))
                continue
            }
            retry.listenerReady(nowMs: clock())
            portProblem = nil
            if opened {
                refresh()
            } else {
                opened = true
                await openJarvis(asItIs: jarvisMayHaveIt)
            }
            // Ends with the reason, or without one when the task is cancelled.
            var reason: String?
            for await why in ends { reason = why }
            guard let reason, !Task.isCancelled else { break }
            await port.close()
            portProblem = reason
            refresh()
            await sleep(.milliseconds(Int64(clamping: retry.listenerFailed(nowMs: clock()))))
        }
        running = false
        await port.close()
        await server.stop()
        report(.stopped)
    }

    /// "Open Jarvis" on the runner's screen. Jarvis comes to the front as it is, so a task or
    /// a workflow in it goes on. When it then does not use this runner (it was installed again
    /// and lost its key, for example), it is started again with the key. So it is when the
    /// screen has said what that costs.
    public func openJarvis() async {
        guard state.canOpenJarvis else { return }
        await openJarvis(asItIs: state != .jarvisCrowdedOut)
    }

    private func keptKey() -> Redacted<Data>? {
        guard let secrets else { return nil }
        return try? ProvisionedRunnerKeySource(store: secrets).runnerKey()
    }

    private func newKey() throws -> Redacted<Data> {
        let key = try RunnerKey.generate(random)
        try? secrets?.write(ProvisionedRunnerKeySource.secretKey, key.reveal().base64EncodedString())
        return key
    }

    /// `asItIs`: first without starting it again; when it then does not use this runner though
    /// it could have, and always when `asItIs` is false, it is started with the key.
    private func openJarvis(asItIs: Bool) async {
        guard !opening, let app = ids?.app, let key else { return }
        opening = true
        refresh()
        let sinceMs = clock()
        var front = false
        crowdedOut = false
        if asItIs, await opener.activate(app) {
            facts?.opened(atMs: clock(), afresh: false)
            front = await jarvisUsesRunner(sinceMs: sinceMs)
            if !front, let crowded = await server?.crowdedOutMs { crowdedOut = crowded >= sinceMs }
        }
        if !front, !crowdedOut {
            front = await opener.launch(app, environment: ProvisionedRunnerKeySource.environment(for: key))
            if front { facts?.opened(atMs: clock(), afresh: true) }
        }
        opening = false
        didNotOpen = !front && !crowdedOut
        refresh()
    }

    /// Whether a client that proved the key used the runner after `sinceMs`; waits for it up to
    /// `answerWait`.
    private func jarvisUsesRunner(sinceMs: UInt64) async -> Bool {
        let limitMs = Self.answerWait.wholeMilliseconds
        while !Task.isCancelled {
            if let used = await server?.lastUsedMs, used >= sinceMs { return true }
            guard clock() &- sinceMs < limitMs else { return false }
            await sleep(Self.answerPoll)
        }
        return false
    }

    private func refresh() {
        guard running else { return }
        if permission.isMissing {
            report(.notAllowed)
        } else if let portProblem {
            report(.noPort(portProblem))
        } else if opening {
            report(.openingJarvis)
        } else if didNotOpen {
            report(.jarvisDidNotOpen(id: ids?.app ?? ""))
        } else if crowdedOut {
            report(.jarvisCrowdedOut)
        } else {
            report(.serving)
        }
    }

    private func report(_ new: State) {
        guard new != state || new == .starting else { return }
        state = new
        onState(new)
    }
}
