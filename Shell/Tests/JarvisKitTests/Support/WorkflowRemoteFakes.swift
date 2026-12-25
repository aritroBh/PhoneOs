import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

func scratchDirectory(_ name: String) -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-\(name)-\(UUID().uuidString)")
}

/// The owner, answering prompts by rule (as the sheets' buttons would). Confirmations whose
/// category is in `approve` are approved, those in `decline` declined, others left on
/// screen; yes/no questions get `yes`.
final class ScriptedOwner: Sendable {
    struct Rules {
        var approve: Set<RiskCategory> = [.firstUse]
        var decline: Set<RiskCategory> = []
        /// `nil`: leave yes/no questions unanswered.
        var yes: Bool? = true
    }

    let rules: Mutex<Rules>
    let seen = Mutex<[HumanPrompt]>([])
    private let ref = Mutex<HumanPromptBroker?>(nil)

    init(_ rules: Rules = Rules()) {
        self.rules = Mutex(rules)
    }

    var broker: HumanPromptBroker {
        if let b = ref.withLock({ $0 }) { return b }
        let broker = HumanPromptBroker { [weak self] prompt in
            guard let self, let prompt else { return }
            self.seen.withLock { $0.append(prompt) }
            let rules = self.rules.withLock { $0 }
            Task { [weak self] in
                guard let broker = self?.ref.withLock({ $0 }) else { return }
                switch prompt {
                case .confirm(let id, let request):
                    if rules.approve.contains(request.category) { broker.approve(id) }
                    if rules.decline.contains(request.category) { broker.decline(id) }
                case .yesNo(let id, _):
                    if let yes = rules.yes { broker.answerYesNo(id, yes: yes) }
                case .question:
                    break
                }
            }
        }
        ref.withLock { $0 = broker }
        return broker
    }

    var confirmCategories: [RiskCategory] {
        seen.withLock { $0.compactMap { if case .confirm(_, let r) = $0 { r.category } else { nil } } }
    }
}

/// Records notify steps.
final class RecordingNotifier: WorkflowNotifier {
    let posted = Mutex<[String]>([])
    let notes = Mutex<[WorkflowNote]>([])
    func post(_ note: WorkflowNote, workflow: String) async throws {
        posted.withLock { $0.append(note.text) }
        notes.withLock { $0.append(note) }
    }
}

/// A value that closures share. (A `Mutex` as a local is refused by Xcode 26's compiler.)
final class Shared<Value: Sendable>: Sendable {
    private let value: Mutex<Value>
    init(_ value: Value) { self.value = Mutex(value) }
    func change<Result: Sendable>(_ change: @Sendable (inout Value) -> Result) -> Result { value.withLock { change(&$0) } }
    var now: Value { value.withLock { $0 } }
}

/// Stands in for the look at what a task needs (`TaskCenter`'s `missing`).
@MainActor
final class StartGate {
    /// What the look finds; `nil`: nothing is missing.
    var block: ReadinessBlock?
    /// Who asked, one entry per look.
    private(set) var asked: [TaskOrigin] = []
    /// When set, a look hangs on it.
    var hang: Latch?
    /// A look begins.
    var onLook: (() -> Void)?

    init(_ block: ReadinessBlock? = nil, hang: Latch? = nil) {
        self.block = block
        self.hang = hang
    }

    func look(_ origin: TaskOrigin) async -> ReadinessBlock? {
        asked.append(origin)
        onLook?()
        if let hang { await hang.hang() }
        return block
    }
}

/// Stands in for whoever tells the owner that a run is about to take the phone
/// (`TaskCenter.tellFirst`).
@MainActor
final class ToldFirst {
    /// What comes of it, one answer per time, the last one again for every later time.
    var answers: [Told]
    /// What the owner was told, in order.
    private(set) var asked: [UnaskedRun] = []
    /// When set, telling hangs on it.
    var hang: Latch?
    /// Called at once, before anything hangs.
    var onTell: (UnaskedRun) -> Void = { _ in }

    init(_ answers: [Told] = [.told], hang: Latch? = nil) {
        self.answers = answers
        self.hang = hang
    }

