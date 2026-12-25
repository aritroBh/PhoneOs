import Foundation
import JarvisCore

/// Whether Apple's built-in model can run now.
public enum AppleModelAvailability: Sendable, Equatable {
    case available
    /// This iPhone cannot run Apple Intelligence.
    case notSupported
    /// Apple Intelligence is switched off in Settings.
    case switchedOff
    /// iOS has not finished getting the model.
    case notReady
    /// A reason this version of Jarvis does not know.
    case other

    /// What the model screen shows beside it.
    public var words: String {
        switch self {
        case .available: "Ready. It is part of iOS and needs no download."
        case .notSupported: "This iPhone does not support Apple Intelligence."
        case .switchedOff: "Apple Intelligence is switched off. You can switch it on in iPhone Settings."
        case .notReady: "iOS is still downloading it. Try again later."
        case .other: "iOS does not offer it right now."
        }
    }
}

/// Apple's built-in model. The app's adapter is `App/Jarvis/Platform/AppleModelProvider.swift`.
public protocol AppleModelSource: Sendable {
    func availability() -> AppleModelAvailability
    /// A provider for one task.
    func makeProvider() -> any ModelProvider
}

/// Why Apple's model gave no reply. The app's adapter maps the system's errors to these.
public enum AppleModelProblem: Error, Sendable, Equatable, CaseIterable {
    /// Prompt and reply together are longer than the model can take.
    case tooLong
    /// Apple's safety filter stopped the prompt or the reply.
    case filtered
    case refused
    /// iOS allows an app that is not in front only so many requests.
    case tooOften
    /// The model is not on the phone (yet, or any more).
    case missing
    case language
    /// The reply ended before it was complete.
    case brokenOff
    case timedOut
    case busy

    /// One sentence for the owner.
    public var words: String {
        switch self {
        case .tooLong: "This screen is longer than Apple's model can read at once."
        case .filtered: "Apple's safety filter stopped this step. Another model may do it: choose one in Control, On-device model."
        case .refused: "Apple's model refused to answer."
        case .tooOften: "iOS allows no more requests to Apple's model for now, because Jarvis works behind another app. Try again later, or choose another model in Control, On-device model."
        case .missing: "Apple's model is not on this phone right now. Try again later."
        case .language: "Apple's model does not know the language of this task or screen."
        case .brokenOff: "Apple's model broke off its reply."
        case .timedOut: "Apple's model took too long."
        case .busy: "Apple's model is still busy with another request."
        }
    }

    /// The window the core plans with for a model that holds `size` tokens. The core estimates
    /// tokens, and a text took up to 1.09 times its estimate with other models
    /// (`LocalModelEntry.windowTokens`). Apple publishes no tokenizer, so more is kept free
    /// here: the core is told of four fifths of the room.
    public static func plannedTokens(of size: Int) -> UInt32 { UInt32(clamping: size / 5 * 4) }
}

/// A model that is ready for one task.
public struct PreparedModel: Sendable {
    public let provider: any ModelProvider
    /// The task has ended: a loaded model may be given back.
    public let finish: @Sendable () -> Void
    /// How long one reply may take, when that is more than the driver allows any model.
    public let replyLimit: Duration?

    public init(provider: any ModelProvider, finish: @escaping @Sendable () -> Void = {}, replyLimit: Duration? = nil) {
        self.provider = provider
        self.finish = finish
        self.replyLimit = replyLimit
    }
}

/// What "Try it" showed.
public struct ModelTrial: Sendable, Equatable {
    /// From the request to the whole reply, without the engine's rests (it takes them only
    /// when Jarvis is behind another app).
    public let milliseconds: Int
    /// The reply as the model wrote it.
    public let reply: String
    /// What the engine counted; nil for models that do not say.
    public let counts: Counts?

    public struct Counts: Sendable, Equatable {
        public let promptTokens: Int
        public let replyTokens: Int
    }

    /// `Replied in 4.2 s`.
    public var summary: String {
        let tenths = (max(milliseconds, 0) + 50) / 100
        var text = "Replied in \(tenths / 10).\(tenths % 10) s"
        if let counts { text += " \u{00B7} read \(counts.promptTokens) tokens, wrote \(counts.replyTokens)" }
        return text
    }
}

