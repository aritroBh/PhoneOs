import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

private func completion(_ content: JSONValue) -> StubHTTPServer.Response {
    .json(["id": "x", "object": "chat.completion",
           "choices": [["index": 0, "message": ["role": "assistant", "content": content], "finish_reason": "stop"]]])
}

private func request(
    image: ImageRef? = nil,
    kind: RequestKind = .text,
    grammar: String? = nil,
    schema: String? = nil,
    marks: [Mark] = []
) -> ModelRequest {
    ModelRequest(system: "SYSTEM", user: "USER", image: image, marks: marks, maxTokens: 160,
                 grammar: grammar, jsonSchema: schema, kind: kind)
}

private func model(
    _ server: StubHTTPServer,
    store: ScreenshotStore = ScreenshotStore(),
    vision: Bool = false,
    decoding: ConstrainedDecoding = .jsonSchema,
    timeout: TimeInterval = 5,
    apiKey: String? = nil,
    pauses: Pauses = Pauses()
) -> OpenAICompatibleModel {
    OpenAICompatibleModel(
        configuration: .init(
            baseURL: server.baseURL, model: "gemma-test", apiKey: apiKey, timeout: timeout,
            capabilities: ModelCapabilities(contextTokens: 8_192, supportsVision: vision, constrainedDecoding: decoding)
        ),
        screenshots: store,
        pause: { try pauses.add($0) }
    )
}

/// The pauses a client would have made; none of them is waited for.
private final class Pauses: Sendable {
    private let all = Mutex<[Duration]>([])
    private let stopAt: Int?

    /// `stopAt`: the task is stopped during this pause (counted from 1).
    init(stopAt: Int? = nil) { self.stopAt = stopAt }

    var seconds: [Int64] { all.withLock { $0.map(\.components.seconds) } }

    func add(_ pause: Duration) throws {
        let count = all.withLock { $0.append(pause); return $0.count }
        if count == stopAt { throw CancellationError() }
    }
}

@Suite("OpenAICompatibleModel against a stub server", .timeLimit(.minutes(1)))
struct OpenAICompatibleModelTests {
    @Test("text request shape with the core's JSON schema")
    func textRequest() async throws {
        let server = try StubHTTPServer { _ in completion(#"{"action":"done","summary":"ok"}"#) }
        defer { server.stop() }
        let schema = try actionJsonSchema()
        let reply = try await model(server, apiKey: "sk-test").generate(request(grammar: "root ::= x", schema: schema))
        #expect(reply == #"{"action":"done","summary":"ok"}"#)

        let sent = try #require(server.requests.first)
        #expect(sent.method == "POST")
        #expect(sent.path == "/v1/chat/completions")
        #expect(sent.headers["authorization"] == "Bearer sk-test")
        #expect(sent.headers["content-type"] == "application/json")
        let body = try sent.json()
        #expect(body["model"] == "gemma-test")
        #expect(body["max_tokens"] == 160)
        #expect(body["temperature"] == 0)
        #expect(body["stream"] == false)
        #expect(body["messages"] == [
            ["role": "system", "content": "SYSTEM"],
            ["role": "user", "content": "USER"],
        ])
        #expect(body["response_format"]?["type"] == "json_schema")
        #expect(body["response_format"]?["json_schema"]?["name"] == "jarvis_action")
        #expect(body["response_format"]?["json_schema"]?["schema"] == (try JSONValue(parsing: schema)))
        #expect(body["grammar"] == nil, "schema mode sends no grammar")
    }

