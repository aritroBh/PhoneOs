import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

// A whole iPhone for the phone test: its clock goes on only when somebody waits, its owner does
// what the test asks for, and iOS ends Jarvis when it computes too much. What Jarvis knows at one
// time dies with its process (`Life`); what the iPhone knows stays (`TestPhone`).

/// What can be read from any thread.
final class Gauges: Sendable {
    struct State {
        var nowMs: UInt64 = 5_000_000
        var processor = 0.0
        var free: UInt64 = 3_300 * 1_048_576
        var used: UInt64 = 100 * 1_048_576
        var heat = PhoneTestHeat.nominal
        /// Another app is in front of Jarvis.
        var behind = false
    }

    let state = Mutex(State())
    static let start = Date(timeIntervalSince1970: 1_797_000_000)

    var nowMs: UInt64 { state.withLock { $0.nowMs } }
    var date: Date { state.withLock { Self.start.addingTimeInterval(Double($0.nowMs - 5_000_000) / 1_000) } }

    var meters: PhoneTestMeters {
        PhoneTestMeters(
            uptimeMs: { self.nowMs }, date: { self.date }, processorSeconds: { self.state.withLock { $0.processor } },
            processorLimit: { self.state.withLock { $0.behind ? (80, 60) : nil } },
            memory: { self.state.withLock { PhoneTestMemory(free: $0.free, used: $0.used) } },
            heat: { self.state.withLock { $0.heat } }
        )
    }
}

/// How this iPhone behaves. The default is one on which everything works.
struct PhoneTraits: Sendable {
    enum Start: Sendable, Equatable {
        /// The runner has a new key: it starts Jarvis again, this many seconds after the owner was
        /// asked.
        case opensJarvis(after: Double)
        /// It has its key from before and brings Jarvis to the front as it is.
        case bringsJarvis(after: Double)
        /// The owner taps the icon, nothing comes, the owner opens Jarvis again.
        case nothingComes
        /// The owner goes on without it.
        case leftOut
    }

    enum Limit: Sendable { case together, perThread, none }
    enum Model: Sendable { case none, works, doesNotFit }

    var start = Start.opensJarvis(after: 30)
    var limit = Limit.together
    /// There is a runner that answers before the owner starts one.
    var runsBefore = false
    /// Every n-th typed character is lost; 0: none.
    var losesEvery = 0
    /// Points a touch lands beside its target.
    var touchIsOff = 0.0
    var activityArrives = true
    /// The owner has Jarvis's banners stay until they are swiped away.
    var bannersStay = false
    /// The first touch on an app that has just come to the front is lost.
    var losesFirstTouch = false
    /// iOS lets the silent sound start again behind another app.
    var soundComesBack = true
    /// There is less free memory than the model needs.
    var model = Model.none
    /// The engine stays under the limit by itself behind another app.
    var engineRests = true
    /// Calls of Apple's model behind another app before iOS says no.
    var appleCalls = 7
    /// The silent sound keeps Jarvis running.
    var soundHolds = true
    var noticesAllowed = true
    /// The runner is gone after the iPhone was locked.
    var lockEndsRunner = false
    enum Blinding: Sendable, Equatable {
        case byLock
        /// Nobody used it for so long.
        case byRest(hours: Double)
    }

    /// iOS takes the runner's permission to see and tap away; its process lives on.
    var blinds: Blinding?
    /// The owner goes to the Home Screen when asked to.
    var ownerGoesHome = true
    /// The test framework answers an alert that is in the way of a touch.
    var answersAlerts = false
    /// A screen with more levels than this cannot be read; `nil`: every one can.
    var readsLevels: Int?
    /// What the runner says once about ways this version of XCTest does not have.
    var lacks: [PhoneTestRunner.Lack] = []
    /// Megabytes iOS goes on counting for a model that was given back, each time.
    var keepsMegabytes: UInt64 = 0
    /// The runner is ended after this many reads without a pause; `nil`: never.
    var runnerEndsAfterReads: Int?
}

@MainActor
final class TestPhone {
    enum Front: Equatable { case jarvis, settings, page, home, runner }

