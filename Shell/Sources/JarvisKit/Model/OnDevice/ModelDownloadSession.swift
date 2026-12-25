import Foundation
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// `ModelTransferring` over a `URLSession`: every piece is one download task of the system.
///
/// The app gives it a background session (`App/Jarvis/Platform/ModelDownloader.swift`), whose
/// tasks go on while Jarvis is suspended and after iOS ended it; the tests give it an ordinary
/// one and a server on the same computer. What has to be known about a task is written on the
/// task itself (`TaskLabel`): a background task outlives the Jarvis that started it.
public final class ModelDownloadSession: ModelTransferring {
    /// Made at once, but beside the caller: this is a part of Jarvis's launch, and a background
    /// session is set up together with another process.
    private let loaded: Loaded<URLSession>
    private var session: URLSession { loaded.value }
    private let reports: Reports
    private let files: ModelFiles

    public init(files: ModelFiles, configuration: URLSessionConfiguration) {
        self.files = files
        let reports = Reports(files: files)
        self.reports = reports
        // No queue given: the session makes one that calls the delegate in order.
        loaded = Loaded { URLSession(configuration: configuration, delegate: reports, delegateQueue: nil) }
    }

    /// What the servers of the models learn from a request beside the address it comes from and the
    /// file it asks for. Both would otherwise be the system's own words: the one names the iOS
    /// version, the other the languages of the phone.
    static let headers = ["User-Agent": "Jarvis", "Accept-Language": "en"]

    /// Makes `configuration` one whose requests carry nothing about the owner and leave nothing
    /// behind.
    public static func keepPrivate(_ configuration: URLSessionConfiguration) {
        configuration.httpAdditionalHeaders = headers
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCredentialStorage = nil
        configuration.urlCache = nil
    }

    /// (The session keeps its delegate until it is told that nothing more is coming.)
    deinit { session.finishTasksAndInvalidate() }

    public func events() -> AsyncStream<ModelTransferEvent> { reports.stream }

    public func running() async -> [ModelPieceID: Int64] {
        // Also a task that is complete counts while the system lists it: its report is on the
        // way (after a restart they come one by one), and the piece must not be fetched twice.
        await tasks().filter { $0.state != .canceling }.reduce(into: [:]) { pieces, task in
            if let piece = TaskLabel(task.taskDescription)?.piece { pieces[piece] = max(pieces[piece] ?? 0, task.countOfBytesReceived) }
        }
    }

    public func start(_ pieces: [ModelPieceRequest]) async {
        let known = await running()
        // (In this order: a piece is on the disk before the system takes its task off the list.)
        for piece in pieces where known[piece.id] == nil && !files.holds(piece) {
            var request = URLRequest(url: piece.url, cachePolicy: .reloadIgnoringLocalCacheData)
            if let range = piece.rangeHeader { request.setValue(range, forHTTPHeaderField: "Range") }
            // The bytes of the file, not a compressed form of them: a range counts those.
            request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
            request.allowsCellularAccess = piece.mayUseLimitedNetwork
            #if canImport(Darwin)
            // A hotspot, and Low Data Mode.
            request.allowsExpensiveNetworkAccess = piece.mayUseLimitedNetwork
            request.allowsConstrainedNetworkAccess = piece.mayUseLimitedNetwork
            #endif
            let task = session.downloadTask(with: request)
            task.taskDescription = TaskLabel(piece: piece.id, bytes: Int64(piece.range.count)).text
            #if canImport(Darwin)
            // iOS plans background downloads better when it knows their size.
            task.countOfBytesClientExpectsToReceive = Int64(piece.range.count)
            #endif
            task.resume()
        }
    }

    public func stop(model: String, run: String) async { await stop { $0.model == model && $0.run == run } }

    public func stop(_ pieces: Set<ModelPieceID>) async { await stop(pieces.contains) }

    private func stop(_ isMeant: (ModelPieceID) -> Bool) async {
        for task in await tasks() {
            guard let piece = TaskLabel(task.taskDescription)?.piece, isMeant(piece) else { continue }
            reports.silence(task.taskIdentifier)
            task.cancel()
        }
    }

    private func tasks() async -> [URLSessionTask] {
        await withCheckedContinuation { continuation in session.getAllTasks { continuation.resume(returning: $0) } }
    }

