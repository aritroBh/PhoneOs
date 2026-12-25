import Foundation
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// One HTTP exchange. The seam between the runner/model clients and the network, so tests
/// and alternative stacks can replace `URLSession`.
public protocol HTTPTransport: Sendable {
    /// Sends `request` and returns the complete body and the HTTP response. Throws for
    /// transport failures (no connection, timeout, cancelled); any HTTP status is returned.
    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse)
}

/// Errors of `URLSessionTransport`. The descriptions are short and plain: they reach the owner
/// ("Could not read the screen …: runner unreachable: nothing answers at 127.0.0.1:8300").
public enum HTTPTransportError: Error, Equatable, Sendable, CustomStringConvertible {
    /// The response was not an HTTP response.
    case notHTTP
    /// The answer is longer than the transport takes (`limit` bytes); the rest was not read.
    case tooLarge(limit: Int)
    /// The request did not complete; the message says why.
    case failed(String)
    /// Nobody is at the address, or the connection broke off: the other end may be starting
    /// again.
    case gone(String)

    public var description: String {
        switch self {
        case .notHTTP: "the answer is not HTTP"
        case .tooLarge(let limit): "the answer is larger than \(limit / 1_048_576) MB"
        case .failed(let why), .gone(let why): why
        }
    }

    /// Something did answer, only not in a way that can be used ("unreachable" would mislead).
    var isAnAnswer: Bool {
        switch self {
        case .notHTTP, .tooLarge: true
        case .failed, .gone: false
        }
    }

    var isGone: Bool {
        if case .gone = self { true } else { false }
    }
}

/// `HTTPTransport` over a `URLSession` (FoundationNetworking on Linux). An answer longer than
/// `maxResponseBytes` is cut off while it arrives and is an error: `URLSession` on its own
/// keeps whatever it is sent, and a runner or model server that never stops would take the
/// phone's memory, and with it the app in the middle of a task.
public struct URLSessionTransport: HTTPTransport {
    /// Enough for a full-resolution PNG screenshot in base64 (about 14 MB on the largest
    /// iPhone) and far more than any screen's text.
    public static let defaultMaxResponseBytes = 32 * 1_048_576

    private let owner: SessionOwner

    /// Uses an ephemeral session (no cookies, no cache) whose request timeout is `timeout`
    /// seconds.
    public init(timeout: TimeInterval = 30, maxResponseBytes: Int = URLSessionTransport.defaultMaxResponseBytes) {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = timeout
        configuration.timeoutIntervalForResource = timeout
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.urlCache = nil
        configuration.httpCookieStorage = nil
        owner = SessionOwner(configuration, maxResponseBytes: maxResponseBytes)
    }