/// The models that run on this phone, as the rest of Jarvis uses them: says before a task
/// starts whether one can run it, gets it ready, and tries it out.
///
/// The owner's settings decide which way is used. Nothing here picks another way when the
/// chosen one cannot be used: the task is refused with a sentence that says what to do.
@MainActor
public final class PhoneModels {
    public let library: ModelLibrary
    public let runtime: LocalModelRuntime
    private let apple: AppleModelGate?
    private let clock: any MonotonicClock

    /// "Try it" is running.
    public private(set) var isTrying = false

    public convenience init(library: ModelLibrary, runtime: LocalModelRuntime, apple: (any AppleModelSource)? = nil,
                            clock: any MonotonicClock = SystemMonotonicClock()) {
        self.init(library: library, runtime: runtime, apple: apple, clock: clock, appleSleep: nil)
    }

    /// `appleSleep`: a seam for tests (`AppleModelGate`).
    init(library: ModelLibrary, runtime: LocalModelRuntime, apple: (any AppleModelSource)?, clock: any MonotonicClock,
         appleSleep: (@Sendable (Duration) async throws -> Void)?) {
        self.library = library
        self.runtime = runtime
        self.apple = apple.map { AppleModelGate($0, isTooHot: { [runtime] in runtime.isTooHot }, sleep: appleSleep) }
        self.clock = clock
        library.isInUse = { [runtime] in runtime.isInUse($0) }
        library.letGo = { [runtime] in await runtime.letGo($0) }
        library.memoryNeed = { [runtime] in try runtime.memoryNeed(path: $0, options: $1) }
    }

    /// Where the owner finds all of this.
    nonisolated static let place = "Control, On-device model"
    /// A live run without this part wired in.
    nonisolated static let notSetUp = ModelUnavailable("This version of Jarvis cannot run models on the phone. Choose a server in \(place).")

    /// Whether Apple's model can be used, asked now and here: for the moment before a task.
    public var appleAvailability: AppleModelAvailability { apple?.availability() ?? .notSupported }

    /// The same for a screen, asked away from the main thread: the first question loads a part
    /// of iOS and waits for its answer, right when Jarvis comes to the front.
    public func appleAvailabilityForScreen() async -> AppleModelAvailability {
        guard let apple else { return .notSupported }
        return await Task.detached(priority: .userInitiated) { apple.availability() }.value
    }

    /// Why no model file can run in this build or on this phone, whichever it is; nil when
    /// they can.
    public var engineProblem: String? {
        guard runtime.isBuiltIn else { return LocalModelError.NotBuiltIn.words("") }
        return runtime.suitsProcessor ? nil
            : "This iPhone's processor is too old to run a model file; it takes an iPhone 13 or newer. Choose another way in \(Self.place)."
    }

    /// Jarvis is in front: iOS answers for Apple's model again.
    public func cameToFront() { apple?.cameToFront() }

    /// Apple's model is left alone for now (`AppleModelGate`).
    var isAppleResting: Bool { apple?.isResting ?? false }

    // MARK: - Before a task

    /// Why no task can start with `settings`, in one sentence that names what to do; nil when
    /// one can. Quick: it looks at the list, it does not load anything.
    public func refusal(for settings: JarvisSettings) -> String? {
        switch settings.modelBackend {
        case .openAICompatible:
            return nil
        case .apple:
            let availability = appleAvailability
            guard availability != .available else { return apple?.refusal }
            return "Apple's model cannot be used. \(availability.words) Or choose another model in \(Self.place)."
        case .onDevice:
            if let problem = engineProblem ?? library.problem { return problem }
            if let id = settings.onDeviceModel, library.usable(id) != nil {
                guard let item = library.items.first(where: { $0.id == id }), let obstacle = item.obstacle else {
                    return runtime.isTooHot ? TooHot.words : nil
                }
                return "\(item.entry.name) cannot run on this iPhone. \(obstacle) Choose a smaller model in \(Self.place)."
            }
            return notUsable(settings.onDeviceModel)
        }
    }

    /// Why the chosen model file cannot be used.
    private func notUsable(_ id: String?) -> String {
        if let chosen = library.items.first(where: { $0.id == id }) {
            let name = chosen.entry.name
            switch chosen.state {
            case .downloading: return "\(name) is still being downloaded. Try again when it is installed: see \(Self.place)."
            case .checking: return "\(name) is still being checked. Try again in a moment."
            case .paused: return "The download of \(name) is paused. Continue it in \(Self.place)."
            case .failed, .notInstalled, .installed: return "\(name) is not installed. Download it, or choose another model, in \(Self.place)."
            }
        }
        if library.items.contains(where: { $0.state == .installed }) {
            return "No model is chosen. Choose one in \(Self.place)."
        }
        if library.items.contains(where: { if case .downloading = $0.state { true } else { $0.state == .checking } }) {
            return "The model is still being downloaded. Try again when it is installed: see \(Self.place)."
        }
        return "No model is installed yet. Choose one in \(Self.place)."
    }

