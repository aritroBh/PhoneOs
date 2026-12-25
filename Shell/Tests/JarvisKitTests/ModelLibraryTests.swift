import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

@Suite("SHA-256", .timeLimit(.minutes(1)))
struct SHA256StreamTests {
    /// FIPS 180-4 / NIST example vectors.
    private let vectors: [(String, String)] = [
        ("", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        ("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        ("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
         "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"),
        ("abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
         "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"),
        (String(repeating: "a", count: 200_000), SHA256Stream.hex(of: Data(repeating: UInt8(ascii: "a"), count: 200_000))),
    ]

    @Test("the platform's hash and the portable one give the published digests")
    func published() {
        for (text, expected) in vectors {
            #expect(SHA256Stream.hex(of: Data(text.utf8)) == expected)
            var portable = PortableSHA256()
            Array(text.utf8).withUnsafeBytes { portable.update($0) }
            #expect(SHA256Stream.hex(portable.digest()) == expected)
        }
    }

    @Test("bytes that arrive in parts of any size give the same digest")
    func parts() {
        let data = modelBytes(1_000)
        let expected = SHA256Stream.hex(of: data)
        for size in [1, 3, 55, 56, 63, 64, 65, 127, 128, 999] {
            var portable = PortableSHA256()
            var stream = SHA256Stream()
            for start in stride(from: 0, to: data.count, by: size) {
                let part = Array(data[start..<min(start + size, data.count)])
                part.withUnsafeBytes {
                    portable.update($0)
                    stream.update($0)
                }
            }
            #expect(SHA256Stream.hex(portable.digest()) == expected, "parts of \(size)")
            #expect(stream.hex() == expected, "parts of \(size)")
        }
    }
}

@Suite("The model catalog")
struct LocalModelCatalogTests {
    @Test("every entry is pinned to a commit and complete")
    func entries() throws {
        let entries = LocalModelCatalog.standard
        #expect(entries.count >= 3)
        #expect(Set(entries.map(\.id)).count == entries.count)
        #expect(entries.first?.id == LocalModelCatalog.recommended, "the recommended model is not in the list")
        for entry in entries {
            #expect(ModelFiles.isPlainName(entry.id), "\(entry.id) is a file name")
            #expect(!entry.id.hasPrefix("own-"), "own- marks the owner's files")
            let url = try #require(entry.url)
            #expect(url.scheme == "https" && url.host == "huggingface.co")
            let parts = url.pathComponents
            let commit = try #require(parts.firstIndex(of: "resolve").map { parts[$0 + 1] })
            #expect(commit.count == 40 && commit.allSatisfy { $0.isHexDigit && !$0.isUppercase }, "\(entry.id): \(commit) is a commit, not a branch")
            #expect(url.pathExtension == "gguf")
            #expect(entry.bytes > 2_000_000_000, "\(entry.id): none that small got the test tasks right")
            #expect(entry.sha256.count == 64 && entry.sha256.allSatisfy { $0.isHexDigit && !$0.isUppercase })
            #expect(entry.licence?.isEmpty == false && entry.licenceURL != nil)
            #expect(!entry.name.isEmpty && !entry.note.isEmpty && !entry.note.contains("\n"))
            // The engine maps the file, and mapped pages are not counted (before: the number held
            // the file too, and iOS's normal limit kept every model out). Each fits that limit.
            #expect(entry.memoryBytes > 0 && entry.memoryBytes < entry.bytes)
            #expect(entry.memoryBytes <= ModelMemory.room(under: 3_376 << 20), "\(entry.id) needs Apple's memory entitlement")
            #expect(entry.contextTokens >= 4_096 && entry.windowTokens > entry.contextTokens)
        }
    }

    @Test("a window planned full by the core's estimate fits the one the model is opened with")
    func window() {
        // Measured (LocalModelEntry.windowTokens): a prompt takes up to 1.09 tokens for each
        // estimated one; 256 are kept for the reply; a conversation's marks are part of what
        // the core plans, the template's opening and closing ones about 20 more.
        for entry in LocalModelCatalog.standard {
            // In typed steps: see `AppleModelTests.window`.
            let prompt: Double = Double(entry.contextTokens) - 256
            let tokens: Double = prompt * 1.09 + 256 + 20
            #expect(tokens <= Double(entry.windowTokens))
        }
    }

    @Test("sizes in the units of iPhone Settings")
    func sizes() {
        #expect(ModelSize.words(2_740_937_888) == "2.7 GB")
        #expect(ModelSize.words(1_000_000_000) == "1.0 GB")
        #expect(ModelSize.words(999_400_000) == "999 MB")
        #expect(ModelSize.words(3_500) == "0 MB")
        #expect(ModelSize.words(-1) == "0 MB")
    }

