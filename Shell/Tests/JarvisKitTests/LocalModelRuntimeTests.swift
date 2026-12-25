import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A model file on disk and a runtime over a fake engine.
private final class RuntimeHarness: Sendable {
    let directory: URL
    let model: UsableModel
    let engine: FakeEngine
    let clock = ManualClock()
    let sleep = ManualSleep()
    let runtime: LocalModelRuntime

    init(_ name: String, memory: Int64? = nil, isBuiltIn: Bool = true, answer: @escaping FakeEngine.Answer = { _ in "reply" },
         endless: @escaping @Sendable (LocalRequest) -> Bool = { _ in false }) throws {
        directory = scratchDirectory(name)
        model = try Self.file("small", in: directory)
        engine = FakeEngine(isBuiltIn: isBuiltIn, answer: answer, endless: endless)
        runtime = LocalModelRuntime(engine: engine, memory: FakeMemory(available: memory), idle: .seconds(300), clock: clock,
                                    sleep: { [sleep] in try await sleep.sleep($0) })
    }

    static func file(_ id: String, in directory: URL) throws -> UsableModel {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let content = modelBytes(2_000, seed: UInt8(id.utf8.reduce(0, &+)))
        let url = directory.appendingPathComponent("\(id).gguf")
        try content.write(to: url)
        let stamp = try #require(ModelFile.stamp(url))
        return UsableModel(entry: modelEntry(id, content: content), isOwnFile: false, file: url, modifiedNs: stamp.modifiedNs)
    }

    func cleanUp() { try? FileManager.default.removeItem(at: directory) }
}

private func request(_ user: String = "USER") -> ModelRequest {
    ModelRequest(system: "SYSTEM", user: user, image: nil, marks: [], maxTokens: 256, grammar: "root ::= \"x\"", jsonSchema: "{}", kind: .text)
}

@Suite("On-device model: replies", .timeLimit(.minutes(1)))
struct LocalModelProviderTests {
    @Test("a request reaches the engine as the core wrote it; the capabilities are the catalog's")
    func request() async throws {
        let h = try RuntimeHarness("local-request")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        #expect(provider.capabilities == ModelCapabilities(contextTokens: 4_096, supportsVision: false, constrainedDecoding: .gbnfGrammar))
        #expect(try await provider.generate(JarvisKitTests.request()) == "reply")
        #expect(h.engine.requests == [LocalRequest(system: "SYSTEM", user: "USER", grammar: "root ::= \"x\"", maxReplyTokens: 256,
                                                   temperature: 0, seed: 0)])
        let open = try #require(h.engine.state.withLock { $0.opens.first })
        #expect(open.path == h.model.file.path)
        #expect(open.options == LocalModelOptions(contextTokens: 4_608, threads: 0, template: .chatMl))

        // What was said before reaches it too: it goes on from there.
        var next = JarvisKitTests.request("MORE")
        next.turns = [ChatTurn(user: "USER", reply: "reply")]
        _ = try await provider.generate(next)
        #expect(h.engine.requests.last?.turns == next.turns)
        #expect(h.engine.requests.last?.user == "MORE")

        var withImage = JarvisKitTests.request()
        withImage.image = ImageRef(id: "shot", width: 1, height: 1)
        await #expect(throws: ModelError.visionUnsupported) { _ = try await provider.generate(withImage) }
        #expect(h.engine.requests.count == 2)
    }

    /// TIME-3: whoever waits for the model hears that it works, also while it still does what
    /// comes before the request (the warm-up can take longer than the reply).
    @Test("a request that waits hears every sign of life of the model, and nothing after its end")
    @MainActor
    func signsOfLife() async throws {
        let h = try RuntimeHarness("local-beat")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        let heard = Mutex(0)
        h.engine.gate.close()
        let warmUp = Task { await provider.warmUp(system: "SYSTEM") }
        try await eventually("the warm-up to run") { h.engine.state.withLock { $0.began } == 1 }
        let reply = Task {
            try await WorkBeat.$current.withValue({ heard.withLock { $0 += 1 } }) { try await provider.generate(JarvisKitTests.request()) }
        }
        try await eventually("the request to wait") { h.runtime.waitingJobs == 1 }
        #expect(heard.withLock { $0 } == 0)
        h.engine.sayThatItWorks()
        #expect(heard.withLock { $0 } == 1, "the warm-up's work is not heard")
        h.engine.gate.open()
        _ = try await reply.value
        await warmUp.value
        #expect(heard.withLock { $0 } == 2, "the reply's own work is not heard")
        _ = try await provider.generate(JarvisKitTests.request())
        #expect(heard.withLock { $0 } == 2, "told although it has its reply")
    }

    @Test("everything that blocks runs on the model's own thread")
    @MainActor
    func ownThread() async throws {
        let h = try RuntimeHarness("local-thread")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        await provider.warmUp(system: "SYSTEM")
        _ = try await provider.generate(JarvisKitTests.request())
        provider.finish()
        h.runtime.memoryWarning()
        try await eventually("the model to be gone") { h.engine.alive == 0 }
        #expect(h.engine.threads == [LocalModelRuntime.threadName])
    }

    @Test("the model's thread has its name, however soon it begins")
    func threadName() async throws {
        // On Linux a thread that names itself before the call that started it has returned
        // stays without a name: about 1 of 3,000, so many are made here.
        var others: Set<String?> = []
        for _ in 0..<20_000 {
            let name = try await BlockingWorker(name: "jarvis.named").run { _ in Thread.current.name }
            if name != "jarvis.named" { others.insert(name) }
        }
        #expect(others.isEmpty, "\(others)")
    }

    @Test("an engine error becomes one sentence for the owner")
    func errors() async throws {
        let h = try RuntimeHarness("local-errors") { _ in throw LocalModelError.TooLong(promptTokens: 9_000, limit: 6_144) }
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        await #expect(throws: ModelError.onDevice("This screen is longer than Small can read at once.")) {
            _ = try await provider.generate(JarvisKitTests.request())
        }
        #expect(String(describing: ModelError.onDevice("One sentence.")) == "One sentence.")
    }

    @Test("the fixed prompt is evaluated once per task, and a new task's again")
    func warmUp() async throws {
        let h = try RuntimeHarness("local-warm-up")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        await provider.warmUp(system: "A")
        await provider.warmUp(system: "A")
        await provider.warmUp(system: "B")
        await provider.warmUp(system: "A", force: true)
        #expect(h.engine.state.withLock { $0.warmUps } == ["A", "B", "A"])
        await (try h.runtime.lend(h.model)).warmUp(system: "A")
        #expect(h.engine.state.withLock { $0.warmUps }.count == 4)
    }
}