    /// What is written on a task: its piece, and how many bytes that has.
    struct TaskLabel: Equatable {
        let piece: ModelPieceID
        let bytes: Int64

        init(piece: ModelPieceID, bytes: Int64) {
            self.piece = piece
            self.bytes = bytes
        }

        var text: String { "\(piece) \(bytes)" }

        init?(_ text: String?) {
            let parts = (text ?? "").split(separator: " ", omittingEmptySubsequences: false)
            guard parts.count == 2, let piece = ModelPieceID(String(parts[0])), let bytes = Int64(parts[1]), bytes > 0 else { return nil }
            self.init(piece: piece, bytes: bytes)
        }
    }

    /// The session's delegate: turns the system's calls into the library's events.
    private final class Reports: NSObject, URLSessionDownloadDelegate {
        /// A progress bar needs no more than a report per megabyte; the system may call for
        /// every few kilobytes.
        private static let step: Int64 = 1 << 20

        let stream: AsyncStream<ModelTransferEvent>
        private let sink: AsyncStream<ModelTransferEvent>.Continuation
        private let files: ModelFiles

        /// By task number, which a session never uses twice.
        private struct State {
            /// Told to stop: nothing more is said about them.
            var silenced: Set<Int> = []
            /// Ended here because the answer is longer than the piece: of these the system
            /// only says "cancelled".
            var cutOff: Set<Int> = []
            var told: [Int: Int64] = [:]
        }

        /// Held over a report and what belongs to it, so that nothing is said or stored about
        /// a task once `silence` has returned.
        private let state = Mutex(State())

        init(files: ModelFiles) {
            self.files = files
            (stream, sink) = AsyncStream.makeStream(of: ModelTransferEvent.self)
        }

        func silence(_ task: Int) { state.withLock { _ = $0.silenced.insert(task) } }

        private static func status(of task: URLSessionTask) -> Int { (task.response as? HTTPURLResponse)?.statusCode ?? 0 }

        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                        totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
            guard let label = TaskLabel(downloadTask.taskDescription) else { return }
            let task = downloadTask.taskIdentifier
            let cut = state.withLock { s -> Bool in
                guard !s.silenced.contains(task), !s.cutOff.contains(task) else { return false }
                // The expected length is -1 when the server does not say it.
                if max(totalBytesWritten, totalBytesExpectedToWrite) > label.bytes {
                    s.cutOff.insert(task)
                    return true
                }
                if totalBytesWritten - (s.told[task] ?? 0) >= Self.step {
                    s.told[task] = totalBytesWritten
                    sink.yield(.received(label.piece, bytes: totalBytesWritten))
                }
                return false
            }
            if cut { downloadTask.cancel() }
        }

        /// The system deletes the file at `location` as soon as this returns.
        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
            guard let label = TaskLabel(downloadTask.taskDescription) else { return }
            let task = downloadTask.taskIdentifier
            let status = Self.status(of: downloadTask)
            state.withLock { s in
                guard !s.silenced.contains(task), !s.cutOff.contains(task) else { return }
                do {
                    try files.takeIn(location, as: label.piece)
                    sink.yield(.finished(label.piece, status: status))
                } catch {
                    let full = (error as? ModelFileError)?.isStorageFull == true
                    sink.yield(.stopped(label.piece, full ? .storageFull : ModelTransferProblem(error)))
                }
            }
        }

        /// The last call about a task; without an error it adds nothing to the one above.
        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
            guard let label = TaskLabel(task.taskDescription) else { return }
            let status = Self.status(of: task)
            state.withLock { s in
                let silenced = s.silenced.remove(task.taskIdentifier) != nil
                var why = error.map(ModelTransferProblem.init)
                if s.cutOff.remove(task.taskIdentifier) != nil {
                    // Too long: an error page (its status says so), else the file and more.
                    why = status >= 400 ? .server(status) : .rangeIgnored
                }
                s.told[task.taskIdentifier] = nil
                if !silenced, let why { sink.yield(.stopped(label.piece, why)) }
            }
        }

        #if os(iOS)
        func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) { sink.yield(.caughtUp) }
        #endif
    }
}
