import Foundation
import JarvisCore
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Whether chat requests ask the server to keep the prompt prefix in its KV cache.
/// The system prompt is byte-identical at every step and is sent first, so a server that
/// caches the prefix evaluates only the user part per step.
public enum PromptCaching: String, Codable, Sendable, CaseIterable {
    /// Send `"cache_prompt": true`; when the server rejects the field (HTTP 400/422 naming
    /// it), retry that request once without it and stop sending it from this client on.
    case automatic
    /// Always send `"cache_prompt": true`; a server error is reported as it is.
    case on
    /// Never send the field.
    case off
}

/// A model client that can evaluate the fixed system prompt ahead of the first step.
/// Separate from `ModelProvider` so fakes need not implement it.
public protocol PromptWarming: Sendable {
    /// Best-effort prefix warm-up: never throws, never blocks other requests, result
    /// ignored. Once per distinct `system` per client unless `force`.
    func warmUp(system: String, force: Bool) async
}

extension PromptWarming {
    /// `warmUp(system:force:)` without forcing.
    public func warmUp(system: String) async { await warmUp(system: system, force: false) }
}

/// Starts `model`'s warm-up (when it has one) without awaiting it: a detached task whose
/// outcome the caller never sees. Call at task start; it cannot delay or alter the run.
public func startPromptWarmUp(for model: any ModelProvider, system: String) {
    guard let warming = model as? any PromptWarming else { return }
    Task.detached(priority: .utility) { await warming.warmUp(system: system, force: false) }
}

/// `ModelProvider` over an OpenAI-compatible `/v1/chat/completions` endpoint (llama.cpp
/// server, LM Studio, Ollama, vLLM, hosted APIs). The development backend and the
/// reference for on-device backends.
///
/// Request: a system and a user message (the user message becomes text + `image_url` data
/// URL parts when the request has a screenshot), `max_tokens`, `temperature: 0`, and when
/// the core sends a JSON schema and `constrainedDecoding == .jsonSchema`, a
/// `response_format` of type `json_schema`. With `.gbnfGrammar` the GBNF goes in a
/// top-level `grammar` field (a llama.cpp server extension). When the server refuses the
/// format, the request is sent again with less (`json_object` with the schema beside it,
/// then no format), and what worked is kept for this client's later requests. A server that
/// is loading its model or being restarted is asked again after a pause.
public final class OpenAICompatibleModel: ModelProvider, PromptWarming {
    /// Server and model settings.
    public struct Configuration: Sendable {
        /// Server base URL, e.g. `http://127.0.0.1:8080`, with or without `/v1`.
        public var baseURL: URL
        /// Path of the endpoint.
        public var path: String
        /// The `model` field.
        public var model: String
        /// Sent as `Authorization: Bearer …` when set.
        public var apiKey: String?
        /// HTTP timeout in seconds.
        public var timeout: TimeInterval
        /// Sampling temperature (0 for reproducible actions).
        public var temperature: Double
        /// What the model can do; `constrainedDecoding` selects `response_format` or
        /// `grammar`.
        public var capabilities: ModelCapabilities
        /// Name given to the schema in `response_format.json_schema.name`.
        public var schemaName: String
        /// `response_format.json_schema.strict`.
        public var strictSchema: Bool
        /// Whether requests carry `"cache_prompt": true` (llama.cpp's prompt-prefix KV
        /// cache). See `PromptCaching`.
        public var promptCaching: PromptCaching

        /// Settings with development defaults.
        public init(
            baseURL: URL,
            path: String = "/v1/chat/completions",
            model: String,
            apiKey: String? = nil,
            timeout: TimeInterval = 120,
            temperature: Double = 0,
            capabilities: ModelCapabilities = ModelCapabilities(contextTokens: 8_192, supportsVision: false, constrainedDecoding: .jsonSchema),
            schemaName: String = "jarvis_action",
            strictSchema: Bool = false,
            promptCaching: PromptCaching = .automatic
        ) {
            self.baseURL = baseURL
            self.path = path
            self.model = model
            self.apiKey = apiKey
            self.timeout = timeout
            self.temperature = temperature
            self.capabilities = capabilities
            self.schemaName = schemaName
            self.strictSchema = strictSchema
            self.promptCaching = promptCaching
        }
    }

    public var capabilities: ModelCapabilities { configuration.capabilities }

    private let configuration: Configuration
    private let screenshots: ScreenshotStore
    private let annotator: any ScreenshotAnnotator
    private let transport: any HTTPTransport
    private let pause: @Sendable (Duration) async throws -> Void