    @Test("an unknown template in a stored record reads as the file's own")
    func unknownTemplate() throws {
        let read = try JSONDecoder().decode([LocalChatTemplate].self, from: Data(#"["chatml","from_the_future"]"#.utf8))
        #expect(read == [.chatML, .fromFile])
    }
}

@Suite("Model library: installing", .timeLimit(.minutes(1)))
@MainActor
struct ModelInstallTests {
    @Test("a download asks for every piece of the pinned file and installs it once it was checked")
    func install() async throws {
        let h = LibraryHarness("install")
        defer { h.cleanUp() }
        await h.library.start()
        #expect(h.state() == .notInstalled)
        #expect(h.transfer.started.isEmpty, "nothing is fetched without a touch")

        #expect(await h.library.download(h.entry.id) == .started)
        try await eventually("four pieces") { h.transfer.started.count == 4 }
        #expect(h.transfer.started.map(\.range) == [0..<1_000, 1_000..<2_000, 2_000..<3_000, 3_000..<3_500])
        #expect(h.transfer.started.last?.rangeHeader == "bytes=3000-3499")
        #expect(h.transfer.started.allSatisfy { !$0.isWholeFile && $0.expectedStatus == 206 })
        #expect(h.transfer.started.allSatisfy { $0.url == h.entry.url && !$0.mayUseLimitedNetwork })
        #expect(h.state() == .downloading(bytes: 0, total: 3_500))

        // Progress adds up over the pieces, whatever their order.
        let third = try #require(h.transfer.request(2))
        h.transfer.progress(third.id, bytes: 400)
        try await h.waitFor("400 bytes") { $0 == .downloading(bytes: 399, total: 3_500) || $0 == .downloading(bytes: 400, total: 3_500) }
        for index in [2, 0, 3] { try await h.arrive(index) }
        try await h.waitFor("three pieces") { $0 == .downloading(bytes: 2_499, total: 3_500) || $0 == .downloading(bytes: 2_500, total: 3_500) }
        #expect(!h.hasFinalFile, "the file has its final name before it was checked")

        try await h.arrive(1)
        try await h.waitFor("the model") { $0 == .installed }
        #expect(try Data(contentsOf: h.finalFile) == h.content)
        #expect(h.incoming.isEmpty, "left behind: \(h.incoming)")
        #expect(h.installedCalls == [h.entry.id])
        #expect(h.library.usable(h.entry.id)?.entry == h.entry)
        #expect(await h.library.download(h.entry.id) == .refused("Small is already installed."))

        // Known again after a restart, without the network.
        let again = h.reopened()
        await again.library.start()
        #expect(again.state() == .installed)
        #expect(again.transfer.started.isEmpty)
    }

    @Test("a file with one wrong byte is deleted, told and never gets its final name")
    func wrongFile() async throws {
        let h = LibraryHarness("wrong-file")
        defer { h.cleanUp() }
        try await h.begin()
        var bad = h.content
        bad[1_234] ^= 1
        for index in 0..<4 {
            let request = try #require(h.transfer.request(index))
            h.transfer.arrive(request.id, bad)
        }
        try await h.waitFor("the refusal") { $0?.failure != nil }
        #expect(h.state()?.failure == "The file that arrived is not the one Jarvis expects, so it was deleted. Download it again.")
        #expect(!h.hasFinalFile)
        #expect(h.incoming.isEmpty, "the wrong file is still there: \(h.incoming)")
        #expect(h.library.usable(h.entry.id) == nil)
        #expect(h.installedCalls.isEmpty)
        // Try again: from the beginning.
        #expect(await h.library.download(h.entry.id) == .started)
        try await eventually("all pieces again") { h.transfer.runningIndexes == [0, 1, 2, 3] }
    }

    @Test("a piece that is cut short is fetched again, not joined")
    func cutPiece() async throws {
        let h = LibraryHarness("cut-piece")
        defer { h.cleanUp() }
        try await h.begin()
        for index in [0, 1, 3] { try await h.arrive(index) }
        let request = try #require(h.transfer.request(2))
        h.transfer.arrive(request.id, h.content, answer: h.content.subdata(in: 2_000..<2_600))
        try await eventually("a pause before the next try") { h.sleep.waiting == 1 }
        #expect(!h.hasFinalFile)
        h.sleep.wake()
        try await eventually("the cut piece again") { h.transfer.runningIndexes == [2] }
        try await h.arrive(2)
        try await h.waitFor("the model") { $0 == .installed }
        #expect(try Data(contentsOf: h.finalFile) == h.content)
    }

    @Test("a server that does not send parts is asked for the whole file, once, and that is checked like any other")
    func noParts() async throws {
        for right in [true, false] {
            let h = LibraryHarness("no-parts")
            defer { h.cleanUp() }
            try await h.begin()
            try await h.arrive(0)
            try await h.waitFor("a piece") { if case .downloading(let b, _) = $0 { b >= 999 } else { false } }
            let first = try #require(h.transfer.started.first?.id.run)
            try await h.drop(.rangeIgnored)
            try await eventually("the whole file") { h.transfer.started.count == 5 }
            let whole = try #require(h.transfer.started.last)
            #expect(whole.isWholeFile && whole.rangeHeader == nil && whole.expectedStatus == 200 && whole.range == 0..<3_500)
            #expect(whole.id.run != first && h.transfer.stops == [first])
            #expect(h.sleep.asked.isEmpty)
            h.transfer.arrive(whole.id, right ? h.content : modelBytes(3_500, seed: 9))
            try await h.waitFor("the outcome") { $0 == .installed || $0?.failure != nil }
            #expect((h.state() == .installed) == right && h.hasFinalFile == right)
            #expect(h.incoming.isEmpty)
        }
        // Even then the server sends something else: like any other drop.
        let h = LibraryHarness("no-parts-either")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.drop(.rangeIgnored)
        try await eventually("the whole file") { h.transfer.started.last?.isWholeFile == true }
        try await h.drop(.rangeIgnored)
        try await eventually("a pause") { h.sleep.waiting == 1 }
    }

    @Test("an error page is not the file: tried again, then told with its status")
    func serverError() async throws {
        let h = LibraryHarness("server-error")
        defer { h.cleanUp() }
        try await h.begin()
        for attempt in 1...(ModelLibrary.retryDelays.count + 1) {
            try await eventually("attempt \(attempt)") { h.transfer.request(0) != nil }
            let request = try #require(h.transfer.request(0))
            h.transfer.arrive(request.id, h.content, answer: Data("Not here".utf8), status: 404)
            if attempt <= ModelLibrary.retryDelays.count {
                try await eventually("the pause after attempt \(attempt)") { h.sleep.waiting == 1 }
                h.sleep.wake()
            }
        }
        try await h.waitFor("the failure") { $0?.failure != nil }
        #expect(h.state()?.failure == "The download stopped: the server did not send the file (HTTP 404). Nothing of it was complete yet.")
        #expect(h.sleep.asked == ModelLibrary.retryDelays)
    }
}

@Suite("Model library: before a download", .timeLimit(.minutes(1)))
@MainActor
struct ModelDownloadRulesTests {
    @Test("free space is checked first: the file, one piece and the spare room")
    func freeSpace() async throws {
        let need = Int64(3_500) + LibraryHarness.pieceBytes + ModelLibrary.spareBytes
        let short = LibraryHarness("no-room", free: need - 1)
        defer { short.cleanUp() }
        await short.library.start()
        #expect(await short.library.download(short.entry.id)
            == .refused("There is not enough free space. Small needs 500 MB, and 500 MB is free."))
        #expect(short.transfer.started.isEmpty && short.state() == .notInstalled)

        let enough = LibraryHarness("just-room", free: need)
        defer { enough.cleanUp() }
        await enough.library.start()
        #expect(await enough.library.download(enough.entry.id) == .started)

        let unknown = LibraryHarness("room-unknown", free: nil)
        defer { unknown.cleanUp() }
        await unknown.library.start()
        guard case .refused(let why) = await unknown.library.download(unknown.entry.id) else {
            Issue.record("started without knowing the free space")
            return
        }
        #expect(why.contains("could not find out how much space is free"))
    }

    @Test("a model that is too large is so with every limit: what the memory entitlement adds is room to spare")
    func farTooLarge() async {
        let content = modelBytes(3_500)
        let small = modelEntry(content: content)
        let huge = LocalModelEntry(id: "huge", name: "Huge", note: "", url: small.url, bytes: small.bytes, sha256: small.sha256, licence: nil,
                                   licenceURL: nil, template: .chatML, contextTokens: 4_096, memoryBytes: 6_000_000_000)
        for limit in [3_376, 6_144] as [Int64] {
            let h = LibraryHarness("far-too-large", content: content, catalog: [huge], memoryLimit: limit << 20)
            defer { h.cleanUp() }
            await h.library.start()
            #expect(h.item()?.obstacle == "It needs 6.0 GB of memory, and iOS leaves Jarvis 2.7 GB for a model.")
            // So no other installation is recommended for it.
            #expect(h.library.memoryNote == "iOS lets Jarvis use at most \(limit == 3_376 ? "3.5" : "6.4") GB of memory as it is installed now, "
                + "and installing it another way makes no room for a larger model: only a smaller one helps.")
        }
    }