@Suite("On-device model: stopping", .timeLimit(.minutes(1)))
struct LocalModelStopTests {
    @Test("cancelling the task returns at once and ends the reply; the next call is not touched")
    func cancel() async throws {
        let h = try RuntimeHarness("stop-reply")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.gate.close()
        let held = Task { try await provider.generate(request()) }
        try await waitUntil { h.engine.state.withLock { $0.began } == 1 }
        held.cancel()
        await #expect(throws: CancellationError.self) { _ = try await held.value }
        try await waitUntil { h.engine.state.withLock { $0.ended } == 1 }
        #expect(h.engine.state.withLock { $0.stops } >= 1)
        h.engine.gate.open()
        #expect(try await provider.generate(request()) == "reply")
    }

    @Test("the driver's deadline ends the reply in the engine too")
    func deadline() async throws {
        let h = try RuntimeHarness("stop-deadline")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.gate.close()
        await #expect(throws: DriverIOError.timedOut(.infer, .milliseconds(50))) {
            _ = try await IORace<String>().run(kind: .infer, timeout: .milliseconds(50)) { try await provider.generate(request()) }
        }
        try await waitUntil { h.engine.state.withLock { $0.ended } == 1 }
        #expect(h.engine.state.withLock { $0.stops } >= 1)
    }

    @Test("a call that waits its turn is dropped without disturbing the one that runs")
    func waitingCall() async throws {
        let h = try RuntimeHarness("stop-waiting")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.gate.close()
        let first = Task { try await provider.generate(request("first")) }
        try await waitUntil { h.engine.state.withLock { $0.began } == 1 }
        let second = Task { try await provider.generate(request("second")) }
        // The second is behind the first on the model's thread; it is cancelled there.
        try await waitUntil { h.runtime.waitingJobs == 1 }
        second.cancel()
        await #expect(throws: CancellationError.self) { _ = try await second.value }
        h.engine.gate.open()
        #expect(try await first.value == "reply", "the running call was stopped in its place")
        #expect(try await provider.generate(request("third")) == "reply")
        #expect(h.engine.requests.map(\.user) == ["first", "third"])
        #expect(h.engine.state.withLock { $0.stops } == 0)
    }

    @Test("a stop in the moment before the engine has begun is not lost")
    func earlyStop() async throws {
        // The engine forgets a stop that comes before a call; the call announces itself to the
        // runtime a moment before it begins there.
        for _ in 0..<30 {
            let h = try RuntimeHarness("stop-early")
            defer { h.cleanUp() }
            let provider = try await h.runtime.lend(h.model)
            h.engine.gate.close()
            let task = Task { try await provider.generate(request()) }
            await Task.yield()
            task.cancel()
            await #expect(throws: CancellationError.self) { _ = try await task.value }
            // Whether it was skipped or stopped, nothing keeps thinking.
            try await waitUntil { h.engine.state.withLock { $0.began == $0.ended } }
            h.engine.gate.open()
            #expect(try await provider.generate(request()) == "reply")
        }
    }

    @Test("when a task ends, a warm-up that is still running ends with it")
    func warmUpEnds() async throws {
        let h = try RuntimeHarness("stop-warm-up")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.gate.close()
        startPromptWarmUp(for: provider, system: "SYSTEM")
        try await waitUntil { h.engine.state.withLock { $0.began } == 1 }
        provider.finish()
        try await waitUntil { h.engine.state.withLock { $0.ended } == 1 }
    }
}

