import Foundation
import JarvisCore
import Synchronization

/// Models without a network and without a model, for the app's playground mode and its UI
/// tests. Everything between the button and the file is the real thing: `ModelLibrary`
/// downloads, checks and stores two small files (their SHA-256 is computed, and a wrong byte
/// is refused like anywhere else), `LocalModelRuntime` opens them. Only the ends are
/// scripted: where the bytes come from, and what a "model" answers.
public enum ScriptedModels {
    /// The two files. They read like the real catalog on screen, and are marked as tests.
    static let first = file("test-model-one", name: "Test model one", seed: 1,
                            note: "Stands in for a real model in the QA Playground. It answers every question the same way.")
    static let second = file("test-model-two", name: "Test model two", seed: 2,
                             note: "A second one, to choose between.")

    struct File: Sendable {
        let entry: LocalModelEntry
        let content: Data
    }

    /// 1 MB: large enough to be shown as a size, and to arrive in steps.
    static let bytes = 1_000_000

    private static func file(_ id: String, name: String, seed: UInt32, note: String) -> File {
        // A fixed sequence (a linear congruential generator, constants of Numerical Recipes)
        // behind the four bytes every GGUF file begins with.
        var x = seed
        let words = (0..<bytes / 4 - 1).map { _ -> UInt32 in
            x = x &* 1_664_525 &+ 1_013_904_223
            return x.littleEndian
        }
        let content = Data("GGUF".utf8) + words.withUnsafeBytes { Data($0) }
        let entry = LocalModelEntry(
            id: id, name: name, note: note, url: URL(string: "https://models.invalid/\(id).gguf"), bytes: Int64(content.count),
            sha256: SHA256Stream.hex(of: content), licence: "Apache 2.0", licenceURL: URL(string: "https://www.apache.org/licenses/LICENSE-2.0"),
            // (No memory is taken: a number like a real model's.)
            template: .chatML, contextTokens: 4_096, memoryBytes: 700_000_000
        )
        return File(entry: entry, content: content)
    }

    /// The whole feature over scripted ends, with its files in `directory`. `network`: what
    /// the phone says it has. `littleMemory`: iOS gives Jarvis less than the models need.
    /// `step`: the pause between two parts of a download.
    @MainActor
    public static func phoneModels(directory: URL, network: ModelNetwork = .open, littleMemory: Bool = false,
                                   step: Duration = .milliseconds(250), apple: (any AppleModelSource)? = nil) -> PhoneModels {
        let files = ModelFiles(directory: directory)
        let library = ModelLibrary(
            files: files, catalog: [first.entry, second.entry],
            transfer: ScriptedTransfer(files: files, contents: [first, second], network: network, step: step),
            storage: VolumeStorage(), network: FixedNetwork(network), memory: FixedMemory(limit: littleMemory ? 1_000_000_000 : nil),
            pieceBytes: 400_000
        )
        return PhoneModels(library: library, runtime: LocalModelRuntime(engine: ScriptedEngine()),
                           apple: apple ?? SwitchedOffAppleModel())
    }
}

/// Apple's model as most simulators and many phones have it: not to be used, with a reason.
struct SwitchedOffAppleModel: AppleModelSource {
    func availability() -> AppleModelAvailability { .switchedOff }
    /// Never asked for while it is not available; it would answer nothing.
    func makeProvider() -> any ModelProvider { ScriptedModel(steps: []) }
}

/// Delivers the pieces of its files one after the other, in steps. Like the system it keeps a
/// piece that may not use the network there is.
final class ScriptedTransfer: ModelTransferring {
    private let files: ModelFiles
    private let contents: [String: Data]
    private let network: ModelNetwork
    private let step: Duration
    private let stream: AsyncStream<ModelTransferEvent>
    private let sink: AsyncStream<ModelTransferEvent>.Continuation
    /// The pieces to deliver, and the task that does.
    private let state = Mutex<(waiting: [ModelPieceRequest], delivery: Task<Void, Never>?)>(([], nil))