    /// Gets the chosen model ready for one task: compares its file with the record and loads
    /// it, unless it is loaded already. Throws `ModelUnavailable` or `CancellationError`.
    public func prepare(_ settings: JarvisSettings) async throws -> PreparedModel {
        if let refusal = refusal(for: settings) { throw ModelUnavailable(refusal) }
        switch settings.modelBackend {
        case .apple:
            guard let apple else { throw Self.notSetUp }
            return PreparedModel(provider: try await apple.provider())
        case .onDevice:
            guard let id = settings.onDeviceModel, let model = library.usable(id) else {
                throw ModelUnavailable(notUsable(settings.onDeviceModel))
            }
            do {
                let provider = try await runtime.lend(model)
                return PreparedModel(provider: provider, finish: { provider.finish() }, replyLimit: LocalModelRuntime.replyLimit)
            } catch is WrongModelFile {
                library.removeWrongFile(id)
                throw ModelUnavailable("The file of \(model.entry.name) changed on this phone, so Jarvis deleted it. Get it again in \(Self.place).")
            }
        case .openAICompatible:
            throw Self.notSetUp // `ModelBackendFactory` builds this one
        }
    }

    /// What to offer on the result of `run`: another model, when the one it ran on gave no reply
    /// (Apple's) or was too large for the memory this phone had. `settings`: as they are now. `nil`
    /// when nothing speaks for another model, and once the owner has chosen one.
    public func offer(after run: LiveRun, with settings: JarvisSettings) -> ModelOffer? {
        guard let result = run.result else { return nil }
        guard let id = run.model else { return offerAfterApple(result.outcome.summary, settings) }
        return settings.modelFile == id && MemoryShortage.madeSlow(run.costs) ? offerAfterShortage(of: id) : nil
    }

    /// The task became slow because iOS took parts of the model out of memory. The smallest model is
    /// offered, also when one between the two is installed: counted on a computer, two steps of a
    /// task read 2,603 MB of the file of Qwen3.5 4B (all of it), 2,696 of Gemma 4 E4B (of 4,901) and
    /// 1,224 of Gemma 4 E2B (of 2,483), so from E4B to Qwen3.5 there is nothing to gain.
    private func offerAfterShortage(of id: String) -> ModelOffer? {
        guard let slow = library.items.first(where: { $0.id == id })?.entry else { return nil }
        let why = "This task became slow because this iPhone had too little free memory for \(slow.name)"
        let smaller = library.items.filter { item in
            item.obstacle == nil && item.entry.bytes < slow.bytes && item.entry.memoryBytes < slow.memoryBytes
                && (item.state == .installed || item.entry.url != nil)
        }
        guard let item = smaller.min(by: { $0.entry.bytes < $1.entry.bytes }) else {
            return ModelOffer(text: "\(why), and Jarvis has no smaller model to offer.", button: nil)
        }
        return ModelOffer(text: "\(why). \(item.entry.name) needs less.", button: Self.button(for: item))
    }

    private static func button(for item: ModelItem) -> String {
        switch item.state {
        case .installed: "Choose \(item.entry.name)"
        case .downloading, .checking: "See the download"
        case .notInstalled, .paused, .failed: "Get \(item.entry.name)"
        }
    }

    /// Apple's model gave no reply. (Nil when no other model can run here.)
    private func offerAfterApple(_ summary: String, _ settings: JarvisSettings) -> ModelOffer? {
        guard settings.modelBackend == .apple, engineProblem == nil, library.problem == nil,
              // (The core cuts a long reason off.)
              AppleModelProblem.allCases.contains(where: { summary.contains($0.words.prefix(60)) }) else { return nil }
        let items = library.items.filter { $0.obstacle == nil }
        let here = items.filter { $0.state == .installed }
        if let item = here.first(where: { $0.id == settings.onDeviceModel }) ?? here.first {
            return ModelOffer(text: "\(item.entry.name) is on this iPhone too. Choose it, and start the task again.",
                              button: "Choose \(item.entry.name)")
        }
        if let item = items.first(where: { if case .downloading = $0.state { true } else { $0.state == .checking } }) {
            return ModelOffer(text: "\(item.entry.name) is on its way to this iPhone. Choose it when it is installed, and start the task again.",
                              button: "See the download")
        }
        guard let item = items.first(where: { $0.entry.url != nil }) else { return nil }
        return ModelOffer(text: "\(item.entry.name) can run on this iPhone as well: \(ModelSize.words(item.entry.bytes)) to download.",
                          button: "Get \(item.entry.name)")
    }

