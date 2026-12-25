import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The library, the runtime and Apple's model together, as the app wires them.
@MainActor
private final class PhoneHarness {
    let library: LibraryHarness
    let engine: FakeEngine
    let runtime: LocalModelRuntime
    let apple: FakeApple
    let models: PhoneModels
    let clock = ManualClock()
    var settings = JarvisSettings()

    init(_ name: String, apple: AppleModelAvailability = .available, isBuiltIn: Bool = true, suitsProcessor: Bool = true,
         memoryLimit: Int64? = nil, directory: URL? = nil, answer: @escaping FakeEngine.Answer = { _ in #"{"action":"look"}"# }) {
        library = LibraryHarness(name, serving: true, memoryLimit: memoryLimit, directory: directory)
        engine = FakeEngine(isBuiltIn: isBuiltIn, suitsProcessor: suitsProcessor, answer: answer)
        runtime = LocalModelRuntime(engine: engine)
        self.apple = FakeApple(apple)
        models = PhoneModels(library: library.library, runtime: runtime, apple: self.apple, clock: clock)
    }

    var refusal: String? { models.refusal(for: settings) }

    /// Downloads the model and chooses it.
    func install() async throws {
        await library.library.start()
        guard await library.library.download("small") == .started else { throw WaitTimeout() }
        try await library.waitFor("the model") { $0 == .installed }
        settings.onDeviceModel = "small"
    }

    func cleanUp() { library.cleanUp() }
}

@Suite("Models on the phone: Apple's model and the heat", .timeLimit(.minutes(1)))
@MainActor
struct PhoneModelsGateTests {
    private static let step = ModelRequest(system: "SYSTEM", user: "STEP", image: nil, marks: [], maxTokens: 256, grammar: nil, jsonSchema: "{}",
                                           kind: .text)

    @Test("before a task Apple's model is asked one tiny question; without an answer the task ends before the phone is touched")
    func firstQuestion() async throws {
        let h = PhoneHarness("apple-first-question")
        defer { h.cleanUp() }
        h.settings.modelBackend = .apple
        _ = try await h.models.prepare(h.settings)
        #expect(h.apple.requests.withLock { $0 } == ["Say yes."])

        h.apple.beforeReply.withLock { $0 = { throw ModelError.onDevice(AppleModelProblem.missing.words) } }
        #expect(h.refusal == nil, "iOS calls it available")
        await #expect(throws: ModelUnavailable("Apple's model is not on this phone right now. Try again later.")) {
            _ = try await h.models.prepare(h.settings)
        }

        // No answer at all: a limit of its own, below that of a step.
        let never = Latch(), limit = ManualSleep()
        defer { never.release() }
        h.apple.beforeReply.withLock { $0 = { await never.hang() } }
        let patient = PhoneModels(library: h.library.library, runtime: h.runtime, apple: h.apple, clock: h.clock,
                                  appleSleep: { try await limit.sleep($0) })
        let preparing = Task { [settings = h.settings] in try await patient.prepare(settings) }
        try await eventually("the question and its limit") { never.entered == 1 && limit.asked == [.seconds(15)] && limit.waiting == 1 }
        limit.wake()
        await #expect(throws: ModelUnavailable("Apple's model took too long.")) { _ = try await preparing.value }

        let stopped = Task { [settings = h.settings] in try await patient.prepare(settings) }
        try await eventually("the next question") { never.entered == 2 }
        stopped.cancel()
        await #expect(throws: CancellationError.self) { _ = try await stopped.value }
    }

    @Test("after \"too often\" Apple's model is left alone until Jarvis is in front again")
    func leftAlone() async throws {
        let h = PhoneHarness("apple-left-alone")
        defer { h.cleanUp() }
        h.settings.modelBackend = .apple
        let provider = try await h.models.prepare(h.settings).provider
        #expect(try await provider.generate(Self.step) == #"{"action":"look"}"#)
        let words = AppleModelProblem.tooOften.words
        h.apple.beforeReply.withLock { $0 = { throw ModelError.onDevice(words) } }
        for _ in 0..<3 { await #expect(throws: ModelError.onDevice(words)) { _ = try await provider.generate(Self.step) } }
        #expect(h.apple.requests.withLock { $0.count } == 3, "iOS was asked again right after its refusal")
        #expect(h.refusal == words)
        await #expect(throws: ModelUnavailable(words)) { _ = try await h.models.prepare(h.settings) }

        h.apple.beforeReply.withLock { $0 = nil }
        h.models.cameToFront()
        #expect(h.refusal == nil)
        #expect(try await provider.generate(Self.step) == #"{"action":"look"}"#)
    }

    @Test("too hot: no task begins on this phone's models, and one on a server does")
    func tooHot() async throws {
        let h = PhoneHarness("phone-too-hot")
        defer { h.cleanUp() }
        try await h.install()
        #expect(h.refusal == nil)
        h.runtime.setHeat(.critical)
        let words = "This iPhone is too hot to run a model now. Let it cool down, then start the task again."
        #expect(h.refusal == words)
        h.settings.modelBackend = .apple
        #expect(h.refusal == words)
        h.settings.modelBackend = .openAICompatible
        #expect(h.refusal == nil)
        h.settings.modelBackend = .onDevice
        h.runtime.setHeat(.serious)
        #expect(h.refusal == nil)
    }

    /// A run that ended with `summary`.
    private static func run(_ summary: String, model: String? = nil, costs: [ModelCost] = []) -> LiveRun {
        var run = LiveRun(task: "Turn off Wi-Fi", model: model)
        run.costs = costs
        run.result = RunResult(outcome: Outcome(status: .success, summary: summary, steps: 3, durationMs: 1),
                               endReason: .sessionFinished, memory: .saved, effectCount: 3, modelCalls: costs.count)
        return run
    }

    /// As the core ends a task whose model failed: "Model error: " and at most 200 characters.
    private static func ending(_ words: String) -> LiveRun { run("Model error: " + words.prefix(200)) }

    @Test("when Apple's model gave no reply another one is offered by name: the one that is here, or one to get")
    func offers() async throws {
        let h = PhoneHarness("apple-offer")
        defer { h.cleanUp() }
        await h.library.library.start()
        h.settings.modelBackend = .apple
        for problem in AppleModelProblem.allCases {
            #expect(h.models.offer(after: Self.ending(problem.words), with: h.settings)
                == ModelOffer(text: "Small can run on this iPhone as well: 0 MB to download.", button: "Get Small"), "\(problem)")
        }
        let filtered = Self.ending(AppleModelProblem.filtered.words)
        #expect(await h.library.library.download("small") == .started)
        #expect(h.models.offer(after: filtered, with: h.settings)?.button == "See the download")
        try await h.library.waitFor("the model") { $0 == .installed }
        #expect(h.models.offer(after: filtered, with: h.settings)
            == ModelOffer(text: "Small is on this iPhone too. Choose it, and start the task again.", button: "Choose Small"))

