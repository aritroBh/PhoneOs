import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
import Synchronization
import Testing
@testable import JarvisKit

/// The downloads as the system does them, against a server on this computer. In the app the
/// session is a background one; the delegate, the requests and the events are the same.
@Suite("Model downloads over URLSession")
struct ModelDownloadSessionTests {
    /// A server with one file of 3 MB and a bit, and a session that stores in a folder.
    final class Setup: Sendable {
        let directory: URL
        let files: ModelFiles
        let server: StubHTTPServer
        let session: ModelDownloadSession
        static let content = modelBytes(3_300_000)
        /// A tenth of it, for the tests that also hash the file: that takes most of their time
        /// on Linux, where a debug build of Jarvis's own SHA-256 does it.
        static let small = modelBytes(330_000)

        /// `private`: with what the app sets up for the owner's privacy.
        init(_ name: String, private: Bool = false, answer: @escaping StubHTTPServer.Handler = Setup.withRanges) throws {
            directory = scratchDirectory(name)
            files = ModelFiles(directory: directory.appendingPathComponent("Models", isDirectory: true))
            server = try StubHTTPServer(handler: answer)
            let configuration = URLSessionConfiguration.ephemeral
            if `private` { ModelDownloadSession.keepPrivate(configuration) }
            session = ModelDownloadSession(files: files, configuration: configuration)
        }

        deinit {
            server.stop()
            try? FileManager.default.removeItem(at: directory)
        }

        /// Sends the part that is asked for, like a storage server.
        static let withRanges = ranges(of: content)

        static func ranges(of content: Data) -> StubHTTPServer.Handler {
            { request in
                guard let range = request.headers["range"] else { return .init(status: 200, body: content, contentType: "binary/octet-stream") }
                let ends = range.dropFirst("bytes=".count).split(separator: "-").compactMap { Int($0) }
                guard ends.count == 2, ends[0] <= ends[1], ends[1] < content.count else { return .text("no such range", status: 416) }
                return .init(status: 206, body: content.subdata(in: ends[0]..<ends[1] + 1), contentType: "binary/octet-stream")
            }
        }

        func request(_ index: Int, _ range: Range<Int64>, whole: Bool = false, run: String = "run1") -> ModelPieceRequest {
            ModelPieceRequest(id: ModelPieceID(model: "small", run: run, index: index), url: server.baseURL.appendingPathComponent("small.gguf"),
                              range: range, isWholeFile: whole, mayUseLimitedNetwork: true)
        }

        /// The events up to `count` pieces that have ended, in the order they came.
        func events(untilEnded count: Int) async throws -> [ModelTransferEvent] {
            let stream = session.events()
            return try await value(of: Task {
                var events: [ModelTransferEvent] = []
                var ended = 0
                for await event in stream {
                    events.append(event)
                    if case .received = event { continue }
                    ended += 1
                    if ended == count { break }
                }
                return events
            }, "\(count) pieces to end")
        }

        func stored(_ index: Int, run: String = "run1") -> Data? {
            try? Data(contentsOf: files.piece(ModelPieceID(model: "small", run: run, index: index)))
        }
    }

    @Test("two parts arrive as they were asked for, with their progress")
    func parts() async throws {
        let s = try Setup("download-parts")
        await s.session.start([s.request(0, 0..<2_500_000), s.request(1, 2_500_000..<3_300_000)])
        let events = try await s.events(untilEnded: 2)
        #expect(events.contains(.finished(s.request(0, 0..<1).id, status: 206)))
        #expect(events.contains(.finished(s.request(1, 0..<1).id, status: 206)))
        #expect(s.stored(0) == Setup.content.prefix(2_500_000) && s.stored(1) == Setup.content.suffix(800_000))
        #expect(Set(s.server.requests.compactMap { $0.headers["range"] }) == ["bytes=0-2499999", "bytes=2500000-3299999"])
        #expect(s.server.requests.allSatisfy { $0.headers["accept-encoding"] == "identity" })
        // At most one report per megabyte, growing, none above the piece.
        let progress = events.compactMap { if case .received(let id, let bytes) = $0, id.index == 0 { bytes } else { nil } }
        #expect((1...2).contains(progress.count) && progress == progress.sorted() && progress.allSatisfy { $0 <= 2_500_000 })
    }

