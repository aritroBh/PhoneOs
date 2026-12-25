import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// What reviewers found in the downloads of the models, each as the story they told
/// (docs/reviews/2026-12-24: phone-model.md, restart.md, first-hour.md).
@Suite("Model downloads: what a pause costs", .timeLimit(.minutes(1)))
@MainActor
struct ModelPauseCostTests {
    /// 41 pieces, the last one half as long: as many as the first model of the catalog has.
    private static let many = modelBytes(40_500)

    /// LLM-1. Before, all 41 ran side by side and were complete at almost the same moment, at the
    /// very end: a pause at 2.2 of 2.7 GB kept nothing.
    @Test("in front three pieces run at a time: a pause, or the change to mobile data, throws away no more than those")
    func fewAtATime() async throws {
        let h = LibraryHarness("few-at-a-time", content: Self.many)
        defer { h.cleanUp() }
        h.library.cameToFront()
        try await h.begin()
        for index in 0..<30 {
            try await eventually("three pieces, from \(index)") { h.transfer.runningIndexes == [index, index + 1, index + 2] }
            try await h.arrive(index)
        }
        try await eventually("the next three") { h.transfer.runningIndexes == [30, 31, 32] }
        for index in 30...32 { try h.transfer.progress(index, bytes: 800) }
        try await h.allReportsRead()
        #expect(h.state() == .downloading(bytes: 32_400, total: 40_500))

        // The question names what is really still to come, and what of it comes again.
        h.network.become(.limited(.mobileData))
        #expect(await h.library.download(h.entry.id)
            == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 10_500, again: 2_400)))
        h.network.become(.open)
        h.library.pause(h.entry.id)
        #expect(h.state() == .paused(bytes: 30_000, total: 40_500))

        let before = h.transfer.started.count
        #expect(await h.library.download(h.entry.id) == .started)
        // (Until the pause has reached the transfer, its pieces still run, and could arrive.)
        try await eventually("the pause and the start") { h.library.isIdle }
        try await h.waitFor("the model") { state in
            for index in h.transfer.runningIndexes { if let piece = h.transfer.request(index) { h.transfer.arrive(piece.id, h.content) } }
            return state == .installed
        }
        #expect(h.transfer.started.dropFirst(before).reduce(0) { $0 + $1.range.count } == 10_500)
    }

    @Test("when Jarvis leaves the front the system has every missing piece before Jarvis may be suspended; back in front, few run again")
    func leavesTheFront() async throws {
        let h = LibraryHarness("leaves-the-front", content: Self.many)
        defer { h.cleanUp() }
        h.library.cameToFront()
        try await h.begin()
        #expect(h.transfer.runningIndexes == [0, 1, 2])
        await h.library.leaveFront(within: .seconds(30))
        #expect(h.transfer.runningIndexes == Array(0..<41), "only what the system has goes on without Jarvis")

        // Side by side, these got on while Jarvis was away.
        for (index, bytes) in [(0, 900), (1, 900), (2, 900), (3, 800), (4, 300)] as [(Int, Int64)] { try h.transfer.progress(index, bytes: bytes) }
        h.library.cameToFront()
        try await eventually("a moment for the reports of what arrived") { h.sleep.asked.count == 2 && h.sleep.waiting == 1 }
        #expect(h.sleep.asked.last == ModelLibrary.afterReturn && h.transfer.runningIndexes.count == 41)
        h.sleep.wake()
        // The 300 bytes of piece 4 are thrown away. Those of piece 3 are not: together it would be
        // more than one piece.
        try await eventually("few pieces") { h.transfer.runningIndexes == [0, 1, 2, 3] }
        try await eventually("the row shows what is still there") { h.state() == .downloading(bytes: 3_480, total: 40_500) }

        // From there on the next one begins when fewer than three run.
        try await h.arrive(0)
        try await h.allReportsRead()
        try await eventually("nothing new") { h.library.isIdle && h.transfer.runningIndexes == [1, 2, 3] }
        try await h.arrive(1)
        try await eventually("the next piece") { h.transfer.runningIndexes == [2, 3, 4] }
    }

    @Test("the pause before the next try does not go on while Jarvis is suspended: the system has the pieces")
    func leavesDuringARetry() async throws {
        let h = LibraryHarness("leaves-during-a-retry")
        defer { h.cleanUp() }
        h.library.cameToFront()
        try await h.begin()
        try await h.drop()
        try await eventually("the pause") { h.sleep.asked.contains(ModelLibrary.retryDelays[0]) }
        #expect(h.transfer.runningIndexes.isEmpty)
        await h.library.leaveFront(within: .seconds(30))
        #expect(h.transfer.runningIndexes == [0, 1, 2, 3])
    }

    /// What iOS is asked for from the background it may put off until the phone is on a charger.
    @Test("back in front, pieces of which nothing has arrived are asked for anew")
    func putOff() async throws {
        let h = LibraryHarness("put-off")
        defer { h.cleanUp() }
        try await h.begin()
        try h.transfer.progress(1, bytes: 500)
        h.library.cameToFront()
        try await eventually("a moment") { h.sleep.waiting == 1 }
        h.sleep.wake()
        try await eventually("asked for again") { h.transfer.started.count == 6 }
        #expect(h.transfer.takenBack == [0, 2, 3] && h.transfer.runningIndexes == [0, 1, 2])
    }

    /// Before, "Use mobile data" was refused for want of the very room that the parts of the
    /// running pieces took.
    @Test("what has arrived has its room already, also of pieces that are not complete")
    func roomOfTheParts() async throws {
        let need = Int64(3_500) + LibraryHarness.pieceBytes + ModelLibrary.spareBytes
        let h = LibraryHarness("room-of-the-parts", free: need)
        defer { h.cleanUp() }
        try await h.begin()
        for (index, bytes) in [(0, 800), (1, 800), (2, 800), (3, 400)] as [(Int, Int64)] { try h.transfer.progress(index, bytes: bytes) }
        try await h.allReportsRead()
        h.storage.free.withLock { $0 = need - 2_800 }
        h.network.become(.limited(.mobileData))
        #expect(await h.library.download(h.entry.id)
            == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 3_500, again: 2_800)))
        #expect(h.library.storageNeeded(h.entry.id) == need - 2_800)
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
    }

    @Test("a pause that throws away more than usual asks first, and the question about mobile data says what comes twice")
    func words() {
        func item(_ unfinished: Int64) -> ModelItem {
            ModelItem(entry: modelEntry(content: modelBytes(100)), isOwnFile: false, state: .downloading(bytes: unfinished, total: 2_740_937_888),
                      unfinishedBytes: unfinished)
        }
        // Three pieces of 64 MiB.
        #expect(item(201_326_592).pauseWarning == nil)
        #expect(item(1_900_000_000).pauseWarning
            == "1.9 GB of what has arrived is in parts that are not complete. After a pause they are downloaded again.")
        #expect(ModelDataQuestion(limit: .mobileData, bytes: 2_740_937_888).words(for: "Small")
            == "Small: 2.7 GB to download. This iPhone is on mobile data.")
        #expect(ModelDataQuestion(limit: .hotspot, bytes: 1_400_000_000, again: 900_000_000).words(for: "Small")
            == "Small: 1.4 GB to download, 900 MB of it a second time. This iPhone is on a hotspot, which uses the mobile data of another phone.")
    }

    /// LLM-4. Before, every report of progress began the count again: the same megabytes were
    /// fetched for ever, also over mobile data, and the owner was never told.
    @Test("pieces that break off in the middle bring nothing: after five more tries the owner is told", arguments: [false, true])
    func breaksInTheMiddle(whole: Bool) async throws {
        let h = LibraryHarness("breaks-in-the-middle-\(whole)")
        defer { h.cleanUp() }
        try await h.begin()
        if whole {
            try await h.drop(.rangeIgnored)
            try await eventually("the whole file as one piece") { h.transfer.request(0)?.isWholeFile == true }
        }
        for attempt in 0...ModelLibrary.retryDelays.count {
            try await eventually("attempt \(attempt)") { !h.transfer.runningIndexes.isEmpty }
            for bytes in [100, 200] as [Int64] {
                for index in h.transfer.runningIndexes { try h.transfer.progress(index, bytes: bytes) }
            }
            try await h.drop()
            if attempt < ModelLibrary.retryDelays.count {
                try await eventually("the pause after attempt \(attempt)") { h.sleep.waiting == 1 }
                h.sleep.wake()
            }
        }
        #expect(h.state()?.failure == "The download stopped: the connection was lost. Nothing of it was complete yet.")
        #expect(h.sleep.asked == ModelLibrary.retryDelays)
    }
}