    let traits: PhoneTraits
    let folder: URL
    nonisolated let gauges = Gauges()
    private(set) var life: Life?
    private(set) var lives = 0
    private(set) var front = Front.jarvis { didSet { tellFront() } }
    private(set) var isLocked = false { didSet { tellFront() } }
    /// Something of iOS's is over Jarvis.
    var isCovered = false { didSet { tellFront() } }
    private var frontSinceMs: UInt64 = 0
    private(set) var runnerRuns = false
    private(set) var ownerActs = 0
    /// Everything the runner was told to do, in order.
    private(set) var commands: [RunnerCommand] = []
    private(set) var expects: [String?] = []
    var brightness = 0.6
    var battery = 0.82
    var charging = false
    var banner = false
    /// How long Safari's first start takes, until when its start page stands there.
    var safariStartsSeconds = 0.0
    private var pageComesMs: UInt64?
    var pageIsLoaded: Bool { pageComesMs.map { gauges.nowMs >= $0 } ?? false }
    var activity: (shows: Int, sent: Int)?
    var counts: PhoneTestExitCounts?
    /// What iOS has not handed over yet.
    var countsLater = PhoneTestExitCounts()
    /// What the settings' search field and Jarvis's field hold.
    var settingsText = ""
    private var settingsFocused = false
    private var events: [(atMs: UInt64, act: @MainActor () -> Void)] = []
    /// When each thread computed: (end of the stretch, seconds). `made`: threads with the same
    /// number are the same threads.
    private var stretches: [(atMs: UInt64, perThread: Double, threads: Double, made: Int)] = []
    private var readsInARow = 0
    private var hasSaidLacks = false
    /// What the runner says about its start.
    private var facts: RunnerFacts?
    private var runnerWorkedMs: UInt64 = 0
    /// iOS no longer lets the runner see and tap, and what the runner knows about that.
    private var isBlind = false
    private var permission = AutomationPermission()
    private var runnerUsedMs: UInt64 = 0
    /// Called at every step's begin, for a test that ends Jarvis there.
    var atStep: (@MainActor (PhoneTestStepID) -> Void)?
    /// The owner opens Jarvis this long after it ended.
    var opensAgainAfter = 20.0
    /// How long the parts of a test take that is not quick.
    var times = PhoneTestTimes.standard
    private var asked: PhoneTestInstruction?
    private var lastStep: PhoneTestStepID?

