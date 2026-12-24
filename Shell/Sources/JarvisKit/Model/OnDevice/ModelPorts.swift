import Foundation
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

// The IO the model library needs, one port per system service. Every decision (what to
// fetch, whether there is room, whether a file is the right one) is `ModelLibrary`'s; the
// ports only carry out and report. The app's adapters are in `App/Jarvis/Platform/
// ModelDownloader.swift`; tests use the fakes in `Tests/JarvisKitTests/Support/ModelFakes.swift`.

/// One piece of one download. A download has a name of its own (`run`), made when it starts,
/// so a late report about an earlier download of the same model is never taken for this one.
public struct ModelPieceID: Sendable, Hashable, CustomStringConvertible {
    public let model: String
    public let run: String
    /// Counted from 0.
    public let index: Int

    public init(model: String, run: String, index: Int) {
        self.model = model
        self.run = run
        self.index = index
    }

    /// `model/run/index`: what the app writes on a system download, to know it again after a
    /// restart.
    public var description: String { "\(model)/\(run)/\(index)" }

    /// Reads `description` back; `nil` for anything else.
    public init?(_ text: String) {
        let parts = text.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 3, ModelFiles.isPlainName(parts[0]), ModelFiles.isPlainName(parts[1]),
              let index = Int(parts[2]), index >= 0 else { return nil }
        self.init(model: String(parts[0]), run: String(parts[1]), index: index)
    }
}

/// A piece to fetch: the bytes `range` of `url`.
public struct ModelPieceRequest: Sendable, Equatable {
    public let id: ModelPieceID
    public let url: URL
    public let range: Range<Int64>
    /// The owner agreed to use mobile data (or another limited network) for this download.
    /// Without it the system must wait for a network that is not limited.
    public let mayUseLimitedNetwork: Bool

    public init(id: ModelPieceID, url: URL, range: Range<Int64>, mayUseLimitedNetwork: Bool) {
        self.id = id
        self.url = url
        self.range = range
        self.mayUseLimitedNetwork = mayUseLimitedNetwork
    }

    /// The value of the HTTP `Range` header (its last byte is included).
    public var rangeHeader: String { "bytes=\(range.lowerBound)-\(range.upperBound - 1)" }
}

/// What a transfer reports.
public enum ModelTransferEvent: Sendable, Equatable {
    /// `bytes` of the piece have arrived so far.
    case received(ModelPieceID, bytes: Int64)
    /// The server's whole answer is at `ModelFiles.piece(_:)`; `status` is its HTTP status.
    /// Nothing about the answer has been checked.
    case finished(ModelPieceID, status: Int)
    /// The piece stopped before its end.
    case stopped(ModelPieceID, ModelTransferProblem)
}

/// Why a piece stopped.
public enum ModelTransferProblem: Sendable, Equatable {
    case offline
    case connectionLost
    case storageFull
    /// The server answered with this HTTP status, which is not the file.
    case server(Int)
    case other(String)

    /// The problem behind an error of the system's downloads.
    public init(_ error: any Error) {
        let ns = error as NSError
        if ns.domain == NSPOSIXErrorDomain, ns.code == Int(ENOSPC) {
            self = .storageFull
            return
        }
        guard ns.domain == NSURLErrorDomain else {
            self = .other(ns.localizedDescription)
            return
        }
        switch URLError.Code(rawValue: ns.code) {
        case .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff:
            self = .offline
        case .networkConnectionLost, .timedOut, .cannotConnectToHost, .cannotFindHost, .dnsLookupFailed, .cancelled:
            // Cancelled: the system ended the download (the owner closed Jarvis in the app
            // switcher). What the library itself stops is never reported.
            self = .connectionLost
        case .cannotWriteToFile, .cannotCreateFile:
            self = .storageFull
        default:
            self = .other(ns.localizedDescription)
        }
    }

    /// The reason in the owner's words, to follow "The download stopped: ".
    public var words: String {
        switch self {
        case .offline: "this phone is offline"
        case .connectionLost: "the connection was lost"
        case .storageFull: "this phone's storage is full"
        case .server(let status): "the server did not send the file (HTTP \(status))"
        case .other(let why): why
        }
    }
}

/// Fetches pieces of model files. The app's adapter is a background `URLSession`, which
/// goes on while Jarvis is suspended.
///
/// - Everything that ends a piece is one event: `.finished` or `.stopped`.
/// - After `stop` nothing more is reported about its pieces.
public protocol ModelTransferring: Sendable {
    /// Every piece's events, in order (one stream for the port's lifetime).
    func events() -> AsyncStream<ModelTransferEvent>
    /// The pieces the system is fetching now (some may go on from before a restart).
    func running() async -> Set<ModelPieceID>
    /// Fetches `pieces`. A piece that is being fetched already is left alone; one that was
    /// stopped with `keepPartial` goes on from where it was, when the system still can.
    func start(_ pieces: [ModelPieceRequest]) async
    /// Stops every piece of one download. `keepPartial`: keep what the unfinished pieces
    /// have, for a later `start`.
    func stop(model: String, run: String, keepPartial: Bool) async
}

/// How much room the phone has.
public protocol ModelStorage: Sendable {
    /// Bytes that can be written at `url`; `nil` when the system does not say.
    func freeBytes(at url: URL) -> Int64?
}

/// `ModelStorage` over the file system.
public struct VolumeStorage: ModelStorage {
    public init() {}

    public func freeBytes(at url: URL) -> Int64? {
        #if canImport(Darwin)
        // "Important usage": iOS counts what it would clear for something the owner asked
        // for, which is what a download by touch is.
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        return values?.volumeAvailableCapacityForImportantUsage
        #else
        let attributes = try? FileManager.default.attributesOfFileSystem(forPath: url.path)
        return (attributes?[.systemFreeSize] as? NSNumber)?.int64Value
        #endif
    }
}

/// The network the phone has now.
public enum ModelNetwork: Sendable, Equatable {
    /// Wi-Fi (or a cable) without a limit.
    case open
    /// Mobile data, somebody's hotspot, or Low Data Mode: the owner is asked before it is
    /// used for a model.
    case limited
    case offline
}

public protocol ModelNetworkReading: Sendable {
    func current() async -> ModelNetwork
    /// The network after every change (one stream for the port's lifetime).
    func changes() -> AsyncStream<ModelNetwork>
}

/// How much memory the system lets Jarvis use now.
public protocol ModelMemoryReading: Sendable {
    /// `nil` when the system does not say (the simulator, a Mac, Linux).
    func availableBytes() -> Int64?
}

/// No word about memory: nothing is refused for it.
public struct UnknownMemory: ModelMemoryReading {
    public init() {}
    public func availableBytes() -> Int64? { nil }
}
