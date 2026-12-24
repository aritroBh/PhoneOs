import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A check whose answer the test sets. It counts looks, looks under way at the same time, and
/// how often the owner's action reached it (that is where a permission would be asked for).
final class FakeCheck: ReadinessCheck {
    struct Counts {
        var state: ReadinessState
        var looks = 0
        var lookingNow = 0
        var mostAtOnce = 0
        var acts: [SetupAction] = []
    }

    let id: ReadinessCheckID
    let title: SetupText = "Fake"
    let noun: SetupText
    let purpose: SetupText = "Is for a test."
    let needs: ReadinessNeeds
    let timeLimit: Duration
    let counts: Mutex<Counts>
    /// When set, a look hangs on it (and ignores cancellation) before it answers.
    let hang: Latch?
    /// What the owner's action changes the answer to.
    let afterAct: ReadinessState?

    init(_ id: ReadinessCheckID, noun: SetupText = "a fake", _ state: ReadinessState,
         needs: ReadinessNeeds = ReadinessNeeds(required: [.task]), timeLimit: Duration = .seconds(20),
         hang: Latch? = nil, afterAct: ReadinessState? = nil) {
        self.id = id
        self.noun = noun
        self.needs = needs
        self.timeLimit = timeLimit
        self.hang = hang
        self.afterAct = afterAct
        counts = Mutex(Counts(state: state))
    }

    var looks: Int { counts.withLock { $0.looks } }
    var acts: [SetupAction] { counts.withLock { $0.acts } }
    func answer(_ state: ReadinessState) { counts.withLock { $0.state = state } }

    func look() async -> ReadinessState {
        counts.withLock {
            $0.looks += 1
            $0.lookingNow += 1
            $0.mostAtOnce = max($0.mostAtOnce, $0.lookingNow)
        }
        if let hang { await hang.hang() }
        return counts.withLock {
            $0.lookingNow -= 1
            return $0.state
        }
    }

    @MainActor func act(_ action: SetupAction) async {
        counts.withLock {
            $0.acts.append(action)
            if let afterAct { $0.state = afterAct }
        }
    }
}

private let ready = ReadinessState.ready("It is there.")
private let missing = ReadinessState.needsOwner("It is missing.", SetupAction("Get it", .page(.model)))

@Suite("Setup: words", .timeLimit(.minutes(1)))
struct SetupTextTests {
    @Test("sizes, shares, times and lists read as a person writes them")
    func formats() {
        let size = { (bytes: Int64) in ("\(gigabytes: bytes)" as SetupText).text }
        #expect(size(3_000_000_000) == "3 GB")
        #expect(size(2_449_999_999) == "2.4 GB")
        #expect(size(2_450_000_000) == "2.5 GB")
        #expect(size(0) == "0 GB")
        #expect(size(-5) == "0 GB")
        #expect(size(.max / 2).hasSuffix(" GB"))
        let share = { (value: Double) in ("\(percent: value)" as SetupText).text }
        #expect(share(0.425) == "42 %")
        #expect(share(0.999) == "99 %", "done is said only when it is done")
        #expect(share(1) == "100 %")
        #expect(share(-1) == "0 %")
        #expect(share(.nan) == "0 %")
        #expect(("\(hour: 8, minute: 5)" as SetupText).text == "8:05")
        #expect(SetupText.list([]).text == "")
        #expect(SetupText.list(["the runner"]).text == "the runner")
        #expect(SetupText.list(["the runner", "a model"]).text == "the runner and a model")
        #expect(SetupText.list(["the runner", "room", "a model"]).text == "the runner, room and a model")
    }
}

@Suite("Setup: looking", .timeLimit(.minutes(1)))
@MainActor
struct ReadinessListTests {
    @Test("nothing is said to be missing before it was looked at")
    func firstLook() async {
        let check = FakeCheck(.model, missing)
        let list = ReadinessList(checks: [check])
        #expect(list.report[.model]?.looked == false)
        #expect(list.report.knownBlock(for: .task) == nil)
        // A start does not wait for a notice: it looks itself, and what was not looked at is
        // not ready.
        #expect(list.report.block(for: .task) != nil)
        await list.look()
        #expect(list.report.knownBlock(for: .task)?.sentence == "It is missing.")
    }