    #if canImport(Darwin)
    // On the Mac only, with the networking the iPhone has. (On Linux any redirect ends the
    // process inside FoundationNetworking of Swift 6.2: EasyHandle.swift, line 293.)
    @Test("the catalog's address sends the phone on to a storage server: the range goes along")
    func redirect() async throws {
        let s = try Setup("download-redirect") { request in
            guard request.path.hasPrefix("/storage/") else {
                return .init(status: 302, body: Data(), headers: ["Location": "/storage/small.gguf"])
            }
            return Setup.withRanges(request)
        }
        await s.session.start([s.request(0, 0..<1_000_000)])
        #expect(try await s.events(untilEnded: 1).last == .finished(s.request(0, 0..<1).id, status: 206))
        #expect(s.stored(0) == Setup.content.prefix(1_000_000))
        #expect(s.server.requests.map(\.path) == ["/small.gguf", "/storage/small.gguf"])
    }
    #endif

    /// The library works out what is missing, and a piece may arrive before the order is here.
    /// It is on the disk before the system takes its task off the list.
    @Test("a piece that has arrived since it was asked for is not fetched again")
    func arrivedMeanwhile() async throws {
        let s = try Setup("download-arrived")
        let first = s.request(0, 0..<1_000_000)
        await s.session.start([first])
        _ = try await s.events(untilEnded: 1)
        await s.session.start([first, s.request(1, 1_000_000..<1_200_000)])
        _ = try await s.events(untilEnded: 1)
        #expect(s.server.requests.compactMap { $0.headers["range"] } == ["bytes=0-999999", "bytes=1000000-1199999"])
    }

    @Test("a server that sends the whole file instead of a part is cut off, and nothing of it is kept")
    func rangeIgnored() async throws {
        let s = try Setup("download-ignored") { _ in .init(status: 200, body: Setup.content) }
        await s.session.start([s.request(0, 0..<500_000)])
        #expect(try await s.events(untilEnded: 1).last == .stopped(s.request(0, 0..<1).id, .rangeIgnored))
        #expect(s.stored(0) == nil)
    }

    @Test("an error page is reported with its status, also one that is longer than the piece")
    func errorPages() async throws {
        let s = try Setup("download-errors") { _ in .text(String(repeating: "No. ", count: 100), status: 404) }
        await s.session.start([s.request(0, 0..<500_000)])
        #expect(try await s.events(untilEnded: 1).last == .finished(s.request(0, 0..<1).id, status: 404))

        let long = try Setup("download-long-error") { _ in .text(String(repeating: "No. ", count: 100_000), status: 503) }
        await long.session.start([long.request(0, 0..<1_000)])
        #expect(try await long.events(untilEnded: 1).last == .stopped(long.request(0, 0..<1).id, .server(503)))
    }

    @Test("nobody answering is a lost connection")
    func nobodyThere() async throws {
        let s = try Setup("download-nobody")
        let nobody = try RefusingPort()
        let piece = ModelPieceRequest(id: ModelPieceID(model: "small", run: "run1", index: 0), url: nobody.baseURL.appendingPathComponent("x"),
                                      range: 0..<10, isWholeFile: false, mayUseLimitedNetwork: true)
        await s.session.start([piece])
        #expect(try await s.events(untilEnded: 1).last == .stopped(piece.id, .connectionLost))
    }