        // Any other end, and a model that is not Apple's.
        #expect(h.models.offer(after: Self.run("Wi-Fi is off."), with: h.settings) == nil)
        #expect(h.models.offer(after: LiveRun(task: "Turn off Wi-Fi"), with: h.settings) == nil, "it still runs")
        h.settings.modelBackend = .onDevice
        #expect(h.models.offer(after: filtered, with: h.settings) == nil)

        let small = PhoneHarness("apple-offer-no-room", memoryLimit: 187_500_000)
        defer { small.cleanUp() }
        await small.library.library.start()
        small.settings.modelBackend = .apple
        #expect(small.models.offer(after: filtered, with: small.settings) == nil, "a model that cannot run here is offered")
    }

    @Test("a task that became slow for want of memory says so once, and offers the smallest model by name until the owner has chosen")
    func offersSmaller() async throws {
        // Three models of the catalog's kind: the one between is smaller than the largest too.
        let content = modelBytes(3_500), less = modelBytes(3_000, seed: 2), least = modelBytes(2_500, seed: 3)
        var large = modelEntry("large", content: content, name: "Large"), middle = modelEntry("middle", content: less, name: "Middle")
        (large.memoryBytes, middle.memoryBytes) = (3_000_000, 2_000_000)
        let small = modelEntry("small", content: least)
        let h = LibraryHarness("offer-smaller", content: content, catalog: [large, middle, small])
        defer { h.cleanUp() }
        await h.library.start()
        let models = PhoneModels(library: h.library, runtime: LocalModelRuntime(engine: FakeEngine()))
        var settings = JarvisSettings()
        settings.onDeviceModel = "large"
        let slow = MemoryShortageTests.linux, steady = Array(slow.prefix(4))
        func offer(_ costs: [ModelCost], ranOn id: String = "large") -> ModelOffer? {
            models.offer(after: Self.run("Wi-Fi is off.", model: id, costs: costs), with: settings)
        }
        let why = "This task became slow because this iPhone had too little free memory for Large. Small needs less."
        #expect(offer(slow) == ModelOffer(text: why, button: "Get Small"))
        #expect(offer(steady) == nil && offer([]) == nil)

        #expect(await h.library.download("small") == .started)
        #expect(offer(slow) == ModelOffer(text: why, button: "See the download"))
        for index in 0..<3 {
            try await eventually("piece \(index)") { h.transfer.request(index) != nil }
            h.transfer.arrive(try #require(h.transfer.request(index)).id, least)
        }
        try await eventually("the model") { h.state("small") == .installed }
        #expect(offer(slow) == ModelOffer(text: why, button: "Choose Small"))

        // The owner has chosen: nothing more to offer, and nothing is said of the new one.
        settings.onDeviceModel = "small"
        #expect(offer(slow) == nil)
        settings.modelBackend = .apple
        #expect(offer(slow) == nil)
        // The smallest was slow itself.
        settings.modelBackend = .onDevice
        #expect(offer(slow, ranOn: "small") == ModelOffer(
            text: "This task became slow because this iPhone had too little free memory for Small, and Jarvis has no smaller model to offer.",
            button: nil))
    }
}

