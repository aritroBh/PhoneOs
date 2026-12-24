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
    /// Loads the model file at `path`. Blocks for as long as that takes (seconds). The file
    /// must stay as it is while the model lives.
    func open(path: String, options: LocalModelOptions) throws -> any LoadedModel
}

extension LocalModelEngine {
    public var suitsProcessor: Bool { true }
}

/// One loaded model. Every call except `cancel` blocks its thread until it is done. The
/// model's memory is given back when the last reference goes.
public protocol LoadedModel: Sendable {
    /// Evaluates the fixed system prompt ahead of the first request; returns how many tokens
    /// that took.
    func warmUp(system: String) throws -> UInt32
    func generate(request: LocalRequest) throws -> LocalReply
    /// Ends the call that is running, from any thread: it throws `LocalModelError.Cancelled`.
    /// A call made afterwards is not affected.
    func cancel()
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
            "Jarvis cannot run \(name): \(reason). Choose another way in Control, On-device model."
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
}