    init(_ name: String, traits: PhoneTraits = PhoneTraits()) {
        self.traits = traits
        folder = scratchDirectory("phone-test-\(name)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        runnerRuns = traits.runsBefore
    }

    func cleanUp() { try? FileManager.default.removeItem(at: folder) }

    var store: PhoneTestStore { PhoneTestStore(folder: folder, reports: folder) }

    // MARK: - Processes

    /// Starts Jarvis. `files`: what goes wrong with its files.
    @discardableResult
    func open(byRunner: Bool = false) -> Life {
        life?.end()
        lives += 1
        let files = filesOfLife?(lives) ?? FaultyFiles(syncsDisk: false)
        asked = nil
        lastStep = nil
        // A new process: nothing computed, no model open.
        gauges.state.withLock {
            let new = Gauges.State()
            ($0.processor, $0.free, $0.used) = (new.processor, new.free, new.used)
        }
        stretches = []
        let new = Life(self, files: files)
        life = new
        front = .jarvis
        new.test.launched(byRunner: byRunner)
        tellFront()
        return new
    }

    /// Jarvis is gone, for whatever reason.
    func end(_ counted: WritableKeyPath<PhoneTestExitCounts, Int>? = nil) {
        guard let life, !life.isDead else { return }
        life.end()
        if let counted { countsLater[keyPath: counted] += 1 }
        front = .home
        at(opensAgainAfter) { [weak self] in
            guard let self, self.life?.isDead == true else { return }
            self.ownerActs += 1
            self.open()
        }
    }

    private func tellFront() {
        gauges.state.withLock { $0.behind = scene == .background }
        if scene != .front { frontSinceMs = gauges.nowMs }
        if let life, !life.isDead { life.test.moved(to: scene) }
    }

    var scene: AppScene { front != .jarvis || isLocked ? .background : isCovered ? .covered : .front }
    var jarvisIsInFront: Bool { front == .jarvis && !isLocked }

    // MARK: - Time

    func at(_ seconds: Double, _ act: @escaping @MainActor () -> Void) {
        events.append((gauges.nowMs + UInt64(seconds * 1_000), act))
    }

    /// Time goes by, second by second: what is due happens, the pulse beats (every third second:
    /// that is soon enough for everything it is read for, and the tests are done sooner), iOS
    /// looks at the processor time.
    func pass(_ milliseconds: UInt64) {
        var left = max(1, milliseconds)
        while left > 0 {
            let now = gauges.nowMs
            let part = min(left, 1_000 - now % 1_000)
            gauges.state.withLock { $0.nowMs += part }
            left -= part
            let due = events.filter { $0.atMs <= now + part }
            events.removeAll { $0.atMs <= now + part }
            for event in due { event.act() }
            if endsWithFiles, let life, life.files.isDead { end() }
            let awake = jarvisIsInFront || traits.soundHolds
            if (now + part) % 3_000 == 0, awake, let life, !life.isDead { life.test.pulse.beat() }
            judgeProcessorTime()
        }
    }

    /// An iPhone on which the silent sound does not hold: behind another app Jarvis stands still
    /// until the owner, whom the notification called, opens it.
    func sleepsWithoutSound() {
        guard !traits.soundHolds, !jarvisIsInFront, let life, !life.isDead, asked == nil else { return }
        pass(90_000)
        guard !jarvisIsInFront, !isLocked else { return }
        ownerActs += 1
        front = .jarvis
    }

    /// `threads` threads computed for `seconds` each, in the time that has just gone by.
    func computed(threads: Double, seconds: Double, made: Int) {
        gauges.state.withLock { $0.processor += threads * seconds }
        stretches.append((gauges.nowMs, seconds, threads, made))
        judgeProcessorTime()
    }

    /// Processor seconds of all threads in the last 60.
    var used60: Double {
        let from = gauges.nowMs - min(gauges.nowMs, 60_000)
        return stretches.reduce(0) { $1.atMs <= from ? $0 : $0 + $1.perThread * $1.threads }
    }

    private func judgeProcessorTime() {
        guard let life, !life.isDead, !jarvisIsInFront else { return }
        let from = gauges.nowMs - min(gauges.nowMs, 60_000)
        stretches.removeAll { $0.atMs <= from }
        let used = switch traits.limit {
        case .together: stretches.reduce(0) { $0 + $1.perThread * $1.threads }
        case .perThread: Dictionary(grouping: stretches, by: \.made).values.map { $0.reduce(0) { $0 + $1.perThread } }.max() ?? 0
        case .none: 0.0
        }
        if used >= 48 { end(\.processor) }
    }

    // MARK: - The owner

    /// The owner opens Jarvis without being asked.
    func ownerLooks() { front = .jarvis }

    func ownerSees(_ test: PhoneTest) {
        if let step = test.record?.running?.id, step != lastStep {
            lastStep = step
            atStep?(step)
        }
        guard case .waiting(let instruction) = test.phase else {
            asked = nil
            return
        }
        guard instruction != asked else { return }
        asked = instruction
        ownerActs += 1
        switch instruction {
        case .startRunner:
            switch traits.start {
            case .opensJarvis(let after):
                at(3) { self.front = .home; self.runnerRuns = false }
                at(after - 6) { self.front = .runner }
                at(after) {
                    self.runnerStarts(afresh: true)
                    self.open(byRunner: true)
                }
            case .bringsJarvis(let after):
                at(3) { self.front = .home; self.runnerRuns = false }
                at(after - 6) { self.front = .runner }
                at(after) {
                    self.runnerStarts(afresh: false)
                    self.front = .jarvis
                }
            case .nothingComes:
                at(3) { self.front = .home; self.runnerRuns = false }
                at(70) { self.front = .jarvis }
            case .leftOut:
                at(3) { [weak test] in test?.leaveOut() }
            }
        case .lock:
            at(4) { self.isLocked = true }
            at(26) {
                self.isLocked = false
                if self.traits.lockEndsRunner { self.runnerRuns = false }
                if self.traits.blinds == .byLock { self.isBlind = true }
            }
        case .goHome:
            if traits.ownerGoesHome { at(5) { self.front = .home } } else { at(5) { [weak test] in test?.leaveOut() } }
        case .openJarvis:
            at(5) { self.front = .jarvis }
        }
    }

    // MARK: - The runner

    /// Its process began six seconds ago, its test one and a half.
    private func runnerStarts(afresh: Bool) {
        runnerRuns = true
        runnerWorkedMs = 0
        isBlind = false
        permission = AutomationPermission(clock: { [gauges] in gauges.nowMs })
        let now = gauges.nowMs
        facts = RunnerFacts(startedMs: now - 6_000, begunMs: now - 1_500, openedMs: now, openedAfresh: afresh,
                            limit: RunnerFacts.Limit(percent: 80, seconds: 60), freeMB: 3_300)
    }

    private func requireRunner() throws {
        guard runnerRuns else { throw JarvisRunnerError.unreachable("refused") }
        let now = gauges.nowMs
        if case .byRest(let hours)? = traits.blinds, runnerUsedMs > 0, Double(now - runnerUsedMs) / 3_600_000 > hours { isBlind = true }
        runnerUsedMs = now
    }

    /// What XCTest says when iOS refuses.
    private struct NotAuthorized: Error, CustomStringConvertible {
        var description: String { "Not authorized for performing UI testing actions." }
    }

    /// A call to the runner, with the error in the words Jarvis gets it in.
    private func asRunner<T>(_ call: () throws -> T) throws -> T {
        do { return try call() } catch let error as AutomationPermission.Missing { throw JarvisRunnerError.runnerFailed(error.description) }
    }

    private func reachForScreen() throws { if isBlind { throw NotAuthorized() } }

    /// Bundle ids and texts no report may hold.
    static let secrets = ["Mum", "Bank card 1234 5678", "Reply to Alex", "com.example.dating"]

    var frontId: String {
        switch front {
        case .jarvis: Life.bundleId
        case .settings: PhoneTestRunner.settings
        case .page: PhoneTestRunner.safari
        case .home: "com.apple.springboard"
        case .runner: "\(Life.bundleId).runner.xctrunner"
        }
    }

    func snapshot() throws -> RunnerObservation {
        try requireRunner()
        permission.working()
        try asRunner { try permission.checking(reachForScreen) }
        pass(front == .settings ? 420 : 260)
        runnerWorkedMs += 150
        try requireRunner()
        readsInARow += 1
        if let limit = traits.runnerEndsAfterReads, readsInARow > limit {
            runnerRuns = false
            throw JarvisRunnerError.unreachable("gone")
        }
        let size = Size(width: 440, height: 956)
        func node(_ role: Role, _ label: String?, value: String? = nil, _ frame: Rect = Rect(x: 0, y: 0, width: 440, height: 40),
                  _ children: [UiNode] = []) -> UiNode {
            UiNode(role: role, label: label, value: value, identifier: nil, placeholder: role == .searchField ? "Search" : nil,
                   frame: frame, enabled: true, visible: true, hittable: true, focused: false, selected: false, secure: false,
                   children: children)
        }
        let whole = Rect(x: 0, y: 0, width: 440, height: 956)
        var notes = ["lock signals: notify(com.apple.springboard.lockstate)=\(isLocked), lock screen=\(isLocked ? "true" : "not checked"), front=\(Self.secrets[3]) -> \(isLocked ? "locked" : "unlocked")"]
        if var facts {
            facts.processorMs = runnerWorkedMs
            notes.append(facts.note)
        }
        if !hasSaidLacks {
            hasSaidLacks = true
            notes += traits.lacks.map { $0.rawValue + ($0 == .directTree ? " (lacks frame); snapshot() has no time limit" : "") }
        }
        if isLocked {
            return RunnerObservation(root: node(.application, nil, whole), appBundleId: "com.apple.springboard", screenSize: size,
                                     deviceLocked: true, notes: notes)
        }
        var children = Self.secrets.map { node(.staticText, $0) }
        switch front {
        case .jarvis:
            children.append(node(.button, "Start"))
            if life?.test.pad.mode == .deep {
                if let limit = traits.readsLevels, limit < PhoneTestPad.levels { throw JarvisRunnerError.runnerFailed("kAXErrorIllegalArgument") }
                notes.append("the tree came in 3 requests of 56 levels")
                children.append((1...PhoneTestPad.levels).reversed().reduce(node(.other(name: "Other"), nil)) { inner, level in
                    let named = PhoneTestPad.namedLevels.contains(level) ? [node(.staticText, PhoneTestPad.levelText(level))] : []
                    return node(.other(name: "Other"), nil, whole, [inner] + named)
                })
            }
        case .settings:
            children += (1...40).map { node(.cell, "Row \($0)") }
            children.append(node(.searchField, "Search", value: settingsText.isEmpty ? "Search" : settingsText, Rect(x: 33, y: 885, width: 374, height: 38)))
            notes.append("front app: the last launched app (com.apple.Preferences) is in front (its application state)")
        case .page:
            children.append(node(.webView, nil, Rect(x: 0, y: 60, width: 440, height: 800), [node(.staticText, pageIsLoaded ? PhoneTestPage.title : "Start Page")]))
            notes.append("front app: private path (accessibilityInterface): active applications: \(Self.secrets[3]) -> com.apple.mobilesafari")
        case .home:
            children += (1...24).map { node(.button, "App \($0)") }
            if let activity { children.append(node(.staticText, "Jarvis, \(PhoneTestRunner.activityText(activity.shows))", Rect(x: 300, y: 14, width: 40, height: 37))) }
        case .runner: break
        }
        if banner, front != .home { notes.append("a notification banner (SpringBoard's) is up: 1 covering node(s) with no text added at its frame") }
        return RunnerObservation(root: node(.application, "App", whole, children), appBundleId: frontId, screenSize: size,
                                 keyboardVisible: settingsFocused && front == .settings, notes: notes)
    }

    func perform(_ command: RunnerCommand, expect: CommandExpect?) throws -> RunnerResult {
        do { try requireRunner() } catch { throw CommandNotSent(error) }
        permission.working()
        if isBlind {
            permission.heard(NotAuthorized().description)
            return RunnerResult(ok: false, error: AutomationPermission.Missing().description)
        }
        commands.append(command)
        expects.append(expect?.bundleId)
        readsInARow = 0
        pass(180)
        if isLocked { return .deviceLocked() }
        if let expect, expect.bundleId != frontId { return .stale(front: frontId, expected: expect.bundleId) }
        if banner, front != .home, BannerGate.synthesizesEvent(command) {
            if traits.bannersStay {
                pass(10_000)
                return BannerGate.refusal(waited: .seconds(10), bannerLeft: false)
            }
            pass(5_000)
            banner = false
            return BannerGate.refusal(waited: .seconds(5), bannerLeft: true)
        }
        switch command {
        case .launchApp(let id):
            settingsFocused = false
            front = id == Life.bundleId ? .jarvis : id == PhoneTestRunner.settings ? .settings : .home
        case .openUrl:
            front = .page
            pageComesMs = pageComesMs ?? gauges.nowMs + UInt64(safariStartsSeconds * 1_000)
        case .pressKey(.home): front = .home
        case .tap(let x, let y):
            if front == .settings, y > 880 { settingsFocused = true }
            let isFirst = gauges.nowMs - frontSinceMs < 1_000
            if front == .jarvis, life?.test.pad.alert == .up {
                if traits.answersAlerts { life?.test.pad.alertAnswered() }
            } else if front == .jarvis, !(traits.losesFirstTouch && isFirst) {
                life?.touched(x: x + traits.touchIsOff, y: y)
            }
        case .typeText(let text):
            if text.hasPrefix("\u{8}") {
                settingsText = String(settingsText.dropLast(text.count))
            } else {
                let arrived = String(text.enumerated().filter { traits.losesEvery == 0 || ($0.offset + 1) % traits.losesEvery != 0 }.map(\.element))
                if front == .settings { settingsText += arrived } else { life?.typed(arrived) }
            }
        default: return RunnerResult(ok: false, error: "not in the phone test")
        }
        return RunnerResult(ok: true, error: nil)
    }

    func lockState() throws -> DeviceLockState {
        try requireRunner()
        permission.working()
        pass(60)
        return isLocked ? .locked : .unlocked
    }

    func frontBundleId() throws -> String? {
        try requireRunner()
        try asRunner { try permission.prove(by: reachForScreen) }
        pass(40)
        return frontId
    }

    // MARK: - Until the end

    /// The process ends where its files do (`FaultyFiles.Fault.kill`).
    var endsWithFiles = false
    /// Jarvis's files for its next start, by the number of the start.
    var filesOfLife: (@MainActor (Int) -> FaultyFiles)?

    /// Jarvis was started again and knows of no test.
    struct NothingLeft: Error {}

    /// Lets the phone go on until the test is over. A test that hangs fails here.
    func untilDone(minutes: Double = 60) async throws -> PhoneTestRecord {
        let limit = gauges.nowMs + UInt64(minutes * 60_000)
        while gauges.nowMs < limit {
            if endsWithFiles, let life, life.files.isDead { end() }
            if let life, !life.isDead, !life.test.isRunning {
                guard let record = life.test.record else { throw NothingLeft() }
                if record.finishedAt != nil { return record }
            }
            // Nobody waits any more (Jarvis is dead, or stands still): time goes on by itself.
            if life?.isDead != false || life?.test.phase == .cutOff { pass(1_000) }
            await Task.yield()
        }
        throw PhoneTestProblem.tookTooLong
    }
}

/// One process of Jarvis, with the ports of the phone test.
@MainActor
final class Life {
    static let bundleId = "org.example.helper"
    unowned let phone: TestPhone
    let files: FaultyFiles
    private(set) var isDead = false
    private(set) var test: PhoneTest!
    /// The alert on its way is known to the phone.
    private var alertIsDue = false
    /// The test holds the silent sound.
    var holdsSound = false
    var plays = false