    public func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        try Task.checkCancellation()
        let task = owner.session.dataTask(with: request)
        let exchange = Exchange(address: Self.address(of: request.url), limit: owner.maxResponseBytes)
        owner.collector.add(exchange, for: task.taskIdentifier)
        defer { owner.collector.remove(task.taskIdentifier) }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                exchange.await(continuation)
                task.resume()
            }
        } onCancel: {
            exchange.finish(.failure(CancellationError()))
            task.cancel()
        }
    }

    /// `host:port`, for the sentence "nothing answers at …".
    private static func address(of url: URL?) -> String {
        guard let url, let host = url.host else { return "the address" }
        return url.port.map { "\(host):\($0)" } ?? host
    }

    /// Ends the session with the transport: a `URLSession` keeps its delegate, and itself,
    /// until it is told to go.
    private final class SessionOwner: Sendable {
        let session: URLSession
        let collector = Collector()
        let maxResponseBytes: Int

        init(_ configuration: URLSessionConfiguration, maxResponseBytes: Int) {
            session = URLSession(configuration: configuration, delegate: collector, delegateQueue: nil)
            self.maxResponseBytes = maxResponseBytes
        }

        deinit { session.finishTasksAndInvalidate() }
    }

    /// One request's answer while it arrives. Whoever ends it first (the last byte, an error,
    /// the limit, a cancelled caller) decides; the rest is ignored.
    private final class Exchange: Sendable {
        typealias Answer = Result<(Data, HTTPURLResponse), any Error>

        private struct State {
            var body = Data()
            var continuation: CheckedContinuation<(Data, HTTPURLResponse), any Error>?
            var answer: Answer?
        }

        let address: String
        let limit: Int
        private let state = Mutex(State())

        init(address: String, limit: Int) {
            self.address = address
            self.limit = limit
        }

        func await(_ continuation: CheckedContinuation<(Data, HTTPURLResponse), any Error>) {
            let answer = state.withLock { s -> Answer? in
                if s.answer == nil { s.continuation = continuation }
                return s.answer
            }
            if let answer { continuation.resume(with: answer) }
        }

        func finish(_ answer: Answer) {
            let waiting = state.withLock { s -> CheckedContinuation<(Data, HTTPURLResponse), any Error>? in
                guard s.answer == nil else { return nil }
                s.answer = answer
                s.body = Data()
                defer { s.continuation = nil }
                return s.continuation
            }
            waiting?.resume(with: answer)
        }

        /// Whether `count` announced or received bytes fit; ends the exchange when not.
        func fits(_ count: Int64) -> Bool {
            if count <= Int64(limit) { return true }
            finish(.failure(HTTPTransportError.tooLarge(limit: limit)))
            return false
        }

        /// Keeps `bytes`; `false` when the exchange is over and the transfer should stop.
        func append(_ bytes: Data) -> Bool {
            let total = state.withLock { s -> Int? in
                guard s.answer == nil else { return nil }
                guard s.body.count + bytes.count <= limit else { return s.body.count + bytes.count }
                s.body.append(bytes)
                return s.body.count
            }
            return total.map { fits(Int64($0)) } ?? false
        }

        func complete(_ response: URLResponse?) {
            guard let http = response as? HTTPURLResponse, Self.hasHeader(http) else {
                return finish(.failure(HTTPTransportError.notHTTP))
            }
            finish(.success((state.withLock { $0.body }, http)))
        }

        /// Apple's URLSession takes any bytes for an HTTP/0.9 answer: status 200 and no header but
        /// the `Date` and `Max-Age` it puts there itself (macOS 26, run 51686808243). Every runner
        /// and model server sends more, at least the length of its answer or its kind.
        private static func hasHeader(_ response: HTTPURLResponse) -> Bool {
            response.allHeaderFields.keys.contains { !["date", "max-age"].contains("\($0)".lowercased()) }
        }
    }

    /// The session's delegate: hands each task's bytes to its `Exchange`.
    private final class Collector: NSObject, URLSessionDataDelegate, Sendable {
        private let exchanges = Mutex<[Int: Exchange]>([:])

        func add(_ exchange: Exchange, for task: Int) {
            exchanges.withLock { $0[task] = exchange }
        }

        func remove(_ task: Int) {
            exchanges.withLock { $0[task] = nil }
        }

        private func exchange(of task: URLSessionTask) -> Exchange? {
            exchanges.withLock { $0[task.taskIdentifier] }
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                        completionHandler: @escaping @Sendable (URLSession.ResponseDisposition) -> Void) {
            // The announced length (-1 when unknown): nothing of an answer that is too long is read.
            let go = exchange(of: dataTask)?.fits(response.expectedContentLength) ?? false
            completionHandler(go ? .allow : .cancel)
            // FoundationNetworking does not act on `.cancel` here.
            if !go { dataTask.cancel() }
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            if exchange(of: dataTask)?.append(data) != true { dataTask.cancel() }
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
            guard let exchange = exchange(of: task) else { return }
            if let error {
                let why = URLSessionTransport.words(for: error, at: exchange.address)
                let code = (error as? URLError)?.code
                let gone = code == .cannotConnectToHost || code == .networkConnectionLost
                exchange.finish(.failure(gone ? HTTPTransportError.gone(why) : .failed(why)))
            } else {
                exchange.complete(task.response)
            }
        }
    }

    /// Why a request failed, in a few plain words (`String(describing:)` of these errors is a
    /// dump of error domains and keys; the system's own sentences differ by platform).
    static func words(for error: any Error, at address: String) -> String {
        switch (error as? URLError)?.code {
        case .cannotConnectToHost?, .cannotFindHost?, .dnsLookupFailed?: "nothing answers at \(address)"
        case .timedOut?: "no answer from \(address) in time"
        case .networkConnectionLost?: "the connection to \(address) broke off"
        // What iOS answers when the owner refused the local network, too (TN3179).
        case .notConnectedToInternet? where LocalNetwork.has("http://\(address)"):
            "this phone has no network, or it does not let Jarvis into yours: Settings > Privacy & Security > Local Network"
        case .notConnectedToInternet?, .dataNotAllowed?, .internationalRoamingOff?: "this phone has no network"
        case .appTransportSecurityRequiresSecureConnection?: "iOS allows only https for \(address)"
        case .badServerResponse?, .cannotParseResponse?, .zeroByteResource?: "what answers at \(address) does not speak HTTP"
        default: error.localizedDescription
        }
    }
}

extension Data {
    /// The first `limit` bytes as (lossy) UTF-8, for error messages.
    func snippet(_ limit: Int = 300) -> String {
        String(decoding: prefix(limit), as: UTF8.self)
    }
}