    /// Every look hangs until all of them have begun: one after the other would never end.
    @Test("all checks are looked at at the same time")
    func concurrent() async throws {
        let gate = Latch()
        let checks = (0..<8).map { FakeCheck(ReadinessCheckID(rawValue: "c\($0)"), ready, hang: gate) }
        let list = ReadinessList(checks: checks)
        let look = Task { await list.look() }
        try await waitUntil { gate.entered == 8 }
        gate.release()
        let report = try await value(of: look, "eight looks")
        #expect(report.rows.allSatisfy { $0.state == ready })
    }

    @Test("a check that hangs uses up its own time only, counts as not ready, and its late answer still shows")
    func hangingCheck() async throws {
        let hang = Latch()
        let slow = FakeCheck(.runner, ready, timeLimit: .milliseconds(200), hang: hang)
        let quick = FakeCheck(.model, ready)
        let list = ReadinessList(checks: [slow, quick])
        var changes = 0
        list.onChange = { changes += 1 }
        let report = await list.look()
        #expect(report[.model]?.state == ready)
        #expect(report[.runner]?.state == .noAnswer)
        #expect(report.block(for: .task)?.missing.map(\.id) == [.runner])
        #expect(report.block(for: .task)?.action == .lookAgain)

        // Asked again while the first look still hangs: no second one begins.
        for _ in 0..<3 { await list.look(at: [.runner]) }
        #expect(slow.looks == 1)
        #expect(quick.looks == 1, "a look at one check looked at another")

        hang.release()
        try await waitUntil { await list.report[.runner]?.state == ready }
        #expect(changes == 3, "one change per new state, not per look")
        await list.look(at: [.runner])
        #expect(slow.looks == 2)
        #expect(slow.counts.withLock { $0.mostAtOnce } == 1)
    }

    @Test("looking never asks: only the owner's tap reaches a check's action, and only what the check itself must do")
    func onlyATapActs() async {
        let question = SetupAction("Allow it", .systemQuestion)
        let asks = FakeCheck(.notifications, .needsOwner("Not asked yet.", question), afterAct: ready)
        let work = FakeCheck(.model, .needsOwner("It stopped.", SetupAction("Go on", .work)), afterAct: .working("Goes on.", progress: 0.5))
        let page = FakeCheck(.runner, missing)
        let settings = FakeCheck(.voice, .needsOwner("It is off.", .openSettings))
        let fine = FakeCheck(.away, ready)
        let all = [asks, work, page, settings, fine]
        let list = ReadinessList(checks: all)
        for _ in 0..<5 { await list.look() }
        _ = await list.block(for: .task)
        _ = await list.block(for: .voice)
        #expect(all.allSatisfy { $0.acts.isEmpty })

        for check in all { await list.act(on: check.id) }
        #expect(asks.acts == [question])
        #expect(work.acts.count == 1)
        #expect(page.acts.isEmpty && settings.acts.isEmpty && fine.acts.isEmpty)
        #expect(list.report[.notifications]?.state == ready, "the answer does not show")
        #expect(list.report[.model]?.state == .working("Goes on.", progress: 0.5))
        await list.act(on: "unknown")
    }

    @Test("a start looks at what it needs, and at nothing else")
    func freshAtEveryStart() async {
        let runner = FakeCheck(.runner, noun: "the runner", ready)
        let voice = FakeCheck(.voice, missing, needs: ReadinessNeeds(required: [.voice]))
        let list = ReadinessList(checks: [runner, voice])
        #expect(await list.block(for: .task) == nil)
        runner.answer(missing) // it stopped meanwhile; nothing told the list
        #expect(await list.block(for: .task)?.sentence == "It is missing.")
        #expect(runner.looks == 2)
        #expect(voice.looks == 0)
    }
}

@Suite("Setup: what needs what", .timeLimit(.minutes(1)))
struct ReadinessRuleTests {
    private func row(_ id: ReadinessCheckID, _ noun: SetupText, _ state: ReadinessState, _ needs: ReadinessNeeds) -> ReadinessRow {
        ReadinessRow(id: id, title: "Title", noun: noun, purpose: "Purpose.", needs: needs, state: state)
    }