    /// The owner's choice changed: a model that is no longer it gives its memory back.
    public func settingsChanged(_ settings: JarvisSettings) {
        runtime.chosen(settings.modelFile)
    }

    // MARK: - The connection tile

    /// The state of the model `settings` choose, for the Apps screen; nil for a server, which
    /// has to be asked over the network.
    public func status(for settings: JarvisSettings) -> ConnectionStatus? {
        guard settings.modelBackend != .openAICompatible else { return nil }
        if let refusal = refusal(for: settings) { return .unreachable(refusal) }
        return .reachable("\(name(for: settings)). Nothing leaves this phone.")
    }

    /// What the owner calls the chosen way.
    public func name(for settings: JarvisSettings) -> String {
        switch settings.modelBackend {
        case .openAICompatible: settings.modelName
        case .apple: "Apple's model"
        case .onDevice: library.items.first { $0.id == settings.onDeviceModel }?.entry.name ?? "No model"
        }
    }

    // MARK: - Try it

    /// The task of the one fixed prompt. It is the first step of a real task, built by the
    /// core over the demo phone's Settings screen; nothing on this phone is read or touched.
    public nonisolated static let trialTask = "Turn off Wi-Fi"

    /// Runs the one fixed prompt with the chosen model. `isBusy`: a task is running.
    public func tryIt(_ settings: JarvisSettings, isBusy: Bool, server: () throws -> any ModelProvider) async -> Result<ModelTrial, ModelUnavailable> {
        guard !isBusy, !isTrying else { return .failure(ModelUnavailable("Jarvis is busy. Try the model when no task is running.")) }
        isTrying = true
        defer { isTrying = false }
        do {
            let prepared = settings.modelBackend == .openAICompatible
                ? PreparedModel(provider: try server()) : try await prepare(settings)
            defer { prepared.finish() }
            let request = try await Self.trialRequest(for: prepared.provider.capabilities)
            let started = clock.nowMs()
            if let local = prepared.provider as? LocalModelProvider {
                let reply = try await local.reply(to: request)
                let took = clock.nowMs() - started
                return .success(ModelTrial(milliseconds: Int(clamping: took - min(reply.waitedMs, took)), reply: reply.text,
                                           counts: .init(promptTokens: Int(reply.promptTokens), replyTokens: Int(reply.replyTokens))))
            }
            let reply = try await prepared.provider.generate(request)
            return .success(ModelTrial(milliseconds: Int(clamping: clock.nowMs() - started), reply: reply, counts: nil))
        } catch let error as ModelUnavailable {
            return .failure(error)
        } catch is CancellationError {
            return .failure(ModelUnavailable("Stopped."))
        } catch {
            return .failure(ModelUnavailable(String(describing: error)))
        }
    }

    /// The model request a real task makes first, over the demo phone's Settings screen.
    nonisolated static func trialRequest(for capabilities: ModelCapabilities) async throws -> ModelRequest {
        let config = try SessionConfigBuilder.make(capabilities: capabilities, knownApps: DemoPhone.knownApps, adjustPolicy: { _ in })
        let session = try JarvisSession(config: config, task: TaskSpec(id: "try-it", text: trialTask), memoryJson: "")
        let screen = try await DemoPhone(delay: .zero).snapshot(includeScreenshot: false)
        var effect = session.step(nowMs: 0, event: .start)
        // Start, look (twice at most: the core may let the screen settle), then ask the model.
        for now in 1...4 {
            if case .infer(let request) = effect { return request }
            effect = session.step(nowMs: UInt64(now), event: screen.event(screenshot: nil))
        }
        throw ModelUnavailable("Jarvis could not make its test prompt.")
    }
}

extension JarvisSettings {
    /// The model file tasks run with; `nil` when they run on Apple's model or on a server.
    public var modelFile: String? { modelBackend == .onDevice ? onDeviceModel : nil }
}