    @Test("stopped pieces say nothing more; the same pieces can be asked for again at once")
    func stopAndGoOn() async throws {
        let held = Mutex(true)
        let release = DispatchSemaphore(value: 0)
        let s = try Setup("download-stop") { request in
            // The first answers wait until the test has stopped them (20 s: a test that failed).
            if held.withLock({ $0 }) { _ = release.wait(timeout: .now() + 20) }
            return Setup.withRanges(request)
        }
        defer { for _ in 0..<2 { release.signal() } }
        let pieces = [s.request(0, 0..<1_000_000), s.request(1, 1_000_000..<2_000_000)]
        await s.session.start(pieces)
        #expect(await Set(s.session.running().keys) == Set(pieces.map(\.id)))
        // Asked for again while they run: left alone.
        await s.session.start(pieces)
        try await eventually("both requests") { s.server.requests.count == 2 }
        await s.session.stop(model: "small", run: "another")
        #expect(await s.session.running().count == 2, "another download was stopped")

        held.withLock { $0 = false }
        await s.session.stop(model: "small", run: "run1")
        #expect(await s.session.running().isEmpty)
        await s.session.start(pieces)
        let ends = try await s.events(untilEnded: 2).filter { if case .received = $0 { false } else { true } }
        #expect(Set(ends.map(String.init(describing:))) == Set(pieces.map { String(describing: ModelTransferEvent.finished($0.id, status: 206)) }),
                "a stopped piece was reported")
        #expect(s.server.requests.count == 4 && s.stored(0)?.count == 1_000_000 && s.stored(1)?.count == 1_000_000)
    }

    /// LLM-6. The screen says that the servers learn nothing about the owner. Before, a request also
    /// carried the languages of the phone (here "en", from this computer).
    @Test("a request says who asks and for what, and nothing about the owner")
    func headers() async throws {
        // (This computer's own word for its language is "en" too: that Jarvis says it, and not the
        // system, only the configuration shows.)
        let configuration = URLSessionConfiguration.ephemeral
        ModelDownloadSession.keepPrivate(configuration)
        #expect(configuration.httpAdditionalHeaders as? [String: String] == ["User-Agent": "Jarvis", "Accept-Language": "en"])

        let s = try Setup("download-headers", private: true)
        await s.session.start([s.request(0, 0..<1_000)])
        _ = try await s.events(untilEnded: 1)
        let headers = try #require(s.server.requests.first).headers
        #expect(headers["user-agent"] == "Jarvis" && headers["accept-language"] == "en")
        #expect(headers["range"] == "bytes=0-999" && headers["accept-encoding"] == "identity")
        // What every request has beside these.
        #expect(Set(headers.keys).subtracting(["user-agent", "accept-language", "range", "accept-encoding"])
            .isSubset(of: ["host", "accept", "connection"]), "\(headers)")
    }

    @Test("what is written on a task is read back, and nothing else")
    func labels() {
        let label = ModelDownloadSession.TaskLabel(piece: ModelPieceID(model: "qwen3.5-4b-q4_k_m", run: "1a2b3c4d", index: 12), bytes: 67_108_864)
        #expect(label.text == "qwen3.5-4b-q4_k_m/1a2b3c4d/12 67108864")
        #expect(ModelDownloadSession.TaskLabel(label.text) == label)
        for other in [nil, "", "a/b/0", "a/b/0 ", "a/b/0 0", "a/b/0 -5", "a/b/0 5 6", "../b/0 5", "a/b/x 5"] {
            #expect(ModelDownloadSession.TaskLabel(other) == nil, "\(other ?? "nil")")
        }
    }

    /// The library over real downloads, from the touch to the installed file.
    @MainActor
    private func install(_ s: Setup) async throws -> ModelLibrary {
        let entry = LocalModelEntry(
            id: "small", name: "Small", note: "", url: s.server.baseURL.appendingPathComponent("small.gguf"), bytes: Int64(Setup.small.count),
            sha256: SHA256Stream.hex(of: Setup.small), licence: nil, licenceURL: nil, template: .chatML, contextTokens: 4_096, memoryBytes: 1
        )
        let library = ModelLibrary(files: s.files, catalog: [entry], transfer: s.session, storage: FakeStorage(), network: FakeNetwork(),
                                   pieceBytes: 100_000)
        await library.start()
        #expect(await library.download("small") == .started)
        try await eventually("the model to be installed") { library.items.first?.state == .installed }
        #expect(try Data(contentsOf: s.files.model("small")) == Setup.small)
        return library
    }

    @Test("a whole model over the network, in parts")
    @MainActor
    func wholeModel() async throws {
        let s = try Setup("download-model", answer: Setup.ranges(of: Setup.small))
        _ = try await install(s)
        #expect(s.server.requests.count == 4)
    }

    @Test("a whole model from a server that knows no parts")
    @MainActor
    func wholeModelAtOnce() async throws {
        let s = try Setup("download-model-whole") { _ in .init(status: 200, body: Setup.small) }
        _ = try await install(s)
        #expect(s.server.requests.last?.headers["range"] == nil)
    }
}
