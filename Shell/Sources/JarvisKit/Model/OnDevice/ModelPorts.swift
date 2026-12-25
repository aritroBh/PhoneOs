import Foundation
import Synchronization
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

// The IO the model library needs, one port per system service. Every decision (what to
// fetch, whether there is room, whether a file is the right one) is `ModelLibrary`'s; the
// ports only carry out and report. What only a phone has is in the app, in
// `App/Jarvis/Platform/ModelDownloader.swift`; tests use the fakes in
// `Tests/JarvisKitTests/Support/ModelFakes.swift`.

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
    /// The piece is the whole file: asked for without a range.
    public let isWholeFile: Bool
    /// The owner agreed to use mobile data (or another limited network) for this download.
    /// Without it the system must wait for a network that is not limited.
    public let mayUseLimitedNetwork: Bool

    public init(id: ModelPieceID, url: URL, range: Range<Int64>, isWholeFile: Bool, mayUseLimitedNetwork: Bool) {
        self.id = id
        self.url = url
        self.range = range
        self.isWholeFile = isWholeFile
        self.mayUseLimitedNetwork = mayUseLimitedNetwork
    }

    /// The value of the HTTP `Range` header (its last byte is included); nil for a whole file.
    public var rangeHeader: String? { isWholeFile ? nil : "bytes=\(range.lowerBound)-\(range.upperBound - 1)" }

    /// The HTTP status of the right answer: Partial Content, or OK for a whole file.
    public var expectedStatus: Int { isWholeFile ? 200 : 206 }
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
    /// Everything the system had to say from while Jarvis was suspended or closed has been
    /// said.
    case caughtUp
}

/// Why a piece stopped.
public enum ModelTransferProblem: Sendable, Equatable {
    case offline
    case connectionLost
    case storageFull
    /// The server answered with this HTTP status, which is not the file.
    case server(Int)
    /// The server began to send more than the piece that was asked for.
    case rangeIgnored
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
        case .rangeIgnored: "the server sent more than it was asked for"
        case .other(let why): why
        }
    }
}

/// Fetches pieces of model files (`ModelDownloadSession`; in the app over a background
/// `URLSession`, which goes on while Jarvis is suspended).
///
/// - Everything that ends a piece is one event: `.finished` or `.stopped`.
/// - An answer longer than the piece is cut off at once (`.rangeIgnored`): on mobile data it
///   could be gigabytes nobody agreed to.
/// - After `stop` nothing more is reported about its pieces.
public protocol ModelTransferring: Sendable {
    /// Every piece's events, in order (one stream for the port's lifetime).
    func events() -> AsyncStream<ModelTransferEvent>
    /// The pieces the system is fetching now, each with the bytes that have arrived of it (some
    /// may go on from before a restart).
    func running() async -> [ModelPieceID: Int64]
    /// Fetches `pieces`, each from its first byte. One that is being fetched already, or has
    /// arrived since the library looked, is left alone.
    func start(_ pieces: [ModelPieceRequest]) async
    /// Stops every piece of one download. What an unfinished piece had is lost; the finished
    /// ones are the library's.
    func stop(model: String, run: String) async
    /// Stops these pieces, in the same way.
    func stop(_ pieces: Set<ModelPieceID>) async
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
    /// The owner is asked before it is used for a model.
    case limited(Limit)
    case offline

    /// Why the owner is asked.
    public enum Limit: Sendable, Equatable, CaseIterable {
        case mobileData
        /// Wi-Fi from somebody's phone: it uses the mobile data of that one.
        case hotspot
        /// The owner told iOS to use little data on this Wi-Fi.
        case lowDataMode
    }

    /// From what iOS says about the network it uses (`NWPath`).
    ///
    /// That it is not "expensive" does not mean that it is Wi-Fi: with "Allow More Data on 5G",
    /// which some contracts have switched on from the start, iOS says that of 5G too. A download
    /// the owner has not allowed mobile data for would then stand still without a word: every
    /// one of its requests forbids the mobile network, whatever that costs.
    public init(isSatisfied: Bool, isExpensive: Bool, isConstrained: Bool, usesCellular: Bool, usesWiFiOrCable: Bool) {
        self = if !isSatisfied {
            .offline
        } else if !usesWiFiOrCable, usesCellular || isExpensive {
            .limited(.mobileData)
        } else if isExpensive {
            .limited(.hotspot)
        } else if isConstrained {
            .limited(.lowDataMode)
        } else {
            .open
        }
    }
}

