import Foundation
import FoundationModels
import Synchronization
import JarvisCore
import JarvisKit

// Apple's built-in model through the FoundationModels framework (iOS 26). A second choice:
// it is used only when the owner chose it. Mac-only: not compiled on Linux.

/// Whether Apple's model can run, and a provider for one task.
struct AppleModel: AppleModelSource {
    func availability() -> AppleModelAvailability {
        switch SystemLanguageModel.default.availability {
        case .available: .available
        case .unavailable(.deviceNotEligible): .notSupported
        case .unavailable(.appleIntelligenceNotEnabled): .switchedOff
        case .unavailable(.modelNotReady): .notReady
        case .unavailable: .other
        }
    }

    func makeProvider() -> any ModelProvider { AppleModelProvider() }
}

/// `ModelProvider` over Apple's model. The prompt and the screen in it stay on the phone.
///
/// - The core's system prompt becomes the session's instructions. Every request gets a session
///   of its own: a session keeps everything said in it, and the core's prompt already holds
///   what the model has to know.
/// - The reply is held to the core's JSON schema (guided generation) where that can be
///   expressed (`GuidedSchema`); where it cannot, the model writes freely and the core's
///   tolerant parser reads it.
/// - The core plans with less than the model's window (`AppleModelProblem.plannedTokens`).
/// - Apple's safety filter stays as it is.
final class AppleModelProvider: ModelProvider, PromptWarming {
    let capabilities: ModelCapabilities

    private struct State {
        /// A session made ahead for the next request with these instructions.
        var warm: (system: String, session: LanguageModelSession)?
        /// The core sends the same schema with every step: made once. `nil`: it cannot be
        /// expressed, or the system did not take it.
        var schemas: [String: GenerationSchema?] = [:]
    }

    private let state = Mutex(State())

    init() {
        // 4,096 is the smallest there is (iOS 26); a system that is not ready says 0.
        let window = max(SystemLanguageModel.default.contextSize, 4_096)
        capabilities = ModelCapabilities(contextTokens: AppleModelProblem.plannedTokens(of: window),
                                         supportsVision: false, constrainedDecoding: .jsonSchema)
    }

    func warmUp(system: String, force: Bool) async {
        guard force || state.withLock({ $0.warm?.system != system }) else { return }
        let session = LanguageModelSession(instructions: system)
        session.prewarm()
        state.withLock { $0.warm = (system, session) }
    }

    func generate(_ request: ModelRequest) async throws -> String {
        guard request.image == nil else { throw ModelError.visionUnsupported }
        // The likeliest token each time: the same screen gives the same action.
        let options = GenerationOptions(sampling: .greedy, maximumResponseTokens: Int(request.maxTokens))
        if let text = request.jsonSchema, let schema = schema(text) {
            do {
                // The system prompt describes every action already; the schema in the prompt
                // would take the room the screen needs.
                let reply = try await session(request.system).respond(to: request.user, schema: schema, includeSchemaInPrompt: false, options: options)
                return reply.content.jsonString
            } catch where Self.isUnsupportedGuide(error) {
                state.withLock { $0.schemas[text] = .some(nil) }
            } catch {
                throw Self.told(error)
            }
        }
        do {
            return try await session(request.system).respond(to: request.user, options: options).content
        } catch {
            throw Self.told(error)
        }
    }

    private func session(_ system: String) -> LanguageModelSession {
        let warm = state.withLock { s -> LanguageModelSession? in
            guard let warm = s.warm, warm.system == system else { return nil }
            s.warm = nil
            return warm.session
        }
        return warm ?? LanguageModelSession(instructions: system)
    }

    // MARK: - The schema

    private func schema(_ text: String) -> GenerationSchema? {
        if let known = state.withLock({ $0.schemas[text] }) { return known }
        var names = 0
        let made = (try? GuidedSchema(jsonSchema: text)).flatMap { guided in
            try? GenerationSchema(root: Self.dynamic(guided, names: &names), dependencies: [])
        }
        state.withLock { $0.schemas[text] = .some(made) }
        return made
    }