    init(files: ModelFiles, contents: [ScriptedModels.File], network: ModelNetwork, step: Duration) {
        self.files = files
        self.network = network
        self.contents = Dictionary(uniqueKeysWithValues: contents.map { ($0.entry.id, $0.content) })
        self.step = step
        (stream, sink) = AsyncStream.makeStream(of: ModelTransferEvent.self)
    }

    func events() -> AsyncStream<ModelTransferEvent> { stream }
    func running() async -> [ModelPieceID: Int64] {
        state.withLock { s in Dictionary(uniqueKeysWithValues: s.waiting.map { ($0.id, 0) }) }
    }

    func start(_ pieces: [ModelPieceRequest]) async {
        state.withLock { s in
            let known = Set(s.waiting.map(\.id))
            s.waiting += pieces.filter { !known.contains($0.id) }
            if s.delivery == nil { s.delivery = Task { [self] in await deliver() } }
        }
    }

    func stop(model: String, run: String) async { await stop { $0.model == model && $0.run == run } }
    func stop(_ pieces: Set<ModelPieceID>) async { await stop(pieces.contains) }

    private func stop(_ isMeant: (ModelPieceID) -> Bool) async {
        let delivery = state.withLock { s in
            s.waiting.removeAll { isMeant($0.id) }
            defer { s.delivery = nil }
            return s.delivery
        }
        delivery?.cancel()
        await delivery?.value
        // What another download still waits for goes on.
        state.withLock { s in
            if !s.waiting.isEmpty { s.delivery = Task { [self] in await deliver() } }
        }
    }

    private func deliver() async {
        while !Task.isCancelled {
            let next = state.withLock { s -> ModelPieceRequest? in
                let next = s.waiting.first { network == .open || $0.mayUseLimitedNetwork }
                if next == nil { s.delivery = nil }
                return next
            }
            guard let piece = next, let content = contents[piece.id.model] else { return }
            let total = Int64(piece.range.count)
            for part in 1...3 {
                do { try await Task.sleep(for: step) } catch { return }
                sink.yield(.received(piece.id, bytes: total * Int64(part) / 4))
            }
            let location = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            do {
                try content.subdata(in: Int(piece.range.lowerBound)..<Int(piece.range.upperBound)).write(to: location)
                try files.takeIn(location, as: piece.id)
                sink.yield(.finished(piece.id, status: piece.expectedStatus))
            } catch {
                sink.yield(.stopped(piece.id, .other(String(describing: error))))
            }
            state.withLock { $0.waiting.removeAll { $0.id == piece.id } }
        }
    }
}

/// A network that never changes.
struct FixedNetwork: ModelNetworkReading {
    private let network: ModelNetwork
    init(_ network: ModelNetwork) { self.network = network }
    func current() async -> ModelNetwork { network }
    func changes() -> AsyncStream<ModelNetwork> { AsyncStream { _ in } }
}

/// A limit that never changes.
struct FixedMemory: ModelMemoryReading {
    let limit: Int64?
    func availableBytes() -> Int64? { limit }
    func limitBytes() -> Int64? { limit }
}

/// Opens any file and gives every request the same answer after a moment.
struct ScriptedEngine: LocalModelEngine {
    var isBuiltIn: Bool { true }
    /// (No memory is taken: a number like a real model's.)
    func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64 { 700_000_000 }
    func open(path: String, options: LocalModelOptions) throws -> any LoadedModel { ScriptedLoadedModel() }
}

private final class ScriptedLoadedModel: LoadedModel {
    func warmUp(system: String) throws -> UInt32 { 0 }

    func generate(request: LocalRequest) throws -> LocalReply {
        // Long enough to be seen on screen ("Trying…"); on the model's own thread.
        Thread.sleep(forTimeInterval: 0.5)
        return LocalReply(text: #"{"thought":"Open Wi-Fi","action":"tap","element":2}"#, promptTokens: 700, reusedTokens: 0,
                          replyTokens: 18, promptMs: 300, replyMs: 200, stop: .endOfReply)
    }

    func setInFront(inFront: Bool) {}
    func cancel() {}
}