    /// What this client has learned about its server.
    private struct ServerState {
        /// The server rejected `cache_prompt` (automatic mode only).
        var noCachePrompt = false
        /// The server rejected the field that asks for no thinking.
        var noThinkingField = false
        /// The strongest reply constraint the server has not refused.
        var constraint: ReplyConstraint
        var warmInFlight = false
        var warmedPrompts: Set<Int> = []
    }
    private let server: Mutex<ServerState>

    /// Seconds a warm-up may take.
    static let warmUpTimeout: TimeInterval = 5
    /// The most of an answer that is read. One action is a few hundred characters of JSON; a
    /// server that never stops writing must not take the phone's memory.
    static let maxResponseBytes = 4 * 1_048_576

    /// A client. `screenshots` must be the store the `SessionDriver` writes to. `pause` is for
    /// tests; it waits otherwise.
    public init(
        configuration: Configuration,
        screenshots: ScreenshotStore,
        annotator: any ScreenshotAnnotator = NoAnnotation(),
        transport: (any HTTPTransport)? = nil,
        pause: (@Sendable (Duration) async throws -> Void)? = nil
    ) {
        self.configuration = configuration
        self.screenshots = screenshots
        self.annotator = annotator
        self.pause = pause ?? { try await Task.sleep(for: $0) }
        self.transport = transport ?? URLSessionTransport(timeout: configuration.timeout, maxResponseBytes: Self.maxResponseBytes)
        server = Mutex(ServerState(constraint: ReplyConstraint(configuration.capabilities.constrainedDecoding)))
    }

    /// A refused field costs one more HTTP call, made with the full `configuration.timeout`:
    /// the refusal was an answer, not a timeout. The caller's own deadline (the driver's
    /// per-call timeout) covers `generate` as a whole. Every round but the last gives one
    /// thing up, so there are at most five.
    public func generate(_ request: ModelRequest) async throws -> String {
        let body = try await chatRequest(for: request)
        while true {
            let constraint = body.constraint(server.withLock { $0.constraint })
            let cachePrompt = sendsCachePrompt
            let noThinking = !server.withLock { $0.noThinkingField }
            do {
                return try await post(try body.encoded(constraint, cachePrompt: cachePrompt, noThinking: noThinking),
                                      timeout: configuration.timeout, patient: true)
            } catch let ModelError.httpStatus(code, text) {
                switch Self.refused(code: code, text, constraint: constraint,
                                    cachePrompt: cachePrompt && configuration.promptCaching == .automatic, noThinking: noThinking) {
                case .cachePrompt: server.withLock { $0.noCachePrompt = true }
                case .noThinking: server.withLock { $0.noThinkingField = true }
                case .constraint: server.withLock { $0.constraint = constraint.next }
                case nil: throw ModelError.httpStatus(code, body: text)
                }
            }
        }
    }

    /// A field of a request that a server may not know.
    enum Refused: Equatable {
        case cachePrompt
        case noThinking
        case constraint
    }

    /// Which optional field an error answer is about, if it is about one that was sent
    /// (conservative: any other answer is reported as it is).
    ///
    /// Servers refuse a reply format in their own words, and llama-cpp-python answers 500
    /// for it, so its names count with every error status. An answer that only says there
    /// was a field too many means one that is not in the OpenAI API: `cache_prompt` first,
    /// then the one about thinking, then `grammar`.
    static func refused(code: Int, _ text: String, constraint: ReplyConstraint, cachePrompt: Bool, noThinking: Bool) -> Refused? {
        let t = text.lowercased()
        func says(_ words: String...) -> Bool { words.contains { t.contains($0) } }
        let badRequest = code == 400 || code == 422
        // Named, but the owner wants it sent (`PromptCaching.on`): reported as it is.
        if badRequest, says("cache_prompt") { return cachePrompt ? .cachePrompt : nil }
        if noThinking, code >= 400, says("chat_template_kwargs", "enable_thinking") { return .noThinking }
        if constraint != .none, code >= 400,
           says("response_format", "json_schema", "json schema", "json_object", "grammar") {
            return .constraint
        }
        if badRequest, says("unrecognized", "unknown field", "extra fields", "additional properties") {
            if cachePrompt { return .cachePrompt }
            if noThinking { return .noThinking }
            if constraint == .grammar { return .constraint }
        }
        return nil
    }