    /// The system's form of `schema`. Every object and every choice in it needs a name that
    /// is used once: they are numbered.
    private static func dynamic(_ schema: GuidedSchema, names: inout Int) -> DynamicGenerationSchema {
        func next(_ what: String) -> String {
            names += 1
            return "\(what)\(names)"
        }
        switch schema {
        case .constant(let text):
            return DynamicGenerationSchema(type: String.self, guides: [.constant(text)])
        case .oneOf(let texts):
            return DynamicGenerationSchema(type: String.self, guides: [.anyOf(texts)])
        case .text:
            return DynamicGenerationSchema(type: String.self)
        case .integer(let minimum, let maximum):
            var guides: [GenerationGuide<Int>] = []
            if let minimum { guides.append(.minimum(minimum)) }
            if let maximum { guides.append(.maximum(maximum)) }
            return DynamicGenerationSchema(type: Int.self, guides: guides)
        case .number(let minimum, let maximum):
            var guides: [GenerationGuide<Double>] = []
            if let minimum { guides.append(.minimum(minimum)) }
            if let maximum { guides.append(.maximum(maximum)) }
            return DynamicGenerationSchema(type: Double.self, guides: guides)
        case .boolean:
            return DynamicGenerationSchema(type: Bool.self)
        case .object(let properties):
            let name = next("Object")
            return DynamicGenerationSchema(name: name, properties: properties.map {
                DynamicGenerationSchema.Property(name: $0.name, description: $0.note, schema: dynamic($0.schema, names: &names), isOptional: $0.isOptional)
            })
        case .anyOf(let choices):
            let name = next("Choice")
            return DynamicGenerationSchema(name: name, anyOf: choices.map { dynamic($0, names: &names) })
        }
    }

    // MARK: - Errors

    // iOS 27 throws `LanguageModelError` (new with its SDK, Swift 6.4) where iOS 26 throws
    // `LanguageModelSession.GenerationError`.

    private static func isUnsupportedGuide(_ error: any Error) -> Bool {
        #if compiler(>=6.4)
        if #available(iOS 27.0, *), let error = error as? LanguageModelError {
            if case .unsupportedGenerationGuide = error { return true }
            return false
        }
        #endif
        if case .unsupportedGuide? = error as? LanguageModelSession.GenerationError { return true }
        return false
    }

    /// The owner's sentence for `error`; a cancelled request stays one.
    private static func told(_ error: any Error) -> any Error {
        if error is CancellationError { return error }
        guard let problem = cause(of: error) else {
            return ModelError.onDevice("Apple's model stopped with an error: \(error.localizedDescription)")
        }
        return ModelError.onDevice(problem.words)
    }

    private static func cause(of error: any Error) -> AppleModelProblem? {
        #if compiler(>=6.4)
        if #available(iOS 27.0, *) {
            if error is SystemLanguageModel.Error { return .missing }
            if let error = error as? LanguageModelError {
                switch error {
                case .contextSizeExceeded: return .tooLong
                case .guardrailViolation: return .filtered
                case .refusal: return .refused
                case .rateLimited: return .tooOften
                case .timeout: return .timedOut
                case .unsupportedLanguageOrLocale: return .language
                default: return nil
                }
            }
        }
        #endif
        guard let error = error as? LanguageModelSession.GenerationError else { return nil }
        switch error {
        case .exceededContextWindowSize: return .tooLong
        case .guardrailViolation: return .filtered
        case .refusal: return .refused
        case .rateLimited: return .tooOften
        case .assetsUnavailable: return .missing
        case .unsupportedLanguageOrLocale: return .language
        case .decodingFailure: return .brokenOff
        case .concurrentRequests: return .busy
        default: return nil
        }
    }
}