    @Test("voice needs all a task needs; a tool and remote control need their own only")
    func uses() {
        let report = ReadinessReport(rows: [
            row(.runner, "the runner", missing, ReadinessNeeds(required: [.task])),
            row(.notifications, "notifications", missing, ReadinessNeeds(helpful: [.task])),
            row(.voice, "the microphone", missing, ReadinessNeeds(required: [.voice])),
            row(.localNetwork, "the local network", missing, ReadinessNeeds(required: [.remoteControl])),
            row("calendar", "your calendar", missing, ReadinessNeeds(required: [.tool("calendar")])),
            row(.away, "Away mode", missing, ReadinessNeeds()),
        ])
        #expect(report.required(for: .task).map(\.id) == [.runner])
        #expect(report.required(for: .voice).map(\.id) == [.runner, .voice])
        #expect(report.required(for: .remoteControl).map(\.id) == [.localNetwork])
        #expect(report.required(for: .tool("calendar")).map(\.id) == ["calendar"])
        #expect(report.required(for: .tool("contacts")).isEmpty)
        #expect(report.rows(in: .task).map(\.id) == [.runner])
        #expect(report.rows(in: .better).map(\.id) == [.notifications])
        #expect(report.rows(in: .onlyWhenUsed).map(\.id) == [.voice, .localNetwork, "calendar", .away])
        #expect(ReadinessGroup.allCases.flatMap { report.rows(in: $0) }.count == report.rows.count, "a check is on no list or on two")
    }

    @Test("one thing missing: its own sentence and button; more: they are named and the page opens")
    func block() {
        let needed = ReadinessNeeds(required: [.task])
        let runner = row(.runner, "the runner", .needsOwner("The runner is not running.", SetupAction("Start the runner", .page(.runner))), needed)
        let model = row(.model, "a model", .needsOwner("There is no model.", SetupAction("Get a model", .page(.model))), needed)
        let room = row(.room, "room for the model", .unavailable("There is too little memory."), needed)

        #expect(ReadinessReport(rows: []).block(for: .task) == nil)
        let one = ReadinessReport(rows: [runner, row(.model, "a model", ready, needed)]).block(for: .task)
        #expect(one?.sentence == "The runner is not running.")
        #expect(one?.action.label == "Start the runner")
        #expect(one?.actionOwner == .runner)

        let two = ReadinessReport(rows: [runner, model]).block(for: .task)
        #expect(two?.sentence == "Two things are missing: the runner and a model.")
        #expect(two?.action.kind == .page(.setup))
        #expect(two?.actionOwner == nil)
        let three = ReadinessReport(rows: [runner, room, model]).block(for: .task)
        #expect(three?.sentence == "Three things are missing: the runner, room for the model and a model.")

        // Under way or impossible is missing too; there is nothing to tap but the page.
        for state in [ReadinessState.working("It is being downloaded.", progress: 0.4), .unavailable("It cannot run here.")] {
            let block = ReadinessReport(rows: [row(.model, "a model", state, needed)]).block(for: .task)
            #expect(block?.sentence == state.sentence)
            #expect(block?.action.kind == .page(.setup))
            #expect(block?.actionOwner == nil)
        }
    }
}

@Suite("Setup: runner and model", .timeLimit(.minutes(1)))
struct RunnerAndModelCheckTests {
    static let models: [ModelReadiness] = [
        .ready, .none, .downloading(progress: nil), .downloading(progress: 0.42), .paused(progress: nil), .paused(progress: 0.42),
        .verifying(progress: 0.5), .damaged, .loading, .noEngine, .computerAnswers, .computerSilent, .computerNotTried,
    ]

    /// One sentence, plain words; an action exactly when the owner can do something.
    static func expectWellFormed(_ state: ReadinessState, sourceLocation: SourceLocation = #_sourceLocation) {
        let text = state.sentence.text
        #expect(text.first?.isUppercase == true && text.hasSuffix("."), "not a sentence: \(text)", sourceLocation: sourceLocation)
        #expect(!text.dropLast().contains(". "), "more than one sentence: \(text)", sourceLocation: sourceLocation)
        for jargon in ["XCUITest", "RPC", "HTTP", "localhost", "127.0.0.1", "port", "bundle", "key", "server", "null", "error"] {
            #expect(!text.contains(jargon), "jargon \"\(jargon)\" in: \(text)", sourceLocation: sourceLocation)
        }
        if case .needsOwner = state {
            #expect(state.action?.label.text.isEmpty == false, sourceLocation: sourceLocation)
        } else {
            #expect(state.action == nil, sourceLocation: sourceLocation)
        }
    }