@Suite("Models on the phone: may a task start", .timeLimit(.minutes(1)))
@MainActor
struct PhoneModelsRefusalTests {
    @Test("a fresh install has no model: one sentence that says where to get one, never another model instead")
    func fresh() async throws {
        let h = PhoneHarness("phone-fresh", apple: .available)
        defer { h.cleanUp() }
        await h.library.library.start()
        #expect(h.settings.modelBackend == .onDevice)
        #expect(h.refusal == "No model is installed yet. Choose one in Control, On-device model.")
        await #expect(throws: ModelUnavailable("No model is installed yet. Choose one in Control, On-device model.")) {
            _ = try await h.models.prepare(h.settings)
        }
        #expect(h.engine.opens == 0)
        #expect(h.models.status(for: h.settings) == .unreachable("No model is installed yet. Choose one in Control, On-device model."))
        #expect(h.models.name(for: h.settings) == "No model")
    }

    @Test("every state of the chosen model has its own words")
    func states() async throws {
        let h = PhoneHarness("phone-states")
        defer { h.cleanUp() }
        let transfer = FakeTransfer(files: h.library.files)
        let library = ModelLibrary(files: h.library.files, catalog: [h.library.entry], transfer: transfer, storage: FakeStorage(),
                                   network: FakeNetwork(), pieceBytes: 1_000)
        let models = PhoneModels(library: library, runtime: h.runtime)
        await library.start()
        #expect(await library.download("small") == .started)
        #expect(models.refusal(for: h.settings) == "The model is still being downloaded. Try again when it is installed: see Control, On-device model.")
        h.settings.onDeviceModel = "small"
        #expect(models.refusal(for: h.settings) == "Small is still being downloaded. Try again when it is installed: see Control, On-device model.")
        library.pause("small")
        #expect(models.refusal(for: h.settings) == "The download of Small is paused. Continue it in Control, On-device model.")
        library.cancel("small")
        #expect(models.refusal(for: h.settings) == "Small is not installed. Download it, or choose another model, in Control, On-device model.")
        h.settings.onDeviceModel = "own-gone"
        #expect(models.refusal(for: h.settings) == "No model is installed yet. Choose one in Control, On-device model.")
    }

    @Test("installed but not chosen, chosen and ready")
    func installed() async throws {
        let h = PhoneHarness("phone-installed")
        defer { h.cleanUp() }
        try await h.install()
        #expect(h.refusal == nil)
        #expect(h.models.status(for: h.settings) == .reachable("Small. Nothing leaves this phone."))
        h.settings.onDeviceModel = nil
        #expect(h.refusal == "No model is chosen. Choose one in Control, On-device model.")
    }

    @Test("an installed model that iOS no longer gives the memory for (Jarvis was signed anew) is refused, not tried")
    func tooLarge() async throws {
        let before = PhoneHarness("may-too-large")
        defer { before.cleanUp() }
        try await before.install()
        let h = PhoneHarness("", memoryLimit: 187_500_000, directory: before.library.directory)
        await h.library.library.start()
        h.settings = before.settings
        #expect(h.library.state() == .installed)
        #expect(h.refusal == "Small cannot run on this iPhone. It needs 1 MB of memory, and iOS leaves Jarvis 0 MB for a model. "
            + "Choose a smaller model in Control, On-device model.")
        await #expect(throws: ModelUnavailable.self) { _ = try await h.models.prepare(h.settings) }
        #expect(h.engine.opens == 0)
    }

    @Test("Apple's model is refused with its reason, and a server is never refused here")
    func appleAndServer() async throws {
        let h = PhoneHarness("phone-apple")
        defer { h.cleanUp() }
        h.settings.modelBackend = .apple
        #expect(h.refusal == nil)
        #expect(h.models.status(for: h.settings) == .reachable("Apple's model. Nothing leaves this phone."))
        #expect(try await h.models.prepare(h.settings).provider.capabilities.constrainedDecoding == .jsonSchema)
        let words: [(AppleModelAvailability, String)] = [
            (.notSupported, "This iPhone does not support Apple Intelligence."),
            (.switchedOff, "Apple Intelligence is switched off. You can switch it on in iPhone Settings."),
            (.notReady, "iOS is still downloading it. Try again later."),
            (.other, "iOS does not offer it right now."),
        ]
        for (availability, why) in words {
            h.apple.now.withLock { $0 = availability }
            #expect(h.refusal == "Apple's model cannot be used. \(why) Or choose another model in Control, On-device model.")
        }
        h.settings.modelBackend = .openAICompatible
        #expect(h.refusal == nil)
        #expect(h.models.status(for: h.settings) == nil, "a server has to be asked over the network")
    }

    @Test("the model screen's look at Apple's model does not hold up the main thread; before a task it is asked anew")
    func appleForTheScreen() async throws {
        let h = PhoneHarness("phone-apple-screen", apple: .notReady)
        defer { h.cleanUp() }
        #expect(await h.models.appleAvailabilityForScreen() == .notReady)
        #expect(h.apple.askedOnMain.withLock { $0 } == [false])
        h.apple.now.withLock { $0 = .available }
        h.settings.modelBackend = .apple
        #expect(h.refusal == nil)
        #expect(h.apple.askedOnMain.withLock { $0 } == [false, true])
        let without = PhoneModels(library: h.library.library, runtime: h.runtime)
        #expect(await without.appleAvailabilityForScreen() == .notSupported)
    }

    @Test("a build without the engine says so instead of offering what it cannot run")
    func noEngine() async throws {
        let h = PhoneHarness("phone-no-engine", isBuiltIn: false)
        defer { h.cleanUp() }
        try await h.install()
        #expect(h.refusal == "This version of Jarvis cannot run models on the phone. Choose another way in Control, On-device model.")
    }

    @Test("a phone whose processor cannot run the engine is told before a file is fetched")
    func oldProcessor() async throws {
        let h = PhoneHarness("phone-old-processor", suitsProcessor: false)
        defer { h.cleanUp() }
        await h.library.library.start()
        let why = "This iPhone's processor is too old to run a model file; it takes an iPhone 13 or newer. Choose another way in Control, On-device model."
        #expect(h.models.engineProblem == why && h.refusal == why)
        // Apple's model and a server need no engine.
        h.settings.modelBackend = .apple
        #expect(h.refusal == nil)
    }

    @Test("the list cannot be read before the first unlock: tasks wait with those words")
    func unreadable() async throws {
        let h = PhoneHarness("phone-unreadable")
        defer { h.cleanUp() }
        try FileManager.default.createDirectory(at: h.library.files.index, withIntermediateDirectories: true)
        await h.library.library.start()
        #expect(h.refusal == ModelLibrary.unreadable)
    }
}