@Suite("On-device model: keeping and giving back", .timeLimit(.minutes(1)))
struct LocalModelMemoryTests {
    @Test("kept between tasks, given back when nobody used it for five minutes")
    func idle() async throws {
        let h = try RuntimeHarness("idle")
        defer { h.cleanUp() }
        let first = try await h.runtime.lend(h.model)
        #expect(h.runtime.isInUse("small") && h.runtime.loadedID == "small")
        #expect(h.sleep.asked.isEmpty, "counted as idle while a task uses it")
        first.finish()
        first.finish()
        #expect(!h.runtime.isInUse("small"))
        try await waitUntil { h.sleep.waiting == 1 }
        #expect(h.sleep.asked == [.seconds(300)])

        // The next task finds it loaded, and the count starts again after it.
        let second = try await h.runtime.lend(h.model)
        #expect(h.engine.opens == 1)
        try await waitUntil { h.sleep.waiting == 0 }
        #expect(h.engine.alive == 1)
        second.finish()
        try await waitUntil { h.sleep.waiting == 1 }
        h.sleep.wake()
        try await waitUntil { h.engine.alive == 0 }
        #expect(h.runtime.loadedID == nil)

        // And it is loaded again for the task after that.
        _ = try await h.runtime.lend(h.model)
        #expect(h.engine.opens == 2)
    }

    @Test("a task that forgets to finish gives the model back when it goes")
    func forgotten() async throws {
        let h = try RuntimeHarness("forgotten")
        defer { h.cleanUp() }
        do { _ = try await h.runtime.lend(h.model) }
        try await waitUntil { !h.runtime.isInUse("small") }
        try await waitUntil { h.sleep.waiting == 1 }
    }

    @Test("a memory warning takes an idle model at once and never one that works")
    func memoryWarning() async throws {
        let h = try RuntimeHarness("memory-warning")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.runtime.memoryWarning()
        #expect(try await provider.generate(request()) == "reply")
        #expect(h.engine.alive == 1)
        provider.finish()
        h.runtime.memoryWarning()
        try await waitUntil { h.engine.alive == 0 }
    }

    @Test("time in which iOS suspended Jarvis is not counted")
    func behindAnotherApp() async throws {
        let h = try RuntimeHarness("behind")
        defer { h.cleanUp() }
        h.runtime.setInFront(false)
        (try await h.runtime.lend(h.model)).finish()
        try await waitUntil { h.sleep.waiting == 1 }

        // Suspended for an hour: the pause ends when Jarvis runs again, and another one begins.
        h.clock.advance(by: .seconds(3_600))
        h.sleep.wake()
        try await waitUntil { h.sleep.asked.count == 2 && h.sleep.waiting == 1 }
        #expect(h.engine.alive == 1 && h.runtime.loadedID == "small")

        // Five minutes that Jarvis was awake in do count, also when the pause ends a little late.
        h.clock.advance(by: .seconds(309))
        h.sleep.wake()
        try await waitUntil { h.engine.alive == 0 }
        #expect(h.sleep.asked.count == 2)
    }