    init(_ phone: TestPhone, files: FaultyFiles) {
        self.phone = phone
        self.files = files
        let runner = LifeRunner(self)
        let clock = LifeClock(self, phone.gauges)
        let parts = LifeParts(self)
        let model = phone.traits.model == .none ? nil : LifeLoad(self, kind: "model", fits: phone.traits.model == .works)
        let ports = PhoneTestPorts(
            clock: clock, meters: phone.gauges.meters, facts: parts, screen: parts,
            runner: PhoneTestRunner(runner, own: Self.bundleId, clock: clock, hangUp: {}),
            sound: parts, notices: parts, activity: parts, appleModel: parts, exits: parts, model: { model }, fixedLoad: LifeLoad(self, kind: "fixed_load"),
            waits: LifeWaits(),
            page: { URL(string: "http://127.0.0.1:50123/")! },
            pageAsked: { [unowned phone] in phone.pageIsLoaded }
        )
        test = PhoneTest(ports: ports, store: PhoneTestStore(folder: phone.folder, reports: phone.folder, files: files), ownPulse: false, standard: phone.times)
        test.onChange = { [weak self] in
            guard let self, !self.isDead else { return }
            self.phone.ownerSees(self.test)
            // The field gets its place on the screen when it is drawn.
            if self.test.pad.mode == .field, self.test.pad.fieldMiddle == nil { self.test.pad.fieldMiddle = (220, 300) }
            if case .coming(let after) = self.test.pad.alert, !self.alertIsDue {
                self.alertIsDue = true
                self.phone.at(after.inSeconds) { [weak self] in
                    guard let self, !self.isDead else { return }
                    self.alertIsDue = false
                    self.test.pad.alertComes()
                }
            }
        }
        test.pad.onChange = test.onChange
    }

