import Foundation
import JarvisCore

/// Where one model stands.
public enum ModelState: Sendable, Equatable {
    case notInstalled
    /// `bytes` of `total` have arrived.
    case downloading(bytes: Int64, total: Int64)
    /// Stopped by the owner; `bytes` of `total` are kept.
    case paused(bytes: Int64, total: Int64)
    /// The whole file is here and is being compared with what it should be.
    case checking
    case installed
    /// Why it is not installed, in the owner's words. What arrived may still be there:
    /// `ModelLibrary.download` then goes on from it.
    case failed(String)
}

/// What a download that stands still waits for.
public enum ModelWait: Sendable, Equatable {
    /// Wi-Fi without a limit: the phone has only a limited network, and the owner did not agree
    /// to use that.
    case wifi(ModelNetwork.Limit)
    /// The phone is offline.
    case network
}

/// One row of the model screen.
public struct ModelItem: Sendable, Equatable, Identifiable {
    public let entry: LocalModelEntry
    /// A file the owner brought: Jarvis knows nothing about it but its name, size and hash.
    public let isOwnFile: Bool
    public let state: ModelState
    /// Bytes of an unfinished download that stay on this phone when it stops (its complete
    /// pieces; 0 without one).
    public let arrivedBytes: Int64
    /// What has arrived of the pieces that are not complete: a pause throws it away, and it is
    /// fetched again.
    public let unfinishedBytes: Int64
    /// The download goes on by itself when this comes.
    public let waitsFor: ModelWait?
    /// Why it cannot run on this phone at all, in the owner's words: then it is not offered
    /// for download, and no task starts on it.
    public let obstacle: String?

    public var id: String { entry.id }

    /// The question before a pause that throws away more than a pause usually does (what had
    /// arrived of the few pieces that run at a time in front); nil when it does not. After a time
    /// in the background it can be nearly everything: there all pieces run side by side.
    public var pauseWarning: String? {
        guard unfinishedBytes > Int64(ModelLibrary.piecesAtOnce) * ModelPiecePlan.pieceBytes else { return nil }
        return "\(ModelSize.words(unfinishedBytes)) of what has arrived is in parts that are not complete. "
            + "After a pause they are downloaded again."
    }

    public init(entry: LocalModelEntry, isOwnFile: Bool, state: ModelState, arrivedBytes: Int64 = 0, unfinishedBytes: Int64 = 0,
                waitsFor: ModelWait? = nil, obstacle: String? = nil) {
        self.entry = entry
        self.isOwnFile = isOwnFile
        self.state = state
        self.arrivedBytes = arrivedBytes
        self.unfinishedBytes = unfinishedBytes
        self.waitsFor = waitsFor
        self.obstacle = obstacle
    }
}

/// What a touch on Download led to.
public enum ModelDownloadAnswer: Sendable, Equatable {
    case started
    /// The phone is on mobile data, a hotspot or in Low Data Mode. Ask the owner, and call
    /// `download` again with their consent, or `downloadOnWiFi`.
    case asksForMobileData(ModelDataQuestion)
    /// Why nothing was started, in the owner's words.
    case refused(String)
}

/// What the owner is asked before a limited network is used for a model.
public struct ModelDataQuestion: Sendable, Equatable {
    public let limit: ModelNetwork.Limit
    /// Bytes that are still to come.
    public let bytes: Int64
    /// Of these, what has arrived already in pieces that are not complete: it is fetched again.
    public let again: Int64

    public init(limit: ModelNetwork.Limit, bytes: Int64, again: Int64 = 0) {
        self.limit = limit
        self.bytes = bytes
        self.again = again
    }

    /// The question about the model called `name`.
    public func words(for name: String) -> String {
        let repeated = again >= Self.worthSaying ? ", \(ModelSize.words(again)) of it a second time" : ""
        return "\(name): \(ModelSize.words(bytes)) to download\(repeated). \(limit.fact)"
    }

    /// Less is not worth a word: "0 MB".
    private static let worthSaying: Int64 = 1_000_000
}

/// An installed model as a task needs it.
public struct UsableModel: Sendable, Equatable {
    public let entry: LocalModelEntry
    public let isOwnFile: Bool
    let file: URL
    /// The file's date when it was checked and recorded.
    let modifiedNs: Int64

    /// Compares the file with its record right before it is opened: its size, for a file the
    /// owner brought also its date, then the SHA-256 of every byte. Returns the stamp of
    /// exactly the file that was read. Blocks for as long as reading the file takes.
    func check(stop: StopFlag) throws -> FileStamp {
        guard let stamp = ModelFile.stamp(file), stamp.bytes == entry.bytes else { throw WrongModelFile() }
        if isOwnFile, stamp.modifiedNs != modifiedNs { throw WrongModelFile() }
        let read = try ModelFile.digest(of: file, stop: stop)
        guard read.sha256 == entry.sha256, read.stamp == stamp else { throw WrongModelFile() }
        return stamp
    }

    /// Whether the file at the model's place is still the one `check` read.
    func isStill(_ stamp: FileStamp) -> Bool { ModelFile.stamp(file) == stamp }
}

/// The file is not the one that was recorded: missing, cut, changed or swapped.
struct WrongModelFile: Error, Equatable {}

/// The models on this phone: which are offered, which are installed, and the one download
/// that may be going on.
///
/// - **Nothing starts without a touch.** `download` is called by a button only. What the
///   library does by itself is go on with a download the owner started: after the
///   connection dropped, and after Jarvis was closed and opened again.
/// - **What cannot run is not fetched.** A model that needs more memory than iOS ever gives
///   Jarvis on this phone is shown with that reason and refused.
/// - **Mobile data is asked for.** On a limited network `download` starts nothing and names
///   the size; every request without the owner's consent also forbids the system to use such
///   a network, so a phone that leaves the Wi-Fi waits.
/// - **A file is used only after it was checked.** Pieces arrive in `incoming`; the whole
///   file gets its final name, in one step, only when its size and SHA-256 are the
///   catalog's. Anything else is deleted. `UsableModel.check` compares again before a model
///   is opened.
/// - **Few pieces at a time while Jarvis is in front.** Only complete pieces are kept, so what
///   a pause or a dropped connection costs is what had arrived of the pieces that were running.
///   When Jarvis leaves the front the system gets all that is missing: it goes on without
///   Jarvis only with what it has.
/// - **The disk is the truth.** What has arrived is read from the files, so a crash or a
///   restart at any moment loses at most the unfinished pieces.
@MainActor
public final class ModelLibrary {
    /// Room left for iOS and the other apps when a model is stored: an iPhone without free
    /// storage stops saving photos and messages. Chosen, not measured.
    public static let spareBytes: Int64 = 500_000_000
    /// Pauses before a dropped download is started again, one per attempt in a row that
    /// brought nothing; after the last the owner is told. Together under two minutes.
    static let retryDelays: [Duration] = [.seconds(2), .seconds(5), .seconds(15), .seconds(30), .seconds(60)]
    /// Pieces that are fetched at a time while Jarvis is in front. Chosen, not measured: more
    /// than one, so that the next piece is on its way when one ends; few, because of what a pause
    /// costs, and to leave room for whatever else the owner does.
    ///
    /// The library counts them itself. The system's own limit (`httpMaximumConnectionsPerHost`)
    /// says nothing about HTTP/2, which the servers of the models speak: there all pieces share
    /// one connection, and 41 of them, handed over together, were complete at almost the same
    /// moment, at the very end (measured from a computer; docs/reviews/2026-12-24/phone-model.md).
    nonisolated static let piecesAtOnce = 3
    /// Back in front, Jarvis waits this long for the reports about what arrived meanwhile before
    /// it takes pieces back (`takeBack`). Chosen, not measured.
    static let afterReturn: Duration = .seconds(5)
    /// What the tasks are refused with while the list of models cannot be read.
    public static let unreadable = "Jarvis cannot read its models yet. Unlock the phone and try again."