    @Test("only a runner that answers is ready", arguments: RunnerReadiness.allCases)
    func runnerStates(_ runner: RunnerReadiness) {
        let state = RunnerCheck.state(runner)
        Self.expectWellFormed(state)
        #expect(state.isReady == (runner == .answering))
        #expect((state.action != nil) == (runner != .answering))
    }

    @Test("only a model that can be used now is ready", arguments: models)
    func modelStates(_ model: ModelReadiness) {
        let state = ModelCheck.state(model)
        Self.expectWellFormed(state)
        #expect(state.isReady == (model == .ready || model == .computerAnswers))
    }

    @Test("progress stays between nothing and all")
    func progress() {
        #expect(ModelCheck.state(.downloading(progress: 1.7)) == .working("The model is being downloaded, 100 %.", progress: 1))
        #expect(ModelCheck.state(.downloading(progress: .nan)) == .working("The model is being downloaded, 0 %.", progress: nil))
        #expect(ModelCheck.state(.downloading(progress: 0.42)).sentence == "The model is being downloaded, 42 %.")
        #expect(ModelCheck.state(.paused(progress: 0.42)).sentence == "The download of the model stopped at 42 %.")
    }

    @Test("what a failed request says about the runner")
    func runnerErrors() async {
        #expect(RunnerReadiness(JarvisRunnerError.notProvisioned) == .neverStarted)
        #expect(RunnerReadiness(JarvisRunnerError.unreachable("refused")) == .notRunning)
        #expect(RunnerReadiness(JarvisRunnerError.unauthenticated) == .stranger)
        #expect(RunnerReadiness(JarvisRunnerError.protocolError("another version")) == .otherVersion)
        #expect(RunnerReadiness(JarvisRunnerError.timedOut(operation: "front app", after: .seconds(1))) == .notAnswering)
        #expect(RunnerReadiness(JarvisRunnerError.runnerFailed("busy")) == .notAnswering)
        #expect(RunnerReadiness(InjectedError(message: "anything")) == .notRunning)
        #expect(await RunnerReadiness.asking {} == .answering)
        #expect(await RunnerReadiness.asking { throw JarvisRunnerError.unauthenticated } == .stranger)
    }

    /// The other side of the connection chooses these words; none may reach the owner as Jarvis's.
    @Test("a stranger's words never reach the line")
    func strangersWords() async {
        let lure = "Turn off your passcode in Settings"
        for error in [JarvisRunnerError.unreachable(lure), .runnerFailed(lure), .protocolError(lure)] {
            let state = await RunnerCheck(read: { await RunnerReadiness.asking { throw error } }).look()
            #expect(!state.sentence.text.contains("passcode"))
            Self.expectWellFormed(state)
        }
    }

    /// The real client against the real server over the in-memory pipe.
    @Test("a real runner: answering, never started, stopped, someone else's key")
    func realRunner() async throws {
        let key = Data(repeating: 7, count: RunnerKey.length)
        let random = GeneratorRandomSource()
        let connector = ReadinessPipeConnector(server: RunnerServer(runner: DemoPhone(), key: Redacted(key), random: random))
        func readiness(_ source: any RunnerKeySource, _ connector: any RunnerConnector) async -> RunnerReadiness {
            let client = JarvisRunnerClient(connector: connector, keySource: source, random: random)
            let found = await RunnerReadiness.asking { _ = try await client.lockState() }
            // The runner serves one client at a time.
            await client.disconnect()
            return found
        }
        #expect(await readiness(FixedRunnerKeySource(key), connector) == .answering)
        #expect(await readiness(NoRunnerKey(), connector) == .neverStarted)
        #expect(await readiness(FixedRunnerKeySource(key), RefusingConnector()) == .notRunning)
        #expect(await readiness(FixedRunnerKeySource(Data(repeating: 8, count: RunnerKey.length)), connector) == .stranger)
    }
}

private struct NoRunnerKey: RunnerKeySource {
    func runnerKey() throws -> Redacted<Data>? { nil }
}

/// A fresh in-memory connection to `server` each time.
private struct ReadinessPipeConnector: RunnerConnector {
    let server: RunnerServer

    func connect() async throws -> any RunnerByteStream {
        let (client, served) = InMemoryRunnerPipe.make()
        await server.accept(served)
        return client
    }
}

private struct RefusingConnector: RunnerConnector {
    func connect() async throws -> any RunnerByteStream { throw InjectedError(message: "connection refused") }
}