    // The run is over behind another app: `BackgroundRunning` says so.
    @Test("when no run goes on behind another app the model goes at once, but never one that works")
    func rests() async throws {
        let h = try RuntimeHarness("rests")
        defer { h.cleanUp() }
        h.runtime.rest() // nothing is loaded
        #expect(h.runtime.waitingJobs == 0)
        let provider = try await h.runtime.lend(h.model)
        h.runtime.rest()
        #expect(try await provider.generate(request()) == "reply")
        provider.finish()
        h.runtime.rest()
        try await waitUntil { h.engine.alive == 0 }
        #expect(h.runtime.loadedID == nil)
    }

    enum Farewell: CaseIterable { case rest, anotherChoice, deletion }

    /// The owner stops a task from the Live Activity while its model still loads. iOS suspends Jarvis
    /// a moment later, and would find the model in its memory.
    @Test("a model whose task was stopped while it loaded goes as soon as it is there", arguments: Farewell.allCases)
    func goesWhileLoading(_ farewell: Farewell) async throws {
        let h = try RuntimeHarness("goes-loading")
        defer { h.cleanUp() }
        let latch = DispatchSemaphore(value: 0)
        defer { latch.signal() }
        h.engine.state.withLock { $0.duringOpen = { latch.wait() } }
        let loading = Task { try await h.runtime.lend(h.model) }
        try await waitUntil { h.engine.opens == 1 }
        loading.cancel()
        await #expect(throws: CancellationError.self) { _ = try await loading.value }
        switch farewell {
        case .rest: h.runtime.rest()
        case .anotherChoice: h.runtime.chosen("other")
        case .deletion: Task { await h.runtime.letGo("small") }
        }
        try await waitUntil { h.runtime.waitingJobs == 1 }
        latch.signal()
        try await waitUntil { h.engine.state.withLock { $0.mostAlive == 1 && $0.alive == 0 } }
        #expect(h.runtime.loadedID == nil)
    }

    @Test("another choice gives the old model back: at once, or when its task has ended")
    func anotherChoice() async throws {
        let h = try RuntimeHarness("another-choice")
        defer { h.cleanUp() }
        let other = try RuntimeHarness.file("other", in: h.directory)
        (try await h.runtime.lend(h.model)).finish()
        // Its five minutes have begun; otherwise they could be counted further down.
        try await waitUntil { h.sleep.waiting == 1 }
        h.runtime.chosen("small")
        #expect(h.runtime.loadedID == "small", "the same choice gave the model back")
        h.runtime.chosen("other")
        try await waitUntil { h.engine.alive == 0 }

        let working = try await h.runtime.lend(h.model)
        h.runtime.chosen(nil)
        #expect(try await working.generate(request()) == "reply")
        await #expect(throws: ModelUnavailable("Another model is working. Wait until it has finished.")) {
            _ = try await h.runtime.lend(other)
        }
        let asked = h.sleep.asked.count
        working.finish()
        try await waitUntil { h.engine.alive == 0 }
        #expect(h.sleep.asked.count == asked, "it waited five minutes to go")

        // Changed and changed back while the task ran: nothing to give back early.
        let again = try await h.runtime.lend(h.model)
        h.runtime.chosen("other")
        h.runtime.chosen("small")
        again.finish()
        try await waitUntil { h.sleep.waiting == 1 }
        #expect(h.engine.alive == 1)

        // Two do not fit: the loaded one goes before the other is opened.
        let alive = Mutex<Int?>(nil)
        h.engine.state.withLock { $0.duringOpen = { [engine = h.engine] in alive.withLock { $0 = engine.alive } } }
        _ = try await h.runtime.lend(other)
        #expect(alive.withLock { $0 } == 0)
    }

    @Test("letting go waits until the model is gone, and leaves one that is used")
    func letGo() async throws {
        let h = try RuntimeHarness("let-go")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        await h.runtime.letGo("small")
        #expect(h.engine.alive == 1)
        provider.finish()
        await h.runtime.letGo("other")
        #expect(h.engine.alive == 1)
        await h.runtime.letGo("small")
        #expect(h.engine.alive == 0)
    }
}