    @Test("what was said before goes along, word for word and in order, before the new user part")
    func conversation() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        var asked = request()
        asked.turns = [
            ChatTurn(user: "first\n<<<SCREEN_DATA>>>", reply: #"{"action":"tap", "element":3}"#),
            ChatTurn(user: "second", reply: "  not JSON\n"),
        ]
        _ = try await model(server).generate(asked)
        let body = try #require(try server.requests.first?.json())
        #expect(body["messages"] == [
            ["role": "system", "content": "SYSTEM"],
            ["role": "user", "content": "first\n<<<SCREEN_DATA>>>"],
            ["role": "assistant", "content": #"{"action":"tap", "element":3}"#],
            ["role": "user", "content": "second"],
            ["role": "assistant", "content": "  not JSON\n"],
            ["role": "user", "content": "USER"],
        ])
    }

    /// llama.cpp makes a model write its reply in the order in which the schema's keys stand,
    /// so the server must get the core's own text. A copy with sorted keys makes the model
    /// choose its action before it has thought.
    @Test("the core's schema is sent exactly as the core wrote it")
    func schemaTextUnchanged() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        let schema = try actionJsonSchema()
        _ = try await model(server).generate(request(schema: schema))
        let sent = try #require(server.requests.first)
        #expect(String(decoding: sent.body, as: UTF8.self).contains(schema))
        // A key order no sorting would give.
        let own = #"{"type":"object","properties":{"z":{"type":"string"},"a":{"type":"integer"}},"required":["z","a"]}"#
        _ = try await model(server).generate(request(schema: own))
        #expect(String(decoding: try #require(server.requests.last).body, as: UTF8.self).contains(own))
    }

    @Test("no schema in the request, no response_format")
    func noSchema() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        _ = try await model(server).generate(request())
        let body = try #require(try server.requests.first?.json())
        #expect(body["response_format"] == nil)
        #expect(body["grammar"] == nil)
        #expect(server.requests.first?.headers["authorization"] == nil)
    }

    @Test("GBNF mode passes the grammar through")
    func grammarMode() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        let gbnf = try actionGbnf()
        _ = try await model(server, decoding: .gbnfGrammar).generate(request(grammar: gbnf, schema: "{}"))
        let body = try #require(try server.requests.first?.json())
        #expect(body["grammar"] == .string(gbnf))
        #expect(body["response_format"] == nil)
    }

    @Test("vision request carries the stored screenshot as a data URL")
    func visionRequest() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        let store = ScreenshotStore()
        let bytes = Data([0xFF, 0xD8, 0xFF, 0x01, 0x02])
        let ref = store.store(CapturedScreenshot(data: bytes, mimeType: "image/jpeg", pixelWidth: 10, pixelHeight: 20))
        _ = try await model(server, store: store, vision: true).generate(request(image: ref, kind: .vision))
        let body = try #require(try server.requests.first?.json())
        let user = try #require(body["messages"]?.arrayValue?.last)
        #expect(user["content"] == [
            ["type": "text", "text": "USER"],
            ["type": "image_url", "image_url": ["url": .string("data:image/jpeg;base64,\(bytes.base64EncodedString())")]],
        ])
    }

    @Test("missing image and no vision are typed errors, sent nowhere")
    func imageErrors() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        let ghost = ImageRef(id: "shot-404", width: 1, height: 1)
        await #expect(throws: ModelError.imageNotFound("shot-404")) {
            _ = try await model(server, vision: true).generate(request(image: ghost, kind: .vision))
        }
        await #expect(throws: ModelError.visionUnsupported) {
            _ = try await model(server, vision: false).generate(request(image: ghost, kind: .vision))
        }
        #expect(server.requests.isEmpty)
    }

    @Test("non-2xx, error objects and malformed bodies are typed errors")
    func responseErrors() async throws {
        let cases: [(StubHTTPServer.Response, ModelError)] = [
            (.text("overloaded", status: 503), .httpStatus(503, body: "overloaded")),
            (.text("not json"), .malformedResponse("not a JSON object: not json")),
            (.json(["error": ["message": "model not loaded"]]), .server("model not loaded")),
            (.json(["choices": []]), .malformedResponse("empty choices")),
            (.json(["object": "x"]), .malformedResponse("no choices array")),
            (.json(["choices": [["message": ["role": "assistant"]]]]), .malformedResponse("choices[0].message.content missing")),
            (completion(.null), .malformedResponse("content is null")),
        ]
        for (response, expected) in cases {
            let server = try StubHTTPServer { _ in response }
            await #expect(throws: expected) {
                _ = try await model(server).generate(request())
            }
            server.stop()
        }
    }

    @Test("content parts are joined")
    func contentParts() async throws {
        let server = try StubHTTPServer { _ in completion([["type": "text", "text": "{\"a\":"], ["type": "text", "text": "1}"]]) }
        defer { server.stop() }
        #expect(try await model(server).generate(request()) == "{\"a\":1}")
    }

    @Test("an invalid schema is a typed error")
    func invalidSchema() async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        await #expect {
            _ = try await model(server).generate(request(schema: "{not json"))
        } throws: { error in
            if case ModelError.invalidSchema = error { return true }
            return false
        }
    }

    @Test("a server that does not answer times out")
    func timeout() async throws {
        // No reply until the test is over: only the timeout can end the request.
        let held = DispatchSemaphore(value: 0)
        defer { held.signal() }
        let server = try StubHTTPServer { _ in
            held.wait()
            return .json(["choices": []])
        }
        defer { server.stop() }
        await #expect {
            _ = try await model(server, timeout: 0.3).generate(request())
        } throws: { error in
            if case ModelError.transport = error { return true }
            return false
        }
    }

    // What llama-cpp-python 0.3.37 answered in the model evaluation (docs/MODEL-EVAL.md).
    private static let noJsonSchema = "[{'type': 'literal_error', 'loc': ('body', 'response_format', 'type'), 'msg': \"Input should be 'text' or 'json_object'\"}]"

    /// The response format of a request, or `none`.
    private static func format(_ request: StubHTTPServer.Request) -> String {
        (try? request.json())?["response_format"]?["type"]?.stringValue ?? "none"
    }

    @Test("a server that does not know json_schema gets json_object with the schema, and stays on it")
    func fallsBackToJsonObject() async throws {
        let server = try StubHTTPServer { r in
            Self.format(r) == "json_schema" ? .text(Self.noJsonSchema, status: 500) : completion("reply")
        }
        defer { server.stop() }
        let schema = try actionJsonSchema()
        let client = model(server)
        #expect(try await client.generate(request(schema: schema)) == "reply")
        #expect(server.requests.map(Self.format) == ["json_schema", "json_object"])
        #expect(String(decoding: server.requests[1].body, as: UTF8.self).contains(#""schema":"# + schema))
        #expect(try server.requests[1].json()["messages"] == server.requests[0].json()["messages"])
        #expect(try await client.generate(request(schema: schema)) == "reply")
        #expect(server.requests.map(Self.format) == ["json_schema", "json_object", "json_object"])
    }

    @Test("a server that knows no response format is asked without one")
    func fallsBackToNoFormat() async throws {
        let server = try StubHTTPServer { r in
            Self.format(r) == "none" ? completion("reply") : .text("response_format is not supported by this model", status: 400)
        }
        defer { server.stop() }
        let client = model(server)
        #expect(try await client.generate(request(schema: "{}")) == "reply")
        #expect(server.requests.map(Self.format) == ["json_schema", "json_object", "none"])
        #expect(try await client.generate(request(schema: "{}")) == "reply")
        #expect(server.requests.count == 4)
    }

    @Test("a server that cannot use the grammar is asked without one")
    func fallsBackFromGrammar() async throws {
        let server = try StubHTTPServer { r in
            (try? r.json())?["grammar"] == nil ? completion("reply") : .text("failed to parse grammar", status: 400)
        }
        defer { server.stop() }
        let client = model(server, decoding: .gbnfGrammar)
        #expect(try await client.generate(request(grammar: "root ::= x")) == "reply")
        #expect(try await client.generate(request(grammar: "root ::= x")) == "reply")
        #expect(server.requests.count == 3)
    }

    @Test("a server that only says there are extra fields gets none that is not in the OpenAI API, one less each time")
    func fallsBackFromUnnamedExtraFields() async throws {
        let server = try StubHTTPServer { r in
            let body = try? r.json()
            return body?["grammar"] == nil && body?["cache_prompt"] == nil
                ? completion("reply") : .text("Extra fields not permitted", status: 422)
        }
        defer { server.stop() }
        let client = model(server, decoding: .gbnfGrammar)
        #expect(try await client.generate(request(grammar: "root ::= x")) == "reply")
        let sent = try server.requests.map { r in
            let body = try r.json()
            return ["cache_prompt", "chat_template_kwargs", "grammar"].filter { body[$0] != nil }
        }
        #expect(sent == [["cache_prompt", "chat_template_kwargs", "grammar"], ["chat_template_kwargs", "grammar"], ["grammar"], []])
        // What was learned holds for the next request.
        #expect(try await client.generate(request(grammar: "root ::= x")) == "reply")
        #expect(server.requests.count == 5)
    }

    @Test("a server that knows neither cache_prompt nor json_schema is asked without both")
    func dropsBoth() async throws {
        let server = try StubHTTPServer { r in
            if (try? r.json())?["cache_prompt"] != nil { return .text("Unrecognized request argument: cache_prompt", status: 400) }
            return Self.format(r) == "json_schema" ? .text(Self.noJsonSchema, status: 500) : completion("reply")
        }
        defer { server.stop() }
        #expect(try await model(server).generate(request(schema: "{}")) == "reply")
        #expect(server.requests.map(Self.format) == ["json_schema", "json_schema", "json_object"])
    }

    @Test("an error that does not name the format is reported at once")
    func unrelatedErrorIsNotRetried() async throws {
        let server = try StubHTTPServer { _ in .text("out of memory", status: 500) }
        defer { server.stop() }
        let pauses = Pauses()
        await #expect(throws: ModelError.httpStatus(500, body: "out of memory")) {
            _ = try await model(server, pauses: pauses).generate(request(schema: "{}"))
        }
        #expect(server.requests.count == 1 && pauses.seconds.isEmpty)
    }

    /// MODEL-15 (review of 2026-12-24): the core's two repeats came at once, so a server that
    /// was loading its model ended the task within a second.
    @Test("a server that is loading its model is asked again, for a while")
    func loadingServer() async throws {
        let left = Mutex(5)
        let server = try StubHTTPServer { _ in
            let ready = left.withLock { n in n -= 1; return n < 0 }
            return ready ? completion("reply") : .text("Loading model", status: 503)
        }
        defer { server.stop() }
        let pauses = Pauses()
        #expect(try await model(server, pauses: pauses).generate(request()) == "reply")
        #expect(pauses.seconds == [2, 2, 2, 4, 4])

        left.withLock { $0 = .max }
        let long = Pauses()
        await #expect(throws: ModelError.httpStatus(503, body: "Loading model")) {
            _ = try await model(server, pauses: long).generate(request())
        }
        #expect((150..<180).contains(long.seconds.reduce(0, +)), "the driver ends a call after 180 s")

        // Stop during a pause ends the call.
        await #expect(throws: CancellationError.self) {
            _ = try await model(server, pauses: Pauses(stopAt: 2)).generate(request())
        }
    }

    @Test("a server that starts again is asked twice more, then reported")
    func restartedServer() async throws {
        /// Refuses the first `refused` requests like an address with nobody at it.
        final class Restarting: HTTPTransport {
            let left: Mutex<Int>
            init(refused: Int) { left = Mutex(refused) }
            func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
                if left.withLock({ n in n -= 1; return n >= 0 }) { throw HTTPTransportError.gone("nothing answers at 127.0.0.1:8080") }
                let url = try #require(request.url)
                let response = try #require(HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil))
                return (completion("reply").body, response)
            }
        }
        for (refused, waited) in [(1, [1]), (2, [1, 3]), (3, [1, 3])] as [(Int, [Int64])] {
            let pauses = Pauses()
            let url = try #require(URL(string: "http://127.0.0.1:8080"))
            let client = OpenAICompatibleModel(configuration: .init(baseURL: url, model: "m"), screenshots: ScreenshotStore(),
                                               transport: Restarting(refused: refused), pause: { try pauses.add($0) })
            if refused < 3 {
                #expect(try await client.generate(request()) == "reply")
            } else {
                await #expect(throws: ModelError.transport("nothing answers at 127.0.0.1:8080")) { _ = try await client.generate(request()) }
            }
            #expect(pauses.seconds == waited)
        }
    }

    /// MODEL-11 (review of 2026-12-24): llama.cpp lets a model think whenever its template can;
    /// the thinking used up the reply's tokens, the answer was empty, and every task failed.
    @Test("a model is asked not to think; a server that does not know the field is asked without it")
    func noThinking() async throws {
        let field: JSONValue = ["enable_thinking": false]
        let knows = try StubHTTPServer { _ in completion("reply") }
        defer { knows.stop() }
        let client = model(knows)
        _ = try await client.generate(request())
        await client.warmUp(system: "SYSTEM")
        #expect(try knows.requests.map { try $0.json()["chat_template_kwargs"] } == [field, field])

        let refuses = try StubHTTPServer { r in
            (try? r.json())?["chat_template_kwargs"] == nil
                ? completion("reply") : .text("Unrecognized request argument supplied: chat_template_kwargs", status: 400)
        }
        defer { refuses.stop() }
        let other = model(refuses)
        #expect(try await other.generate(request()) == "reply")
        #expect(try await other.generate(request()) == "reply")
        #expect(refuses.requests.count == 3, "refused once, not asked for again")
    }

    @Test("thinking that used up the reply is told from an answer that is empty")
    func thinkingOnly() async throws {
        func answer(_ message: JSONValue, _ finish: String) -> StubHTTPServer.Response {
            .json(["choices": [["index": 0, "message": message, "finish_reason": .string(finish)]]])
        }
        let thinking = "The owner wants Wi-Fi off, so I could tap(3) and"
        let cases: [(StubHTTPServer.Response, String)] = [
            (answer(["content": "", "reasoning_content": .string(thinking)], "length"), "<think>" + thinking),
            (answer(["content": .null, "reasoning_content": .string(thinking)], "length"), "<think>" + thinking),
            (answer(["content": .null, "reasoning": .string(thinking)], "stop"), "<think>" + thinking + "</think>"),
            (answer(["content": .null], "length"), "<think>"),
            (answer(["content": ""], "stop"), ""),
            (answer(["content": "{\"a\":1}", "reasoning_content": .string(thinking)], "stop"), "{\"a\":1}"),
        ]
        for (response, expected) in cases {
            let server = try StubHTTPServer { _ in response }
            #expect(try await model(server).generate(request()) == expected)
            server.stop()
        }
    }

    @Test("a base URL is the same server with and without /v1", arguments: [
        ("", "/v1/chat/completions"), ("/", "/v1/chat/completions"),
        ("/v1", "/v1/chat/completions"), ("/v1/", "/v1/chat/completions"),
        ("/v1/chat/completions", "/v1/chat/completions"),
        ("/llm", "/llm/v1/chat/completions"), ("/llm/v1", "/llm/v1/chat/completions"),
    ])
    func baseURLForms(suffix: String, path: String) async throws {
        let server = try StubHTTPServer { _ in completion("x") }
        defer { server.stop() }
        let url = try #require(URL(string: server.baseURL.absoluteString + suffix))
        let client = OpenAICompatibleModel(configuration: .init(baseURL: url, model: "m"), screenshots: ScreenshotStore())
        _ = try await client.generate(request())
        #expect(server.requests.first?.path == path)
    }

    @Test("capabilities fill the core's model profile from its defaults")
    func capabilitiesProfile() throws {
        let caps = ModelCapabilities(contextTokens: 32_000, supportsVision: true, constrainedDecoding: .gbnfGrammar)
        let profile = try caps.modelProfile()
        #expect(profile.contextTokens == 32_000)
        #expect(profile.supportsVision)
        #expect(profile.supportsGrammar)
        #expect(try ModelCapabilities(contextTokens: 1, supportsVision: false).modelProfile().supportsGrammar == false)
    }
}