/// What the model screen says about a limited network.
extension ModelNetwork.Limit {
    /// The question whether to use it.
    public var question: String {
        switch self {
        case .mobileData: "Use mobile data?"
        case .hotspot: "Use the hotspot?"
        case .lowDataMode: "Download in Low Data Mode?"
        }
    }

    /// What the phone has now, a sentence of the question.
    public var fact: String {
        switch self {
        case .mobileData: "This iPhone is on mobile data."
        case .hotspot: "This iPhone is on a hotspot, which uses the mobile data of another phone."
        case .lowDataMode: "Low Data Mode is on for this Wi-Fi."
        }
    }

    /// The answer that waits.
    public var wait: String {
        switch self {
        case .mobileData: "Wait for Wi-Fi"
        case .hotspot: "Wait for other Wi-Fi"
        case .lowDataMode: "Wait until it is off"
        }
    }

    /// What the row says of a download that waits.
    public var waiting: String {
        switch self {
        case .mobileData: "Waiting for Wi-Fi"
        case .hotspot: "Waiting for Wi-Fi that is not a hotspot"
        case .lowDataMode: "Waiting until Low Data Mode is off"
        }
    }

    /// The button of a download that waits.
    public var useIt: String {
        switch self {
        case .mobileData: "Use mobile data"
        case .hotspot: "Use the hotspot"
        case .lowDataMode: "Download anyway"
        }
    }
}

public protocol ModelNetworkReading: Sendable {
    func current() async -> ModelNetwork
    /// The network after every change (one stream for the port's lifetime).
    func changes() -> AsyncStream<ModelNetwork>
}

/// How much memory the system lets Jarvis have. Both are `nil` when it does not say (the
/// simulator, a Mac, Linux). Asked for every decision: the limit can change while Jarvis runs.
public protocol ModelMemoryReading: Sendable {
    /// What Jarvis may take now in addition to what it has.
    func availableBytes() -> Int64?
    /// The most it may have, with what it has now. It depends on the phone and on how Jarvis
    /// was signed (docs/research/iphone/memory.md: 3,376 MB, or 6,144 MB with Apple's memory
    /// entitlement), not on what else runs.
    func limitBytes() -> Int64?
}

/// How much of its memory Jarvis leaves to a model. iOS ends an app, without a word, in the
/// moment its counted memory passes the limit, so there is room to spare.
public enum ModelMemory {
    /// What Jarvis takes beside a model: its screens, pictures and lists. Reckoned, not
    /// measured on a phone (docs/research/iphone/memory.md).
    static let ofJarvis: Int64 = 150_000_000
    /// The most of a limit that is planned with: 3,376 MB, the normal one. The entitlement
    /// raises it to 6,144 MB, but an iPhone 17 Pro ended an app that held 4.6 GB of those (same
    /// place). What it adds is room to spare, not a larger model.
    static let mostCounted: Int64 = 3_376 << 20

    /// The room for a model when iOS gives Jarvis `limit`: four fifths of that, less what
    /// Jarvis takes itself.
    public static func room(under limit: Int64) -> Int64 {
        max(min(limit, mostCounted) / 5 * 4 - ofJarvis, 0)
    }

    /// For a page with a model that does not fit: how much iOS gives this installation, and what
    /// helps. `need`: of the smallest model that does not fit. (The way of installing decides about
    /// Apple's entitlement, docs/research/iphone/memory.md. It can only help up to `mostCounted`.)
    static func whatHelps(under limit: Int64, need: Int64) -> String {
        let now = "iOS lets Jarvis use at most \(ModelSize.words(limit)) of memory as it is installed now"
        return need > room(under: mostCounted)
            ? "\(now), and installing it another way makes no room for a larger model: only a smaller one helps."
            : "\(now): a smaller model helps, and so does, on some iPhones, installing Jarvis with Xcode, AltStore or iloader."
    }
}

/// No word about memory: nothing is refused for it.
public struct UnknownMemory: ModelMemoryReading {
    public init() {}
    public func availableBytes() -> Int64? { nil }
    public func limitBytes() -> Int64? { nil }
}
