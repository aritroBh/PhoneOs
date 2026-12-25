import Foundation
import JarvisCore

/// What replies of a model on this phone took, as its engine counted it. Numbers only: nothing of
/// the screen, the task or the reply is in them, so they are kept with a task's steps (`RunLog`)
/// and printed by the phone test. They say whether a slow step was a long one, rested, or waited
/// for storage.
public struct ModelCost: Codable, Sendable, Equatable {
    /// Tokens of the prompt that had to be read.
    public var newTokens: Int
    /// Tokens of the prompt that were known from the step before.
    public var keptTokens: Int
    /// Tokens of the reply.
    public var replyTokens: Int
    /// Milliseconds the prompt and the reply took, without the engine's rests.
    public var promptMs: Int
    public var replyMs: Int
    /// Milliseconds it rested, because iOS allows an app behind another one only so much of the
    /// processor (`ModelPace`).
    public var waitedMs: Int
    /// How often Jarvis had to wait for storage because a part of the model was not in memory.
    public var pageReads: Int

    public init(newTokens: Int, keptTokens: Int, replyTokens: Int, promptMs: Int, replyMs: Int, waitedMs: Int = 0, pageReads: Int = 0) {
        self.newTokens = newTokens
        self.keptTokens = keptTokens
        self.replyTokens = replyTokens
        self.promptMs = promptMs
        self.replyMs = replyMs
        self.waitedMs = waitedMs
        self.pageReads = pageReads
    }

    /// Two replies together. (A step can take more than one: the first could not be used.)
    public static func + (a: Self, b: Self) -> Self {
        ModelCost(newTokens: a.newTokens + b.newTokens, keptTokens: a.keptTokens + b.keptTokens, replyTokens: a.replyTokens + b.replyTokens,
                  promptMs: a.promptMs + b.promptMs, replyMs: a.replyMs + b.replyMs, waitedMs: a.waitedMs + b.waitedMs,
                  pageReads: a.pageReads + b.pageReads)
    }

    /// For the page of a past task: `4.2 s · 212 tokens read, 2310 kept, 23 written`. A rest and
    /// waits for storage only when there were any worth a word.
    public var words: String {
        var parts = [Self.seconds(Double(promptMs) + Double(replyMs)), "\(newTokens) tokens read, \(keptTokens) kept, \(replyTokens) written"]
        if waitedMs >= 1_000 { parts.append("rested \(Self.seconds(Double(waitedMs)))") }
        if pageReads > 0 { parts.append("waited \(pageReads == 1 ? "once" : "\(pageReads) times") for storage") }
        return parts.joined(separator: " \u{00B7} ")
    }

    /// (Whatever a damaged file says: at most 11 days.)
    private static func seconds(_ ms: Double) -> String {
        let tenths = Int(min(max(ms, 0), 1e9) / 100 + 0.5)
        return "\(tenths / 10).\(tenths % 10) s"
    }
}

/// A model that counts what its replies take: the one on this phone.
public protocol CountingModel: ModelProvider {
    func generateCounted(_ request: ModelRequest) async throws -> (reply: String, cost: ModelCost)
}