    func tell(_ why: UnaskedRun) async -> Told {
        asked.append(why)
        onTell(why)
        if let hang { await hang.hang() }
        return answers.count > 1 ? answers.removeFirst() : answers[0]
    }
}

/// A test's start is a touch unless it says otherwise. The app has no such default: a start
/// there that does not say what began it does not compile.
extension TaskCenter {
    func start(_ text: String, skill: SkillContext? = nil, origin: TaskOrigin = .owner, voiceRequest: UInt64? = nil)
        -> Result<Task<TaskRunOutcome, Never>, Refusal> {
        start(text, skill: skill, origin: origin, voiceRequest: voiceRequest, unasked: origin.unasked)
    }

    func run(_ text: String, skill: SkillContext?, origin: TaskOrigin) async -> Result<TaskRunOutcome, Refusal> {
        await run(text, skill: skill, origin: origin, unasked: origin.unasked)
    }
}

extension WorkflowRunner {
    func start(id: String, origin: TaskOrigin = .owner) -> Result<Task<WorkflowOutcome, Never>, StartRefusal> {
        start(id: id, origin: origin, unasked: origin.unasked)
    }

    func run(id: String, origin: TaskOrigin = .owner) async -> Result<WorkflowOutcome, StartRefusal> {
        await run(id: id, origin: origin, unasked: origin.unasked)
    }
}

/// Everything a workflow or remote test needs, on the demo backend (DemoPhone + scripted
/// model) and the real core.
@MainActor
final class AppHarness {
    let dir: URL
    let owner: ScriptedOwner
    let coordinator: JarvisCoordinator
    let center: TaskCenter
    let skills: SkillLibrary
    let library: WorkflowLibrary
    let notifier = RecordingNotifier()
    let runner: WorkflowRunner
    /// The file calls of everything here. `kill()` ends them: the disk stays as it is.
    let files: FaultyFiles

    /// The process ends now: nothing this harness still does reaches the disk. What it left
    /// running in memory is stopped, so it does not go on beside the relaunch.
    func kill() {
        files.kill()
        runner.cancel()
        center.cancelSession()
    }

    init(_ name: String, rules: ScriptedOwner.Rules = ScriptedOwner.Rules(), limits: RunLimits? = nil,
         askTimeout: Duration? = nil,
         libraryNow: @escaping @Sendable () -> Date = Date.init,
         clock: any MonotonicClock = SystemMonotonicClock(),
         sleep: (@Sendable (Duration) async throws -> Void)? = nil,
         settings: JarvisSettings = JarvisSettings(),
         settingsProblem: @escaping @MainActor () -> String? = { nil },
         modelProblem: @escaping @MainActor () -> String? = { nil },
         gate: StartGate? = nil, device: (any DevicePort)? = nil, told: ToldFirst? = nil,
         demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)? = nil,
         demoModel: (@Sendable (String) -> any ModelProvider)? = nil,
         configuration: DriverConfiguration = DriverConfiguration(), maxLockedWaitMs: UInt64? = nil,
         maxOwnerWaitMs: UInt64? = nil, attention: any OwnerAttention = NoOwnerAttention(),
         relaunchOf dead: AppHarness? = nil, files: FaultyFiles? = nil) {
        // A relaunch: new objects over what the dead process left on the disk.
        dir = dead?.dir ?? scratchDirectory(name)
        self.files = files ?? FaultyFiles()
        owner = ScriptedOwner(rules)
        let paths = JarvisPaths(directory: dir)
        // As the app does at every launch: the kill may have come in the middle of a save.
        if dead != nil { paths.removeLeftovers() }
        coordinator = JarvisCoordinator(
            paths: paths, selection: .demo, agentBundleIds: JarvisOwnBundles.ids(main: "dev.jarvis.app"), tools: nil, configuration: configuration,
            demoDelay: .zero, demoLockedPolls: 0, maxLockedWaitOverrideMs: maxLockedWaitMs, maxOwnerWaitMs: maxOwnerWaitMs,
            viewerFrames: ViewerFrameStore(),
            approvalFrames: ApprovalFrameStore(), demoRunner: demoRunner, demoModel: demoModel, files: self.files
        )
        var missing: (@MainActor (TaskOrigin, UnaskedRun?) async -> ReadinessBlock?)?
        if let gate { missing = { origin, _ in await gate.look(origin) } }
        if let device {
            // As the app: the battery first, then the rest.
            missing = { [missing] origin, unasked in
                if let block = await BatteryRule.block(origin, unasked, device: device) { return block }
                return await missing?(origin, unasked)
            }
        }
        center = TaskCenter(coordinator: coordinator, broker: owner.broker, attention: attention, settings: { settings },
                            settingsProblem: settingsProblem, modelProblem: modelProblem, missing: missing)
        if let told { center.tellFirst = { await told.tell($0) } }
        skills = SkillLibrary(fileURL: paths.skills, files: self.files)
        library = WorkflowLibrary(fileURL: paths.workflows, skills: skills, files: self.files, now: libraryNow)
        runner = WorkflowRunner(library: library, center: center, notifier: notifier, clock: clock, limits: limits, askTimeout: askTimeout,
                                sleep: sleep)
    }

    /// Stops whatever a test left running (a failed test must not leave a session waiting
    /// in the background for the rest of the run), then removes the files.
    func cleanUp() {
        runner.cancel()
        center.cancelSession()
        try? FileManager.default.removeItem(at: dir)
    }

    var history: [TaskRecord] { TaskHistoryStore(fileURL: coordinator.paths.history).load() }
}

