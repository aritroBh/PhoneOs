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
    /// The phone has only a limited network, and the owner did not agree to use it.
    case wifi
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
    /// The download goes on by itself when this comes.
    public let waitsFor: ModelWait?
    /// Why it cannot run on this phone at all, in the owner's words: then it is not offered
    /// for download, and no task starts on it.
    public let obstacle: String?

    public var id: String { entry.id }

    public init(entry: LocalModelEntry, isOwnFile: Bool, state: ModelState, arrivedBytes: Int64 = 0, waitsFor: ModelWait? = nil,
                obstacle: String? = nil) {
        self.entry = entry
        self.isOwnFile = isOwnFile
        self.state = state
        self.arrivedBytes = arrivedBytes
        self.waitsFor = waitsFor
        self.obstacle = obstacle
    }
}

/// What a touch on Download led to.
public enum ModelDownloadAnswer: Sendable, Equatable {
    case started
    /// The phone is on mobile data, a hotspot or in Low Data Mode. Tell the owner that
    /// `bytes` are still to come, and call `download` again with their consent.
    case asksForMobileData(bytes: Int64)
    /// Why nothing was started, in the owner's words.
    case refused(String)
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
    /// What the tasks are refused with while the list of models cannot be read.
    public static let unreadable = "Jarvis cannot read its models yet. Unlock the phone and try again."

    /// The offered models first, in the catalog's order, then what else is installed.
    public private(set) var items: [ModelItem] = []
    /// Why the library cannot be used now (its list could not be read), in the owner's words.
    public private(set) var problem: String?
    /// Something the owner should know that belongs to no row (a file they brought was gone
    /// or changed).
    public private(set) var notice: String?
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
    /// An injected pause (tests); nil sleeps on the continuous clock.
    private let sleep: (@Sendable (Duration) async throws -> Void)?
    /// Reads and joins files of several gigabytes.
    private let worker = BlockingWorker(name: "jarvis.models.files")

    private var index = Index()
    private var started = false
    /// The list has been read (none counts as read), and what is on the disk was compared with it.
    private var isRead = false
    private var isTakenUp = false
    private var consumers: [Task<Void, Never>] = []
    /// What the transfer is told, one order after the other: a Continue right after a Pause
    /// must not reach it first.
    private let orders: AsyncStream<Order>
    private let orderSink: AsyncStream<Order>.Continuation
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
    private var networkNow: ModelNetwork = .open

    private enum Order {
        /// Fetch what is missing, or check the file when nothing is.
        case goOn(String)
        case stop(model: String, run: String)
        /// Stop and delete everything that arrived.
        case discard(Index.Download)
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

    /// `pieceBytes` and `sleep` are seams for tests.
    init(files: ModelFiles, catalog: [LocalModelEntry], transfer: any ModelTransferring, storage: any ModelStorage,
         network: any ModelNetworkReading, memory: any ModelMemoryReading = UnknownMemory(), pieceBytes: Int64,
         sleep: (@Sendable (Duration) async throws -> Void)? = nil) {
        self.files = files
        self.catalog = catalog
        self.transfer = transfer
        self.storage = storage
        self.network = network
        self.memory = memory
        self.pieceBytes = pieceBytes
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
        switch StoredFile.read(files.index, decode: { try JSONDecoder().decode(Index.self, from: $0) }) {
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
        }
        problem = nil
        return true
    }

