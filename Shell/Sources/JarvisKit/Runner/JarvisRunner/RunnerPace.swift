import Foundation

/// Keeps the runner under what iOS lets an app in the background compute.
///
/// iOS ends one that uses 48 seconds of processor time within 60, and it ended runners like this
/// one for it (docs/research/iphone/what-it-means.md, 1.21). A look or a touch costs far less
/// than a second, so this only holds something that goes round and round.
public struct RunnerPace: Sendable {
    public static let window: Duration = .seconds(60)
    /// Seconds of processor time in the window.
    public static let budget = 30.0
    /// The longest rest at once: the one who asked waits for an answer.
    public static let longestRest: Duration = .seconds(5)

    private struct Mark {
        let ms: UInt64
        let used: Double
    }

    private var marks: [Mark] = []

    /// How many moments it remembers.
    var remembered: Int { marks.count }

    public init() {}

    /// Asked before every look and every command. `used`: the processor time of this process
    /// since its start, in seconds. How long to rest first.
    public mutating func rest(nowMs: UInt64, used: Double) -> Duration {
        marks.append(Mark(ms: nowMs, used: used))
        let window = Self.window.wholeMilliseconds
        // The last mark before the window stays: the window begins somewhere behind it.
        while marks.count > 2, marks[1].ms &+ window <= nowMs { marks.removeFirst() }
        // What is over the budget has to lie before the window: it does once the window begins
        // after the moment when so much had been used.
        guard used - Self.budget > marks[0].used else { return .zero }
        let free = moment(of: used - Self.budget) &+ window
        return free <= nowMs ? .zero : min(Self.longestRest, .milliseconds(Int64(clamping: free - nowMs)))
    }

    /// When the process had used `used` seconds. Between two marks it is taken to have worked
    /// evenly: after a night without a question the last minute was no busier than the others.
    private func moment(of used: Double) -> UInt64 {
        guard let next = marks.firstIndex(where: { $0.used >= used }), next > 0 else { return marks[marks.count - 1].ms }
        let (a, b) = (marks[next - 1], marks[next])
        return a.ms + UInt64(Double(b.ms - a.ms) * (used - a.used) / (b.used - a.used))
    }
}