@Suite("Models on the phone: getting one ready", .timeLimit(.minutes(1)))
@MainActor
struct PhoneModelsPrepareTests {
    @Test("the chosen model is lent to one task; its file cannot be deleted meanwhile")
    func prepare() async throws {
        let h = PhoneHarness("prepare")
        defer { h.cleanUp() }
        try await h.install()
        let prepared = try await h.models.prepare(h.settings)
        #expect(prepared.provider is LocalModelProvider)
        #expect(await h.library.library.delete("small") == "A task is using this model. Stop the task, or wait until it has ended.")
        #expect(h.library.hasFinalFile)
        prepared.finish()
        #expect(h.engine.alive == 1)
        #expect(await h.library.library.delete("small") == nil)
        #expect(h.engine.alive == 0, "the file was deleted under a loaded model")
        #expect(!h.library.hasFinalFile)
        #expect(h.refusal == "Small is not installed. Download it, or choose another model, in Control, On-device model.")
    }

    @Test("a file that changed is deleted, never opened, and the task is refused")
    func wrongFile() async throws {
        let h = PhoneHarness("prepare-wrong")
        defer { h.cleanUp() }
        try await h.install()
        try modelBytes(3_500, seed: 42).write(to: h.library.finalFile)
        await #expect(throws: ModelUnavailable("The file of Small changed on this phone, so Jarvis deleted it. Get it again in Control, On-device model.")) {
            _ = try await h.models.prepare(h.settings)
        }
        #expect(h.engine.opens == 0 && !h.library.hasFinalFile)
        #expect(h.library.state()?.failure != nil)
    }

    @Test("another choice gives the loaded model back")
    func settingsChanged() async throws {
        let h = PhoneHarness("prepare-choice")
        defer { h.cleanUp() }
        try await h.install()
        try await h.models.prepare(h.settings).finish()
        h.models.settingsChanged(h.settings)
        #expect(h.runtime.loadedID == "small")
        h.settings.modelBackend = .apple
        h.models.settingsChanged(h.settings)
        try await eventually("the model to go") { h.engine.alive == 0 }
    }
}

@Suite("Models on the phone: Try it", .timeLimit(.minutes(1)))
@MainActor
struct TryItTests {
    @Test("the fixed prompt is the first step of a real task, built by the core")
    func prompt() async throws {
        let request = try await PhoneModels.trialRequest(for: ModelCapabilities(contextTokens: 4_096, supportsVision: false, constrainedDecoding: .gbnfGrammar))
        #expect(request.system == (try systemPrompt()))
        #expect(request.user.contains("Task: Turn off Wi-Fi") && request.user.contains("Cell \"Wi-Fi\""))
        // The request's own grammar, not the one for any screen: it names the elements this
        // prompt lists, and nothing this model cannot do.
        let grammar = try #require(request.grammar)
        #expect(grammar.hasPrefix("root ::= ") && grammar.contains("\nelement ::= ") && !grammar.contains("look"))
        #expect(try grammar != actionGbnf() && request.image == nil)
        let again = try await PhoneModels.trialRequest(for: ModelCapabilities(contextTokens: 4_096, supportsVision: false, constrainedDecoding: .gbnfGrammar))
        #expect(again == request, "it is not fixed")
    }

    @Test("shows the reply and the time it took, and gives the model back")
    func reply() async throws {
        let clock = Mutex<ManualClock?>(nil)
        let h = PhoneHarness("try-it") { _ in
            clock.withLock { $0 }?.advance(by: .milliseconds(4_230))
            return #"{"action":"tap","element":2}"#
        }
        defer { h.cleanUp() }
        clock.withLock { $0 = h.clock }
        try await h.install()
        let trial = try await h.models.tryIt(h.settings, isBusy: false) { throw WaitTimeout() }.get()
        #expect(trial.reply == #"{"action":"tap","element":2}"#)
        #expect(trial.milliseconds == 4_230)
        #expect(trial.summary == "Replied in 4.2 s \u{00B7} read 700 tokens, wrote 20")
        #expect(!h.runtime.isInUse("small") && !h.models.isTrying)

        // Behind another app the engine rests in between: that says nothing about the model.
        h.engine.state.withLock { $0.waitedMs = 3_000 }
        #expect(try await h.models.tryIt(h.settings, isBusy: false) { throw WaitTimeout() }.get().milliseconds == 1_230)
        h.engine.state.withLock { $0.waitedMs = 9_000 }
        #expect(try await h.models.tryIt(h.settings, isBusy: false) { throw WaitTimeout() }.get().milliseconds == 0)
    }