    private func takeUp() async {
        let lost = adoptFiles()
        // A download whose model this build offers from another file (or not at all) is over.
        for (id, download) in index.downloads {
            let entry = catalog.first { $0.id == id }
            if entry?.url != download.entry.url || entry?.bytes != download.entry.bytes || entry?.sha256 != download.entry.sha256 {
                index.downloads[id] = nil
            }
        }
        files.removeStrays(keeping: Set(index.downloads.map { "\($0.key)-\($0.value.run)" }))
        save()
        for (id, download) in index.downloads { arrived[id] = staging(download).arrivedBytes }
        networkNow = await network.current()
        listen()
        publish()
        // What the system still fetches from before the restart: the pieces of a download that
        // is going on are left alone, all others stop.
        let running = await transfer.running()
        for piece in Set(running.map { ModelPieceID(model: $0.model, run: $0.run, index: 0) }) {
            let download = index.downloads[piece.model]
            if download?.run != piece.run || download?.paused == true {
                orderSink.yield(.stop(model: piece.model, run: piece.run))
            }
        }
        for (id, download) in index.downloads where !download.paused { orderSink.yield(.goOn(id)) }
        for id in lost { await recover(id) }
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

    /// A model file without a record (the list was damaged, or Jarvis ended between storing a
    /// file and writing it down): it is read whole. A file with the catalog's SHA-256 is that
    /// model; a file the owner brought is known by its name, which holds the start of its
    /// SHA-256. Anything else is deleted.
    private func recover(_ id: String) async {
        guard index.installed[id] == nil, checking.insert(id).inserted else { return }
        publish()
        let file = files.model(id)
        let read = try? await worker.run { try ModelFile.digest(of: file, stop: $0) }
        checking.remove(id)
        if let read, let entry = catalog.first(where: { $0.id == id }), read.stamp.bytes == entry.bytes, read.sha256 == entry.sha256 {
            index.installed[id] = Index.Installed(entry: entry, modifiedNs: read.stamp.modifiedNs, isOwnFile: false)
        } else if let read, id == Self.ownID(read.sha256) {
            let entry = Self.ownEntry(id: id, name: "Model file", sha256: read.sha256, bytes: read.stamp.bytes)
            index.installed[id] = Index.Installed(entry: entry, modifiedNs: read.stamp.modifiedNs, isOwnFile: true)
        } else {
            try? FileManager.default.removeItem(at: file)
        }
        save()
        publish()
    }

    private func forget(_ id: String, _ installed: Index.Installed, because why: String) {
        try? FileManager.default.removeItem(at: files.model(id))
        index.installed[id] = nil
        let text = "The file of \(installed.entry.name) \(why)."
        if catalog.contains(where: { $0.id == id }) {
            failures[id] = text + " Download it again to use it."
        } else {
            notice = text
        }
    }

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
                for await order in orders { await self?.carryOut(order) }
            },
        ]
    }

    deinit {
        orderSink.finish()
        consumers.forEach { $0.cancel() }
    }

    // MARK: - Downloading

    /// The owner touched Download (or Continue, or Try again) on `id`. `useMobileData`: they
    /// were told the size and agreed to use a limited network for it.
    public func download(_ id: String, useMobileData: Bool = false) async -> ModelDownloadAnswer {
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
        if networkNow == .offline { return .refused("This phone is offline. Connect to Wi-Fi and try again.") }

        let known = index.downloads[id]
        if let known { arrived[id] = staging(known).arrivedBytes }
        let left = entry.bytes - (known == nil ? 0 : arrived[id] ?? 0)
        let consent = useMobileData || known?.mayUseLimitedNetwork == true
        if networkNow == .limited, !consent { return .asksForMobileData(bytes: left) }
        // One piece more than what is left: the pieces are joined one by one.
        let piece = min(known?.pieceBytes ?? pieceBytes, entry.bytes)
        if let refusal = roomRefusal(for: entry.name, bytes: left + piece) { return .refused(refusal) }

        var download = known ?? Index.Download(entry: entry, run: Self.newRun(), pieceBytes: pieceBytes, mayUseLimitedNetwork: false, paused: false)
        let consentIsNew = consent && !download.mayUseLimitedNetwork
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
        if known?.paused == false, consentIsNew {
            // The pieces that wait were asked for without mobile data: they start again.
            underway = underway.filter { $0.key.model != id }
            orderSink.yield(.stop(model: id, run: download.run))
        }
        orderSink.yield(.goOn(id))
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
            orderSink.yield(.discard(download))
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
        orderSink.yield(.stop(model: id, run: download.run))
    }

    private func carryOut(_ order: Order) async {
        switch order {
        case .stop(let model, let run):
            await transfer.stop(model: model, run: run)
        case .discard(let download):
            await transfer.stop(model: download.entry.id, run: download.run)
            // While its file is being checked, `check` deletes the folder when it returns.
            if !checking.contains(download.entry.id) { staging(download).remove() }
        case .goOn(let id):
            guard let download = index.downloads[id], !download.paused, !checking.contains(id), let url = download.entry.url else { return }
            let staging = staging(download)
            let missing = staging.missing
            if missing.isEmpty {
                check(id)
                return
            }
            await transfer.start(missing.map {
                ModelPieceRequest(id: staging.id($0), url: url, range: staging.plan.range($0), isWholeFile: staging.plan.isWholeFile,
                                  mayUseLimitedNetwork: download.mayUseLimitedNetwork)
            })
        }
    }

    /// For the moment iOS wakes Jarvis because a download has finished, and suspends it again
    /// when it says it is done: returns when everything the system had to say has been read
    /// and a file that is complete now has been checked, or after `limit`. (What is not done
    /// by then goes on the next time Jarvis runs.)
    public func settle(within limit: Duration) async {
        let before = catchUps
        let end = ContinuousClock.now + limit
        while catchUps == before || !checking.isEmpty, ContinuousClock.now < end {
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    private func networkChanged(_ network: ModelNetwork) {
        networkNow = network
        // A download that waited for it goes on (pieces that are being fetched are left alone).
        for (id, download) in index.downloads where !download.paused && wait(of: download) == nil && retries[id] == nil {
            orderSink.yield(.goOn(id))
        }
        publish()
    }

    /// What `download` waits for in the network the phone has now.
    private func wait(of download: Index.Download) -> ModelWait? {
        switch networkNow {
        case .open: nil
        case .limited: download.mayUseLimitedNetwork ? nil : .wifi
        case .offline: .network
        }
    }

    private func handle(_ event: ModelTransferEvent) {
        switch event {
        case .received(let piece, let bytes):
            guard isCurrent(piece) else { return }
            if bytes > underway[piece] ?? 0 { fruitless[piece.model] = nil }
            underway[piece] = bytes
            publish()
        case .finished(let piece, let status):
            guard index.downloads[piece.model]?.run == piece.run else {
                // Of a download that is over, and nobody else would delete it before the next
                // start: the list was lost with it, and the system had gone on.
                try? FileManager.default.removeItem(at: files.run(piece.model, piece.run))
                return
            }
            guard isCurrent(piece), let download = index.downloads[piece.model] else { return }
            let id = piece.model
            underway[piece] = nil
            let staging = staging(download)
            let expected = staging.plan.isWholeFile ? 200 : 206
            guard status == expected, staging.has(piece.index) else {
                try? FileManager.default.removeItem(at: files.piece(piece))
                stopped(id, status == expected ? .connectionLost : status == 200 ? .rangeIgnored : .server(status))
                return
            }
            fruitless[id] = nil
            arrived[id] = staging.arrivedBytes
            publish()
            if staging.missing.isEmpty { check(id) }
        case .stopped(let piece, let why):
            guard isCurrent(piece) else { return }
            stopped(piece.model, why)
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
            failures[id] = "The download stopped: \(why.words). What has arrived is kept."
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
            self.orderSink.yield(.goOn(id))
        }
    }

    /// The server does not send parts of a file: the download begins again as one piece.
    /// Returns false when it is one already.
    private func askForWholeFile(_ id: String) -> Bool {
        guard var download = index.downloads[id], !ModelPiecePlan(bytes: download.entry.bytes, pieceBytes: download.pieceBytes).isWholeFile else {
            return false
        }
        orderSink.yield(.discard(download))
        download.run = Self.newRun()
        download.pieceBytes = download.entry.bytes
        index.downloads[id] = download
        underway = underway.filter { $0.key.model != id }
        arrived[id] = 0
        save()
        orderSink.yield(.goOn(id))
        publish()
        return true
    }

    /// Joins the pieces, compares the file with the catalog and gives it its final name.
    private func check(_ id: String) {
        guard let download = index.downloads[id], checking.insert(id).inserted else { return }
        retries.removeValue(forKey: id)?.cancel()
        // Every piece is here: what still runs is a second request for one of them.
        orderSink.yield(.stop(model: id, run: download.run))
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
            return
        }
        switch read {
        case .success(let found) where found.stamp.bytes == download.entry.bytes && found.sha256 == download.entry.sha256:
            guard store(staging.whole, found.stamp, as: download.entry, isOwnFile: false) else {
                halt(id)
                failures[id] = "The model could not be stored on this phone. What has arrived is kept."
                return
            }
            index.downloads[id] = nil
            arrived[id] = nil
            save()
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
                ? "There is not enough free space to put the file together. What has arrived is kept."
                : "The file could not be checked (\(error)). What has arrived is kept."
        }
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
        notice = nil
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
            if let refusal = roomRefusal(for: "This file", bytes: size) { return .failure(ModelUnavailable(refusal)) }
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

    public func dismissNotice() {
        notice = nil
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
        let partial = underway.filter { $0.key.model == id && $0.key.run == download.run }.values.reduce(0, +)
        return min((arrived[id] ?? 0) + partial, download.entry.bytes)
    }

    /// How much must be free for `download(id)` to start, or a download that goes on to come to
    /// its end; 0 once the model is installed.
    public func storageNeeded(_ id: String) -> Int64 {
        guard index.installed[id] == nil, let entry = catalog.first(where: { $0.id == id }) else { return 0 }
        let known = index.downloads[id]
        let left = entry.bytes - (known == nil ? 0 : arrived[id] ?? 0)
        return left + min(known?.pieceBytes ?? pieceBytes, entry.bytes) + Self.spareBytes
    }

    /// Why there is no room for `bytes` more; nil when there is.
    private func roomRefusal(for name: String, bytes: Int64) -> String? {
        // The folder may not exist yet: its nearest existing parent is on the same volume.
        var place = files.directory
        while !FileManager.default.fileExists(atPath: place.path), place.pathComponents.count > 1 { place.deleteLastPathComponent() }
        guard let free = storage.freeBytes(at: place) else {
            return "Jarvis could not find out how much space is free on this phone, so it did not start."
        }
        let need = bytes + Self.spareBytes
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
        try StoredFile.write(try encoder.encode(index), to: files.index)
    }

    /// Writes the list down. A failure is not told: the files themselves say what is here, and
    /// the next start reads them (`adoptFiles`, `recover`).
    private func save() { try? writeIndex() }

    private func state(of id: String) -> ModelState {
        if checking.contains(id) { return .checking }
        if index.installed[id] != nil { return .installed }
        if let failure = failures[id] { return .failed(failure) }
        guard let download = index.downloads[id] else { return .notInstalled }
        let total = download.entry.bytes
        if download.paused { return .paused(bytes: arrived[id] ?? 0, total: total) }
        // In steps of a thousandth: the many reports of a download must not redraw the screen
        // each time.
        let step = max(total / 1_000, 1)
        return .downloading(bytes: received(id) / step * step, total: total)
    }

    /// Rebuilds the rows and tells the screen when something changed.
    private func publish() {
        var rows = catalog.map { entry in
            let download = index.downloads[entry.id]
            let waits = download?.paused == false && !checking.contains(entry.id) ? download.flatMap(wait(of:)) : nil
            let shown = index.installed[entry.id].map(self.entry(of:)) ?? entry
            return ModelItem(entry: shown, isOwnFile: false, state: state(of: entry.id),
                             arrivedBytes: download == nil ? 0 : arrived[entry.id] ?? 0, waitsFor: waits, obstacle: obstacle(to: shown))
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
