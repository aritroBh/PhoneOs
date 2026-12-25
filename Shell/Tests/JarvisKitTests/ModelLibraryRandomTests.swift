import Foundation
import Synchronization
import Testing
@testable import JarvisKit

/// Two models, a server, a network and an owner that do anything at any time.
@MainActor
private final class RandomWorld {
    private let directory: URL
    private let files: ModelFiles
    /// The right bytes, by id.
    private let contents: [String: Data]
    private let ids: [String]
    private var transfer: FakeTransfer
    private var network: FakeNetwork
    private var sleep = ManualSleep()
    private var library: ModelLibrary
    private var luck: SeededLuck
    private var networkNow = ModelNetwork.open
    private var isInFront = false
    /// Pieces at a time in front.
    private static let atOnce = 2
    /// Models whose download may use mobile data: the owner said so since it was begun.
    private var agreed: Set<String> = []
    /// Downloads (by their run) that were seen to use mobile data rightly.
    private var agreedRuns: Set<String> = []
    private var seen = 0
    /// What was done, for the message of a failure.
    private(set) var log: [String] = []

    init(seed: UInt64) {
        directory = scratchDirectory("random-\(seed)")
        files = ModelFiles(directory: directory.appendingPathComponent("Models", isDirectory: true))
        luck = SeededLuck(state: seed)
        // Four pieces and three, the last ones shorter.
        contents = ["one": modelBytes(3_500, seed: 1), "two": modelBytes(2_200, seed: 2)]
        ids = contents.keys.sorted()
        transfer = FakeTransfer(files: files)
        network = FakeNetwork()
        library = Self.library(files, contents, transfer, network, sleep)
    }

    func cleanUp() {
        sleep.wake()
        try? FileManager.default.removeItem(at: directory)
    }

    private static func library(_ files: ModelFiles, _ contents: [String: Data], _ transfer: FakeTransfer, _ network: FakeNetwork,
                                _ sleep: ManualSleep) -> ModelLibrary {
        let catalog = contents.sorted { $0.key < $1.key }.map { modelEntry($0.key, content: $0.value, name: "Model \($0.key)") }
        return ModelLibrary(files: files, catalog: catalog, transfer: transfer, storage: FakeStorage(), network: network, pieceBytes: 1_000,
                            piecesAtOnce: atOnce, sleep: { try await sleep.sleep($0) })
    }

    private func pick<T>(_ list: [T]) -> T { list[Int.random(in: 0..<list.count, using: &luck)] }
    private func state(_ id: String) -> ModelState { library.items.first { $0.id == id }?.state ?? .notInstalled }
    private var running: [ModelPieceID] { transfer.state.withLock { $0.running.keys.sorted { "\($0)" < "\($1)" } } }

    /// Ends the running piece `id` with `why`.
    private func stop(_ id: ModelPieceID, _ why: ModelTransferProblem) {
        transfer.state.withLock { $0.running[id] = nil }
        transfer.report(.stopped(id, why))
    }

    // MARK: Steps

    func start() async { await library.start() }

    /// One thing happens. After most, everything it leads to is waited for; the next thing
    /// comes in the middle of it otherwise.
    func step() async throws {
        try await act()
        if Int.random(in: 0..<10, using: &luck) < 7 { try await settle() }
        check()
    }

    private func act() async throws {
        let id = pick(ids)
        // With both installed nothing more would happen, and with nothing going on not much.
        if ids.allSatisfy({ state($0) == .installed }) {
            log.append("delete \(id), as both are here")
            _ = await library.delete(id)
        }
        let idle = !library.items.contains { if case .downloading = $0.state { true } else { false } }
        if idle, Bool.random(using: &luck) { return await download(id) }
        switch Int.random(in: 0..<100, using: &luck) {
        case 0..<6:
            await download(id)
        case 6..<12:
            log.append("pause \(id)")
            library.pause(id)
        case 12..<15:
            log.append("cancel \(id)")
            library.cancel(id)
            // What the owner agreed to for this download is over once nothing of it is on its way.
            try await settle()
            check()
            agreed.remove(id)
        case 15..<18:
            log.append("delete \(id)")
            _ = await library.delete(id)
        case 18..<24:
            networkNow = pick([.open, .open, .limited(.mobileData), .offline])
            log.append("network \(networkNow)")
            network.become(networkNow)
        case 24..<31:
            log.append("the pause before the next attempt ends")
            sleep.wake()
        case 31..<35:
            try await relaunch()
        case 38..<44:
            isInFront.toggle()
            log.append(isInFront ? "in front" : "away")
            if isInFront { library.cameToFront() } else { await library.leaveFront(within: .seconds(20)) }
        case 44..<47:
            try await wokenByTheSystem()
        case 35..<38:
            log.append("reports about a download that is over")
            let old = ModelPieceID(model: id, run: "0ld", index: 0)
            for event in [ModelTransferEvent.received(old, bytes: 900), .finished(old, status: 206), .stopped(old, .connectionLost)] { transfer.report(event) }
        default:
            guard !running.isEmpty else { return }
            serverActs(pick(running))
        }
    }