    /// The offered models first, in the catalog's order, then what else is installed.
    public private(set) var items: [ModelItem] = []
    /// Why the library cannot be used now (its list could not be read), in the owner's words.
    public private(set) var problem: String?
    /// Something the owner should know that belongs to no row (a file they brought was gone
    /// or changed, the list could not be saved).
    public var notice: String? {
        let unsaved = unsaved.map { "Jarvis could not save its list of models (\($0)) and keeps trying. "
            + "If it is closed before that works, a download you paused or cancelled can go on by itself." }
        return unsaved.map { problem in told.map { "\(problem) \($0)" } ?? problem } ?? told
    }
    /// A file is being copied in from Files.
    public private(set) var isImporting = false

    /// Called after every change of the above.
    public var onChange: (@MainActor () -> Void)?
    /// Called with the id once a model is installed.
    public var onInstalled: (@MainActor (String) -> Void)?
    /// Whether a task uses the model (its file must stay).
    public var isInUse: @MainActor (String) -> Bool = { _ in false }
    /// Gives a loaded model back before its file goes.
    public var letGo: (@MainActor (String) async -> Void)?
    /// Asks the engine what a file that nobody has measured needs of the memory, on the thread
    /// it is called on (`LocalModelEngine.memoryNeed`). Asked once, when the owner brings a file.
    public var memoryNeed: (@Sendable (_ path: String, _ options: LocalModelOptions) throws -> Int64)?

    public let files: ModelFiles
    public let catalog: [LocalModelEntry]
    private let transfer: any ModelTransferring
    private let storage: any ModelStorage
    private let network: any ModelNetworkReading
    private let memory: any ModelMemoryReading
    private let pieceBytes: Int64
    private let piecesAtOnce: Int
    /// Where the list is written and read.
    private let list: any FileLayer
    /// An injected pause (tests); nil sleeps on the continuous clock.
    private let sleep: (@Sendable (Duration) async throws -> Void)?
    /// Reads and joins files of several gigabytes.
    private let worker = BlockingWorker(name: "jarvis.models.files")

    private var index = Index()
    private var started = false
    /// The list has been read (none counts as read), and what is on the disk was compared with it.
    private var isRead = false
    private var isTakenUp = false
    /// The list was found damaged and begun anew.
    private var listWasDamaged = false
    /// Why the list on the disk is older than what the owner decided; nil when it is not.
    private var unsaved: String?
    /// What `notice` says beside that, until the owner has read it.
    private var told: String?
    private var consumers: [Task<Void, Never>] = []
    /// What the transfer is told, one order after the other: a Continue right after a Pause
    /// must not reach it first.
    private let orders: AsyncStream<Order>
    private let orderSink: AsyncStream<Order>.Continuation
    private var ordersGiven = 0
    private var ordersDone = 0
    /// Jarvis is in front, and stays there as far as it knows: it hands the pieces over itself,
    /// a few at a time. "No" until the app says otherwise: iOS also starts Jarvis in the
    /// background, where nobody may be there to hand over the next piece.
    private var inFront = false
    private var lookAfterReturn: Task<Void, Never>?
    /// Bytes of each download's complete pieces, as last read from the disk.
    private var arrived: [String: Int64] = [:]
    /// Bytes of the unfinished pieces, as reported.
    private var underway: [ModelPieceID: Int64] = [:]
    /// Attempts in a row that brought nothing, per model.
    private var fruitless: [String: Int] = [:]
    private var retries: [String: Task<Void, Never>] = [:]
    private var checking: Set<String> = []
    private var failures: [String: String] = [:]
    /// How often the system has said everything it had to say (`ModelTransferEvent.caughtUp`).
    private(set) var catchUps = 0
    private(set) var networkNow: ModelNetwork = .open

    private enum Order {
        /// Fetch what is missing, or check the file when nothing is.
        case goOn(String)
        case stop(model: String, run: String)
        /// Stop and delete everything that arrived.
        case discard(Index.Download)
        /// Jarvis is in front again: back to few pieces at a time.
        case takeBack(String)
    }

    /// `models.json`.
    struct Index: Codable, Equatable {
        struct Installed: Codable, Equatable {
            /// As it was when the file was checked: the file is held to this record.
            var entry: LocalModelEntry
            var modifiedNs: Int64
            var isOwnFile: Bool
        }

        struct Download: Codable, Equatable {
            var entry: LocalModelEntry
            var run: String
            /// The file is fetched in pieces of this length (the whole file, when its server
            /// does not send parts).
            var pieceBytes: Int64
            var mayUseLimitedNetwork: Bool
            var paused: Bool
        }

        var installed: [String: Installed] = [:]
        var downloads: [String: Download] = [:]
    }

    public convenience init(files: ModelFiles, catalog: [LocalModelEntry] = LocalModelCatalog.standard,
                            transfer: any ModelTransferring, storage: any ModelStorage = VolumeStorage(),
                            network: any ModelNetworkReading, memory: any ModelMemoryReading = UnknownMemory()) {
        self.init(files: files, catalog: catalog, transfer: transfer, storage: storage, network: network, memory: memory,
                  pieceBytes: ModelPiecePlan.pieceBytes, sleep: nil)
    }