/// Polls on the main actor (yielding it between checks) until `condition` holds. The limit is
/// for a test that hangs: with all suites running, the main actor itself can be out of reach
/// for seconds (10 s were not enough once).
@MainActor
func eventually(_ what: String, seconds: Double = 30, _ condition: @MainActor () -> Bool) async throws {
    let deadline = ContinuousClock.now + .milliseconds(Int(seconds * 1_000))
    while ContinuousClock.now < deadline {
        if condition() { return }
        try await Task.sleep(for: .milliseconds(5))
    }
    if condition() { return }
    Issue.record("timed out waiting for \(what)")
    throw WaitTimeout()
}

// MARK: - Remote fakes

/// One ordered log shared by the fake store and the recording transport.
final class IOLog: Sendable {
    enum Entry: Equatable, Sendable {
        case write
        case send(UInt64, Data)
        case close(UInt64)
    }

    let entries = Mutex<[Entry]>([])
    func add(_ e: Entry) { entries.withLock { $0.append(e) } }
    var all: [Entry] { entries.withLock { $0 } }
}

final class RecordingSecretStore: SecretStore {
    let log: IOLog
    let inner: InMemorySecretStore
    let failReads = Mutex(false)
    let failWrites = Mutex(false)
    let writes = Mutex(0)
    /// The process ends at write number `at` (a deletion counts too), before or after it is made.
    struct End { var at: Int, afterwards: Bool }
    let end = Mutex<End?>(nil)
    private let dead = Mutex(false)

    /// `inner`: what an earlier launch left in the Keychain.
    init(log: IOLog, inner: InMemorySecretStore = InMemorySecretStore()) {
        self.log = log
        self.inner = inner
    }

    /// The process has ended: nothing is read or written any more.
    var isDead: Bool { dead.withLock { $0 } }
    func kill() { dead.withLock { $0 = true } }

    func read(_ key: String) throws -> String? {
        if isDead { throw FaultyFiles.ProcessEnded() }
        if failReads.withLock({ $0 }) { throw InjectedError(message: "the keychain is unavailable") }
        return try inner.read(key)
    }

    func write(_ key: String, _ value: String) throws {
        if failWrites.withLock({ $0 }) { throw InjectedError(message: "the keychain is unavailable") }
        try change { try inner.write(key, value) }
    }

    func delete(_ key: String) throws { try change { try inner.delete(key) } }

    private func change(_ make: () throws -> Void) throws {
        if isDead { throw FaultyFiles.ProcessEnded() }
        let number = writes.withLock { n -> Int in defer { n += 1 }; return n }
        let end = end.withLock { $0 }
        let ends = end?.at == number
        if ends, end?.afterwards == false { kill(); throw FaultyFiles.ProcessEnded() }
        log.add(.write)
        try make()
        if ends { kill(); throw FaultyFiles.ProcessEnded() }
    }
}

