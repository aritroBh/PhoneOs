import Foundation
import Synchronization
@testable import JarvisKit
#if canImport(Glibc)
import Glibc
#elseif canImport(Darwin)
import Darwin
#endif

/// A tiny HTTP/1.1 server on 127.0.0.1 (ephemeral port) for client tests. One thread per
/// connection; it reads the complete request (headers, then exactly Content-Length body
/// bytes) before calling the handler, answers with `Connection: close` and closes.
final class StubHTTPServer: Sendable {
    struct Request: Sendable {
        var method: String
        var path: String
        /// Header names lowercased.
        var headers: [String: String]
        var body: Data

        /// The body as JSON.
        func json() throws -> JSONValue { try JSONValue(parsing: body) }
    }

    struct Response: Sendable {
        var status: Int
        var body: Data
        var contentType: String = "application/json"
        /// Wait this long before answering (for client timeout tests).
        var delay: TimeInterval = 0
        /// Send `body` again and again (every millisecond, so a slow test does not pile up
        /// gigabytes), with no announced length, until the client goes away.
        var endless = false
        /// Announce the whole body, send only this many bytes of it, then close.
        var sendOnly: Int?
        /// Send exactly these bytes instead of an HTTP response.
        var raw: Data?
        /// Sent besides the type and the length (a redirect's `Location`).
        var headers: [String: String] = [:]

        static func json(_ value: JSONValue, status: Int = 200, delay: TimeInterval = 0) -> Response {
            Response(status: status, body: (try? value.encoded()) ?? Data(), delay: delay)
        }

        static func text(_ text: String, status: Int = 200) -> Response {
            Response(status: status, body: Data(text.utf8), contentType: "text/plain")
        }
    }

    typealias Handler = @Sendable (Request) -> Response

    enum ServerError: Error { case socket(String) }

    let port: UInt16
    private let core: Core

    var baseURL: URL {
        URL(string: "http://127.0.0.1:\(port)") ?? URL(fileURLWithPath: "/")
    }

    /// Every complete request received so far, in arrival order.
    var requests: [Request] { core.recorded.withLock { $0 } }
    /// Bytes of responses the clients took so far.
    var bytesSent: Int { core.sent.withLock { $0 } }
    /// Connections being answered now.
    var openConnections: Int { core.open.withLock { $0 } }

    init(handler: @escaping Handler) throws {
        let (fd, port) = try bindLoopback()
        guard listen(fd, 64) == 0 else {
            close(fd)
            throw ServerError.socket("listen failed")
        }
        self.port = port
        core = Core(listenFD: fd, handler: handler)
        // The threads hold `core`, never the server, so dropping the server (a test that
        // failed before `stop()`) still stops them through `deinit`.
        Thread.detachNewThread { [core] in core.acceptLoop() }
    }

    /// Stops accepting connections. Only the accept loop closes the listening socket (within
    /// one poll interval): closing it here could hand its descriptor number to another
    /// server while this loop still calls accept() on it.
    func stop() { core.stop() }

    deinit { stop() }

    /// The state the server's threads share.
    private final class Core: Sendable {
        let listenFD: Int32
        let handler: Handler
        let recorded = Mutex<[Request]>([])
        let sent = Mutex(0)
        let open = Mutex(0)
        private let stopped = Mutex(false)

        init(listenFD: Int32, handler: @escaping Handler) {
            self.listenFD = listenFD
            self.handler = handler
        }

        func stop() {
            let wasStopped = stopped.withLock { s -> Bool in
                defer { s = true }
                return s
            }
            guard !wasStopped else { return }
            shutdown(listenFD, Int32(SHUT_RDWR))
        }

        func acceptLoop() {
            while true {
                if stopped.withLock({ $0 }) {
                    close(listenFD)
                    return
                }
                var pfd = pollfd(fd: listenFD, events: Int16(POLLIN), revents: 0)
                guard poll(&pfd, 1, 20) > 0 else { continue }
                if stopped.withLock({ $0 }) { continue }
                let client = accept(listenFD, nil, nil)
                if client < 0 {
                    // A persistent failure (out of descriptors) keeps the socket readable:
                    // back off instead of spinning on poll/accept.
                    usleep(10_000)
                    continue
                }
                #if canImport(Darwin)
                var one: Int32 = 1
                setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &one, socklen_t(MemoryLayout<Int32>.size))
                #endif
                Thread.detachNewThread { [self] in serve(client) }
            }
        }