    /// `pieceBytes`, `piecesAtOnce`, `list` and `sleep` are seams for tests.
    init(files: ModelFiles, catalog: [LocalModelEntry], transfer: any ModelTransferring, storage: any ModelStorage,
         network: any ModelNetworkReading, memory: any ModelMemoryReading = UnknownMemory(), pieceBytes: Int64,
         piecesAtOnce: Int = ModelLibrary.piecesAtOnce, list: any FileLayer = DiskFiles(),
         sleep: (@Sendable (Duration) async throws -> Void)? = nil) {
        self.files = files
        self.catalog = catalog
        self.transfer = transfer
        self.storage = storage
        self.network = network
        self.memory = memory
        self.pieceBytes = pieceBytes
        self.piecesAtOnce = piecesAtOnce
        self.list = list
        self.sleep = sleep
        (orders, orderSink) = AsyncStream.makeStream(of: Order.self)
        publish()
    }

    // MARK: - Starting up

    /// Reads the list of what is installed, unless that has worked before: at launch, before
    /// anything can ask for a model, and again when it could not be read then (before the first
    /// unlock after a restart of the phone). At once, like the other small files: a task may be
    /// started in the same moment, by a shortcut that has just started Jarvis. Returns whether the
    /// list can be used.
    @discardableResult
    public func readList() -> Bool {
        if !isRead {
            isRead = load()
            publish()
        }
        return isRead
    }

    /// Reads what is installed and goes on with a download the owner had started. Call once,
    /// at launch.
    public func start() async {
        guard !started else { return }
        started = true
        await goOn()
    }

    /// The same once more when the list could not be read then.
    public func reloadIfBlocked() async {
        guard started else { return }
        await goOn()
    }

    private func goOn() async {
        guard readList(), !isTakenUp else { return }
        isTakenUp = true
        await takeUp()
    }

    private func load() -> Bool {
        switch StoredFile.read(files.index, files: list, decode: { try JSONDecoder().decode(Index.self, from: $0) }) {
        case .loaded(let read):
            index = read
        case .missing:
            index = Index()
        case .unreadable:
            problem = Self.unreadable
            return false
        case .damaged(_, let setAside):
            guard setAside != nil else {
                problem = "Jarvis cannot read its list of models, and could not set the damaged list aside."
                return false
            }
            index = Index()
            listWasDamaged = true
        }
        problem = nil
        return true
    }

    private func takeUp() async {
        let lost = adoptFiles()
        if listWasDamaged {
            bringBackDownloads()
            tell("Jarvis's list of models was damaged. It looks for the installed models again."
                + (index.downloads.isEmpty ? "" : " A download that was going on is paused now; what had arrived of it is kept."))
        }
        for (id, download) in index.downloads {
            let entry = catalog.first { $0.id == id }
            if index.installed[id] != nil {
                // Written by a Jarvis that did not yet write both down in one save: over.
                index.downloads[id] = nil
            } else if entry?.url != download.entry.url || entry?.bytes != download.entry.bytes || entry?.sha256 != download.entry.sha256 {
                index.downloads[id] = nil
                let name = download.entry.name
                tell(entry == nil ? "This version of Jarvis does not offer \(name) any more, so what had arrived of it was deleted."
                    : "This version of Jarvis offers another file of \(name), so what had arrived of the old one was deleted.")
            } else if !FileManager.default.fileExists(atPath: files.run(id, download.run).path) {
                // Its folder is made before it is written down, and goes when the owner cancels
                // it: cancelled, and the list could not be saved then.
                index.downloads[id] = nil
            }
        }
        files.removeStrays(keeping: Set(index.downloads.map { "\($0.key)-\($0.value.run)" }))
        save()
        for (id, download) in index.downloads { arrived[id] = staging(download).arrivedBytes }
        // Until such a file has been read nobody knows whether its model has to be fetched. From
        // here on: the first report about the network comes while the system is still asked below.
        checking.formUnion(lost)
        networkNow = await network.current()
        listen()
        publish()
        // What the system still fetches from before the restart: the pieces of a download that
        // is going on are left alone, all others stop.
        let running = await transfer.running()
        for piece in Set(running.keys.map { ModelPieceID(model: $0.model, run: $0.run, index: 0) }) {
            let download = index.downloads[piece.model]
            if download?.run != piece.run || download?.paused == true {
                order(.stop(model: piece.model, run: piece.run))
            }
        }
        for (piece, bytes) in running where bytes > 0 && isCurrent(piece) && underway[piece] == nil { underway[piece] = bytes }
        for (id, download) in index.downloads where !download.paused { order(.goOn(id)) }
        publish()
        for id in lost { await recover(id) }
    }