    @Test("where iOS gives less than an iPhone 17 Pro's normal limit, a larger one can make room: the page says so, and only when a model does not fit")
    func moreMemoryCanHelp() async {
        let content = modelBytes(3_500)
        var large = modelEntry("large", content: content, name: "Large"), larger = modelEntry("larger", content: content, name: "Larger")
        (large.memoryBytes, larger.memoryBytes) = (2_000_000_000, 3_000_000_000)
        let h = LibraryHarness("more-memory", content: content, catalog: [larger, large, modelEntry(content: content)], memoryLimit: 2_048 << 20)
        defer { h.cleanUp() }
        await h.library.start()
        // (The largest would not fit then either; the next one would.)
        #expect(h.library.memoryNote == "iOS lets Jarvis use at most 2.1 GB of memory as it is installed now: a smaller model helps, "
            + "and so does, on some iPhones, installing Jarvis with Xcode, AltStore or iloader.")

        for limit in [3_376 << 20, nil] as [Int64?] {
            let fits = LibraryHarness("enough-memory", content: content, catalog: [large], memoryLimit: limit)
            defer { fits.cleanUp() }
            await fits.library.start()
            #expect(fits.item()?.obstacle == nil && fits.library.memoryNote == nil)
        }
    }

    @Test("recommended is the first model that can run here, by what it needs and not by its name; and none once one is installed")
    func recommended() async throws {
        let content = modelBytes(3_500)
        var large = modelEntry("large", content: content, name: "Large")
        large.memoryBytes = 3_000_000_000
        let h = LibraryHarness("recommended", content: content, catalog: [large, modelEntry(content: content)], serving: true,
                               memoryLimit: 3_376 << 20)
        defer { h.cleanUp() }
        await h.library.start()
        #expect(h.library.recommended == "small")
        #expect(await h.library.download("small") == .started)
        #expect(h.library.recommended == "small", "it is not there yet")
        try await eventually("the model") { h.state("small") == .installed }
        #expect(h.library.recommended == nil)

        let roomy = LibraryHarness("recommended-roomy", content: content, catalog: [large, modelEntry(content: content)])
        defer { roomy.cleanUp() }
        #expect(roomy.library.recommended == "large")
    }

    @Test("a model leaves a fifth of the limit free, and what Jarvis needs itself; more than 3,376 MB is not planned with")
    func memoryRule() {
        // The two limits of docs/research/iphone/memory.md, in MB as iOS counts them. Before,
        // four fifths of the raised one were planned with too: more than the 4.6 GB for which
        // an iPhone ended an app under that limit.
        #expect(ModelMemory.room(under: 3_376 << 20) == 2_681_994_060)
        #expect(ModelMemory.room(under: 6_144 << 20) == ModelMemory.room(under: 3_376 << 20))
        #expect(ModelMemory.room(under: 2_048 << 20) == 1_567_986_916)
        #expect(ModelMemory.room(under: 100_000_000) == 0)
    }

    /// The smallest limit under which `modelEntry` (1,000,000 bytes) fits: four fifths of it
    /// are 151 MB, and Jarvis takes 150 of those.
    static let justEnough: Int64 = 188_750_000

    @Test("a model that needs more memory than iOS gives Jarvis is shown with that reason and not fetched")
    func tooLarge() async throws {
        let h = LibraryHarness("too-large", memoryLimit: 187_500_000)
        defer { h.cleanUp() }
        await h.library.start()
        // (Before the rule left room to spare: "and iOS gives Jarvis 1 MB here.")
        let why = "It needs 1 MB of memory, and iOS leaves Jarvis 0 MB for a model."
        #expect(h.item()?.obstacle == why)
        #expect(await h.library.download(h.entry.id) == .refused("Small cannot run on this iPhone. \(why)"))
        #expect(h.transfer.started.isEmpty && h.state() == .notInstalled)

        // The limit can change while Jarvis runs: it is read again for every decision.
        h.memory.limit.withLock { $0 = Self.justEnough }
        #expect(await h.library.download(h.entry.id) == .started)
        #expect(h.item()?.obstacle == nil)

        for limit in [Self.justEnough, nil] as [Int64?] {
            let fits = LibraryHarness("fits", memoryLimit: limit)
            defer { fits.cleanUp() }
            await fits.library.start()
            #expect(fits.item()?.obstacle == nil)
            #expect(await fits.library.download(fits.entry.id) == .started)
        }
    }