@Suite("On-device model: in front and behind another app", .timeLimit(.minutes(1)))
struct LocalModelInFrontTests {
    @Test("the engine is told where Jarvis is: right after loading, and at every change, also during a reply")
    func told() async throws {
        let h = try RuntimeHarness("in-front")
        defer { h.cleanUp() }
        // Nobody has said anything yet: the engine rests as behind another app.
        let provider = try await h.runtime.lend(h.model)
        #expect(h.engine.state.withLock { $0.inFront } == [false])
        h.engine.gate.close()
        let reply = Task { try await provider.generate(request()) }
        try await waitUntil { h.engine.state.withLock { $0.began } == 1 }
        h.runtime.setInFront(true)
        h.runtime.setInFront(false)
        h.runtime.setInFront(true)
        #expect(h.engine.state.withLock { $0.inFront } == [false, true, false, true], "it had to wait for the reply")
        h.engine.gate.open()
        #expect(try await reply.value == "reply")

        // A model that is loaded later begins with the last word.
        provider.finish()
        await h.runtime.letGo("small")
        h.runtime.setInFront(false)
        h.runtime.setInFront(true)
        _ = try await h.runtime.lend(h.model)
        #expect(h.engine.state.withLock { $0.inFront } == [false, true, false, true, true])
    }

    /// The numbers: docs/research/iphone/what-it-means.md ("Heat") and audio-keepalive.md.
    @Test("a hot phone and an open microphone leave the engine less, and a model that is loaded later too")
    func limits() async throws {
        func app(_ seconds: UInt32, in window: UInt32) -> LocalCpuLimit { LocalCpuLimit(scope: .app, cpuMs: seconds * 1_000, windowMs: window * 1_000) }
        let (strict, hot, listening) = (app(30, in: 60), app(20, in: 60), app(7, in: 15))
        #expect(localModelStrictLimit() == strict)
        let h = try RuntimeHarness("limits")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.runtime.setHeat(.fair)
        h.runtime.setHeat(.serious)
        h.runtime.setMicrophoneOpen(true)
        h.runtime.setMicrophoneOpen(true)
        h.runtime.setHeat(.nominal)
        #expect(h.engine.state.withLock { $0.limits } == [[strict], [strict], [strict, hot], [strict, hot, listening], [strict, listening]])
        provider.finish()
        await h.runtime.letGo("small")
        _ = try await h.runtime.lend(h.model)
        #expect(h.engine.state.withLock { $0.limits.last } == [strict, listening])
    }

    @Test("a rest of the engine is known, with its reason, and only while a reply is written")
    func pause() async throws {
        let h = try RuntimeHarness("pause")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.state.withLock { $0.waitingMs = 20_000 }
        #expect(h.runtime.pause == nil)
        h.engine.gate.close()
        let reply = Task { try await provider.generate(request()) }
        try await waitUntil { h.runtime.pause == .processorLimit }
        h.runtime.setHeat(.serious)
        #expect(h.runtime.pause == .heat)
        h.engine.state.withLock { $0.waitingMs = nil }
        #expect(h.runtime.pause == nil)
        h.engine.gate.open()
        _ = try await reply.value
    }

    @Test("at critical heat the reply that is being written ends, and none begins until the phone has cooled down")
    func tooHot() async throws {
        let h = try RuntimeHarness("too-hot")
        defer { h.cleanUp() }
        let provider = try await h.runtime.lend(h.model)
        h.engine.gate.close()
        let reply = Task { try await provider.generate(request()) }
        try await waitUntil { h.engine.state.withLock { $0.began } == 1 }
        h.runtime.setHeat(.critical)
        let words = ModelError.onDevice("This iPhone is too hot to run a model now. Let it cool down, then start the task again.")
        await #expect(throws: words) { try await reply.value }
        await #expect(throws: words) { try await provider.generate(request()) }
        #expect(h.engine.requests.count == 1, "the engine was asked although the phone is too hot")
        h.engine.gate.open()
        h.runtime.setHeat(.serious)
        #expect(try await provider.generate(request()) == "reply")
    }

    @Test("a change while a model is being loaded reaches it")
    func whileLoading() async throws {
        let h = try RuntimeHarness("in-front-loading")
        defer { h.cleanUp() }
        h.engine.state.withLock { $0.duringOpen = { [runtime = h.runtime] in runtime.setInFront(true) } }
        _ = try await h.runtime.lend(h.model)
        #expect(h.engine.state.withLock { $0.inFront } == [true])
    }
}