final class RecordingTransport: RemoteTransport {
    let inner: InMemoryRemoteTransport
    let log: IOLog

    init(_ inner: InMemoryRemoteTransport, log: IOLog) {
        self.inner = inner
        self.log = log
    }

    func start(port: UInt16?) -> AsyncStream<RemoteTransportEvent> { inner.start(port: port) }

    func send(_ bytes: Data, to connection: UInt64) {
        log.add(.send(connection, bytes))
        inner.send(bytes, to: connection)
    }

    func send(_ bytes: Data, to connection: UInt64, written: @escaping @Sendable (Int) -> Void) {
        log.add(.send(connection, bytes))
        inner.send(bytes, to: connection, written: written)
    }

    func consumed(_ count: Int, on connection: UInt64) { inner.consumed(count, on: connection) }

    func close(_ connection: UInt64) {
        log.add(.close(connection))
        inner.close(connection)
    }

    func stop() { inner.stop() }

    func localAddresses() -> [RemotePhoneAddress] { inner.localAddresses() }
}

/// Bytes that are obviously not random (the hub must refuse them).
struct ZeroRandomSource: RandomSource {
    func bytes(count: Int) throws -> Data { Data(count: count) }
}

/// The real hub with hooks: extra effects on the next `tick`, and a poisoned call.
final class HubProbe: JarvisRemoteHubProtocol, @unchecked Sendable {
    let hub: JarvisRemoteHub
    let injectOnTick = Mutex<[HubEffect]?>(nil)
    let poisonNext = Mutex(false)
    /// Every effect list the hub returned, in order.
    let returned = Mutex<[[HubEffect]]>([])

    /// A confirmation the phone reported to the hub, with the request id the hub gave it.
    struct ConfirmAnnounced: Sendable {
        let category: RiskCategory
        let requestId: UInt64?
    }

    /// Every `confirmRequested` the hub was told about, in order. The hub's
    /// `pendingRequestId()` alone does not say WHICH confirmation is pending: right after the
    /// owner answered one prompt, the phone can already show the next one while the hub
    /// still holds the previous request (the run's events reach remote control through a
    /// stream, a moment later).
    let confirmations = Mutex<[ConfirmAnnounced]>([])

    /// The hub's request id for the latest confirmation of `category` the phone reported.
    func requestId(for category: RiskCategory) -> UInt64? {
        confirmations.withLock { $0.last { $0.category == category }?.requestId }
    }

    private func keep(_ effects: [HubEffect]) -> [HubEffect] {
        returned.withLock { $0.append(effects) }
        return effects
    }

    init(_ hub: JarvisRemoteHub) { self.hub = hub }

    private func check() throws {
        if poisonNext.withLock({ p in defer { p = false }; return p }) {
            throw JarvisError.Poisoned(message: "injected")
        }
    }