    /// The process ends: nothing it still does reaches the iPhone or its files.
    func end() {
        isDead = true
        files.kill()
    }

    func touched(x: Double, y: Double) {
        test.pad.touched(x: x, y: y)
        if test.pad.mode == .field { test.pad.isFocused = true }
    }

    func typed(_ text: String) { if test.pad.isFocused { test.pad.typed(test.pad.text + text) } }
}

private struct ProcessIsGone: Error {}

private final class LifeClock: PhoneTestClock, Sendable {
    private let life: @MainActor @Sendable () -> Life?
    private let gauges: Gauges

    @MainActor init(_ life: Life, _ gauges: Gauges) {
        self.life = { [weak life] in life }
        self.gauges = gauges
    }

    func nowMs() -> UInt64 { gauges.nowMs }
    func date() -> Date { gauges.date }

    func sleep(for duration: Duration) async throws {
        try Task.checkCancellation()
        try await MainActor.run {
            guard let life = life(), !life.isDead else { throw CancellationError() }
            life.phone.pass(duration.wholeMilliseconds)
            life.phone.sleepsWithoutSound()
            // Nobody comes back from a sleep in which the process ended.
            if life.isDead { throw CancellationError() }
        }
        await Task.yield()
    }
}

private final class LifeRunner: PhoneRunner, Sendable {
    private let life: @MainActor @Sendable () -> Life?