    /// Whether the next request carries `cache_prompt`.
    private var sendsCachePrompt: Bool {
        switch configuration.promptCaching {
        case .on: true
        case .off: false
        case .automatic: !server.withLock { $0.noCachePrompt }
        }
    }

    /// How long to wait before the same request is sent again to a server that is not ready,
    /// when `waited` has passed so far; `nil`: the failure is reported.
    ///
    /// llama.cpp's server answers 503 until it has loaded its model, which can take minutes: it
    /// is asked again for two and a half (the driver ends a call after three). A server that is
    /// being restarted has nobody at its address for a moment. The core repeats a failed call
    /// twice, at once, so a server that is switched off is reported after 12 seconds.
    static func pause(_ why: NotReady, waited: Duration) -> Duration? {
        switch why {
        case .loading: waited < .seconds(150) ? (waited < .seconds(6) ? .seconds(2) : .seconds(4)) : nil
        case .noServer: waited < .seconds(4) ? (waited == .zero ? .seconds(1) : .seconds(3)) : nil
        }
    }

    /// Why a server cannot take a request yet.
    enum NotReady: Equatable {
        case loading
        case noServer
    }

    /// Sends `body` and returns the reply. `patient`: a server that is not ready is asked again
    /// (`pause`).
    private func post(_ body: Data, timeout: TimeInterval, patient: Bool) async throws -> String {
        var http = URLRequest(url: ModelEndpoint.url(configuration.baseURL, configuration.path))
        http.httpMethod = "POST"
        http.timeoutInterval = timeout
        http.setValue("application/json", forHTTPHeaderField: "Content-Type")
        http.setValue("application/json", forHTTPHeaderField: "Accept")
        if let key = configuration.apiKey {
            http.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }
        http.httpBody = body
        var waited = Duration.zero
        while true {
            let failure: ModelError
            let notReady: NotReady?
            do {
                let (data, response) = try await transport.send(http)
                if (200..<300).contains(response.statusCode) { return try Self.replyText(data) }
                failure = .httpStatus(response.statusCode, body: data.snippet())
                notReady = response.statusCode == 503 ? .loading : nil
            } catch is CancellationError {
                throw CancellationError()
            } catch let error as ModelError {
                throw error
            } catch let error as HTTPTransportError where error.isAnAnswer {
                throw ModelError.malformedResponse(error.description)
            } catch {
                failure = .transport(String(describing: error))
                notReady = (error as? HTTPTransportError)?.isGone == true ? .noServer : nil
            }
            guard patient, let notReady, let next = Self.pause(notReady, waited: waited) else { throw failure }
            waited += next
            try await pause(next)
        }
    }

    public func warmUp(system: String, force: Bool) async {
        await warmUp(system: system, force: force, timeout: Self.warmUpTimeout)
    }

    /// `timeout` is a parameter for tests.
    func warmUp(system: String, force: Bool, timeout: TimeInterval) async {
        let key = system.hashValue
        let go = server.withLock { s -> Bool in
            if s.warmInFlight || (!force && s.warmedPrompts.contains(key)) { return false }
            s.warmInFlight = true
            s.warmedPrompts.insert(key)
            return true
        }
        guard go else { return }
        let cachePrompt = sendsCachePrompt
        let noThinking = !server.withLock { $0.noThinkingField }
        let body = chatRequest(fields: [
            "model": .string(configuration.model),
            "messages": [
                ["role": "system", "content": .string(system)],
                ["role": "user", "content": "ok"],
            ],
            "max_tokens": 1,
            "temperature": 0,
            "stream": false,
        ])
        // Bounded by its own deadline even when the transport ignores cancellation: the
        // first of {reply, deadline} resumes the waiter and the other is cancelled.
        await Deadline.race(seconds: timeout) { [self] in
            do {
                _ = try await post(try body.encoded(.none, cachePrompt: cachePrompt, noThinking: noThinking), timeout: timeout, patient: false)
            } catch ModelError.httpStatus(let code, let text) {
                switch Self.refused(code: code, text, constraint: .none,
                                    cachePrompt: cachePrompt && configuration.promptCaching == .automatic, noThinking: noThinking) {
                case .cachePrompt: server.withLock { $0.noCachePrompt = true }
                case .noThinking: server.withLock { $0.noThinkingField = true }
                case .constraint, nil: break
                }
            } catch {}
        }
        server.withLock { $0.warmInFlight = false }
    }

