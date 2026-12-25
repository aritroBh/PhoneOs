import Foundation

/// How a chat request asks the server to keep to the format of a reply.
enum ReplyConstraint: Sendable, Equatable {
    /// `response_format` of type `json_schema`.
    case jsonSchema
    /// `response_format` of type `json_object` with the schema beside it: JSON mode, which
    /// some servers (llama-cpp-python) hold to the schema.
    case jsonObject
    /// The GBNF grammar in a top-level `grammar` field.
    case grammar
    /// Nothing: the prompt asks for the format, and the core reads what comes back.
    case none

    /// What a backend with `decoding` asks for first.
    init(_ decoding: ConstrainedDecoding) {
        switch decoding {
        case .jsonSchema: self = .jsonSchema
        case .gbnfGrammar: self = .grammar
        case .none: self = .none
        }
    }

    /// What to ask for after the server refused this one.
    var next: ReplyConstraint {
        self == .jsonSchema ? .jsonObject : .none
    }
}

/// The body of one chat-completions request.
///
/// The core's JSON schema goes into it exactly as the core wrote it. llama.cpp makes the
/// model write its reply in the order in which the schema's keys stand; `JSONValue` sorts
/// keys, and a model held to a sorted schema chooses its action before it has thought.
struct ChatRequest: Sendable, Equatable {
    /// Every field but the reply constraint, `cache_prompt` and the one that asks for no thinking.
    var fields: [String: JSONValue]
    /// The core's schema, checked to be JSON.
    var schema: String?
    /// The core's GBNF grammar.
    var grammar: String?
    /// The name the schema is given in `response_format`.
    var schemaName: String
    /// `response_format.json_schema.strict`.
    var strictSchema: Bool

    /// The constraint this request can carry when `wanted` is asked for: none without the
    /// text it needs.
    func constraint(_ wanted: ReplyConstraint) -> ReplyConstraint {
        switch wanted {
        case .jsonSchema, .jsonObject: schema == nil ? .none : wanted
        case .grammar: grammar == nil ? .none : wanted
        case .none: .none
        }
    }

    /// The JSON to send. `noThinking`: asks for the answer without thinking before it, in the
    /// field that llama.cpp's server, vLLM and SGLang hand to the model's chat template.
    /// llama.cpp lets a model think whenever its template can; the thinking comes before the
    /// JSON, counts towards `max_tokens`, and used all of them up: the answer was empty.
    func encoded(_ wanted: ReplyConstraint, cachePrompt: Bool, noThinking: Bool) throws -> Data {
        var fields = fields
        if cachePrompt { fields["cache_prompt"] = true }
        if noThinking { fields["chat_template_kwargs"] = ["enable_thinking": false] }
        var format: String?
        switch constraint(wanted) {
        case .jsonSchema:
            let name = String(decoding: try JSONValue.string(schemaName).encoded(), as: UTF8.self)
            format = #"{"type":"json_schema","json_schema":{"name":\#(name),"strict":\#(strictSchema),"schema":\#(schema ?? "{}")}}"#
        case .jsonObject:
            format = #"{"type":"json_object","schema":\#(schema ?? "{}")}"#
        case .grammar:
            fields["grammar"] = grammar.map(JSONValue.string)
        case .none:
            break
        }
        var body = try JSONValue.object(fields).encoded()
        if let format {
            // Behind the opening brace; `fields` is never empty, so more fields follow.
            body.insert(contentsOf: Data(#""response_format":\#(format),"#.utf8), at: body.startIndex + 1)
        }
        return body
    }
}

/// Where the endpoints of an OpenAI-compatible server are.
enum ModelEndpoint {
    /// `path` (`/v1/...`) on the server at `base`. People write the address with and without
    /// `/v1`, and some paste the whole chat endpoint; all of them mean the same server.
    static func url(_ base: URL, _ path: String) -> URL {
        guard var parts = URLComponents(url: base, resolvingAgainstBaseURL: true) else { return base }
        var root = parts.percentEncodedPath
        func drop(_ suffix: String) {
            while root.hasSuffix("/") { root.removeLast() }
            if root.lowercased().hasSuffix(suffix) { root.removeLast(suffix.count) }
        }
        drop("/chat/completions")
        if path.hasPrefix("/v1/") { drop("/v1") }
        while root.hasSuffix("/") { root.removeLast() }
        parts.percentEncodedPath = root + (path.hasPrefix("/") ? path : "/" + path)
        return parts.url ?? base
    }
}