        private func serve(_ fd: Int32) {
            open.withLock { $0 += 1 }
            defer {
                shutdown(fd, Int32(SHUT_RDWR))
                close(fd)
                open.withLock { $0 -= 1 }
            }
            guard let request = StubHTTPServer.readRequest(fd) else { return }
            recorded.withLock { $0.append(request) }
            let response = handler(request)
            if response.delay > 0 { Thread.sleep(forTimeInterval: response.delay) }
            if let raw = response.raw {
                _ = write(fd, raw)
                return
            }
            var head = "HTTP/1.1 \(response.status) \(response.status < 400 ? "OK" : "Error")\r\n"
            head += "Content-Type: \(response.contentType)\r\n"
            if !response.endless { head += "Content-Length: \(response.body.count)\r\n" }
            for (name, value) in response.headers { head += "\(name): \(value)\r\n" }
            head += "Connection: close\r\n\r\n"
            guard write(fd, Data(head.utf8) + response.body.prefix(response.sendOnly ?? response.body.count)) else { return }
            while response.endless, !response.body.isEmpty, !stopped.withLock({ $0 }) {
                usleep(1_000)
                guard write(fd, response.body) else { return }
            }
        }

        /// `false` when the client is gone.
        private func write(_ fd: Int32, _ data: Data) -> Bool {
            let count = StubHTTPServer.writeAll(fd, data)
            sent.withLock { $0 += count }
            return count == data.count
        }
    }

    /// Reads headers up to the blank line, then exactly Content-Length body bytes.
    fileprivate static func readRequest(_ fd: Int32) -> Request? {
        var buffer = Data()
        let separator = Data("\r\n\r\n".utf8)
        var chunk = [UInt8](repeating: 0, count: 64 * 1024)
        var headerEnd: Range<Data.Index>?
        while headerEnd == nil {
            let n = recv(fd, &chunk, chunk.count, 0)
            guard n > 0 else { return nil }
            buffer.append(contentsOf: chunk[0..<n])
            headerEnd = buffer.range(of: separator)
        }
        guard let headerEnd else { return nil }
        let headText = String(decoding: buffer[buffer.startIndex..<headerEnd.lowerBound], as: UTF8.self)
        var lines = headText.components(separatedBy: "\r\n")
        guard !lines.isEmpty else { return nil }
        let requestLine = lines.removeFirst().split(separator: " ")
        guard requestLine.count >= 2 else { return nil }
        var headers: [String: String] = [:]
        for line in lines {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let name = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            headers[name] = value
        }
        let length = Int(headers["content-length"] ?? "0") ?? 0
        var body = Data(buffer[headerEnd.upperBound...])
        while body.count < length {
            let n = recv(fd, &chunk, min(chunk.count, length - body.count), 0)
            guard n > 0 else { return nil }
            body.append(contentsOf: chunk[0..<n])
        }
        return Request(method: String(requestLine[0]), path: String(requestLine[1]), headers: headers, body: body)
    }

    /// Writes `data`; returns how many bytes the client's side took.
    fileprivate static func writeAll(_ fd: Int32, _ data: Data) -> Int {
        #if canImport(Glibc)
        let flags = Int32(MSG_NOSIGNAL)
        #else
        let flags: Int32 = 0
        #endif
        return data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return 0 }
            var sent = 0
            while sent < raw.count {
                let n = send(fd, base + sent, raw.count - sent, flags)
                if n <= 0 { return sent }
                sent += n
            }
            return sent
        }
    }
}

/// A loopback port where nothing answers: connections are refused at once. On Linux the socket
/// stays bound (but never listens) for the lifetime of this object, so no other test can bind
/// the port meanwhile. (Stopping a stub server and reusing its port is not equivalent: a
/// server started by a parallel test can get the same port and answer.)
final class RefusingPort: Sendable {
    let port: UInt16
    private let fd: Int32

    init() throws {
        #if canImport(Darwin)
        // macOS does not refuse a connection to a socket that is bound and does not listen, it
        // says nothing (the request runs into its time limit). Nobody listens on port 1, and no
        // test is given it.
        (fd, port) = (-1, 1)
        #else
        (fd, port) = try bindLoopback()
        #endif
    }

    var baseURL: URL {
        URL(string: "http://127.0.0.1:\(port)") ?? URL(fileURLWithPath: "/")
    }

    deinit { if fd >= 0 { close(fd) } }
}

/// A TCP socket bound to 127.0.0.1 on an ephemeral port (not listening yet).
private func bindLoopback() throws -> (fd: Int32, port: UInt16) {
    #if canImport(Glibc)
    let fd = socket(AF_INET, Int32(SOCK_STREAM.rawValue), 0)
    #else
    let fd = socket(AF_INET, SOCK_STREAM, 0)
    #endif
    guard fd >= 0 else { throw StubHTTPServer.ServerError.socket("socket() failed") }
    var addr = sockaddr_in()
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = in_port_t(0).bigEndian
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    let bound = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
    }
    guard bound == 0 else {
        close(fd)
        throw StubHTTPServer.ServerError.socket("bind failed")
    }
    var actual = sockaddr_in()
    var length = socklen_t(MemoryLayout<sockaddr_in>.size)
    _ = withUnsafeMutablePointer(to: &actual) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(fd, $0, &length) }
    }
    return (fd, UInt16(bigEndian: actual.sin_port))
}