    private func chatRequest(fields: [String: JSONValue], schema: String? = nil, grammar: String? = nil) -> ChatRequest {
        ChatRequest(
            fields: fields, schema: schema, grammar: grammar,
            schemaName: configuration.schemaName, strictSchema: configuration.strictSchema
        )
    }

    /// The chat-completions body for `request`.
    private func chatRequest(for request: ModelRequest) async throws -> ChatRequest {
        var userContent: JSONValue = .string(request.user)
        if let image = request.image {
            guard configuration.capabilities.supportsVision else { throw ModelError.visionUnsupported }
            guard let stored = screenshots.screenshot(for: image.id) else { throw ModelError.imageNotFound(image.id) }
            let annotated = request.marks.isEmpty
                ? stored
                : try await annotator.annotate(stored, marks: request.marks)
            let url = "data:\(annotated.mimeType);base64,\(annotated.data.base64EncodedString())"
            userContent = [
                ["type": "text", "text": .string(request.user)],
                ["type": "image_url", "image_url": ["url": .string(url)]],
            ]
        }
        if let schema = request.jsonSchema, configuration.capabilities.constrainedDecoding == .jsonSchema {
            do {
                _ = try JSONValue(parsing: schema)
            } catch {
                throw ModelError.invalidSchema(String(describing: error))
            }
        }
        // The system prompt first, then the conversation so far, each byte for byte as given
        // and as replied, so the server's prefix cache matches all of it at every step.
        var messages: [JSONValue] = [["role": "system", "content": .string(request.system)]]
        for turn in request.turns {
            messages.append(["role": "user", "content": .string(turn.user)])
            messages.append(["role": "assistant", "content": .string(turn.reply)])
        }
        messages.append(["role": "user", "content": userContent])
        return chatRequest(fields: [
            "model": .string(configuration.model),
            "messages": .array(messages),
            "max_tokens": .number(Double(request.maxTokens)),
            "temperature": .number(configuration.temperature),
            "stream": false,
        ], schema: request.jsonSchema, grammar: request.grammar)
    }

    /// `choices[0].message.content` of a response body. An empty one with thinking beside it, or
    /// one the server ended at `max_tokens`, comes back as that thinking in its own marks: the
    /// core then tells a reply that was cut off from one that says nothing.
    static func replyText(_ data: Data) throws -> String {
        guard let json = try? JSONValue(parsing: data), case .object = json else {
            throw ModelError.malformedResponse("not a JSON object: \(data.snippet(120))")
        }
        if let error = json["error"], error != .null {
            throw ModelError.server(error["message"]?.stringValue ?? error.stringValue ?? "unspecified")
        }
        guard let choices = json["choices"]?.arrayValue else {
            throw ModelError.malformedResponse("no choices array")
        }
        guard let first = choices.first else {
            throw ModelError.malformedResponse("empty choices")
        }
        let message = first["message"]
        let said = message?["content"]
        if said == nil || said == .null || said == .string("") {
            // llama.cpp and vLLM name it `reasoning_content`, Ollama and others `reasoning`.
            let thinking = message?["reasoning_content"]?.stringValue ?? message?["reasoning"]?.stringValue ?? ""
            let cutOff = first["finish_reason"] == "length"
            if cutOff || !thinking.isEmpty { return "<think>" + thinking + (cutOff ? "" : "</think>") }
        }
        guard let content = said else {
            throw ModelError.malformedResponse("choices[0].message.content missing")
        }
        switch content {
        case .string(let text):
            return text
        case .array(let parts):
            // Some servers return content parts; join their text.
            let texts = parts.compactMap { $0["text"]?.stringValue }
            guard !texts.isEmpty else { throw ModelError.malformedResponse("content parts without text") }
            return texts.joined()
        default:
            throw ModelError.malformedResponse("content is \(content.typeName)")
        }
    }
}

/// Runs an operation against a deadline and returns at whichever comes first, even when the
/// operation ignores cancellation (it then finishes detached and its result is dropped).
///
/// Through `IORace`, the driver's own race, which compiles under Swift 6.3 on the Mac: a
/// first version with a local `Mutex` captured by two `Task` closures built with Swift 6.4
/// on Linux and failed on the Mac ("passing closure as a 'sending' parameter risks causing
/// data races").
enum Deadline {
    static func race(seconds: TimeInterval, _ operation: @escaping @Sendable () async -> Void) async {
        _ = try? await IORace<Void>().run(kind: .infer, timeout: .seconds(seconds)) {
            await operation()
        }
    }
}
