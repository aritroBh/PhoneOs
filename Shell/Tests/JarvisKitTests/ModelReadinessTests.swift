import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// What the setup says about the model on this phone, read from the real library over fake
/// ports: every state of a download, and the same answer as `PhoneModels.refusal`, which is
/// what a task would meet.
@Suite("Setup: the model on this phone", .timeLimit(.minutes(1)))
@MainActor
struct ModelReadinessTests {
    @MainActor
    private final class Rig {
        let library: LibraryHarness
        let apple: FakeApple
        let models: PhoneModels
        var settings = JarvisSettings()
        private let memoryLimit: Int64?

        init(_ name: String, serving: Bool = false, network: ModelNetwork = .open, memoryLimit: Int64? = nil, isBuiltIn: Bool = true,
             directory: URL? = nil) {
            library = LibraryHarness(name, serving: serving, network: network, memoryLimit: memoryLimit, directory: directory)
            apple = FakeApple(.available)
            models = PhoneModels(library: library.library, runtime: LocalModelRuntime(engine: FakeEngine(isBuiltIn: isBuiltIn)), apple: apple)
            self.memoryLimit = memoryLimit
        }

        /// How the model is found. A task is refused for the model exactly when the model's
        /// line or the memory in the room's line says that something is missing.
        func readiness(sourceLocation: SourceLocation = #_sourceLocation) -> ModelReadiness? {
            let readiness = models.readiness(for: settings)
            if let readiness {
                let fits = RoomCheck.state(model: models.needs(for: settings), room: PhoneRoom(freeStorage: .max, memoryLimit: memoryLimit)).isReady
                let refusal = models.refusal(for: settings)
                #expect((ModelCheck.state(readiness).isReady && fits) == (refusal == nil), "\(readiness), fits \(fits): \(refusal ?? "no refusal")",
                        sourceLocation: sourceLocation)
            }
            return readiness
        }