    private func download(_ id: String) async {
        let mobile = Bool.random(using: &luck)
        log.append("download \(id)\(mobile ? " also on mobile data" : "")")
        if mobile { agreed.insert(id) }
        let answer = await library.download(id, useMobileData: mobile)
        if case .asksForMobileData = answer { #expect(!mobile && networkNow == .limited(.mobileData), "\(log)") }
    }

    /// iOS wakes Jarvis because its downloads have ended, and suspends it when it says that it is
    /// done: whatever is still missing has to be with the system then.
    private func wokenByTheSystem() async throws {
        if isInFront { await library.leaveFront(within: .seconds(20)) }
        isInFront = false
        log.append("woken by the system")
        let isDone = Mutex(false)
        let wake = Task { [library] in
            await library.settle(within: .seconds(20))
            isDone.withLock { $0 = true }
        }
        try await eventually("the wake-up to end") {
            transfer.report(.caughtUp)
            return isDone.withLock { $0 }
        }
        await wake.value
        for item in library.items {
            guard case .downloading = item.state else { continue }
            let requests = transfer.state.withLock { Array($0.running.values) }
            #expect(item.arrivedBytes + requests.reduce(0) { $0 + Int64($1.range.count) } == item.entry.bytes,
                    "suspended while \(item.id) has \(item.arrivedBytes) and \(running) run, after \(log)")
        }
    }

    /// The server or the network has its say about one running piece.
    private func serverActs(_ piece: ModelPieceID) {
        guard let content = contents[piece.model], let size = transfer.state.withLock({ $0.running[piece]?.range.count }) else { return }
        let luckyNumber = Int.random(in: 0..<100, using: &luck)
        log.append("\(piece): \(luckyNumber)")
        switch luckyNumber {
        case 0..<60: transfer.arrive(piece, content)
        case 60..<66: transfer.progress(piece, bytes: Int64.random(in: 0...Int64(size), using: &luck))
        case 66..<72: transfer.arrive(piece, content, answer: modelBytes(size, seed: 77)) // other bytes, the right number
        case 72..<76: transfer.arrive(piece, content, answer: Data(content.prefix(size - 1)))
        case 76..<79: transfer.arrive(piece, content, answer: Data(repeating: 0, count: size + 1))
        case 79..<83: transfer.arrive(piece, content, answer: Data("not found".utf8), status: 404)
        case 83..<87: stop(piece, .rangeIgnored)
        case 87..<89: stop(piece, .storageFull)
        case 89..<95: stop(piece, .connectionLost)
        default: transfer.dropAll()
        }
    }

    /// Jarvis is closed and opened again. The system's downloads went on, or were lost too.
    private func relaunch() async throws {
        // (Closed while a file is being put together: `ModelRestartTests`. Here the old library's
        // thread would go on in the same folder, which a closed process does not.)
        while library.items.contains(where: { $0.state == .checking }) { try await settle() }
        let goOn = Bool.random(using: &luck), damaged = Int.random(in: 0..<4, using: &luck) == 0
        log.append("closed and opened\(goOn ? "" : ", downloads lost")\(damaged ? ", the list of models damaged" : "")")
        let (oldSleep, stillRunning) = (sleep, transfer.state.withLock { $0.running })
        transfer = FakeTransfer(files: files)
        if goOn { transfer.state.withLock { $0.running = stillRunning } }
        network = FakeNetwork(networkNow)
        sleep = ManualSleep()
        seen = 0
        if damaged { try? Data("{".utf8).write(to: files.index) }
        library = Self.library(files, contents, transfer, network, sleep)
        oldSleep.wake()
        // Opened by the owner, or started by the system in the background.
        isInFront = Bool.random(using: &luck)
        if isInFront { library.cameToFront() }
        await library.start()
    }