    @MainActor init(_ life: Life) { self.life = { [weak life] in life } }

    private func on<T: Sendable>(_ call: @MainActor (TestPhone) throws -> T) async throws -> T {
        try await MainActor.run {
            guard let life = life(), !life.isDead else { throw CancellationError() }
            let answer = try call(life.phone)
            if life.isDead { throw CancellationError() }
            return answer
        }
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { try await on { try $0.snapshot() } }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await perform(command, expect: nil) }
    func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        try await on { try $0.perform(command, expect: expect) }
    }
    func lockState() async throws -> DeviceLockState { try await on { try $0.lockState() } }
    func frontBundleId() async throws -> String? { try await on { try $0.frontBundleId() } }
    var verifiesFrontApp: Bool { true }
}

/// Work that takes the phone's time: 100 units per second and thread, less from the third
/// thread on, a tenth less behind another app.
private final class LifeLoad: PhoneTestLoad, Sendable {
    private let life: @MainActor @Sendable () -> Life?
    let kind: PhoneTestWord
    private let fits: Bool
    /// Which threads work now: other ones after every `finish`.
    private let made: Mutex<Int>

    @MainActor init(_ life: Life, kind: PhoneTestWord, fits: Bool = true) {
        self.life = { [weak life] in life }
        self.kind = kind
        self.fits = fits
        made = Mutex(kind == "model" ? 1_000_000 : 0)
    }

