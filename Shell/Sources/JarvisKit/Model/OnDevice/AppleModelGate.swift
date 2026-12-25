import Foundation
import JarvisCore
import Synchronization

/// Stands between Jarvis and Apple's model.
///
/// - **One tiny question before a task.** iOS calls the model available also when no request gets
///   an answer; then the task ends before the phone is touched. The question has a limit of its
///   own, far below that of a step.
/// - **Left alone after "too often".** iOS lets an app that is not in front ask only a few times.
///   After its first refusal nothing more is asked until Jarvis is in front, or was started
///   again: more tries bring more refusals.
/// - **Not when the phone is too hot**, like a model file.
final class AppleModelGate: Sendable {
    /// For the answer to the tiny question. Chosen, not measured.
    static let firstAnswer: Duration = .seconds(15)

    private let source: any AppleModelSource
    private let isTooHot: @Sendable () -> Bool
    /// An injected pause (tests); nil sleeps on the continuous clock.
    private let sleep: (@Sendable (Duration) async throws -> Void)?
    private let resting = Mutex(false)

    init(_ source: any AppleModelSource, isTooHot: @escaping @Sendable () -> Bool,
         sleep: (@Sendable (Duration) async throws -> Void)? = nil) {
        self.source = source
        self.isTooHot = isTooHot
        self.sleep = sleep
    }

    /// iOS has refused because of too many requests, and Jarvis was not in front since.
    var isResting: Bool { resting.withLock { $0 } }

    func cameToFront() { resting.withLock { $0 = false } }

    /// Why nothing is asked now, in the owner's words.
    var refusal: String? { isTooHot() ? TooHot.words : isResting ? AppleModelProblem.tooOften.words : nil }

    func availability() -> AppleModelAvailability { source.availability() }

    /// A provider for one task, once the model has answered. Throws `ModelUnavailable` or
    /// `CancellationError`.
    func provider() async throws -> any ModelProvider {
        let provider = Provider(base: source.makeProvider(), gate: self)
        let question = ModelRequest(system: "Answer with one word.", user: "Say yes.", image: nil, marks: [], maxTokens: 8, grammar: nil,
                                    jsonSchema: nil, kind: .text)
        let answer = FirstAnswer<Void>()
        let asking = Task {
            do {
                _ = try await provider.generate(question)
                answer.give(.success(()))
            } catch {
                answer.give(.failure(error))
            }
        }
        let limit = Task { [sleep] in
            if let sleep { try await sleep(Self.firstAnswer) } else { try await Task.sleep(for: Self.firstAnswer) }
            answer.give(.failure(ModelError.onDevice(AppleModelProblem.timedOut.words)))
        }
        defer {
            asking.cancel()
            limit.cancel()
        }
        do {
            try await withTaskCancellationHandler { try await answer.wait() } onCancel: { answer.give(.failure(CancellationError())) }
        } catch let error as ModelError {
            throw ModelUnavailable(error.description)
        }
        return provider
    }

    /// Apple's model for one task, behind the gate.
    private struct Provider: ModelProvider, PromptWarming {
        let base: any ModelProvider
        let gate: AppleModelGate

        var capabilities: ModelCapabilities { base.capabilities }

        func generate(_ request: ModelRequest) async throws -> String {
            if let refusal = gate.refusal { throw ModelError.onDevice(refusal) }
            do {
                return try await base.generate(request)
            } catch let error as ModelError where error == .onDevice(AppleModelProblem.tooOften.words) {
                gate.resting.withLock { $0 = true }
                throw error
            }
        }

        func warmUp(system: String, force: Bool) async {
            guard gate.refusal == nil, let warming = base as? any PromptWarming else { return }
            await warming.warmUp(system: system, force: force)
        }
    }
}

/// Another model to go on with, offered on the result of a task: when it ended because Apple's gave
/// no reply, or became slow because this phone was short of memory for the one it ran on. Nothing
/// takes over by itself: the owner chooses, and starts the task again.
public struct ModelOffer: Sendable, Equatable {
    /// Above the button.
    public let text: String
    /// The button, which leads to the model screen; nil when there is no other model to offer.
    public let button: String?
}