    @Test("not while a task runs; a failure is a sentence; a server is asked like any other")
    func others() async throws {
        let h = PhoneHarness("try-it-others")
        defer { h.cleanUp() }
        await h.library.library.start()
        #expect(await h.models.tryIt(h.settings, isBusy: true) { throw WaitTimeout() }
            == .failure(ModelUnavailable("Jarvis is busy. Try the model when no task is running.")))
        #expect(await h.models.tryIt(h.settings, isBusy: false) { throw WaitTimeout() }
            == .failure(ModelUnavailable("No model is installed yet. Choose one in Control, On-device model.")))
        h.settings.modelBackend = .openAICompatible
        let trial = try await h.models.tryIt(h.settings, isBusy: false) { FakeModel { _, _ in "from the server" } }.get()
        #expect(trial.reply == "from the server" && trial.counts == nil && trial.summary == "Replied in 0.0 s")
    }
}

@Suite("Settings: which model")
struct ModelSettingsTests {
    private func decode(_ json: String) throws -> JarvisSettings {
        try JSONDecoder().decode(JarvisSettings.self, from: Data(json.utf8))
    }

    @Test("a fresh install runs on the phone, with nothing chosen; a stored choice stays")
    func defaults() throws {
        #expect(JarvisSettings().modelBackend == .onDevice)
        #expect(JarvisSettings().onDeviceModel == nil)
        #expect(try decode(#"{"model_backend":"openai_compatible"}"#).modelBackend == .openAICompatible)
        #expect(try decode(#"{"model_backend":"apple"}"#).modelBackend == .apple)
        #expect(try decode(#"{"model_backend":"on_device","on_device_model":"qwen"}"#).onDeviceModel == "qwen")
    }

    @Test("the choice survives a round trip")
    func roundTrip() throws {
        var s = JarvisSettings()
        for (backend, id) in [(ModelBackendKind.apple, nil), (.onDevice, "own-0123"), (.openAICompatible, "x")] {
            s.modelBackend = backend
            s.onDeviceModel = id
            #expect(try JSONDecoder().decode(JarvisSettings.self, from: JSONEncoder().encode(s)) == s)
        }
    }

    @Test("a value that cannot be used keeps the text of the screens on the phone, and keeps the rules")
    func tolerant() throws {
        for json in [#"{"model_backend":"quantum"}"#, #"{"model_backend":7}"#, #"{"model_backend":null}"#] {
            #expect(try decode(json).modelBackend == .onDevice, "\(json)")
        }
        let s = try decode(#"{"on_device_model":["a"],"deny_categories":["payment"]}"#)
        #expect(s.onDeviceModel == nil && s.denyCategories == [.payment])
    }
}

@Suite("Apple's model")
struct AppleModelTests {
    @Test("a prompt planned to fill the window fits the model, also when its tokens are short ones")
    func window() throws {
        // 4,096 tokens: what Apple documents for iOS 26. The numbers measured with other
        // models: see `LocalModelCatalogTests.window`.
        let planned = AppleModelProblem.plannedTokens(of: 4_096)
        // In typed steps: as one expression inside #expect, the Mac's compiler gives up on it.
        let prompt: Double = Double(planned) - 256
        let tokens: Double = prompt * 1.2 + 256
        #expect(tokens <= 4_096)
        // The core works with that: its fixed prompt and the reply take a small part of it.
        let request = ModelCapabilities(contextTokens: planned, supportsVision: false, constrainedDecoding: .jsonSchema)
        #expect(try request.modelProfile().contextTokens == planned)
        #expect(try systemPrompt().utf8.count / 3 + 256 < Int(planned) / 2)
    }

    @Test("every reason is one sentence for the owner")
    func words() {
        let all = AppleModelProblem.allCases.map(\.words)
        #expect(Set(all).count == all.count)
        #expect(all.allSatisfy { $0.contains("Apple") && $0.hasSuffix(".") })
    }
}

@Suite("The core's schema for Apple's guided generation")
struct GuidedSchemaTests {
    @Test("every action of the core can be expressed; the thought comes first, then the action")
    func coreSchema() throws {
        guard case .anyOf(let actions) = try GuidedSchema(jsonSchema: try actionJsonSchema()) else {
            Issue.record("not a choice of actions")
            return
        }
        let names = actions.map { action -> String in
            guard case .object(let properties) = action, properties.count >= 2, properties[0].name == "thought",
                  case .constant(let name) = properties[1].schema else { return "?" }
            // Both are required: a thought that may be left out is one a model need not think.
            #expect(!properties[0].isOptional && !properties[1].isOptional && properties[1].name == "action")
            return name
        }
        #expect(names.count == 16 && Set(names).count == 16 && !names.contains("?"))
        let tap = try #require(actions.first { "\($0)".contains("constant(\"tap\")") })
        // Five digits: the core's schema names a largest element number, the same as its
        // grammar and its parser (it had none before).
        #expect(tap == .object([
            .init(name: "thought", schema: .text, isOptional: false),
            .init(name: "action", schema: .constant("tap"), isOptional: false),
            .init(name: "element", schema: .integer(minimum: 1, maximum: 99_999), isOptional: false),
        ]))
        // The fields stand in the order in which the core wrote them, which is the order a model
        // decides in: the field before the text that goes into it, a tool before its arguments.
        let written = try actionJsonSchema().components(separatedBy: #""properties":{"#).dropFirst()
        #expect(written.count == actions.count)
        for (action, text) in zip(actions, written) {
            guard case .object(let properties) = action else { continue }
            let places = try properties.map { try #require(text.range(of: "\"\($0.name)\":"), "\($0.name)").lowerBound }
            #expect(places == places.sorted(), "\(properties.map(\.name))")
        }
        // A tool's arguments have any shape: they are asked for as a text, which the core reads.
        let tool = try #require(actions.first { "\($0)".contains("constant(\"call_tool\")") })
        guard case .object(let properties) = tool else { return }
        #expect(properties.first { $0.name == "args" }?.schema == .text)
        #expect(properties.first { $0.name == "args" }?.note != nil)
    }

    @Test("arguments written as a text reach the tool as an object")
    func argumentsAsText() async throws {
        var h = Harness()
        h.model = FakeModel { _, n in
            n == 1 ? #"{"action":"call_tool","name":"echo","args":"{\"text\":\"hi\"}"}"# : #"{"action":"done","summary":"ok"}"#
        }
        SampleTools.registerEcho(in: h.tools)
        let (_, updates) = try await h.run()
        let results = updates.compactMap { update -> ToolResult? in
            if case .effectCompleted(.callTool, event: .toolResult(let result)) = update { return result }
            return nil
        }
        #expect(results.count == 1 && results.first?.ok == true && results.first?.output == "hi", "\(results)")
    }

    @Test("what has no counterpart is refused, not guessed")
    func notExpressible() {
        let refused = [
            #"{"type":"array","items":{"type":"string"}}"#,
            #"{"type":"string","pattern":"^a$"}"#,
            #"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}"#,
            ##"{"type":"object","properties":{"a":{"$ref":"#/x"}},"additionalProperties":false}"##,
            #"{"const":1}"#, #"{"enum":["a"]}"#, #"{"oneOf":[]}"#, #"{"type":"string","enum":["a",1]}"#, "[]", #"{"type":"object"}"#,
            #"{"type":"object","properties":{"a":{"type":"string"}},"required":["b"],"additionalProperties":false}"#,
        ]
        for text in refused {
            #expect(throws: GuidedSchema.NotExpressible.self, "\(text)") { _ = try GuidedSchema(jsonSchema: text) }
        }
        #expect(throws: ModelError.self) { _ = try GuidedSchema(jsonSchema: "{") }
    }
}