    /// The list was damaged. What had arrived of a download lies in a folder with the model's
    /// name, and can go on from there when the owner wants it: paused, and without their consent
    /// to mobile data, which was lost with the list. (Should a piece be a wrong one, the check of
    /// the whole file finds it.)
    private func bringBackDownloads() {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: files.incoming.path)) ?? []
        for entry in catalog where entry.url != nil && index.installed[entry.id] == nil {
            let found = names.filter { $0.hasPrefix(entry.id + "-") }.map { String($0.dropFirst(entry.id.count + 1)) }
                // (Not the folder of a model whose name begins like this one's.)
                .filter { ModelFiles.isPlainName($0) && !$0.contains("-") }
                .map { Index.Download(entry: entry, run: $0, pieceBytes: pieceBytes, mayUseLimitedNetwork: false, paused: true) }
                .map { (download: $0, bytes: staging($0).arrivedBytes) }
            if let most = found.max(by: { $0.bytes < $1.bytes }), most.bytes > 0 { index.downloads[entry.id] = most.download }
        }
    }

    /// Compares the installed files with the list, without reading them whole (that happens
    /// before a model is opened). Returns the ids of files that have no record.
    private func adoptFiles() -> [String] {
        for (id, installed) in index.installed {
            let stamp = ModelFile.stamp(files.model(id))
            if let stamp, stamp.bytes == installed.entry.bytes, !installed.isOwnFile || stamp.modifiedNs == installed.modifiedNs {
                continue
            }
            forget(id, installed, because: stamp == nil ? "is no longer on this phone" : "changed on this phone, so Jarvis deleted it")
        }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: files.directory.path)) ?? []
        return names.filter { $0.hasSuffix(".gguf") }.map { String($0.dropLast(5)) }.filter { index.installed[$0] == nil }.sorted()
    }

    /// A model file without a record (the list was damaged or could not be saved, or Jarvis ended
    /// between storing a file and writing it down): it is read whole. A file with the catalog's
    /// SHA-256 is that model; a file the owner brought is known by its name, which holds the start
    /// of its SHA-256. Anything else is deleted, and one that cannot be read is left alone.
    private func recover(_ id: String) async {
        let file = files.model(id)
        let read: (sha256: String, stamp: FileStamp)
        do {
            read = try await worker.run { try ModelFile.digest(of: file, stop: $0) }
        } catch {
            checking.remove(id)
            // It may well be the right one: nothing is fetched in its place without a touch.
            if index.downloads[id]?.paused == false { halt(id) }
            tell("A model file could not be read, so Jarvis kept it and tries again at its next start.")
            publish()
            return
        }
        checking.remove(id)
        defer { publish() }
        if let entry = catalog.first(where: { $0.id == id }), read.stamp.bytes == entry.bytes, read.sha256 == entry.sha256 {
            index.installed[id] = Index.Installed(entry: entry, modifiedNs: read.stamp.modifiedNs, isOwnFile: false)
        } else if id == Self.ownID(read.sha256) {
            let entry = Self.ownEntry(id: id, name: "Model file", sha256: read.sha256, bytes: read.stamp.bytes)
            index.installed[id] = Index.Installed(entry: entry, modifiedNs: read.stamp.modifiedNs, isOwnFile: true)
        } else {
            try? FileManager.default.removeItem(at: file)
            tell("Jarvis found a model file it does not know (\(Self.shownName(id)), \(ModelSize.words(read.stamp.bytes))) and deleted it.")
            if index.downloads[id]?.paused == false { order(.goOn(id)) }
            return
        }
        failures[id] = nil
        // It is here, so its download is over.
        let download = index.downloads.removeValue(forKey: id)
        save()
        if let download {
            arrived[id] = nil
            order(.discard(download))
        }
        onInstalled?(id)
    }

    private func forget(_ id: String, _ installed: Index.Installed, because why: String) {
        try? FileManager.default.removeItem(at: files.model(id))
        index.installed[id] = nil
        let text = "The file of \(installed.entry.name) \(why)."
        if catalog.contains(where: { $0.id == id }) {
            failures[id] = text + " Download it again to use it."
        } else {
            tell(text)
        }
    }

    /// Adds to what `notice` says.
    private func tell(_ text: String) { told = told.map { "\($0) \(text)" } ?? text }

    private func listen() {
        guard consumers.isEmpty else { return }
        let (events, changes, orders) = (transfer.events(), network.changes(), orders)
        consumers = [
            Task { @MainActor [weak self] in
                for await event in events { self?.handle(event) }
            },
            Task { @MainActor [weak self] in
                for await change in changes { self?.networkChanged(change) }
            },
            Task { @MainActor [weak self] in
                for await order in orders {
                    await self?.carryOut(order)
                    self?.ordersDone += 1
                }
            },
        ]
    }

    private func order(_ order: Order) {
        ordersGiven += 1
        orderSink.yield(order)
    }

    /// Whether every order so far has been carried out.
    var isIdle: Bool { ordersDone == ordersGiven }

    /// Returns when every order given so far has been carried out, or at `end`.
    private func carriedOut(until end: ContinuousClock.Instant) async {
        let all = ordersGiven
        while ordersDone < all, ContinuousClock.now < end { try? await Task.sleep(for: .milliseconds(20)) }
    }

    deinit {
        orderSink.finish()
        consumers.forEach { $0.cancel() }
    }

    // MARK: - Downloading

    /// The owner touched Download (or Continue, or Try again) on `id`. `useMobileData`: they
    /// were told the size and agreed to use a limited network for it.
    public func download(_ id: String, useMobileData: Bool = false) async -> ModelDownloadAnswer {
        await begin(id, useMobileData ? .agreed : .notAsked)
    }

    /// The owner was asked about a limited network (`.asksForMobileData`) and waits for another
    /// one: the download is written down, also one that was paused, and begins by itself on that.
    /// Every request forbids the system to use a limited network, so it can begin while Jarvis is
    /// suspended.
    public func downloadOnWiFi(_ id: String) async -> ModelDownloadAnswer { await begin(id, .refused) }

    /// What the owner said about a limited network at this touch.
    private enum Consent { case notAsked, agreed, refused }

    private func begin(_ id: String, _ said: Consent) async -> ModelDownloadAnswer {
        if let problem { return .refused(problem) }
        networkNow = await network.current()
        guard let entry = catalog.first(where: { $0.id == id }), entry.url != nil else {
            return .refused("Jarvis does not offer this model.")
        }
        if checking.contains(id) { return .started }
        if index.installed[id] != nil { return .refused("\(entry.name) is already installed.") }
        if let obstacle = obstacle(to: entry) { return .refused("\(entry.name) cannot run on this iPhone. \(obstacle)") }
        if let other = index.downloads.first(where: { $0.key != id && !$0.value.paused }) {
            return .refused("\(other.value.entry.name) is being downloaded. Pause it first: one model downloads at a time.")
        }
        if networkNow == .offline, said != .refused { return .refused("This phone is offline. Connect to Wi-Fi and try again.") }

        let known = index.downloads[id]
        if let known { arrived[id] = staging(known).arrivedBytes }
        let consent = said == .agreed || said == .notAsked && known?.mayUseLimitedNetwork == true
        if case .limited(let limit) = networkNow, !consent, said != .refused {
            return .asksForMobileData(ModelDataQuestion(limit: limit, bytes: entry.bytes - (arrived[id] ?? 0), again: unfinished(id)))
        }
        if let refusal = roomRefusal(for: entry.name, need: storageNeeded(id)) { return .refused(refusal) }

        var download = known ?? Index.Download(entry: entry, run: Self.newRun(), pieceBytes: pieceBytes, mayUseLimitedNetwork: false, paused: false)
        let consentChanges = consent != download.mayUseLimitedNetwork
        download.mayUseLimitedNetwork = consent
        download.paused = false
        index.downloads[id] = download
        do {
            try files.makeFolder(files.directory)
            try files.makeFolder(files.run(id, download.run))
            try writeIndex()
        } catch {
            index.downloads[id] = known
            return .refused("Jarvis could not store anything on this phone, so it did not start the download (\(StoredFile.describe(error))).")
        }
        failures[id] = nil
        fruitless[id] = nil
        retries.removeValue(forKey: id)?.cancel()
        if known?.paused == false, consentChanges {
            // The pieces that run or wait were asked for with the other answer: they start again.
            underway = underway.filter { $0.key.model != id }
            order(.stop(model: id, run: download.run))
        }
        order(.goOn(id))
        publish()
        return .started
    }

    /// Stops the download and keeps the pieces that have arrived.
    public func pause(_ id: String) {
        guard let download = index.downloads[id], !download.paused, !checking.contains(id) else { return }
        halt(id)
        publish()
    }

    /// Ends the download and deletes what arrived.
    public func cancel(_ id: String) {
        failures[id] = nil
        if let download = index.downloads.removeValue(forKey: id) {
            retries.removeValue(forKey: id)?.cancel()
            underway = underway.filter { $0.key.model != id }
            arrived[id] = nil
            save()
            order(.discard(download))
        }
        publish()
    }

    /// The download stands still; what arrived is kept.
    private func halt(_ id: String) {
        guard var download = index.downloads[id] else { return }
        download.paused = true
        index.downloads[id] = download
        underway = underway.filter { $0.key.model != id }
        fruitless[id] = nil
        retries.removeValue(forKey: id)?.cancel()
        save()
        order(.stop(model: id, run: download.run))
    }

    private func carryOut(_ order: Order) async {
        switch order {
        case .stop(let model, let run):
            await transfer.stop(model: model, run: run)
        case .discard(let download):
            await transfer.stop(model: download.entry.id, run: download.run)
            // While its file is being checked, `check` deletes the folder when it returns.
            if !checking.contains(download.entry.id) { staging(download).remove() }
            // Perhaps there was no room for the list, and now there is.
            saveAgain()
        case .goOn(let id):
            await fetch(id)
        case .takeBack(let id):
            await takeBack(id)
            await fetch(id)
        }
    }

    /// Asks for what is missing of download `id`: a few pieces while Jarvis is in front to ask
    /// for the next ones, otherwise all of them. Checks the file when nothing is missing.
    private func fetch(_ id: String) async {
        guard let download = index.downloads[id], !download.paused, !checking.contains(id), let url = download.entry.url else { return }
        let staging = staging(download)
        var pieces = staging.missing
        if pieces.isEmpty {
            check(id)
            return
        }
        if inFront {
            let known = await transfer.running()
            let running = pieces.filter { known[staging.id($0)] != nil }
            // (It may have left the front meanwhile.)
            if inFront { pieces = Array(pieces.filter { !running.contains($0) }.prefix(max(piecesAtOnce - running.count, 0))) }
        }
        await transfer.start(pieces.map {
            ModelPieceRequest(id: staging.id($0), url: url, range: staging.plan.range($0), isWholeFile: staging.plan.isWholeFile,
                              mayUseLimitedNetwork: download.mayUseLimitedNetwork)
        })
    }

    // MARK: - In front and away

    /// Jarvis is in front: from here on it asks for few pieces at a time.
    public func cameToFront() {
        guard !inFront else { return }
        inFront = true
        lookAfterReturn?.cancel()
        lookAfterReturn = Task { @MainActor [weak self, sleep] in
            do {
                if let sleep { try await sleep(Self.afterReturn) } else { try await Task.sleep(for: Self.afterReturn) }
            } catch {
                return // it left again
            }
            guard let self, !Task.isCancelled else { return }
            for (id, download) in self.index.downloads where !download.paused { self.order(.takeBack(id)) }
        }
    }

    /// Jarvis is about to leave the front, where iOS suspends it: everything that is missing is
    /// handed to the system now. Returns when the system has it, or after `limit`: Jarvis must
    /// keep running until then. (Asked for from the background, a download begins when iOS finds
    /// a good moment, which can be when the phone is on a charger.)
    public func leaveFront(within limit: Duration) async {
        inFront = false
        lookAfterReturn?.cancel()
        handOver()
        await carriedOut(until: ContinuousClock.now + limit)
    }

    /// Gives the system all that is missing of a download that goes on, also when that waits for
    /// something here (the pause before the next try, a network): what the system has goes on
    /// without Jarvis, and it keeps a piece until there is a network for it.
    private func handOver() {
        for (id, download) in index.downloads where !download.paused {
            retries.removeValue(forKey: id)?.cancel()
            order(.goOn(id))
        }
    }

    /// Back in front: of the pieces the system was given for the time without Jarvis, those of
    /// which nothing has arrived are taken back. It may have put them off (`leaveFront`), and the
    /// owner looks at a row that stands still. Then, down to `piecesAtOnce`, those that have got
    /// the least, as long as that throws away no more than one piece holds.
    private func takeBack(_ id: String) async {
        guard inFront, let download = index.downloads[id], !download.paused, !checking.contains(id) else { return }
        let running = await transfer.running().filter { $0.key.model == id && $0.key.run == download.run }
        guard inFront else { return }
        let emptiestFirst = running.map { (piece: $0.key, bytes: max($0.value, underway[$0.key] ?? 0)) }
            .sorted { ($0.bytes, $1.piece.index) < ($1.bytes, $0.piece.index) }
        var back: Set<ModelPieceID> = []
        var thrownAway: Int64 = 0
        for (piece, bytes) in emptiestFirst where bytes == 0 || running.count - back.count > piecesAtOnce {
            guard thrownAway + bytes <= download.pieceBytes else { break }
            thrownAway += bytes
            back.insert(piece)
        }
        guard !back.isEmpty else { return }
        await transfer.stop(back)
        for piece in back { underway[piece] = nil }
        publish()
    }

    /// For the moment iOS wakes Jarvis because its downloads have ended, and suspends it again
    /// when it says it is done. Returns when everything the system had to say has been read, a
    /// file that is complete now has been checked, and the system has whatever is still missing
    /// (a piece the server refused), so that it wakes Jarvis once more; or after `limit`. (What is
    /// not done by then goes on the next time Jarvis runs.)
    public func settle(within limit: Duration) async {
        let before = catchUps
        let end = ContinuousClock.now + limit
        while catchUps == before, ContinuousClock.now < end { try? await Task.sleep(for: .milliseconds(100)) }
        repeat {
            while !checking.isEmpty, ContinuousClock.now < end { try? await Task.sleep(for: .milliseconds(100)) }
            handOver()
            // (Its own second: this is what the wake-up is for, also when the check took all the time.)
            await carriedOut(until: max(end, .now + .seconds(1)))
        } while !checking.isEmpty && ContinuousClock.now < end
    }

    private func networkChanged(_ network: ModelNetwork) {
        networkNow = network
        // A download that waited for it goes on (pieces that are being fetched are left alone).
        for (id, download) in index.downloads where !download.paused && wait(of: download) == nil && retries[id] == nil {
            order(.goOn(id))
        }
        publish()
    }

    /// What `download` waits for in the network the phone has now.
    private func wait(of download: Index.Download) -> ModelWait? {
        switch networkNow {
        case .open: nil
        case .limited(let limit): download.mayUseLimitedNetwork ? nil : .wifi(limit)
        case .offline: .network
        }
    }

    private func handle(_ event: ModelTransferEvent) {
        switch event {
        case .received(let piece, let bytes):
            guard isCurrent(piece) else { return }
            // (No word about `fruitless`: what has arrived of a piece is worth nothing when it
            // stops before its end.)
            underway[piece] = bytes
            publish()
        case .finished(let piece, let status):
            guard index.downloads[piece.model]?.run == piece.run else {
                // Of a download that is over, and nobody else would delete it before the next
                // start: the list was lost with it, and the system had gone on.
                try? FileManager.default.removeItem(at: files.run(piece.model, piece.run))
                return
            }
            guard let download = index.downloads[piece.model], !checking.contains(piece.model) else { return }
            let id = piece.model
            let staging = staging(download)
            let expected = staging.plan.isWholeFile ? 200 : 206
            if download.paused {
                // It was on its way when the owner touched Pause.
                if status != expected { try? FileManager.default.removeItem(at: files.piece(piece)) }
                arrived[id] = staging.arrivedBytes
                publish()
                return
            }
            underway[piece] = nil
            guard status == expected, staging.has(piece.index) else {
                try? FileManager.default.removeItem(at: files.piece(piece))
                stopped(id, status == expected ? .connectionLost : status == 200 ? .rangeIgnored : .server(status))
                return
            }
            fruitless[id] = nil
            arrived[id] = staging.arrivedBytes
            publish()
            if staging.missing.isEmpty {
                check(id)
            } else if inFront, retries[id] == nil {
                // The next one. (Otherwise the system has them all, or the next try brings it.)
                order(.goOn(id))
            }
            saveAgain()
        case .stopped(let piece, let why):
            guard isCurrent(piece) else { return }
            underway[piece] = nil
            stopped(piece.model, why)
            publish()
            saveAgain()
        case .caughtUp:
            catchUps += 1
        }
    }

    /// A piece of `id` ended early: all that is missing starts again after a pause, a few
    /// times in a row, then the owner is told. The pieces of one download drop together, so
    /// this counts attempts, not pieces.
    private func stopped(_ id: String, _ why: ModelTransferProblem) {
        guard retries[id] == nil, let download = index.downloads[id] else { return }
        if why == .rangeIgnored, askForWholeFile(id) { return }
        // No failure: there is no network it may use. `networkChanged` starts it again.
        guard wait(of: download) == nil else { return }
        let attempt = fruitless[id] ?? 0
        guard attempt < Self.retryDelays.count, why != .storageFull else {
            halt(id)
            failures[id] = "The download stopped: \(why.words). \(kept(id))"
            publish()
            return
        }
        fruitless[id] = attempt + 1
        let (delay, sleep) = (Self.retryDelays[attempt], sleep)
        retries[id] = Task { @MainActor [weak self] in
            do {
                if let sleep { try await sleep(delay) } else { try await Task.sleep(for: delay) }
            } catch {
                return // paused, cancelled or started again by the owner
            }
            guard let self, !Task.isCancelled else { return }
            self.retries[id] = nil
            self.order(.goOn(id))
        }
    }

    /// The server does not send parts of a file: the download begins again as one piece.
    /// Returns false when it is one already.
    private func askForWholeFile(_ id: String) -> Bool {
        guard var download = index.downloads[id], !ModelPiecePlan(bytes: download.entry.bytes, pieceBytes: download.pieceBytes).isWholeFile else {
            return false
        }
        order(.discard(download))
        download.run = Self.newRun()
        download.pieceBytes = download.entry.bytes
        index.downloads[id] = download
        underway = underway.filter { $0.key.model != id }
        arrived[id] = 0
        // (Without its folder the next start would take the download for a cancelled one.)
        try? files.makeFolder(files.run(id, download.run))
        save()
        order(.goOn(id))
        publish()
        return true
    }

    /// Joins the pieces, compares the file with the catalog and gives it its final name.
    private func check(_ id: String) {
        guard let download = index.downloads[id], checking.insert(id).inserted else { return }
        retries.removeValue(forKey: id)?.cancel()
        // Every piece is here: what still runs is a second request for one of them.
        order(.stop(model: id, run: download.run))
        publish()
        let staging = staging(download)
        let whole = staging.whole
        Task { @MainActor [weak self, worker] in
            let read: Result<(sha256: String, stamp: FileStamp), any Error>
            do {
                read = .success(try await worker.run { stop in
                    try staging.join(stop: stop)
                    return try ModelFile.digest(of: whole, stop: stop)
                })
            } catch {
                read = .failure(error)
            }
            self?.checked(id, download, read)
        }
    }

    private func checked(_ id: String, _ download: Index.Download, _ read: Result<(sha256: String, stamp: FileStamp), any Error>) {
        checking.remove(id)
        let staging = staging(download)
        defer { publish() }
        guard index.downloads[id]?.run == download.run else {
            staging.remove() // cancelled meanwhile
            saveAgain()
            return
        }
        switch read {
        case .success(let found) where found.stamp.bytes == download.entry.bytes && found.sha256 == download.entry.sha256:
            guard store(staging.whole, found.stamp, as: download.entry, isOwnFile: false) else {
                halt(id)
                failures[id] = "The model could not be stored on this phone. \(kept(id))"
                return
            }
            staging.remove()
            onInstalled?(id)
        case .success:
            index.downloads[id] = nil
            arrived[id] = nil
            save()
            staging.remove()
            failures[id] = "The file that arrived is not the one Jarvis expects, so it was deleted. Download it again."
        case .failure(let error):
            halt(id)
            failures[id] = (error as? ModelFileError)?.isStorageFull == true
                ? "There is not enough free space to put the file together. \(kept(id))"
                : "The file could not be checked (\(error)). \(kept(id))"
        }
    }

    /// What a download that has stopped can go on from. (Not all that had arrived: what was there
    /// of pieces that were not complete is gone.)
    private func kept(_ id: String) -> String {
        guard let download = index.downloads[id], let bytes = arrived[id], bytes > 0 else { return "Nothing of it was complete yet." }
        return "\(ModelSize.words(bytes)) of \(ModelSize.words(download.entry.bytes)) is kept."
    }

    /// Gives a checked file its final name, in one step, then records it. (Ended in between:
    /// `recover` finds the file at the next start.)
    private func store(_ file: URL, _ stamp: FileStamp, as entry: LocalModelEntry, isOwnFile: Bool) -> Bool {
        let target = files.model(entry.id)
        guard (try? ModelFile.move(file, over: target)) != nil else { return false }
        guard ModelFile.stamp(target) == stamp else {
            try? FileManager.default.removeItem(at: target)
            return false
        }
        ModelFile.setAttributes(target)
        index.installed[entry.id] = Index.Installed(entry: entry, modifiedNs: stamp.modifiedNs, isOwnFile: isOwnFile)
        // In the same save: a list that has the model as installed and as on its way would have it
        // fetched a second time after a restart.
        index.downloads[entry.id] = nil
        arrived[entry.id] = nil
        failures[entry.id] = nil
        save()
        return true
    }

    // MARK: - Files the owner brings

    /// Copies a model file from outside Jarvis in as "your own file": Jarvis has no idea what
    /// it is, so it records the file's size, date and SHA-256 and holds it to them from then
    /// on. Returns its id, or why it was not taken.
    public func importFile(_ source: URL, name: String) async -> Result<String, ModelUnavailable> {
        if let problem { return .failure(ModelUnavailable(problem)) }
        guard !isImporting else { return .failure(ModelUnavailable("Another file is being copied. Wait until it is done.")) }
        isImporting = true
        told = nil
        publish()
        defer {
            isImporting = false
            publish()
        }
        let copy = files.incoming.appendingPathComponent("own-file.part")
        let read: (sha256: String, stamp: FileStamp)
        do {
            // Also the first look at the file waits on the worker: it may still be coming from
            // the owner's cloud storage.
            let size = try await worker.run { _ in ModelFile.looksLikeGGUF(source) ? ModelFile.size(source) : nil }
            guard let size else {
                return .failure(ModelUnavailable("This is not a model file Jarvis can read. It needs a file in the GGUF format."))
            }
            if let refusal = roomRefusal(for: "This file", need: size + Self.spareBytes) { return .failure(ModelUnavailable(refusal)) }
            try files.makeFolder(files.directory)
            try files.makeFolder(files.incoming)
            read = try await worker.run { stop in
                try? FileManager.default.removeItem(at: copy)
                try ModelFile.append(source, to: copy, stop: stop)
                return try ModelFile.digest(of: copy, stop: stop)
            }
        } catch {
            try? FileManager.default.removeItem(at: copy)
            let full = (error as? ModelFileError)?.isStorageFull == true
            return .failure(ModelUnavailable(full ? "There is not enough free space for this file."
                : "The file could not be copied (\(error))."))
        }
        defer { try? FileManager.default.removeItem(at: copy) }
        let id = Self.ownID(read.sha256)
        guard index.installed[id] == nil else { return .success(id) }
        var entry = Self.ownEntry(id: id, name: Self.shownName(name), sha256: read.sha256, bytes: read.stamp.bytes)
        if let memoryNeed {
            // One the engine cannot run is not kept. (A file that ends Jarvis here, which the
            // engine does not rule out, is not kept either: the copy goes at the next start.)
            do {
                entry.memoryBytes = try await worker.run { [options = entry.engineOptions] _ in try memoryNeed(copy.path, options) }
            } catch LocalModelError.NotBuiltIn {
                // Nobody to ask: `ownEntry` has a number for this.
            } catch {
                return .failure(ModelUnavailable((error as? LocalModelError)?.wordsAboutNewFile
                    ?? "Jarvis could not look into this file (\(error))."))
            }
        }
        guard store(copy, read.stamp, as: entry, isOwnFile: true) else {
            return .failure(ModelUnavailable("The file could not be stored on this phone."))
        }
        onInstalled?(id)
        return .success(id)
    }

    /// The id of a file the owner brought, from its contents: the same file brought twice is
    /// one model.
    static func ownID(_ sha256: String) -> String { "own-" + sha256.prefix(16) }

    static func ownEntry(id: String, name: String, sha256: String, bytes: Int64) -> LocalModelEntry {
        LocalModelEntry(
            id: id, name: name, note: "Your own file. Jarvis does not know this model and has not tested it.",
            url: nil, bytes: bytes, sha256: sha256, licence: nil, licenceURL: nil, template: .fromFile,
            // The window of the evaluation, like the catalog's models.
            contextTokens: 4_096,
            // Until the engine has been asked: as much as the hungriest of the catalog's.
            memoryBytes: LocalModelCatalog.standard.map(\.memoryBytes).max() ?? 0
        )
    }

    /// A file's name as a row shows it. It is somebody else's text: letters, digits, spaces
    /// and a little punctuation, at most 60 characters.
    static func shownName(_ name: String) -> String {
        let base = name.lowercased().hasSuffix(".gguf") ? String(name.dropLast(5)) : name
        let kept = base.filter { $0.isLetter || $0.isNumber || " .-_()+".contains($0) }
        let text = kept.prefix(60).trimmingCharacters(in: .whitespaces)
        return text.isEmpty ? "Model file" : text
    }

    /// The model to get when there is none yet: the first of the offered ones that can run here.
    /// `nil` once one is installed, and when none can.
    public var recommended: String? {
        guard !items.contains(where: { $0.state == .installed }) else { return nil }
        return items.first { $0.entry.url != nil && $0.obstacle == nil }?.id
    }

    /// Under the models, when one of them needs more memory than iOS leaves for it: the limit of
    /// this installation and what helps, in one sentence.
    public var memoryNote: String? {
        guard let need = items.filter({ $0.obstacle != nil }).map(\.entry.memoryBytes).min(), let limit = memory.limitBytes() else { return nil }
        return ModelMemory.whatHelps(under: limit, need: need)
    }

    // MARK: - Using and deleting

    /// What a task needs to open `id`; nil when it is not installed.
    public func usable(_ id: String) -> UsableModel? {
        guard problem == nil, let installed = index.installed[id] else { return nil }
        return UsableModel(entry: entry(of: installed), isOwnFile: installed.isOwnFile, file: files.model(id),
                           modifiedNs: installed.modifiedNs)
    }

    /// What is known about an installed file: what the catalog says now, as long as it is about
    /// this very file (an update of Jarvis can know more about it), otherwise the record.
    private func entry(of installed: Index.Installed) -> LocalModelEntry {
        let record = installed.entry
        guard !installed.isOwnFile, let now = catalog.first(where: { $0.id == record.id }),
              now.sha256 == record.sha256, now.bytes == record.bytes else { return record }
        return now
    }

    /// The file of `id` turned out to be another than the recorded one: it is deleted.
    public func removeWrongFile(_ id: String) {
        guard let installed = index.installed[id] else { return }
        forget(id, installed, because: "changed on this phone, so Jarvis deleted it")
        save()
        publish()
    }

    /// Deletes an installed model. Returns why not, in the owner's words.
    public func delete(_ id: String) async -> String? {
        let refusal = "A task is using this model. Stop the task, or wait until it has ended."
        guard index.installed[id] != nil else { return nil }
        guard !isInUse(id) else { return refusal }
        await letGo?(id)
        // A task may have begun while the model was given back.
        guard index.installed[id] != nil else { return nil }
        guard !isInUse(id) else { return refusal }
        do {
            try FileManager.default.removeItem(at: files.model(id))
        } catch where ModelFile.stamp(files.model(id)) != nil {
            return "The file could not be deleted (\(StoredFile.describe(error)))."
        } catch {} // it was gone already
        index.installed[id] = nil
        failures[id] = nil
        save()
        publish()
        return nil
    }

    /// The owner has read `notice`. What it says about an unsaved list stays until it is saved,
    /// which is tried again here.
    public func dismissNotice() {
        told = nil
        saveAgain()
        publish()
    }

    // MARK: - Helpers

    private static func newRun() -> String { String(UUID().uuidString.lowercased().prefix(8)) }

    private func staging(_ download: Index.Download) -> ModelStaging {
        ModelStaging(files: files, model: download.entry.id, run: download.run,
                     plan: ModelPiecePlan(bytes: download.entry.bytes, pieceBytes: download.pieceBytes))
    }

    /// Whether `piece` belongs to the download that is going on (not paused, not cancelled,
    /// not being checked).
    private func isCurrent(_ piece: ModelPieceID) -> Bool {
        guard let download = index.downloads[piece.model] else { return false }
        return download.run == piece.run && !download.paused && !checking.contains(piece.model)
    }

    /// Bytes that have arrived: the complete pieces and what is reported of the others.
    private func received(_ id: String) -> Int64 {
        guard let download = index.downloads[id] else { return 0 }
        return min((arrived[id] ?? 0) + unfinished(id), download.entry.bytes)
    }

    /// Bytes that have arrived of the pieces that are not complete.
    private func unfinished(_ id: String) -> Int64 {
        guard let download = index.downloads[id] else { return 0 }
        return underway.filter { $0.key.model == id && $0.key.run == download.run }.values.reduce(0, +)
    }

    /// How much must be free for `download(id)` to start, or a download that goes on to come to
    /// its end; 0 once the model is installed.
    public func storageNeeded(_ id: String) -> Int64 {
        guard index.installed[id] == nil, let entry = catalog.first(where: { $0.id == id }) else { return 0 }
        // What has arrived has its room already, also of pieces that are not complete: should they
        // have to be fetched again, the system deletes that first.
        let left = entry.bytes - received(id)
        // One piece more than what is left: the pieces are joined one by one.
        return left + min(index.downloads[id]?.pieceBytes ?? pieceBytes, entry.bytes) + Self.spareBytes
    }

    /// Why there is no room for something that needs `need` bytes; nil when there is.
    private func roomRefusal(for name: String, need: Int64) -> String? {
        // The folder may not exist yet: its nearest existing parent is on the same volume.
        var place = files.directory
        while !FileManager.default.fileExists(atPath: place.path), place.pathComponents.count > 1 { place.deleteLastPathComponent() }
        guard let free = storage.freeBytes(at: place) else {
            return "Jarvis could not find out how much space is free on this phone, so it did not start."
        }
        guard free < need else { return nil }
        return "There is not enough free space. \(name) needs \(ModelSize.words(need)), and \(ModelSize.words(free)) is free."
    }

    /// Why `entry` cannot run here, as Jarvis is installed; nil when it may.
    private func obstacle(to entry: LocalModelEntry) -> String? {
        guard let limit = memory.limitBytes() else { return nil }
        let room = ModelMemory.room(under: limit)
        guard room < entry.memoryBytes else { return nil }
        return "It needs \(ModelSize.words(entry.memoryBytes)) of memory, and iOS leaves Jarvis \(ModelSize.words(room)) for a model."
    }

    private func writeIndex() throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try StoredFile.write(try encoder.encode(index), to: files.index, files: list)
        unsaved = nil
    }

    /// Writes the list down. What is here the files themselves say, and the next start reads them
    /// (`adoptFiles`, `recover`); that a download was paused or cancelled only the list says, so a
    /// failure is told (`notice`) and tried again.
    private func save() {
        do { try writeIndex() } catch { unsaved = StoredFile.describe(error) }
    }

    /// Writes the list down when that has failed before. The app calls it every 20 seconds:
    /// Jarvis may be ended before anything else happens here.
    public func saveAgain() {
        guard unsaved != nil else { return }
        save()
        publish()
    }

    private func state(of id: String) -> ModelState {
        if checking.contains(id) { return .checking }
        if index.installed[id] != nil { return .installed }
        if let failure = failures[id] { return .failed(failure) }
        guard let download = index.downloads[id] else { return .notInstalled }
        let total = download.entry.bytes
        if download.paused { return .paused(bytes: arrived[id] ?? 0, total: total) }
        // In steps of a thousandth: the many reports of a download must not redraw the screen
        // each time.
        return .downloading(bytes: Self.stepped(received(id), of: total), total: total)
    }

    private static func stepped(_ bytes: Int64, of total: Int64) -> Int64 {
        let step = max(total / 1_000, 1)
        return bytes / step * step
    }

    /// Rebuilds the rows and tells the screen when something changed.
    private func publish() {
        var rows = catalog.map { entry in
            let download = index.downloads[entry.id]
            let waits = download?.paused == false && !checking.contains(entry.id) ? download.flatMap(wait(of:)) : nil
            let shown = index.installed[entry.id].map(self.entry(of:)) ?? entry
            return ModelItem(entry: shown, isOwnFile: false, state: state(of: entry.id),
                             arrivedBytes: download == nil ? 0 : arrived[entry.id] ?? 0,
                             unfinishedBytes: Self.stepped(unfinished(entry.id), of: entry.bytes), waitsFor: waits, obstacle: obstacle(to: shown))
        }
        for (id, installed) in index.installed.sorted(by: { $0.key < $1.key }) where !catalog.contains(where: { $0.id == id }) {
            rows.append(ModelItem(entry: installed.entry, isOwnFile: installed.isOwnFile, state: .installed, obstacle: obstacle(to: installed.entry)))
        }
        let now = Published(items: rows, problem: problem, notice: notice, isImporting: isImporting)
        guard now != published else { return }
        published = now
        items = rows
        onChange?()
    }

    private struct Published: Equatable {
        var items: [ModelItem]
        var problem: String?
        var notice: String?
        var isImporting: Bool
    }

    private var published: Published?
}

/// Why no model can run a task, in one sentence for the owner that says what to do.
public struct ModelUnavailable: Error, Sendable, Equatable, CustomStringConvertible {
    public let description: String

    public init(_ description: String) {
        self.description = description
    }
}