    func cancelPairing() throws { try check(); try hub.cancelPairing() }
    func clockMs() throws -> UInt64 { try hub.clockMs() }
    func connectionClosed(connId: UInt64, nowMs: UInt64) throws -> [HubEffect] { try check(); return keep(try hub.connectionClosed(connId: connId, nowMs: nowMs)) }
    func connectedDevice(connId: UInt64) throws -> String? { try hub.connectedDevice(connId: connId) }
    func connectionCount() throws -> UInt32 { try hub.connectionCount() }
    /// While set, the phone closes every new connection before its handshake (as a phone
    /// that does not accept the device does; the hub's own reasons for that, a removed
    /// device or a full table of authenticated connections, are slow to stage).
    let refuseConnections = Mutex(false)
    func connectionOpened(connId: UInt64, nowMs: UInt64, entropy: Data) throws -> [HubEffect] {
        try check()
        if refuseConnections.withLock({ $0 }) { return keep([.close(connId: connId, reason: .tooManyConnections)]) }
        return keep(try hub.connectionOpened(connId: connId, nowMs: nowMs, entropy: entropy))
    }
    func deviceLockedUntilMs(deviceId: String) throws -> UInt64 { try hub.deviceLockedUntilMs(deviceId: deviceId) }
    func devices() throws -> [DeviceInfo] { try hub.devices() }
    func isAuthenticated(connId: UInt64) throws -> Bool { try hub.isAuthenticated(connId: connId) }
    func isBusy() throws -> Bool { try hub.isBusy() }
    func isPairingOpen() throws -> Bool { try hub.isPairingOpen() }
    func localEvent(nowMs: UInt64, event: LocalEvent) throws -> [HubEffect] {
        try check()
        let effects = keep(try hub.localEvent(nowMs: nowMs, event: event))
        if case .confirmRequested(let request) = event {
            let id = try hub.pendingRequestId()
            confirmations.withLock { $0.append(ConfirmAnnounced(category: request.category, requestId: id)) }
        }
        return effects
    }
    func openPairing(nowMs: UInt64, entropy: Data) throws -> PairingOffer { try check(); return try hub.openPairing(nowMs: nowMs, entropy: entropy) }
    func pairingLockedUntilMs() throws -> UInt64 { try hub.pairingLockedUntilMs() }
    func pendingRequestId() throws -> UInt64? { try hub.pendingRequestId() }
    func receive(connId: UInt64, bytes: Data, nowMs: UInt64) throws -> [HubEffect] { try check(); return keep(try hub.receive(connId: connId, bytes: bytes, nowMs: nowMs)) }
    func renameDevice(nowMs: UInt64, deviceId: String, name: String) throws -> [HubEffect] { try check(); return try hub.renameDevice(nowMs: nowMs, deviceId: deviceId, name: name) }
    func revokeDevice(nowMs: UInt64, deviceId: String) throws -> [HubEffect] { try check(); return keep(try hub.revokeDevice(nowMs: nowMs, deviceId: deviceId)) }
    func setPermissions(nowMs: UInt64, deviceId: String, permissions: RemotePermissions) throws -> [HubEffect] {
        try check(); return try hub.setPermissions(nowMs: nowMs, deviceId: deviceId, permissions: permissions)
    }
    func tick(nowMs: UInt64) throws -> [HubEffect] {
        try check()
        let extra = injectOnTick.withLock { e in defer { e = nil }; return e }
        return keep((extra ?? []) + (try hub.tick(nowMs: nowMs)))
    }
    func toJson() throws -> String { try hub.toJson() }
    func written(connId: UInt64, bytes: UInt64, nowMs: UInt64) throws -> [HubEffect] {
        try check(); return keep(try hub.written(connId: connId, bytes: bytes, nowMs: nowMs))
    }
    func setWatchScreen(nowMs: UInt64, deviceId: String, allowed: Bool) throws -> [HubEffect] {
        try check(); return try hub.setWatchScreen(nowMs: nowMs, deviceId: deviceId, allowed: allowed)
    }
    func watchScreen(deviceId: String) throws -> Bool { try hub.watchScreen(deviceId: deviceId) }
    func pendingDevices() throws -> [PendingDevice] { try hub.pendingDevices() }
    func confirmDevice(nowMs: UInt64, deviceId: String) throws -> [HubEffect] {
        try check(); return keep(try hub.confirmDevice(nowMs: nowMs, deviceId: deviceId))
    }
    func pairingFailedAttempts() throws -> UInt32 { try hub.pairingFailedAttempts() }
    /// Times the service reported a failed store write.
    let storeWriteFailures = Mutex(0)
    func storeWriteFailed() throws -> [HubEffect] {
        storeWriteFailures.withLock { $0 += 1 }
        return keep(try hub.storeWriteFailed())
    }
    func isWatching(connId: UInt64) throws -> Bool { try hub.isWatching(connId: connId) }
    func announcement(entropy: Data) throws -> String { try hub.announcement(entropy: entropy) }
}

/// The probe streams the Live view through the real hub it wraps.
extension HubProbe: LiveViewStreamingHub {
    var liveViewHub: JarvisRemoteHub { hub }
}