@Suite("Tasks and the model on the phone", .timeLimit(.minutes(1)))
@MainActor
struct ModelTaskTests {
    /// Reads the demo phone's screen like a model and turns Wi-Fi off.
    private nonisolated static let wifiOff: FakeEngine.Answer = { request in
        let screen = PromptScreen(conversation: request.turns.map(\.user) + [request.user])
        if let sw = ElementQuery("Wi-Fi", match: .exact, roles: ["Switch"], isOn: true).find(in: screen) { return tapJSON(sw.index) }
        if let cell = screen.elements.first(where: { $0.role == "Cell" && $0.label.hasPrefix("Wi-Fi") }) { return tapJSON(cell.index) }
        return doneJSON
    }

    /// A live run whose runner is the demo phone and whose model is `h`'s.
    /// Keep the owner: it answers only while it lives.
    private func center(_ h: PhoneHarness, _ phone: DemoPhone,
                        driver: DriverConfiguration = DriverConfiguration()) -> (TaskCenter, ScriptedOwner) {
        let owner = ScriptedOwner(ScriptedOwner.Rules())
        h.settings.runnerKind = .jarvis
        let coordinator = JarvisCoordinator(
            paths: JarvisPaths(directory: h.library.directory), selection: .live, configuration: driver, jarvisRunner: { phone },
            phoneModel: { [models = h.models] settings in try await models.prepare(settings) }
        )
        let center = TaskCenter(coordinator: coordinator, broker: owner.broker, settings: { h.settings }, modelProblem: { h.refusal })
        return (center, owner)
    }

    @Test("a whole task runs with a downloaded model, and the model is given back afterwards")
    func wholeTask() async throws {
        let h = PhoneHarness("task-whole", answer: Self.wifiOff)
        defer { h.cleanUp() }
        try await h.install()
        let phone = DemoPhone()
        let (center, owner) = center(h, phone)
        let task = try center.start("Turn off Wi-Fi").get()
        let outcome = try await value(of: task, "the task")
        withExtendedLifetime(owner) {}
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(phone.page == .wifi(on: false))
        #expect(result.modelCalls >= 2 && h.engine.requests.count == result.modelCalls)
        #expect(h.engine.requests.allSatisfy { $0.grammar != nil }, "a reply was not held to the grammar")
        #expect(h.engine.opens == 1)
        #expect(!h.runtime.isInUse("small"))
        #expect(h.engine.alive == 1, "not kept for the next task")
    }

    @Test("what every reply took comes with the run's events, and stands beside the steps of its record")
    func costs() async throws {
        let h = PhoneHarness("task-costs", answer: Self.wifiOff)
        defer { h.cleanUp() }
        try await h.install()
        let (center, owner) = center(h, DemoPhone()), screen = RunScreen()
        center.observe { if case .session(_, let event) = $0 { screen.apply(event) } }
        guard case .finished(_, let result) = try await value(of: try center.start("Turn off Wi-Fi").get(), "the task") else {
            Issue.record("not started")
            return
        }
        withExtendedLifetime(owner) {}
        // As the engine counts it: 700 tokens of prompt, 600 of them known.
        let one = ModelCost(newTokens: 100, keptTokens: 600, replyTokens: 20, promptMs: 1_000, replyMs: 2_000)
        #expect(screen.live.costs == Array(repeating: one, count: result.modelCalls))
        let beside = screen.log { $0 }.compactMap(\.cost)
        #expect(beside.count >= 2 && beside.dropFirst().reduce(beside[0], +) == screen.live.costs.dropFirst().reduce(one, +))
    }