    @Test("mobile data: nothing starts, the size is named, and the consent goes into every request")
    func mobileData() async throws {
        let h = LibraryHarness("mobile-data", network: .limited(.mobileData))
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.download(h.entry.id) == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 3_500)))
        #expect(h.transfer.started.isEmpty && h.state() == .notInstalled)
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("the pieces") { h.transfer.started.count == 4 }
        #expect(h.transfer.started.allSatisfy { $0.mayUseLimitedNetwork })
        #expect(h.item()?.waitsFor == nil)
    }

    @Test("a phone that leaves the Wi-Fi waits; with a new consent only the unfinished pieces start again")
    func leavesWiFi() async throws {
        let h = LibraryHarness("leaves-wifi")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        try await h.waitFor("the first piece") { if case .downloading(let b, _) = $0 { b >= 999 } else { false } }
        h.network.become(.limited(.mobileData))
        try await eventually("the row says it waits") { h.item()?.waitsFor == .wifi(.mobileData) }

        #expect(await h.library.download(h.entry.id) == .asksForMobileData(ModelDataQuestion(limit: .mobileData, bytes: 2_500)))
        #expect(h.transfer.started.count == 4, "asking must change nothing")
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("three pieces again") { h.transfer.started.count == 7 }
        #expect(h.transfer.stops.count == 1)
        #expect(h.transfer.started.suffix(3).map(\.id.index) == [1, 2, 3])
        #expect(h.transfer.started.suffix(3).allSatisfy { $0.mayUseLimitedNetwork })
        try await eventually("it no longer waits") { h.item()?.waitsFor == nil }
    }

    @Test("while there is no network it may use, a download waits as long as it takes, and goes on by itself")
    func waitsForNetwork() async throws {
        for (gone, wait) in [(ModelNetwork.limited(.hotspot), ModelWait.wifi(.hotspot)), (.offline, .network)] {
            let h = LibraryHarness("waits-for-network")
            defer { h.cleanUp() }
            try await h.begin()
            try await h.arrive(0)
            h.network.become(gone)
            try await eventually("the row says what it waits for") { h.item()?.waitsFor == wait }
            // The system gives the pieces up; more often than the library tries after a drop.
            for _ in 0...ModelLibrary.retryDelays.count { h.transfer.dropAll(.offline) }
            h.transfer.report(.stopped(ModelPieceID(model: "small", run: h.transfer.started[0].id.run, index: 1), .offline))
            // The network's news and the pieces' reports come on ways of their own.
            try await h.allReportsRead()
            h.network.become(.open)
            try await eventually("the rest is asked for again") { h.transfer.started.count == 7 }
            #expect(h.sleep.asked.isEmpty, "waiting for the network was counted as a failure")
            #expect(h.transfer.runningIndexes == [1, 2, 3] && h.item()?.waitsFor == nil)
        }
    }

    @Test("offline, an unknown id and a second model are refused in plain words")
    func refusals() async throws {
        let other = modelBytes(2_000, seed: 5)
        let first = modelEntry(content: modelBytes(3_500))
        let h = LibraryHarness("refusals", catalog: [first, modelEntry("other", content: other, name: "Other")], network: .offline)
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.download("small") == .refused("This phone is offline. Connect to Wi-Fi and try again."))
        #expect(await h.library.download("made-up") == .refused("Jarvis does not offer this model."))
        h.network.become(.open)
        #expect(await h.library.download("small") == .started)
        #expect(await h.library.download("other")
            == .refused("Small is being downloaded. Pause it first: one model downloads at a time."))
        h.library.pause("small")
        #expect(await h.library.download("other") == .started)
    }

    @Test("errors of the system's downloads in the owner's words")
    func problems() {
        func url(_ code: Int) -> ModelTransferProblem { ModelTransferProblem(NSError(domain: NSURLErrorDomain, code: code)) }
        #expect(url(NSURLErrorNotConnectedToInternet) == .offline)
        #expect(url(NSURLErrorNetworkConnectionLost) == .connectionLost)
        #expect(url(NSURLErrorTimedOut) == .connectionLost)
        #expect(url(NSURLErrorCancelled) == .connectionLost, "ended by the system, not by the library")
        #expect(url(NSURLErrorCannotWriteToFile) == .storageFull)
        #expect(ModelTransferProblem(NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC))) == .storageFull)
        guard case .other(let why) = url(NSURLErrorBadURL) else {
            Issue.record("an unknown error was given a cause")
            return
        }
        #expect(!why.isEmpty)
    }

    @Test("a piece's name survives the trip through the system, and nothing else reads as one")
    func pieceNames() {
        let id = ModelPieceID(model: "qwen3.5-4b-q4_k_m", run: "0a1b2c3d", index: 10)
        #expect(ModelPieceID(id.description) == id)
        for text in ["", "a/b", "a/b/-1", "a/b/x", "../../etc/0", "a/../0", ".a/b/0", "A/b/0", "a/b/0/1", "a//0"] {
            #expect(ModelPieceID(text) == nil, "\(text) read as a piece")
        }
    }
}

@Suite("Model library: drops, pauses and restarts", .timeLimit(.minutes(1)))
@MainActor
struct ModelResumeTests {
    @Test("after a drop only what is missing is fetched again, by itself, after a pause")
    func drop() async throws {
        let h = LibraryHarness("drop")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        try await h.arrive(3)
        try await h.waitFor("two pieces") { if case .downloading(let b, _) = $0 { b >= 1_499 } else { false } }
        try await h.drop()
        try await eventually("one pause for all pieces") { h.sleep.asked == [ModelLibrary.retryDelays[0]] }
        h.sleep.wake()
        try await eventually("the missing pieces") { h.transfer.runningIndexes == [1, 2] }
        try await h.arrive(1)
        try await h.arrive(2)
        try await h.waitFor("the model") { $0 == .installed }
        #expect(try Data(contentsOf: h.finalFile) == h.content)
        #expect(h.sleep.asked.count == 1)
    }

    @Test("a connection that keeps dropping without bringing anything ends as failed; what arrived is kept")
    func keepsDropping() async throws {
        let h = LibraryHarness("keeps-dropping")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        try await h.waitFor("the first piece") { if case .downloading(let b, _) = $0 { b >= 999 } else { false } }
        for attempt in 0...ModelLibrary.retryDelays.count {
            try await eventually("the pieces run (\(attempt))") { h.transfer.runningIndexes == [1, 2, 3] }
            try await h.drop()
            if attempt < ModelLibrary.retryDelays.count {
                try await eventually("pause \(attempt)") { h.sleep.waiting == 1 }
                h.sleep.wake()
            }
        }
        try await h.waitFor("the failure") { $0?.failure != nil }
        #expect(h.state()?.failure == "The download stopped: the connection was lost. 0 MB of 0 MB is kept.")
        #expect(h.item()?.arrivedBytes == 1_000)
        #expect(h.sleep.asked == ModelLibrary.retryDelays)

        // Progress in between starts the count again.
        #expect(await h.library.download(h.entry.id) == .started)
        try await eventually("only the rest") { h.transfer.runningIndexes == [1, 2, 3] }
        try await h.drop()
        try await eventually("a short pause again") { h.sleep.asked.last == ModelLibrary.retryDelays[0] && h.sleep.waiting == 1 }
        h.sleep.wake()
        try await eventually("running") { h.transfer.runningIndexes == [1, 2, 3] }
        try await h.arrive(1)
        try await h.drop()
        try await eventually("still a short pause") { h.sleep.waiting == 1 }
        #expect(h.sleep.asked.last == ModelLibrary.retryDelays[0])
    }

    @Test("a full phone is told at once, not after five tries")
    func storageFull() async throws {
        let h = LibraryHarness("storage-full")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.drop(.storageFull)
        try await h.waitFor("the failure") { $0?.failure != nil }
        #expect(h.state()?.failure == "The download stopped: this phone's storage is full. Nothing of it was complete yet.")
        #expect(h.sleep.asked.isEmpty)
    }