@Suite("On-device model: loading", .timeLimit(.minutes(1)))
struct LocalModelLoadTests {
    @Test("a file that is not the recorded one is never opened; one swapped while it was opened is not used")
    func swapped() async throws {
        let h = try RuntimeHarness("load-swapped")
        defer { h.cleanUp() }
        let good = try Data(contentsOf: h.model.file)
        try modelBytes(2_000, seed: 99).write(to: h.model.file)
        await #expect(throws: WrongModelFile.self) { _ = try await h.runtime.lend(h.model) }
        #expect(h.engine.opens == 0)

        try good.write(to: h.model.file)
        h.engine.state.withLock { $0.duringOpen = { [file = h.model.file] in try? good.write(to: file, options: .atomic) } }
        await #expect(throws: WrongModelFile.self) { _ = try await h.runtime.lend(h.model) }
        #expect(h.engine.opens == 1 && h.engine.alive == 0 && h.runtime.loadedID == nil)
        #expect(!h.runtime.isInUse("small"))
    }

    @Test("a model that cannot be loaded is told in one sentence and may be tried again")
    func failure() async throws {
        let h = try RuntimeHarness("load-failure")
        defer { h.cleanUp() }
        h.engine.state.withLock { $0.openError = .BadFile(reason: "tensor 7 is missing") }
        await #expect(throws: ModelUnavailable("The file of Small cannot be loaded. Delete it and get it again in Control, On-device model.")) {
            _ = try await h.runtime.lend(h.model)
        }
        #expect(!h.runtime.isInUse("small") && h.runtime.loadedID == nil)
        h.engine.state.withLock { $0.openError = nil }
        _ = try await h.runtime.lend(h.model)
    }

    @Test("too little memory is said before the model is opened")
    func memory() async throws {
        let short = try RuntimeHarness("load-memory", memory: 999_999)
        defer { short.cleanUp() }
        do {
            _ = try await short.runtime.lend(short.model)
            Issue.record("loaded without the memory for it")
        } catch let error as ModelUnavailable {
            // Other apps have no part in this number (before: "Close other apps").
            #expect(error.description == "Jarvis has too little memory left for Small: it needs 1 MB, and iOS leaves 1 MB. "
                + "Close Jarvis in the app switcher and open it again, or choose a smaller model in Control, On-device model.")
        }
        #expect(short.engine.opens == 0)
        let enough = try RuntimeHarness("load-memory-enough", memory: 1_000_000)
        defer { enough.cleanUp() }
        _ = try await enough.runtime.lend(enough.model)
    }

    @Test("a file that iOS does not map is not called damaged")
    func notMapped() async throws {
        let h = try RuntimeHarness("load-not-mapped")
        defer { h.cleanUp() }
        h.engine.state.withLock { $0.openError = .BadFile(reason: "mmap failed: Cannot allocate memory") }
        await #expect(throws: ModelUnavailable("iOS did not let Jarvis open the file of Small. Close Jarvis in the app switcher, open it again and try once more.")) {
            _ = try await h.runtime.lend(h.model)
        }
    }

    @Test("Stop while the model loads returns at once; the loaded model then waits for the next task")
    func stopWhileLoading() async throws {
        let h = try RuntimeHarness("load-stop")
        defer { h.cleanUp() }
        let latch = DispatchSemaphore(value: 0)
        h.engine.state.withLock { $0.duringOpen = { latch.wait() } }
        let loading = Task { try await h.runtime.lend(h.model) }
        try await waitUntil { h.engine.opens == 1 }
        loading.cancel()
        await #expect(throws: CancellationError.self) { _ = try await loading.value }
        #expect(!h.runtime.isInUse("small"))
        latch.signal()
        try await waitUntil { h.runtime.loadedID == "small" && h.sleep.waiting == 1 }
        h.engine.state.withLock { $0.duringOpen = nil }
        _ = try await h.runtime.lend(h.model)
        #expect(h.engine.opens == 1)
    }

    @Test("the core's library without an engine says so")
    func notBuiltIn() {
        let engine = CoreLocalEngine()
        #expect(!engine.isBuiltIn)
        let options = LocalModelOptions(contextTokens: 4_096, threads: 0, template: .fromFile)
        #expect(throws: LocalModelError.NotBuiltIn) { _ = try engine.open(path: "/nonexistent.gguf", options: options) }
        #expect(throws: LocalModelError.NotBuiltIn) { _ = try engine.memoryNeed(path: "/nonexistent.gguf", options: options) }
    }
}