        func cleanUp() { library.cleanUp() }
    }

    @Test("a download from nothing to ready: under way, waiting, stopped, going on, checked, chosen")
    func download() async throws {
        let r = Rig("readiness-download")
        defer { r.cleanUp() }
        let library = r.library.library
        await library.start()
        #expect(r.readiness() == ModelReadiness.none)
        #expect(r.models.pausedDownload(for: r.settings) == nil)

        try await r.library.begin()
        #expect(r.readiness() == .downloading(progress: 0))
        try await r.library.arrive(0)
        // (The library reports a download in steps of a thousandth: 999 of the 1,000 bytes.)
        let share = 999.0 / 3_500
        try await eventually("the first piece") { r.readiness() == .downloading(progress: share) }
        r.library.network.become(.limited(.mobileData))
        try await eventually("no Wi-Fi") { r.readiness() == .waitsForWiFi(progress: share) }
        r.library.network.become(.offline)
        try await eventually("no network") { r.readiness() == .waitsForNetwork(progress: share) }
        r.library.network.become(.open)
        try await eventually("Wi-Fi again") { r.readiness() == .downloading(progress: share) }

        library.pause("small")
        #expect(r.readiness() == .paused(progress: 1_000.0 / 3_500))
        #expect(r.models.pausedDownload(for: r.settings) == "small")
        #expect(await library.download("small") == .started)
        try await eventually("the pieces that are missing") { r.library.transfer.started.count == 7 }
        for piece in 1...3 { try await r.library.arrive(piece) }
        // The first model is also the chosen one: the app does that.
        try await eventually("the model") { r.library.installedCalls == ["small"] }
        #expect(r.readiness() == .notChosen)
        r.settings.onDeviceModel = "small"
        #expect(r.readiness() == .ready)

        #expect(await library.delete("small") == nil)
        #expect(r.readiness() == ModelReadiness.none)
    }

    @Test("a file that is not the model, a list that cannot be read, a build without the engine")
    func failures() async throws {
        let r = Rig("readiness-failures")
        defer { r.cleanUp() }
        try await r.library.begin()
        for piece in 0...3 {
            let request = try #require(r.library.transfer.request(piece))
            r.library.transfer.arrive(request.id, r.library.content, answer: Data(count: request.range.count))
        }
        try await eventually("the wrong file is found") { r.readiness() == .failed }

        let locked = Rig("readiness-locked")
        defer { locked.cleanUp() }
        try FileManager.default.createDirectory(at: locked.library.files.index, withIntermediateDirectories: true)
        await locked.library.library.start()
        #expect(locked.readiness() == .unreadable)

        let bare = Rig("readiness-bare", isBuiltIn: false)
        defer { bare.cleanUp() }
        #expect(bare.readiness() == .noEngine)
    }

    @Test("a model iOS gives no memory for: the room's line says it, with a way out")
    func memory() async throws {
        let before = Rig("readiness-memory", serving: true)
        defer { before.cleanUp() }
        await before.library.library.start()
        #expect(await before.library.library.download("small") == .started)
        try await before.library.waitFor("the model") { $0 == .installed }

        // (`ModelMemory.room`: what Jarvis takes itself is all there is.)
        let r = Rig("", memoryLimit: 187_500_000, directory: before.library.directory)
        await r.library.library.start()
        r.settings.onDeviceModel = "small"
        #expect(r.readiness() == .ready)
        let room = RoomCheck.state(model: r.models.needs(for: r.settings), room: PhoneRoom(freeStorage: 0, memoryLimit: 187_500_000))
        #expect(!room.isReady && room.action?.kind == .page(.model))
    }

    @Test("too hot, and Apple's model that is left alone: neither is ready")
    func notNow() async throws {
        let r = Rig("readiness-not-now", serving: true)
        defer { r.cleanUp() }
        await r.library.library.start()
        #expect(await r.library.library.download("small") == .started)
        try await r.library.waitFor("the model") { $0 == .installed }
        r.settings.onDeviceModel = "small"
        r.models.runtime.setHeat(.critical)
        #expect(r.readiness() == .tooHot)
        r.settings.modelBackend = .apple
        #expect(r.readiness() == .tooHot)
        r.models.runtime.setHeat(.fair)
        #expect(r.readiness() == .apple(.available))

        r.apple.beforeReply.withLock { $0 = { throw ModelError.onDevice(AppleModelProblem.tooOften.words) } }
        _ = try? await r.models.prepare(r.settings)
        #expect(r.readiness() == .appleRests)
        r.models.cameToFront()
        #expect(r.readiness() == .apple(.available))
    }

    @Test("Apple's model and a server")
    func others() {
        let r = Rig("readiness-others")
        defer { r.cleanUp() }
        r.settings.modelBackend = .apple
        for availability in [AppleModelAvailability.available, .notSupported, .switchedOff, .notReady, .other] {
            r.apple.now.withLock { $0 = availability }
            #expect(r.readiness() == .apple(availability))
        }
        #expect(r.models.needs(for: r.settings) == .partOfIOS)
        r.settings.modelBackend = .openAICompatible
        #expect(r.readiness() == nil, "a server has to be asked over the network")
        #expect(r.models.needs(for: r.settings) == .elsewhere)
    }

    /// Setup says "there is room" exactly when the library starts the download.
    @Test("the storage the room's line asks for is the library's own rule")
    func storage() async throws {
        let r = Rig("readiness-storage")
        defer { r.cleanUp() }
        await r.library.library.start()
        guard case .file(let needed, let memory) = r.models.needs(for: r.settings) else {
            Issue.record("a model file takes no room")
            return
        }
        #expect(memory == r.library.entry.memoryBytes)
        #expect(needed == 3_500 + LibraryHarness.pieceBytes + ModelLibrary.spareBytes)
        r.library.storage.free.withLock { $0 = needed - 1 }
        guard case .refused = await r.library.library.download("small") else {
            Issue.record("the library started a download that Setup says has no room")
            return
        }
        r.library.storage.free.withLock { $0 = needed }
        #expect(await r.library.library.download("small") == .started)
        try await eventually("the pieces to be asked for") { !r.library.transfer.runningIndexes.isEmpty }
        // What has arrived no longer has to be free.
        try await r.library.arrive(0)
        try await eventually("the first piece") { r.models.needs(for: r.settings) == .file(storage: needed - 1_000, memory: memory) }
    }
}