    @Test("pause keeps the pieces that arrived, also over a restart; continue fetches the rest")
    func pause() async throws {
        let h = LibraryHarness("pause")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        let second = try #require(h.transfer.request(1))
        h.transfer.progress(second.id, bytes: 500)
        try await h.waitFor("1,500 bytes") { if case .downloading(let b, _) = $0 { b >= 1_499 } else { false } }
        h.library.pause(h.entry.id)
        #expect(h.state() == .paused(bytes: 1_000, total: 3_500), "it shows more than it keeps")
        try await eventually("the pieces stop") { h.transfer.stops == [second.id.run] }
        // A report from before the pause changes nothing.
        h.transfer.report(.stopped(second.id, .connectionLost))
        h.transfer.report(.received(second.id, bytes: 900))

        let again = h.reopened()
        await again.library.start()
        #expect(again.state() == .paused(bytes: 1_000, total: 3_500))
        #expect(again.transfer.started.isEmpty, "a paused download went on by itself")
        #expect(h.sleep.asked.isEmpty)

        #expect(await again.library.download(again.entry.id) == .started)
        try await eventually("the rest") { again.transfer.runningIndexes == [1, 2, 3] }
        for index in 1...3 { try await again.arrive(index) }
        try await again.waitFor("the model") { $0 == .installed }
        #expect(try Data(contentsOf: again.finalFile) == again.content)
    }

    @Test("Continue right after Pause reaches the transfer in that order")
    func pauseThenContinue() async throws {
        let h = LibraryHarness("pause-continue")
        defer { h.cleanUp() }
        try await h.begin()
        h.library.pause(h.entry.id)
        #expect(await h.library.download(h.entry.id) == .started)
        try await eventually("stopped, then started") { h.transfer.stops.count == 1 && h.transfer.started.count == 8 }
        #expect(h.transfer.runningIndexes == [0, 1, 2, 3])
    }

    @Test("a download goes on after a restart: missing pieces only, consent kept")
    func restart() async throws {
        let h = LibraryHarness("restart", network: .limited(.mobileData))
        defer { h.cleanUp() }
        await h.library.start()
        #expect(await h.library.download(h.entry.id, useMobileData: true) == .started)
        try await eventually("the pieces") { h.transfer.runningIndexes.count == 4 }
        try await h.arrive(2)
        try await h.waitFor("a piece") { if case .downloading(let b, _) = $0 { b >= 999 } else { false } }

        let again = h.reopened()
        await again.library.start()
        try await eventually("the rest") { again.transfer.runningIndexes == [0, 1, 3] }
        #expect(again.transfer.started.allSatisfy { $0.mayUseLimitedNetwork })
    }

    @Test("what the system still fetches for a cancelled download is stopped at the next start")
    func strayPieces() async throws {
        let h = LibraryHarness("stray-pieces")
        defer { h.cleanUp() }
        let stray = ModelPieceID(model: h.entry.id, run: "gone0000", index: 0)
        await h.transfer.start([ModelPieceRequest(id: stray, url: h.entry.url!, range: 0..<10, isWholeFile: false, mayUseLimitedNetwork: false)])
        try FileManager.default.createDirectory(at: h.files.run("small", "gone0000"), withIntermediateDirectories: true)
        await h.library.start()
        try await eventually("the stray piece stops") { h.transfer.stops == ["gone0000"] }
        #expect(h.incoming.isEmpty)
        #expect(h.state() == .notInstalled)
    }

    /// Found by `ModelLibraryRandomTests`: a piece that arrived in the moment the library asked
    /// for what was missing was asked for twice, and the system went on fetching it after the
    /// model was installed.
    @Test("once every piece is here, whatever still runs is stopped")
    func nothingRunsOn() async throws {
        let h = LibraryHarness("download-twice")
        defer { h.cleanUp() }
        try await h.begin()
        let first = try #require(h.transfer.request(0))
        for index in 0..<3 { try await h.arrive(index) }
        h.transfer.state.withLock { $0.running[first.id] = first }
        try await h.arrive(3)
        try await h.waitFor("the model") { $0 == .installed }
        try await eventually("the second request to stop") { h.transfer.runningIndexes.isEmpty }
        #expect(h.transfer.stops == [first.id.run])
    }

    /// Found by `ModelLibraryRandomTests`: the piece stayed on the disk, up to 64 MiB, until the
    /// next start.
    @Test("a piece that still arrives for a download nobody knows any more is deleted")
    func strayPiece() async throws {
        let h = LibraryHarness("restart-stray")
        defer { h.cleanUp() }
        await h.library.start()
        // The list was lost with the download in it; the system finishes one of its pieces.
        let piece = ModelPieceID(model: h.entry.id, run: "lost0000", index: 1)
        await h.transfer.start([ModelPieceRequest(id: piece, url: try #require(h.entry.url), range: 1_000..<2_000, isWholeFile: false,
                                                  mayUseLimitedNetwork: false)])
        h.transfer.arrive(piece, h.content)
        #expect(h.incoming == ["\(h.entry.id)-lost0000"])
        try await h.allReportsRead()
        #expect(h.incoming.isEmpty, "\(h.incoming)")
        #expect(h.state() == .notInstalled)
    }

    @Test("closed while the file was being put together: the next start finishes it, from any point")
    func closedWhileJoining() async throws {
        let content = modelBytes(3_500)
        // (bytes already joined, pieces still there)
        for (joined, pieces) in [(0, [0, 1, 2, 3]), (400, [0, 1, 2, 3]), (1_000, [1, 2, 3]), (2_700, [2, 3]), (3_000, [3]), (3_500, [])] {
            let h = LibraryHarness("joining-\(joined)", content: content)
            defer { h.cleanUp() }
            try await h.begin()
            let run = try #require(h.transfer.started.first?.id.run)
            let staging = ModelStaging(files: h.files, model: h.entry.id, run: run, plan: ModelPiecePlan(bytes: 3_500, pieceBytes: 1_000))
            try content.prefix(joined).write(to: staging.whole)
            for index in pieces {
                let range = staging.plan.range(index)
                try content.subdata(in: Int(range.lowerBound)..<Int(range.upperBound)).write(to: h.files.piece(staging.id(index)))
            }
            let again = h.reopened()
            await again.library.start()
            try await again.waitFor("the model (\(joined) joined)") { $0 == .installed }
            #expect(try Data(contentsOf: again.finalFile) == content)
            #expect(again.transfer.started.isEmpty, "fetched what was there")
            #expect(again.incoming.isEmpty)
        }
    }

    @Test("woken for a finished download, Jarvis is done when the file has been checked")
    func settles() async throws {
        let h = LibraryHarness("settles")
        defer { h.cleanUp() }
        try await h.begin()
        let settled = Mutex(false)
        let waiting = Task { @MainActor in
            await h.library.settle(within: .seconds(30))
            #expect(h.state() == .installed, "suspended before the file was checked")
            settled.withLock { $0 = true }
        }
        for index in 0..<4 { try await h.arrive(index) }
        #expect(!settled.withLock { $0 })
        h.transfer.report(.caughtUp)
        try await value(of: waiting, "the end of the wait")

        // Nothing comes: the wait ends all the same.
        try await value(of: Task { @MainActor in await h.library.settle(within: .milliseconds(200)) }, "the limit")
    }