    // MARK: What must hold

    /// Waits until everything that was reported and touched has had its effect: the file that
    /// was complete is checked, what runs is what should run, and nothing of a download that
    /// is over stays behind.
    func settle() async throws {
        let before = library.catchUps
        transfer.report(.caughtUp)
        do {
            try await eventually("the library to settle") {
                library.catchUps > before && !library.items.contains { $0.state == .checking } && runsWhatItShould && keepsWhatItShould
            }
        } catch {
            Issue.record("\(library.items.map { ($0.id, $0.state, $0.arrivedBytes) }), running \(running), folders \(folders), after \(log)")
            throw error
        }
    }

    /// Nothing runs but the missing pieces of the one download that is going on, and those all
    /// do (in front at least as many as are to run at a time), unless it waits for a network or
    /// for its next attempt.
    private var runsWhatItShould: Bool {
        let going = library.items.filter { if case .downloading = $0.state { true } else { false } }
        let requests = transfer.state.withLock { Array($0.running.values) }
        guard let item = going.first else { return requests.isEmpty }
        guard going.count == 1, requests.allSatisfy({ $0.id.model == item.id }), Set(requests.map(\.id.run)).count <= 1 else { return false }
        if item.waitsFor != nil || sleep.waiting > 0 { return true }
        return item.arrivedBytes + requests.reduce(0) { $0 + Int64($1.range.count) } == item.entry.bytes
            || isInFront && requests.count >= Self.atOnce
    }

    /// At any moment, also in the middle of something.
    private func check() {
        for (id, content) in contents {
            if let stored = try? Data(contentsOf: files.model(id)) {
                #expect(stored == content, "a wrong file has the name of \(id) after \(log)")
            } else {
                #expect(state(id) != .installed, "\(id) is listed as installed without a file after \(log)")
            }
        }
        let started = transfer.started
        for request in started.dropFirst(seen) where request.mayUseLimitedNetwork {
            #expect(agreed.contains(request.id.model) || agreedRuns.contains(request.id.run), "mobile data without the owner's consent after \(log)")
            agreedRuns.insert(request.id.run)
        }
        seen = started.count
    }

    /// One folder for a download that goes on or can go on, none for any other.
    private var keepsWhatItShould: Bool {
        ids.allSatisfy { id in
            let own = folders.filter { $0.hasPrefix("\(id)-") }.count
            return switch state(id) {
            case .installed, .notInstalled: own == 0
            default: own <= 1
            }
        }
    }

    private var folders: [String] { ((try? FileManager.default.contentsOfDirectory(atPath: files.incoming.path)) ?? []).sorted() }

    /// The network is good again and the server sends the right bytes: whatever happened, the
    /// owner can still get both models. A wrong piece that arrived before is found by the check
    /// of the whole file, so a second attempt may be needed, never a third.
    func finish() async throws {
        log.append("all is well again")
        networkNow = .open
        network.become(.open)
        try await settle()
        for id in ids {
            for item in library.items { library.pause(item.id) }
            var attempts = 0
            while state(id) != .installed {
                attempts += 1
                try #require(attempts <= 2, "\(id): \(state(id)) after \(log)")
                let answer = await library.download(id)
                try #require(answer == .started, "\(id): \(answer) after \(log)")
                try await eventually("\(id) to arrive") {
                    sleep.wake()
                    for piece in running { transfer.arrive(piece, contents[piece.model] ?? Data()) }
                    if state(id) == .installed { return true }
                    return state(id).failure != nil
                }
            }
        }
        try await settle()
        check()
        #expect(ids.allSatisfy { state($0) == .installed }, "\(log)")
        #expect(folders.isEmpty, "\(folders) after \(log)")
    }
}

/// The rows of `ModelLibraryTests` each play one story. Here touches, answers of the server,
/// drops, changes of the network and restarts come in any order, from fixed seeds.
@Suite("Model library: anything in any order", .timeLimit(.minutes(1)))
@MainActor
struct ModelLibraryRandomTests {
    @Test("no wrong file gets a name, nothing runs that should not, and the models can always still be had", arguments: 1...8)
    func anyOrder(seed: UInt64) async throws {
        let world = RandomWorld(seed: seed)
        defer { world.cleanUp() }
        await world.start()
        for _ in 0..<100 { try await world.step() }
        try await world.finish()
    }
}