@Suite("Model downloads: what a restart and a full phone leave", .timeLimit(.minutes(1)))
@MainActor
struct ModelDownloadLeftoverTests {
    private func list(_ h: LibraryHarness) throws -> ModelLibrary.Index {
        try JSONDecoder().decode(ModelLibrary.Index.self, from: Data(contentsOf: h.files.index))
    }

    /// START-10. The file of the list could not be written, and nobody was told.
    @Test("a download that was cancelled while the phone was full does not begin again at the next start", arguments: [true, false])
    func cancelledOnAFullPhone(roomComesBack: Bool) async throws {
        let disk = FaultyFiles(syncsDisk: false)
        let h = LibraryHarness("cancelled-full-\(roomComesBack)", network: .limited(.mobileData), list: disk)
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("the pieces") { h.transfer.runningIndexes.count == 4 }
        try await h.arrive(0)
        try await h.allReportsRead()
        let folder = h.files.run(h.entry.id, try #require(h.transfer.started.first).id.run)
        // Full until what had arrived is deleted, or for good (something else took the room).
        disk.setFault { _, _ in !roomComesBack || FileManager.default.fileExists(atPath: folder.path) ? .full : nil }
        h.library.cancel(h.entry.id)
        #expect(h.library.notice?.hasPrefix("Jarvis could not save its list of models (No space left on this phone)") == true)
        try await eventually("what had arrived to go") { h.library.isIdle && h.incoming.isEmpty }
        #expect((h.library.notice == nil) == roomComesBack)
        #expect(try list(h).downloads.isEmpty == roomComesBack)

        let again = h.reopened()
        await again.library.start()
        try await eventually("all orders") { again.library.isIdle }
        #expect(again.transfer.started.isEmpty, "a cancelled model is fetched again, over mobile data")
        #expect(again.state() == .notInstalled)
        #expect(try list(again).downloads.isEmpty)
    }

    @Test("a pause that could not be saved is told, and saved as soon as there is room")
    func pausedOnAFullPhone() async throws {
        let isFull = Mutex(false)
        let disk = FaultyFiles(syncsDisk: false) { _, _ in isFull.withLock { $0 } ? .full : nil }
        let h = LibraryHarness("paused-full", list: disk)
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        try await h.allReportsRead()
        isFull.withLock { $0 = true }
        h.library.pause(h.entry.id)
        let words = "Jarvis could not save its list of models (No space left on this phone) and keeps trying. "
            + "If it is closed before that works, a download you paused or cancelled can go on by itself."
        #expect(h.library.notice == words)
        // Reading it does not make it untrue.
        h.library.dismissNotice()
        #expect(h.library.notice == words)
        isFull.withLock { $0 = false }
        h.library.saveAgain() // what the app does every 20 seconds
        #expect(h.library.notice == nil)

        let again = h.reopened()
        await again.library.start()
        try await eventually("all orders") { again.library.isIdle }
        #expect(again.state() == .paused(bytes: 1_000, total: 3_500) && again.transfer.started.isEmpty)
    }

    /// LLM-2 and START-2. The list still named the download, or named the model both as installed
    /// and as on its way. On a phone the first report about the network comes while the system is
    /// still asked what it fetches.
    @Test("ended between giving the file its name and writing that down, the next start installs it and fetches nothing",
          arguments: [false, true])
    func endedWhileStoring(listHasBoth: Bool) async throws {
        let first = modelEntry(content: modelBytes(3_500)), other = modelEntry("other", content: modelBytes(2_000, seed: 5), name: "Other")
        let h = LibraryHarness("ended-while-storing-\(listHasBoth)", catalog: [first, other])
        defer { h.cleanUp() }
        try await h.begin()
        for index in 0..<3 { try await h.arrive(index) }
        try await h.allReportsRead()
        var then = try list(h)
        try await h.arrive(3)
        try await h.waitFor("the model") { $0 == .installed }
        if listHasBoth { then.installed = try list(h).installed }
        try FileManager.default.createDirectory(at: h.files.run("small", try #require(then.downloads["small"]).run), withIntermediateDirectories: true)
        try JSONEncoder().encode(then).write(to: h.files.index)

        let again = h.reopened(catalog: [first, other])
        let asked = Latch()
        again.transfer.beforeListing.withLock { $0 = { await asked.hang() } }
        let start = Task { await again.library.start() }
        try await eventually("the system to be asked what it fetches") { asked.entered > 0 }
        for network in [ModelNetwork.offline, .open] {
            again.network.become(network)
            try await eventually("the network to be known") { again.library.networkNow == network }
        }
        try await eventually("what follows from that") { again.library.isIdle }
        asked.release()
        try await value(of: start, "the start")
        try await again.waitFor("the model") { $0 == .installed }
        try await eventually("all orders") { again.library.isIdle }
        #expect(again.transfer.started.isEmpty, "fetches \(again.transfer.started.count) pieces of a model that is here")
        #expect(again.incoming.isEmpty)
        if !listHasBoth { #expect(again.installedCalls == ["small"], "nobody was told: the first model would not be the chosen one") }
        #expect(await again.library.download("other") == .started)
        #expect(try list(again).downloads.keys.sorted() == ["other"])
    }

    @Test("a wrong file at the model's place is deleted, and its download goes on")
    func wrongFileThenDownload() async throws {
        let h = LibraryHarness("wrong-then-download")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        try await h.allReportsRead()
        try modelBytes(3_500, seed: 9).write(to: h.finalFile)
        let again = h.reopened()
        await again.library.start()
        try await eventually("the rest") { again.transfer.runningIndexes == [1, 2, 3] }
        #expect(!again.hasFinalFile)
        #expect(again.library.notice == "Jarvis found a model file it does not know (small, 0 MB) and deleted it.")
    }

    /// START-7. (A folder at the file's place stands for a file that cannot be read: the tests
    /// may run as root, which can read everything.)
    @Test("a model file that cannot be read is kept and told, and nothing is fetched in its place", arguments: [false, true])
    func unreadableFile(whileDownloading: Bool) async throws {
        let h = LibraryHarness("unreadable-file-\(whileDownloading)")
        defer { h.cleanUp() }
        if whileDownloading {
            try await h.begin()
            try await h.arrive(0)
            try await h.allReportsRead()
        }
        try FileManager.default.createDirectory(at: h.finalFile, withIntermediateDirectories: true)
        let again = h.reopened()
        await again.library.start()
        try await eventually("all orders") { again.library.isIdle }
        #expect(again.hasFinalFile, "deleted, although nobody knows what it is")
        #expect(again.library.notice == "A model file could not be read, so Jarvis kept it and tries again at its next start.")
        #expect(again.transfer.started.isEmpty)
        #expect(again.state() == (whileDownloading ? .paused(bytes: 1_000, total: 3_500) : .notInstalled))
    }

    /// START-8.
    @Test("a damaged list: what had arrived of a download is kept, paused, and the owner is told")
    func damagedListWhileDownloading() async throws {
        let h = LibraryHarness("damaged-while-downloading", network: .limited(.mobileData))
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("the pieces") { h.transfer.runningIndexes.count == 4 }
        for index in 0..<2 { try await h.arrive(index) }
        try await h.allReportsRead()
        try Data("{ not json".utf8).write(to: h.files.index)

        let again = h.reopened()
        await again.library.start()
        try await eventually("all orders") { again.library.isIdle }
        #expect(again.state() == .paused(bytes: 2_000, total: 3_500) && again.transfer.started.isEmpty)
        #expect(again.library.notice == "Jarvis's list of models was damaged. It looks for the installed models again. "
            + "A download that was going on is paused now; what had arrived of it is kept.")
        #expect(await again.library.download(h.entry.id) == .started)
        try await eventually("the rest") { again.transfer.runningIndexes == [2, 3] }
        #expect(again.transfer.started.allSatisfy { !$0.mayUseLimitedNetwork }, "the consent was lost with the list")
        for index in 2...3 { try await again.arrive(index) }
        try await again.waitFor("the model") { $0 == .installed }
    }

    @Test("a download that an update of Jarvis ends is told")
    func updateEndsDownload() async throws {
        let h = LibraryHarness("update-ends-download")
        defer { h.cleanUp() }
        try await h.begin()
        let again = h.reopened(catalog: [modelEntry(content: modelBytes(3_500, seed: 7))])
        await again.library.start()
        #expect(again.library.notice == "This version of Jarvis offers another file of Small, so what had arrived of the old one was deleted.")
    }
}

@Suite("Model downloads: networks, and what is left to the system", .timeLimit(.minutes(1)))
@MainActor
struct ModelDownloadWaitingTests {
    /// LLM-7. With "Allow More Data on 5G" iOS does not call the mobile network expensive. Before,
    /// that counted as Wi-Fi: nothing was asked, and every request waited for real Wi-Fi.
    @Test("mobile data is recognised whatever iOS says it costs, and a hotspot and Low Data Mode are what they are")
    func kindsOfNetwork() {
        func network(expensive: Bool = false, constrained: Bool = false, cellular: Bool = false, wifi: Bool = false) -> ModelNetwork {
            ModelNetwork(isSatisfied: true, isExpensive: expensive, isConstrained: constrained, usesCellular: cellular, usesWiFiOrCable: wifi)
        }
        #expect(network(cellular: true) == .limited(.mobileData), "5G that may use more data")
        #expect(network(expensive: true, cellular: true) == .limited(.mobileData))
        #expect(network(expensive: true, constrained: true, cellular: true) == .limited(.mobileData))
        #expect(network(expensive: true) == .limited(.mobileData), "through a VPN, which hides the way below it")
        #expect(network(wifi: true) == .open)
        #expect(network(cellular: true, wifi: true) == .open, "Wi-Fi, with the mobile network beside it")
        #expect(network(expensive: true, wifi: true) == .limited(.hotspot))
        #expect(network(expensive: true, constrained: true, wifi: true) == .limited(.hotspot), "without Low Data Mode it would still be one")
        #expect(network(constrained: true, wifi: true) == .limited(.lowDataMode))
        for flag in [false, true] {
            #expect(ModelNetwork(isSatisfied: false, isExpensive: flag, isConstrained: flag, usesCellular: flag, usesWiFiOrCable: flag) == .offline)
        }
    }

    /// LLM-5, HOUR-6 and HOUR-10. Before, the button closed the question and forgot the download.
    @Test("\"Wait for Wi-Fi\" waits for Wi-Fi, also with a download that was paused", arguments: [false, true])
    func waitsForWiFi(paused: Bool) async throws {
        let h = LibraryHarness("waits-for-wifi-\(paused)")
        defer { h.cleanUp() }
        await h.library.start()
        if paused {
            #expect(await h.library.download(h.entry.id) == .started)
            try await eventually("the pieces") { h.transfer.runningIndexes.count == 4 }
            try await h.arrive(0)
            try await h.allReportsRead()
            h.library.pause(h.entry.id)
            try await eventually("the pause") { h.transfer.runningIndexes.isEmpty }
        }
        let missing = paused ? [1, 2, 3] : [0, 1, 2, 3], arrived: Int64 = paused ? 1_000 : 0
        h.network.become(.limited(.mobileData))
        #expect(await h.library.download(h.entry.id)
            == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 3_500 - arrived)))
        #expect(h.transfer.runningIndexes.isEmpty)
        #expect(await h.library.downloadOnWiFi(h.entry.id) == .started)
        #expect(h.item()?.waitsFor == .wifi(.mobileData))
        // The system has the pieces, and not the consent: it begins on the Wi-Fi without Jarvis.
        try await eventually("the pieces") { h.transfer.runningIndexes == missing }
        #expect(h.transfer.started.allSatisfy { !$0.mayUseLimitedNetwork })

        let again = h.reopened()
        again.network.become(.limited(.mobileData))
        await again.library.start()
        #expect(again.item()?.waitsFor == .wifi(.mobileData), "forgotten at the next start")
        again.network.become(.open)
        try await eventually("Wi-Fi") { again.item()?.waitsFor == nil && again.transfer.runningIndexes == missing }
        for index in missing { try await again.arrive(index) }
        try await again.waitFor("the model") { $0 == .installed }
    }