    @Test("cancel deletes what arrived; late reports about it change nothing; a new download is another run")
    func cancel() async throws {
        let h = LibraryHarness("cancel")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        let old = try #require(h.transfer.request(1))
        h.library.cancel(h.entry.id)
        #expect(h.state() == .notInstalled)
        // (Either may come first: a late piece empties the folder too.)
        try await eventually("everything is gone") { h.incoming.isEmpty && h.transfer.stops == [old.id.run] }

        #expect(await h.library.download(h.entry.id) == .started)
        try await eventually("a new run") { h.transfer.runningIndexes == [0, 1, 2, 3] }
        #expect(h.transfer.request(1)?.id.run != old.id.run)
        h.transfer.report(.received(old.id, bytes: 700))
        h.transfer.report(.stopped(old.id, .connectionLost))
        h.transfer.report(.finished(old.id, status: 206))
        for index in 0..<4 { try await h.arrive(index) }
        try await h.waitFor("the model") { $0 == .installed }
        #expect(h.sleep.asked.isEmpty, "an old report was taken for a drop of the new download")
    }

    @Test("a model this build offers from another file is not finished from the old pieces")
    func catalogMoved() async throws {
        let h = LibraryHarness("catalog-moved")
        defer { h.cleanUp() }
        try await h.begin()
        try await h.arrive(0)
        let new = modelEntry(content: modelBytes(3_500, seed: 7))
        let again = h.reopened(catalog: [new])
        await again.library.start()
        #expect(again.state() == .notInstalled)
        #expect(again.incoming.isEmpty && again.transfer.started.isEmpty)

        // Another text about the same file changes nothing.
        let same = LibraryHarness("catalog-text")
        defer { same.cleanUp() }
        try await same.begin()
        let renamed = modelEntry(content: same.content, name: "New name")
        let later = same.reopened(catalog: [renamed])
        await later.library.start()
        try await eventually("it goes on") { later.transfer.runningIndexes == [0, 1, 2, 3] }
    }
}

@Suite("Model library: files on disk", .timeLimit(.minutes(1)))
@MainActor
struct ModelFilesOnDiskTests {
    /// A library with the model installed.
    private func installed(_ name: String) async throws -> LibraryHarness {
        let h = LibraryHarness(name, serving: true)
        await h.library.start()
        guard await h.library.download(h.entry.id) == .started else { throw WaitTimeout() }
        try await h.waitFor("the model") { $0 == .installed }
        return h
    }

    @Test("right before use the whole file is compared: a swapped or changed file is refused and deleted")
    func checkBeforeUse() async throws {
        let h = try await installed("check-before-use")
        defer { h.cleanUp() }
        let model = try #require(h.library.usable(h.entry.id))
        let stamp = try model.check(stop: StopFlag())
        #expect(stamp.bytes == 3_500 && model.isStill(stamp))

        // Swapped for a file of the same size.
        try modelBytes(3_500, seed: 3).write(to: h.finalFile, options: .atomic)
        #expect(!model.isStill(stamp), "a swap after the check goes unnoticed")
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }
        h.library.removeWrongFile(h.entry.id)
        #expect(!h.hasFinalFile)
        #expect(h.state()?.failure == "The file of Small changed on this phone, so Jarvis deleted it. Download it again to use it.")
        #expect(h.library.usable(h.entry.id) == nil)

