import Foundation

/// Whether a task became slow because iOS took parts of the model out of memory.
///
/// The model's file is only mapped. When memory is short iOS drops its pages, and the engine waits
/// for storage whenever it needs one again, at worst for the whole model at every token: on an
/// iPhone 17 Pro 215 milliseconds a token became 2,117 (docs/research/iphone/memory.md). Only a
/// smaller model helps then, so this must not be said of a phone that is slow for another reason:
///
/// - **a slow phone** is slow from the first reply on: a task is compared with its own beginning;
/// - **a hot one**, and **one that works behind another app**, wait for storage no more often than
///   before. (What the engine rests there is not in these times at all.)
///
/// The writing of the replies is compared, by the token: it costs about the same at every step. What
/// a token of the prompt costs depends on how many are read together.
///
/// Every number of the rule is here. The rule was tried on the numbers of that iPhone and on those of
/// a Linux computer that was made short of memory (`MemoryShortageTests`), and not on our phone.
public enum MemoryShortage {
    /// The replies at the start of a task that say how quick this phone is with this model. More
    /// than one: the first can still find the model on its way into memory.
    static let firstReplies = 3
    /// A reply is slow when it takes this many times as long as it would have at the pace of the
    /// quickest of those. Heat made others' replies a quarter slower, and a reply in which the model
    /// chooses every token takes about twice as long by the token as one the grammar mostly gives
    /// (reckoned from "The engine", docs/ARCHITECTURE.md). The shortage above was tenfold.
    static let timesSlower = 3
    /// ... and when the waits for storage that came on top can account for the time that was lost,
    /// at this many milliseconds each at the most. On that iPhone one took 0.03, on the Linux computer
    /// 1.1: how much is read at once differs.
    static let longestWaitMs = 2
    /// So many slow replies are no accident. (After a rest a single one can wait: iOS had used the
    /// memory for something else, and the model came back.)
    static let slowReplies = 3

    /// `costs`: what the replies of one task took, in order.
    public static func madeSlow(_ costs: [ModelCost]) -> Bool {
        let written = costs.filter { $0.replyTokens > 0 && $0.replyMs > 0 }
        guard let start = written.prefix(firstReplies).min(by: { perToken($0) < perToken($1) }) else { return false }
        let later = written.dropFirst(firstReplies)
        let slow = later.filter { cost in
            // At the pace of the start this reply would have taken so long and waited so often.
            let share = Double(cost.replyTokens) / Double(start.replyTokens)
            let lost = Double(cost.replyMs) - Double(start.replyMs) * share
            let waits = Double(cost.pageReads) - Double(start.pageReads) * share
            return Double(cost.replyMs) >= Double(start.replyMs) * share * Double(timesSlower) && lost <= waits * Double(longestWaitMs)
        }
        // Most of what followed, not three replies out of forty.
        return slow.count >= slowReplies && slow.count * 2 >= later.count
    }

    private static func perToken(_ cost: ModelCost) -> Double { Double(cost.replyMs) / Double(cost.replyTokens) }
}