    @Test("a reply of a model on the phone may take longer than the driver allows others: the engine rests behind another app")
    func slowReplies() async throws {
        // Every reply takes four times what the driver allows a model by itself. (Before, each
        // was given up at that, and the task failed.)
        let allowed = Duration.milliseconds(50)
        let h = PhoneHarness("task-slow") { request in
            usleep(200_000)
            return try Self.wifiOff(request)
        }
        defer { h.cleanUp() }
        try await h.install()
        let phone = DemoPhone()
        let (center, owner) = center(h, phone, driver: DriverConfiguration(inferTimeout: allowed))
        let outcome = try await value(of: try center.start("Turn off Wi-Fi").get(), "the task")
        withExtendedLifetime(owner) {}
        guard case .finished(_, let result) = outcome else {
            Issue.record("not started: \(outcome)")
            return
        }
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(h.engine.state.withLock { $0.stops } == 0 && h.engine.requests.count == result.modelCalls)
        #expect(DriverConfiguration().inferTimeout < LocalModelRuntime.replyLimit)
    }

    @Test("without a model a task is refused before anything happens")
    func refused() async throws {
        let h = PhoneHarness("task-refused")
        defer { h.cleanUp() }
        await h.library.library.start()
        let phone = DemoPhone()
        let (center, _) = center(h, phone)
        var events = 0
        center.observe { _ in events += 1 }
        for origin in [TaskOrigin.owner, .voice, .remote(taskId: 1, deviceId: "d", deviceName: nil)] {
            guard case .failure(let refusal) = center.start("Turn off Wi-Fi", origin: origin) else {
                Issue.record("started without a model")
                return
            }
            #expect(refusal == .modelUnavailable("No model is installed yet. Choose one in Control, On-device model."))
            #expect(refusal.description == "No model is installed yet. Choose one in Control, On-device model.")
        }
        #expect(events == 0 && !center.isBusy && phone.snapshotCount == 0)
        #expect(TaskHistoryStore(fileURL: center.coordinator.paths.history).load().isEmpty)
    }

    @Test("a workflow that would need a model halfway is refused at its start; one without tasks runs")
    func workflows() async throws {
        let h = AppHarness("task-workflows", modelProblem: { "No model is installed yet." })
        defer { h.cleanUp() }
        let mixed = try h.library.save(WorkflowDraft(name: "Mixed", trigger: TriggerDraft(), steps: [
            StepDraft(kind: .notify, text: "starting"), StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
        ], onFailure: .stop))
        guard case .failure(let refusal) = h.runner.start(id: mixed.id) else {
            Issue.record("the workflow started")
            return
        }
        #expect(refusal == .modelUnavailable("No model is installed yet."))
        #expect(h.notifier.posted.withLock { $0 }.isEmpty && !h.center.isBusy)

        let plain = try h.library.save(WorkflowDraft(name: "Plain", trigger: TriggerDraft(), steps: [StepDraft(kind: .notify, text: "hi")],
                                                     onFailure: .stop))
        let task = try h.runner.start(id: plain.id).get()
        #expect(try await value(of: task, "the workflow").status == .succeeded)
        #expect(h.notifier.posted.withLock { $0 } == ["hi"])
    }

    @Test("a schedule that needs a model waits for one inside its window, and holds up no other")
    func scheduleWaits() async throws {
        let model = Mutex<String?>("No model is installed yet.")
        let h = AppHarness("task-schedule", libraryNow: { Date(timeIntervalSince1970: 0) }, modelProblem: { model.withLock { $0 } })
        defer { h.cleanUp() }
        let trigger = TriggerDraft(kind: .schedule, days: Set(WeekdayOption.allCases), hour: 7, minute: 30)
        // Due in the order of their ids: the one that waits comes first.
        let task = try h.library.save(WorkflowDraft(name: "A task", trigger: trigger, steps: [StepDraft(kind: .runTask, text: "Turn off Wi-Fi")],
                                                    onFailure: .stop))
        let plain = try h.library.save(WorkflowDraft(name: "Plain", trigger: trigger, steps: [StepDraft(kind: .notify, text: "hi")], onFailure: .stop))
        #expect(task.id < plain.id)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let day = try #require(calendar.date(from: DateComponents(year: 2026, month: 11, day: 23, hour: 7, minute: 30)))
        func at(_ minute: Int) -> LocalTime { LocalTime(date: day.addingTimeInterval(Double(minute) * 60), calendar: calendar) }
        let scheduler = WorkflowScheduler(library: h.library, stateURL: h.coordinator.paths.workflowSchedule)

        #expect(scheduler.tick(at: at(0), runner: h.runner) == plain.id)
        try await eventually("the plain one") { !h.runner.isRunning }
        #expect(scheduler.tick(at: at(1), runner: h.runner) == nil)
        #expect(scheduler.due(at: at(1)).map(\.workflow.id) == [task.id], "it was counted as run without having run")

        model.withLock { $0 = nil }
        #expect(scheduler.tick(at: at(2), runner: h.runner) == task.id)
        try await eventually("the task") { !h.runner.isRunning }
        #expect(scheduler.due(at: at(3)).isEmpty)
    }