/// A remote-control setup on the demo backend.
@MainActor
final class RemoteHarness {
    let base: AppHarness
    let log = IOLog()
    let transport = InMemoryRemoteTransport()
    let secrets: RecordingSecretStore
    final class Probes: Sendable { let list = Mutex<[HubProbe]>([]) }
    let probes = Probes()
    /// Without a passcode, until a test gives it one.
    let owner = FakeOwner()
    let notices = SimulatedNotices()
    let service: RemoteControlService
    /// The scripted owner confirms every newly paired device on the phone, as the owner
    /// does after comparing the check strings (the confirm step's own tests turn it off and
    /// confirm or remove by hand).
    var autoConfirm = true
    /// Devices the scripted owner confirmed.
    private(set) var confirmedByOwner: [String] = []
    private var confirming = false

    init(_ name: String, rules: ScriptedOwner.Rules = ScriptedOwner.Rules(), random: any RandomSource = GeneratorRandomSource(),
         settingsProblem: @escaping @MainActor () -> String? = { nil },
         gate: StartGate? = nil,
         demoRunner: (@Sendable (Duration, Int) -> any PhoneRunner)? = nil,
         demoModel: (@Sendable (String) -> any ModelProvider)? = nil,
         configuration: DriverConfiguration = DriverConfiguration(), maxOwnerWaitMs: UInt64? = nil,
         network: (HomeNetwork, host: String)? = nil,
         clock: (@Sendable () -> UInt64)? = nil,
         relaunchOf dead: RemoteHarness? = nil) {
        base = AppHarness(name, rules: rules, settingsProblem: settingsProblem, gate: gate, demoRunner: demoRunner,
                          demoModel: demoModel, configuration: configuration, maxOwnerWaitMs: maxOwnerWaitMs,
                          relaunchOf: dead?.base)
        secrets = RecordingSecretStore(log: log, inner: dead?.secrets.inner ?? InMemorySecretStore())
        let recording = RecordingTransport(self.transport, log: log)
        // Every phone has the name iOS gives it, so two on one network are called the same.
        network?.0.join(self.transport, host: network?.host ?? "", name: "iPhone")
        let transport: any RemoteTransport = network.map { NetworkedTransport(recording, on: $0.0) } ?? recording
        let probes = self.probes
        service = RemoteControlService(
            secrets: secrets, random: random, transport: { transport }, phoneName: "Test phone",
            center: base.center, runner: base.runner, owner: OwnerCheck(port: owner), notices: notices,
            clock: clock ?? { UInt64(max(0, Date().timeIntervalSince1970 * 1_000)) }, tickInterval: .seconds(3_600),
            makeHub: { json, name in
                let probe = HubProbe(try JarvisRemoteHub(storeJson: json, phoneName: name))
                probes.list.withLock { $0.append(probe) }
                return probe
            }
        )
        service.onChange = { [weak self] in self?.confirmPending() }
    }

    /// The scripted owner's Confirm on the phone (only while `autoConfirm`).
    private func confirmPending() {
        guard autoConfirm, !confirming else { return }
        confirming = true
        defer { confirming = false }
        for pending in service.pendingDevices where !confirmedByOwner.contains(pending.device.id) {
            confirmedByOwner.append(pending.device.id)
            try? service.confirm(deviceId: pending.device.id)
        }
    }

    var probe: HubProbe? { probes.list.withLock { $0.last } }
    var hubsMade: Int { probes.list.withLock { $0.count } }

    /// Turns remote control on, pairs a device named `name` and returns it connected.
    func pairDevice(_ name: String = "Test Mac") async throws -> InProcessRemote {
        if !service.isOn { service.setEnabled(true) }
        try await eventually("the listener") { transport.isListening }
        let offer = try service.openPairing()
        let before = service.devices.count
        let remote = try await InProcessRemote.pair(code: offer.code, name: name, over: transport)
        // The hub keeps a device once its first authenticated frame arrives, which can be
        // just after the client says it is connected.
        try await eventually("the device to be kept") { service.devices.count > before }
        return remote
    }

    /// The phone's process ends now: neither files nor the Keychain change any more, and every
    /// connection goes.
    func kill() {
        secrets.kill()
        base.kill()
        service.setEnabled(false)
    }

    func cleanUp() {
        service.setEnabled(false)
        base.cleanUp()
    }
}