/// Tasks that come, ask, are stopped and go, with other choices and memory warnings between
/// them, all at once and in any order (the threads make it a new one each time).
@Suite("On-device model: anything at the same time", .timeLimit(.minutes(1)))
struct LocalModelStressTests {
    @Test("one model at a time, every reply to its own request, no call stopped for another, and nothing stays loaded")
    func anythingAtOnce() async throws {
        // Up to 0.3 ms for a reply, on the model's own thread: long enough to be stopped in it.
        let h = try RuntimeHarness("stress", answer: { request in
            usleep(UInt32(request.user.utf8.reduce(0) { ($0 &* 31 &+ Int($1)) & 0xFFFF } % 300))
            return "reply to \(request.user)"
        }, endless: { $0.user.hasSuffix("endless") })
        defer { h.cleanUp() }
        let models = [h.model, try RuntimeHarness.file("other", in: h.directory)]
        for round in 0..<20 {
            try await withThrowingTaskGroup(of: Void.self) { group in
                for person in 0..<3 {
                    group.addTask {
                        var luck = SeededLuck(state: UInt64(round * 10 + person))
                        for turn in 0..<4 {
                            // Mostly the same model: another one is refused while a task runs.
                            let model = models[Int.random(in: 0..<5, using: &luck) == 0 ? 1 : 0]
                            try await Self.task("\(round)/\(person)/\(turn)", model, h, &luck)
                        }
                    }
                }
                group.addTask {
                    var luck = SeededLuck(state: UInt64(round * 10 + 9))
                    for _ in 0..<30 {
                        switch Int.random(in: 0..<5, using: &luck) {
                        case 0: h.runtime.memoryWarning()
                        case 1: h.runtime.chosen("other")
                        case 2: h.runtime.chosen("small")
                        case 3: h.sleep.wake()
                        default: await h.runtime.letGo("small")
                        }
                        await Task.yield()
                    }
                }
                try await group.waitForAll()
            }
            // Nobody holds it any more: it goes when the memory is wanted.
            #expect(!h.runtime.isInUse("small") && !h.runtime.isInUse("other"))
            h.runtime.memoryWarning()
            try await waitUntil { h.engine.alive == 0 }
            #expect(h.runtime.loadedID == nil)
        }
        h.engine.state.withLock { s in
            #expect(s.mostAlive == 1, "two models in memory")
            #expect(s.began == s.ended && s.threads == [LocalModelRuntime.threadName])
            #expect(s.stops > 0, "no reply was ever stopped halfway")
        }
    }

    /// One task: it borrows a model, asks a few times, changes its mind now and then, and goes.
    private static func task(_ name: String, _ model: UsableModel, _ h: RuntimeHarness, _ luck: inout SeededLuck) async throws {
        let provider: LocalModelProvider
        do {
            provider = try await h.runtime.lend(model)
        } catch let refusal as ModelUnavailable {
            #expect(refusal == ModelUnavailable("Another model is working. Wait until it has finished."))
            return
        }
        #expect(h.runtime.isInUse(model.entry.id))
        for step in 0..<Int.random(in: 0..<4, using: &luck) {
            let kind = Int.random(in: 0..<6, using: &luck)
            let words = "\(name)/\(step)" + (kind == 0 ? "/endless" : "")
            let call = Task { try await provider.generate(request(words)) }
            if kind > 1 {
                #expect(try await call.value == "reply to \(words)")
                continue
            }
            if kind == 0 {
                // Surely stopped halfway: this reply never comes by itself.
                try await waitUntil { h.engine.requests.contains { $0.user == words } }
            } else {
                // At any moment: before it begins, in the middle, after its end.
                for _ in 0..<Int.random(in: 0..<20, using: &luck) { await Task.yield() }
            }
            call.cancel()
            do {
                #expect(try await call.value == "reply to \(words)", "it was quicker than the stop")
                #expect(kind == 1, "an endless reply ended")
            } catch {
                #expect(error is CancellationError, "\(words): \(error)")
            }
        }
        provider.finish()
    }
}