    /// The model's engine does, as far as it knows where Jarvis is.
    var restsByItself: Bool { kind == "model" }
    private let inFront = Mutex(false)
    func setInFront(_ new: Bool) { inFront.withLock { $0 = new } }
    func facts() -> [PhoneTestReading] {
        restsByItself ? [PhoneTestReading("engine_dotprod", true), PhoneTestReading("engine_i8mm", true), PhoneTestReading("engine_accelerate", true),
                          PhoneTestReading("engine_gpu", false)] : []
    }

    /// The model takes 900 MB as long as it is open.
    private static let size: UInt64 = 900 * 1_048_576
    private let isOpen = Mutex(false)

    func prepare(threads: Int) async throws {
        if !fits { throw PhoneTestProblem.tooLittleMemory }
        guard kind == "model", isOpen.withLock({ open in defer { open = true }; return !open }) else { return }
        await MainActor.run { life()?.phone.gauges.state.withLock { $0.used += Self.size; $0.free -= Self.size } }
    }

    func finish() async {
        made.withLock { $0 += 1 }
        guard isOpen.withLock({ open in defer { open = false }; return open }) else { return }
        await MainActor.run {
            guard let phone = life()?.phone else { return }
            let back = Self.size - phone.traits.keepsMegabytes * 1_048_576
            phone.gauges.state.withLock { $0.used -= back; $0.free += back }
        }
    }

    func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork {
        try await MainActor.run {
            guard let life = life(), !life.isDead else { throw CancellationError() }
            let phone = life.phone
            let made = made.withLock { $0 }
            var left = duration.wholeMilliseconds, rested: UInt64 = 0
            let rests = restsByItself && phone.traits.engineRests && !inFront.withLock { $0 }
            // In short pieces, so that iOS can end it in the middle.
            while left > 0, !life.isDead {
                let part = min(left, 200)
                while rests, !life.isDead, phone.used60 + Double(threads) * Double(part) / 1_000 > 30 {
                    phone.pass(200)
                    rested += 200
                }
                phone.pass(part)
                if !life.isDead { phone.computed(threads: Double(threads), seconds: Double(part) / 1_000, made: made) }
                left -= part
            }
            if life.isDead { throw CancellationError() }
            let speed = 100 * (Double(min(threads, 2)) + 0.3 * Double(max(0, threads - 2))) * (phone.jarvisIsInFront ? 1 : 0.9)
            return PhoneTestWork(units: speed * duration.inSeconds, seconds: duration.inSeconds, rested: Double(rested) / 1_000,
                                 pageReads: kind == "model" ? 4 : nil)
        }
    }
}

