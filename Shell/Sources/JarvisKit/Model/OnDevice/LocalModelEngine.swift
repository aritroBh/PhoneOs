import Foundation
import JarvisCore

/// What runs a model file on this phone: the core's `LocalModel`, behind a protocol, so that
/// everything around it is tested without a model.
public protocol LocalModelEngine: Sendable {
    /// Whether this build can run model files at all.
    var isBuiltIn: Bool { get }
    /// Whether this phone's processor can run the engine. Asked before anything is
    /// downloaded; the engine checks again when it opens a file.
    var suitsProcessor: Bool { get }
    /// The memory iOS would count for the file at `path` if it were opened with `options`, in
    /// bytes. Reads what the file says about itself, not its weights; blocks for up to a
    /// second. Throws what `open` would, and trusts the file as much. `NotBuiltIn` also from
    /// an engine that cannot say it.
    func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64
    /// Loads the model file at `path`. Blocks for as long as that takes (seconds). The file
    /// must stay as it is while the model lives.
    func open(path: String, options: LocalModelOptions) throws -> any LoadedModel
}

extension LocalModelEngine {
    public var suitsProcessor: Bool { true }
    public func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64 { throw LocalModelError.NotBuiltIn }
}

/// One loaded model. `warmUp` and `generate` block their thread until they are done. The
/// model's memory is given back when the last reference goes.
public protocol LoadedModel: Sendable {
    /// Evaluates the fixed system prompt ahead of the first request; returns how many tokens
    /// that took.
    func warmUp(system: String) throws -> UInt32
    func generate(request: LocalRequest) throws -> LocalReply
    /// Whether Jarvis is on the screen; at once, from any thread, also while a call runs. A
    /// model begins as if it were not. Behind another app every call rests now and then,
    /// because iOS ends an app there that computes without a pause
    /// (docs/research/iphone/cpu-limit.md).
    func setInFront(inFront: Bool)
    /// Replaces the limits on processor time that hold behind another app (`ModelPace`); at
    /// once, from any thread, also while a call runs.
    func setCpuLimits(limits: [LocalCpuLimit]) throws
    /// How far the running call is, and whether it rests; from any thread, without waiting for
    /// the call.
    func progress() -> LocalProgress
    /// Who is told, about once a second, that a call goes on, while it computes and while it
    /// rests. Called on the thread the call runs on: it returns at once and calls nothing of the
    /// model. It holds for the calls that begin from now on.
    func setBeat(beat: (any LocalModelBeat)?)
    /// Ends the call that is running, from any thread: it throws `LocalModelError.Cancelled`.
    /// A call made afterwards is not affected.
    func cancel()
}

/// A model that never rests and says nothing while it works (the playground's).
extension LoadedModel {
    public func setBeat(beat: (any LocalModelBeat)?) {}
    public func setCpuLimits(limits: [LocalCpuLimit]) throws {}
    public func progress() -> LocalProgress {
        LocalProgress(phase: .idle, promptTokens: 0, promptTokensDone: 0, replyTokens: 0, waitedMs: 0, waitingMs: nil)
    }
}

extension LocalModel: LoadedModel {}

/// The engine in the core's library. A library built without it (Linux, tests) says so.
public struct CoreLocalEngine: LocalModelEngine {
    public init() {}

    public var isBuiltIn: Bool { localModelsBuiltIn() }

    /// The library for a real iPhone is compiled with instructions that came with the A15
    /// (core/jarvis-ffi/scripts/build-xcframework.sh); this is the one iOS names.
    public var suitsProcessor: Bool {
        #if os(iOS) && !targetEnvironment(simulator)
        var has: Int32 = 0
        var size = MemoryLayout<Int32>.size
        // No answer is no reason to refuse: `open` says it then.
        return sysctlbyname("hw.optional.arm.FEAT_I8MM", &has, &size, nil, 0) != 0 || has == 1
        #else
        return true
        #endif
    }

    public func memoryNeed(path: String, options: LocalModelOptions) throws -> Int64 {
        Int64(clamping: try localModelMemory(path: path, options: options).countedBytes)
    }

    public func open(path: String, options: LocalModelOptions) throws -> any LoadedModel {
        try LocalModel.open(path: path, options: options)
    }
}

extension LocalModelError {
    /// One sentence for the owner about the model `name`; where the owner can do something
    /// about it, the sentence says what.
    public func words(_ name: String) -> String {
        switch self {
        case .NotBuiltIn:
            "This version of Jarvis cannot run models on the phone. Choose another way in Control, On-device model."
        case .BadFile(let reason) where reason.contains("Cannot allocate memory"):
            // The file is mapped, and what an app can map is limited too.
            "iOS did not let Jarvis open the file of \(name). Close Jarvis in the app switcher, open it again and try once more."
        case .BadFile:
            "The file of \(name) cannot be loaded. Delete it and get it again in Control, On-device model."
        case .Unsupported(let reason):
            "Jarvis cannot run \(name): \(Self.plain(reason)). Choose another way in Control, On-device model."
        case .TooLong:
            "This screen is longer than \(name) can read at once."
        case .BadGrammar:
            "\(name) could not be told which replies are allowed."
        case .Cancelled:
            "\(name) was stopped."
        case .Failed(let reason):
            "\(name) stopped with an error: \(reason)."
        }
    }

    /// Why a file the owner brought is not taken.
    var wordsAboutNewFile: String {
        switch self {
        case .Unsupported(let reason): "Jarvis cannot run this file: \(Self.plain(reason))."
        case .BadFile(let reason): "This file is damaged, or it is not a model Jarvis can read (\(Self.plain(reason)))."
        case .Failed(let reason): "Jarvis could not look into this file (\(reason))."
        default: "Jarvis could not look into this file."
        }
    }

    /// llama.cpp names its functions around what it has to say about a file: "llama_model_load:
    /// error loading model: <why> llama_model_load_from_file_impl: failed to load model".
    private static func plain(_ reason: String) -> String {
        guard let start = reason.range(of: "error loading model: ") else { return reason }
        let why = reason[start.upperBound...]
        return String(why[..<(why.range(of: " llama_")?.lowerBound ?? why.endIndex)])
    }
}