    @Test("a model that does not load is told once, and the phone was not touched")
    func loadFailure() async throws {
        let h = PhoneHarness("task-load-failure")
        defer { h.cleanUp() }
        try await h.install()
        h.engine.state.withLock { $0.openError = .Unsupported(reason: "unknown model architecture: 'x'") }
        let phone = DemoPhone()
        let (center, _) = center(h, phone)
        var notes = 0
        center.observe { if case .session = $0 { notes += 1 } }
        let outcome = try await value(of: try center.start("Turn off Wi-Fi").get(), "the task")
        // The engine's own reason (before: always "a kind of model it does not know", also when
        // the phone was too old).
        #expect(outcome == .notStarted("Jarvis cannot run Small: unknown model architecture: 'x'. Choose another way in Control, On-device model."))
        #expect(h.engine.opens == 1, "it was loaded again and again")
        #expect(notes == 0 && phone.snapshotCount == 0 && phone.commands.isEmpty)
    }

    @Test("Stop while the model is loading ends the task before it began")
    func stopWhileLoading() async throws {
        let h = PhoneHarness("task-stop-loading")
        defer { h.cleanUp() }
        try await h.install()
        let latch = DispatchSemaphore(value: 0)
        h.engine.state.withLock { $0.duringOpen = { latch.wait() } }
        let phone = DemoPhone()
        let (center, _) = center(h, phone)
        let task = try center.start("Turn off Wi-Fi").get()
        try await eventually("the model to load") { h.engine.opens == 1 }
        center.cancelSession()
        // Was `.notStarted` with these words: every view said "Failed", and voice "I could not do
        // that." (ENT-5, docs/reviews/2026-12-24/entrances.md).
        let outcome = try await value(of: task, "the task")
        #expect(outcome == .stoppedBeforeStart)
        #expect(outcome.outcome.status == .cancelled && outcome.outcome.summary == "Stopped before it began.")
        #expect(VoiceService.taskEnd(outcome.outcome) == .stopped)
        #expect(phone.snapshotCount == 0)
        latch.signal()
    }

    @Test("without the models wired in, a live task on the phone's model does not start; a server still does")
    func notWired() async throws {
        let directory = scratchDirectory("task-not-wired")
        defer { try? FileManager.default.removeItem(at: directory) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: directory), selection: .live)
        var settings = JarvisSettings()
        for backend in [ModelBackendKind.onDevice, .apple] {
            settings.modelBackend = backend
            #expect(await coordinator.run(task: "x", settings: settings, human: HumanPromptBroker()) { _ in }
                == .notStarted("This version of Jarvis cannot run models on the phone. Choose a server in Control, On-device model."))
            #expect(throws: ModelBackendFactory.FactoryError.notAServer) {
                _ = try ModelBackendFactory.make(settings: settings, screenshots: ScreenshotStore())
            }
        }
        settings.modelBackend = .openAICompatible
        #expect(try ModelBackendFactory.make(settings: settings, screenshots: ScreenshotStore()) is OpenAICompatibleModel)
    }
}

@Suite("The scripted models of the QA Playground", .timeLimit(.minutes(1)))
@MainActor
struct ScriptedModelsTests {
    private func state(_ models: PhoneModels, _ id: String) -> ModelState? { models.library.items.first { $0.id == id }?.state }

    @Test("both install through the real library, one can be stopped and continued, and Try it answers")
    func install() async throws {
        let directory = scratchDirectory("scripted-models")
        defer { try? FileManager.default.removeItem(at: directory) }
        let models = ScriptedModels.phoneModels(directory: directory, step: .milliseconds(1))
        await models.library.start()
        #expect(models.library.items.map(\.state) == [.notInstalled, .notInstalled])
        #expect(models.library.items.allSatisfy { ModelSize.words($0.entry.bytes) == "1 MB" })

        #expect(await models.library.download("test-model-one") == .started)
        try await eventually("some of it") { if case .downloading(let b, _)? = state(models, "test-model-one") { b > 0 } else { false } }
        models.library.pause("test-model-one")
        guard case .paused? = state(models, "test-model-one") else {
            Issue.record("not paused: \(String(describing: state(models, "test-model-one")))")
            return
        }
        #expect(await models.library.download("test-model-two") == .started)
        try await eventually("the second model") { state(models, "test-model-two") == .installed }
        #expect(await models.library.download("test-model-one") == .started)
        try await eventually("the first model") { state(models, "test-model-one") == .installed }

        var settings = JarvisSettings()
        settings.onDeviceModel = "test-model-two"
        let trial = try await models.tryIt(settings, isBusy: false) { throw WaitTimeout() }.get()
        #expect(trial.reply.contains("\"action\":\"tap\""))
        #expect(await models.library.delete("test-model-two") == nil)
        #expect(state(models, "test-model-two") == .notInstalled)
    }

    @Test("on mobile data the owner is asked; a download that waits for Wi-Fi brings nothing until they agree")
    func mobileData() async throws {
        let directory = scratchDirectory("scripted-mobile")
        defer { try? FileManager.default.removeItem(at: directory) }
        let models = ScriptedModels.phoneModels(directory: directory, network: .limited(.mobileData), step: .milliseconds(1))
        await models.library.start()
        #expect(await models.library.download("test-model-one") == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 1_000_000)))
        #expect(await models.library.downloadOnWiFi("test-model-one") == .started)
        try await eventually("the pieces to be asked for") { models.library.isIdle }
        #expect(models.library.items.first?.waitsFor == .wifi(.mobileData))
        #expect(state(models, "test-model-one") == .downloading(bytes: 0, total: 1_000_000))
        #expect(await models.library.download("test-model-one", useMobileData: true) == .started)
        try await eventually("the model") { state(models, "test-model-one") == .installed }
    }
}