/// Always as late: the phone's clock goes on only when a step waits, not beside it.
private struct LifeWaits: PhoneTestWaits {
    func start() {}
    func latest() -> PhoneTestLateness { PhoneTestLateness(short: 4, long: 21) }
    func stop() {}
}

/// The small ports of one process, over the phone's state.
@MainActor
private final class LifeParts: PhoneTestFacts, PhoneTestScreen, PhoneTestSound, PhoneTestNotices, PhoneTestActivity, PhoneTestAppleModel, PhoneTestExits {
    private weak var life: Life?
    private var phone: TestPhone? { life.flatMap { $0.isDead ? nil : $0.phone } }
    private var appleAnswers = 0

    init(_ life: Life) { self.life = life }

    func installation() async -> [PhoneTestReading] {
        [
            PhoneTestReading("model", version: "iPhone18,2"), PhoneTestReading("ios", version: "27.1"), PhoneTestReading("build", version: "24B83"),
            PhoneTestReading("jarvis", version: "0.1.0"), PhoneTestReading("commit", version: "1a2b3c4"), PhoneTestReading("release", true),
            PhoneTestReading("debugger", false), PhoneTestReading("id_form", "as_built"), PhoneTestReading("keychain", true), PhoneTestReading("extension", false),
            PhoneTestReading("days_left", 6.4), PhoneTestReading("notifications", (phone?.traits.noticesAllowed ?? false) ? "allowed" : "denied"),
        ]
    }

    func chip() -> [PhoneTestReading] {
        [PhoneTestReading("dotprod", true), PhoneTestReading("i8mm", true), PhoneTestReading("sme", true), PhoneTestReading("sme2", true),
         PhoneTestReading("sme_bits", 512), PhoneTestReading("fast_cores", 2), PhoneTestReading("small_cores", 4), PhoneTestReading("engine", true)]
    }

    func memoryLimits() -> [PhoneTestReading] {
        [PhoneTestReading("normal_limit_mb", 3_376), PhoneTestReading("raised_limit_mb", 6_144), PhoneTestReading("entitlement", false)]
    }

    func heldShare(for duration: Duration) async -> Double? { 0.51 }

    var scene: AppScene { phone?.scene ?? .background }
    var isUnlocked: Bool { !(phone?.isLocked ?? true) }
    var isCaptured: Bool { false }
    var brightness: Double {
        get { phone?.brightness ?? 0.5 }
        set { phone?.brightness = newValue }
    }
    func stayAwake(_ on: Bool) {}
    var battery: Double? { phone?.battery }
    var isCharging: Bool { phone?.charging ?? false }

    func hold() { sound(true) }
    func letGo() { sound(false) }
    private func sound(_ on: Bool) {
        life?.holdsSound = on
        life?.plays = on
    }
    func isPlaying() async -> Bool { life?.plays ?? false }
    /// Two seconds later Jarvis has it back, if iOS lets it.
    func interrupt() async {
        life?.plays = false
        guard let phone, let life else { return }
        phone.at(2) { [weak life] in if phone.traits.soundComesBack { life?.plays = life?.holdsSound ?? false } }
    }
    func errorCode() async -> Int { phone?.traits.soundComesBack == true ? 0 : 560_557_684 }

    func ask() async {}
    func showBanner() async throws(PhoneTestProblem) {
        guard let phone else { return }
        if !phone.traits.noticesAllowed { throw .notAllowed }
        phone.at(1) { phone.banner = true }
    }
    func removeBanner() async { phone?.banner = false }
    func call(_ reason: PhoneTestCall) async {}

    func start() async throws(PhoneTestProblem) { phone?.activity = (0, 0) }
    func update(number: Int) async {
        guard let phone else { return }
        phone.activity?.sent = number
        if phone.traits.activityArrives { phone.at(0.8) { if phone.activity != nil { phone.activity?.shows = number } } }
    }
    func end() async { phone?.activity = nil }

    func state() async -> (word: PhoneTestWord, plannedTokens: Int?) { ("available", 5_242) }
    func ask() async -> PhoneTestWord {
        guard let phone else { return "failed" }
        phone.pass(700)
        if phone.jarvisIsInFront { return "answered" }
        appleAnswers += 1
        return appleAnswers > phone.traits.appleCalls ? "rate_limited" : "answered"
    }

    func counts() async -> PhoneTestExitCounts? { phone?.counts }
}