        // Cut, missing, a link in its place.
        try h.content.prefix(3_000).write(to: h.finalFile)
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }
        try FileManager.default.removeItem(at: h.finalFile)
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }
        let elsewhere = h.directory.appendingPathComponent("elsewhere")
        try h.content.write(to: elsewhere)
        try FileManager.default.createSymbolicLink(at: h.finalFile, withDestinationURL: elsewhere)
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }
    }

    @Test("a stopped check ends early")
    func stoppedCheck() async throws {
        let h = try await installed("stopped-check")
        defer { h.cleanUp() }
        let model = try #require(h.library.usable(h.entry.id))
        let stop = StopFlag()
        stop.set()
        #expect(throws: CancellationError.self) { try model.check(stop: stop) }
        #expect(h.hasFinalFile)
    }

    @Test("a file that was cut or removed while Jarvis was closed is not listed as installed")
    func changedWhileClosed() async throws {
        let cut = try await installed("cut-while-closed")
        defer { cut.cleanUp() }
        try cut.content.prefix(10).write(to: cut.finalFile)
        let afterCut = cut.reopened()
        await afterCut.library.start()
        #expect(afterCut.state()?.failure == "The file of Small changed on this phone, so Jarvis deleted it. Download it again to use it.")
        #expect(!afterCut.hasFinalFile)

        let gone = try await installed("gone-while-closed")
        defer { gone.cleanUp() }
        try FileManager.default.removeItem(at: gone.finalFile)
        let afterGone = gone.reopened()
        await afterGone.library.start()
        #expect(afterGone.state()?.failure == "The file of Small is no longer on this phone. Download it again to use it.")
    }

    @Test("a file without a record is read whole: the right one is taken back, any other is deleted")
    func lostRecord() async throws {
        let right = try await installed("lost-record")
        defer { right.cleanUp() }
        try FileManager.default.removeItem(at: right.files.index)
        let again = right.reopened()
        await again.library.start()
        try await again.waitFor("the model") { $0 == .installed }
        #expect(again.transfer.started.isEmpty)

        let wrong = try await installed("lost-record-wrong")
        defer { wrong.cleanUp() }
        try FileManager.default.removeItem(at: wrong.files.index)
        try modelBytes(3_500, seed: 4).write(to: wrong.finalFile)
        let after = wrong.reopened()
        await after.library.start()
        try await after.waitFor("nothing installed") { $0 == .notInstalled }
        #expect(!after.hasFinalFile)
    }

    @Test("a damaged list is set aside and the models are found again; an unreadable one is left alone")
    func damagedList() async throws {
        let h = try await installed("damaged-list")
        defer { h.cleanUp() }
        try Data("{ not json".utf8).write(to: h.files.index)
        let again = h.reopened()
        await again.library.start()
        try await again.waitFor("the model") { $0 == .installed }
        let names = try FileManager.default.contentsOfDirectory(atPath: h.files.directory.path)
        #expect(names.contains { $0.hasPrefix("models.json.corrupt-") }, "the damaged list was not kept: \(names)")

        // Unreadable (as before the first unlock): a folder at the file's place cannot be read.
        try FileManager.default.removeItem(at: h.files.index)
        try FileManager.default.createDirectory(at: h.files.index, withIntermediateDirectories: false)
        let locked = h.reopened()
        await locked.library.start()
        #expect(locked.library.problem == ModelLibrary.unreadable)
        #expect(await locked.library.download(locked.entry.id) == .refused(ModelLibrary.unreadable))
        #expect(locked.library.usable(locked.entry.id) == nil)
        #expect(locked.hasFinalFile, "a file was deleted because the list could not be read")
        try FileManager.default.removeItem(at: h.files.index)
        await locked.library.reloadIfBlocked()
        #expect(locked.library.problem == nil)
        try await locked.waitFor("the model") { $0 == .installed }
    }

    /// ENT-6 (docs/reviews/2026-12-24/entrances.md): a shortcut starts Jarvis and asks for the
    /// model in the same moment; and after the first unlock nobody may have opened Jarvis.
    @Test("an installed model is known at once, at launch and as soon as the list can be read")
    func listAtOnce() async throws {
        let h = try await installed("list-at-once")
        defer { h.cleanUp() }
        var settings = JarvisSettings()
        settings.modelBackend = .onDevice
        settings.onDeviceModel = h.entry.id
        func phoneModels(_ library: ModelLibrary) -> PhoneModels { PhoneModels(library: library, runtime: LocalModelRuntime(engine: FakeEngine())) }

        let fresh = phoneModels(h.reopened().library)
        fresh.library.readList()
        #expect(fresh.refusal(for: settings) == nil, "refused although it is installed")

        // Before the first unlock: a folder at the file's place cannot be read.
        let list = try Data(contentsOf: h.files.index)
        try FileManager.default.removeItem(at: h.files.index)
        try FileManager.default.createDirectory(at: h.files.index, withIntermediateDirectories: false)
        let locked = phoneModels(h.reopened().library)
        #expect(!locked.library.readList())
        await locked.library.start()
        #expect(locked.refusal(for: settings) == ModelLibrary.unreadable)
        try FileManager.default.removeItem(at: h.files.index)
        try list.write(to: h.files.index)
        // What the unlock, or the next shortcut, calls (`AppModel.readModelsIfBlocked`).
        #expect(locked.library.readList())
        #expect(locked.refusal(for: settings) == nil, "still refused on the unlocked phone")
        await locked.library.reloadIfBlocked()
        #expect(locked.library.usable(h.entry.id) != nil && locked.library.problem == nil)
    }

    @Test("an installed model keeps its own record when the catalog moves on")
    func installedOutlivesCatalog() async throws {
        let h = try await installed("outlives-catalog")
        defer { h.cleanUp() }
        let later = h.reopened(catalog: [modelEntry("newer", content: modelBytes(100), name: "Newer")])
        await later.library.start()
        #expect(later.library.items.map(\.id) == ["newer", "small"])
        #expect(later.state("small") == .installed)
        #expect(later.item("small")?.isOwnFile == false)
        _ = try #require(later.library.usable("small")).check(stop: StopFlag())
    }

    @Test("what a new version of Jarvis knows about an installed file holds for it, as long as it is the same file")
    func catalogLearns() async throws {
        let h = try await installed("catalog-learns")
        defer { h.cleanUp() }
        var known = h.entry
        known.memoryBytes = 2_000_000
        let later = h.reopened(catalog: [known])
        await later.library.start()
        #expect(later.state() == .installed)
        #expect(later.item()?.entry == known && later.library.usable("small")?.entry == known)

        // Another file under the same id: the installed one is still what it was.
        let another = h.reopened(catalog: [modelEntry(content: modelBytes(3_500, seed: 5), name: "Another")])
        await another.library.start()
        #expect(another.item()?.entry == h.entry && another.library.usable("small")?.entry == h.entry)
        _ = try #require(another.library.usable("small")).check(stop: StopFlag())
    }

    @Test("deleting: refused while a task uses the model, given back first otherwise")
    func delete() async throws {
        let h = try await installed("delete")
        defer { h.cleanUp() }
        var inUse = true
        var letGo: [String] = []
        h.library.isInUse = { _ in inUse }
        h.library.letGo = { letGo.append($0) }
        #expect(await h.library.delete(h.entry.id) == "A task is using this model. Stop the task, or wait until it has ended.")
        #expect(h.hasFinalFile && h.state() == .installed && letGo.isEmpty)

        // A task that begins while the model is being given back.
        inUse = false
        h.library.letGo = { letGo.append($0); inUse = true }
        #expect(await h.library.delete(h.entry.id) != nil)
        #expect(h.hasFinalFile)

        inUse = false
        h.library.letGo = { letGo.append($0) }
        #expect(await h.library.delete(h.entry.id) == nil)
        #expect(letGo.count == 2)
        #expect(!h.hasFinalFile && h.state() == .notInstalled)
        let again = h.reopened()
        await again.library.start()
        #expect(again.state() == .notInstalled)
    }

    #if canImport(Darwin)
    @Test("model files stay out of the backup")
    func notInBackup() async throws {
        let h = try await installed("not-in-backup")
        defer { h.cleanUp() }
        for url in [h.finalFile, h.files.directory] {
            let values = try url.resourceValues(forKeys: [.isExcludedFromBackupKey])
            #expect(values.isExcludedFromBackup == true, "\(url.lastPathComponent)")
        }
    }
    #endif
}

@Suite("Model library: the owner's own file", .timeLimit(.minutes(1)))
@MainActor
struct OwnModelFileTests {
    private func file(_ h: LibraryHarness, _ name: String, _ data: Data) throws -> URL {
        let url = h.directory.appendingPathComponent(name)
        try FileManager.default.createDirectory(at: h.directory, withIntermediateDirectories: true)
        try data.write(to: url)
        return url
    }

    @Test("a GGUF file comes in as \"your own file\", with its hash recorded, and stays the owner's to keep")
    func importing() async throws {
        let h = LibraryHarness("own-file")
        defer { h.cleanUp() }
        await h.library.start()
        let data = modelBytes(5_000, seed: 8)
        let source = try file(h, "My Model.gguf", data)
        let id = try await h.library.importFile(source, name: "My Model.gguf").get()
        #expect(id == "own-" + SHA256Stream.hex(of: data).prefix(16))
        let item = try #require(h.item(id))
        #expect(item.isOwnFile && item.state == .installed)
        #expect(item.entry.name == "My Model" && item.entry.licence == nil && item.entry.url == nil)
        #expect(item.entry.sha256 == SHA256Stream.hex(of: data) && item.entry.bytes == 5_000)
        #expect(item.entry.note == "Your own file. Jarvis does not know this model and has not tested it.")
        #expect(try Data(contentsOf: source) == data, "the owner's file was touched")
        #expect(h.incoming.isEmpty && h.installedCalls == [id])
        _ = try #require(h.library.usable(id)).check(stop: StopFlag())

        // The same file again is the same model.
        let second = try await h.library.importFile(source, name: "Copy.gguf").get()
        #expect(second == id)
        #expect(h.library.items.filter(\.isOwnFile).count == 1)
        let again = h.reopened()
        await again.library.start()
        #expect(again.state(id) == .installed)
    }