    @Test("to wait is also refused without room, needs no network now, and takes a consent back")
    func waitingRules() async throws {
        let full = LibraryHarness("wait-without-room", free: 1_000, network: .limited(.mobileData))
        defer { full.cleanUp() }
        await full.library.start()
        guard case .refused = await full.library.downloadOnWiFi(full.entry.id) else {
            Issue.record("a download that has no room was written down")
            return
        }
        #expect(full.state() == .notInstalled)

        let h = LibraryHarness("wait-offline", network: .offline)
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.downloadOnWiFi(h.entry.id) == .started)
        #expect(h.item()?.waitsFor == .network)
        h.network.become(.limited(.mobileData))
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("mobile data") { h.transfer.request(0)?.mayUseLimitedNetwork == true }
        #expect(await h.library.downloadOnWiFi(h.entry.id) == .started)
        try await eventually("no mobile data") { h.transfer.request(0)?.mayUseLimitedNetwork == false }
    }

    @Test("each kind of limited network has its own words, and only mobile data is called that")
    func wordsOfTheKinds() {
        for limit in ModelNetwork.Limit.allCases {
            let words = [limit.question, limit.fact, limit.wait, limit.waiting, limit.useIt]
            #expect(Set(words).count == words.count && words.allSatisfy { !$0.isEmpty })
            if limit != .mobileData { #expect(![limit.question, limit.wait, limit.waiting, limit.useIt].contains { $0.contains("mobile data") }) }
        }
    }

    /// LLM-3. Before, Jarvis said that it was done and was suspended while a try was planned 2
    /// seconds ahead, or none at all without a network; nobody fetched the piece until the owner
    /// opened Jarvis.
    @Test("woken in the background, Jarvis is done only when the system has what is still missing", arguments: [false, true])
    func handsOverWhatIsMissing(offline: Bool) async throws {
        let h = LibraryHarness("hands-over-\(offline)")
        defer { h.cleanUp() }
        try await h.begin()
        for index in 0..<3 { try await h.arrive(index) }
        try await h.allReportsRead()
        if offline {
            h.network.become(.offline)
            try await eventually("no network") { h.item()?.waitsFor == .network }
        }
        // (Every refusal counts, also when Jarvis is not awake to wait in between.)
        for refusal in 1...ModelLibrary.retryDelays.count + 1 {
            let last = try #require(h.transfer.request(3))
            let settled = Task { await h.library.settle(within: .seconds(20)) }
            if offline { h.transfer.dropAll(.connectionLost) } else { h.transfer.arrive(last.id, h.content, answer: Data("busy".utf8), status: 429) }
            // (The wake-up counts from the moment it began.)
            try await eventually("the wake-up is over") {
                h.transfer.report(.caughtUp)
                return h.library.isIdle && (h.transfer.runningIndexes == [3] || h.state()?.failure != nil)
            }
            try await value(of: settled, "the end of the wake-up")
            if !offline, refusal > ModelLibrary.retryDelays.count { break }
            #expect(h.transfer.runningIndexes == [3], "suspended, and nobody fetches piece 3 (\(refusal))")
        }
        #expect(h.state()?.failure == (offline ? nil : "The download stopped: the server did not send the file (HTTP 429). 0 MB of 0 MB is kept."))
    }
}