    @Test("the engine is asked about a file before it is kept: what it needs is recorded, and one it cannot run is not taken")
    func engineAsked() async throws {
        let h = LibraryHarness("own-engine")
        defer { h.cleanUp() }
        let engine = FakeEngine()
        let models = PhoneModels(library: h.library, runtime: LocalModelRuntime(engine: engine))
        await h.library.start()
        engine.state.withLock { $0.need = .success(612_000_000) }
        let id = try await h.library.importFile(try file(h, "a.gguf", modelBytes(2_000, seed: 1)), name: "a.gguf").get()
        #expect(h.item(id)?.entry.memoryBytes == 612_000_000)
        let asked = try #require(engine.state.withLock { $0.asked.first })
        #expect(asked.options == LocalModelOptions(contextTokens: 4_608, threads: 0, template: .fromFile))
        #expect(asked.path.hasPrefix(h.files.incoming.path), "asked about a file outside Jarvis's own folder")

        let refusals: [(LocalModelError, String)] = [
            (.Unsupported(reason: "the model file's chat template is not one of the known ones"),
             "Jarvis cannot run this file: the model file's chat template is not one of the known ones."),
            // As llama.cpp words it, with the names of its functions.
            (.Unsupported(reason: "llama_model_load: error loading model: unknown model architecture: 'x' "
                + "llama_model_load_from_file_impl: failed to load model"),
             "Jarvis cannot run this file: unknown model architecture: 'x'."),
            (.BadFile(reason: "llama_model_load: error loading model: tensor 'a.weight' data is not within the file bounds, "
                + "model is corrupted or incomplete llama_model_load_from_file_impl: failed to load model"),
             "This file is damaged, or it is not a model Jarvis can read "
                + "(tensor 'a.weight' data is not within the file bounds, model is corrupted or incomplete)."),
            (.Failed(reason: "no answer"), "Jarvis could not look into this file (no answer)."),
        ]
        let other = try file(h, "b.gguf", modelBytes(2_000, seed: 2))
        for (error, why) in refusals {
            engine.state.withLock { $0.need = .failure(error) }
            #expect(await h.library.importFile(other, name: "b.gguf") == .failure(ModelUnavailable(why)))
            #expect(h.incoming.isEmpty && !h.library.isImporting)
        }
        #expect(h.library.items.filter(\.isOwnFile).map(\.id) == [id])

        // A build without the engine has nobody to ask.
        engine.state.withLock { $0.need = .failure(.NotBuiltIn) }
        let unasked = try await h.library.importFile(other, name: "b.gguf").get()
        #expect(h.item(unasked)?.entry.memoryBytes == LocalModelCatalog.standard.map(\.memoryBytes).max())
        _ = models
    }

    @Test("a file of the catalog brought by the owner is still only their own file")
    func catalogFileAsOwn() async throws {
        let h = LibraryHarness("own-catalog")
        defer { h.cleanUp() }
        await h.library.start()
        let id = try await h.library.importFile(try file(h, "small.gguf", h.content), name: "small.gguf").get()
        #expect(id != h.entry.id)
        #expect(h.item(id)?.isOwnFile == true && h.state() == .notInstalled)
    }

    @Test("before use an own file is held to its size, its date and its hash")
    func ownFileChecks() async throws {
        let h = LibraryHarness("own-checks")
        defer { h.cleanUp() }
        await h.library.start()
        let data = modelBytes(5_000, seed: 8)
        let id = try await h.library.importFile(try file(h, "m.gguf", data), name: "m.gguf").get()
        let model = try #require(h.library.usable(id))
        let stored = h.files.model(id)

        // Another date, the same bytes.
        let date = Date(timeIntervalSince1970: 1_700_000_000)
        try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: stored.path)
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }
        // Another byte, the recorded date.
        var bad = data
        bad[4_000] ^= 1
        try bad.write(to: stored)
        let recorded = Date(timeIntervalSince1970: Double(model.modifiedNs) / 1_000_000_000)
        try FileManager.default.setAttributes([.modificationDate: recorded], ofItemAtPath: stored.path)
        #expect(throws: WrongModelFile.self) { try model.check(stop: StopFlag()) }

        // Changed while Jarvis was closed: gone from the list, and the owner is told.
        let again = h.reopened()
        await again.library.start()
        if again.state(id) == .installed {
            // The file system could not store the exact date: the whole check is what counts.
            again.library.removeWrongFile(id)
        }
        #expect(again.item(id) == nil)
        #expect(again.library.notice == "The file of m changed on this phone, so Jarvis deleted it.")
        #expect(!FileManager.default.fileExists(atPath: stored.path))
    }

    @Test("what is not a GGUF file, or has no room, is not taken")
    func refusedFiles() async throws {
        let h = LibraryHarness("own-refused")
        defer { h.cleanUp() }
        await h.library.start()
        let text = try file(h, "notes.gguf", Data("just text, a few bytes".utf8))
        #expect(await h.library.importFile(text, name: "notes.gguf")
            == .failure(ModelUnavailable("This is not a model file Jarvis can read. It needs a file in the GGUF format.")))
        #expect(await h.library.importFile(h.directory.appendingPathComponent("missing"), name: "missing").isFailure)
        h.storage.free.withLock { $0 = ModelLibrary.spareBytes }
        let model = try file(h, "big.gguf", modelBytes(5_000))
        guard case .failure(let why) = await h.library.importFile(model, name: "big.gguf") else {
            Issue.record("taken without room")
            return
        }
        #expect(why.description.hasPrefix("There is not enough free space. This file needs"))
        #expect(h.library.items.filter(\.isOwnFile).isEmpty && h.incoming.isEmpty && !h.library.isImporting)
    }

    @Test("a file's name is somebody else's text")
    func names() {
        #expect(ModelLibrary.shownName("Llama-3.2 (3B).GGUF") == "Llama-3.2 (3B)")
        #expect(ModelLibrary.shownName("Größe\u{202E}fdp\u{0}\n<b>.gguf") == "Größefdpb")
        #expect(ModelLibrary.shownName("\u{200B}\u{202E}.gguf") == "Model file")
        #expect(ModelLibrary.shownName(String(repeating: "x", count: 500)).count == 60)
    }
}

extension Result {
    fileprivate var isFailure: Bool {
        if case .failure = self { return true }
        return false
    }
}
