import Foundation
import JarvisCore

/// Where the time of one run went, measured by the driver on a clock that only goes forward.
///
/// The driver knows when it hands an event to the core and when carrying out an effect ends.
/// A reader of `SessionDriver.updates` cannot tell: it reads them when it gets to run, which
/// in a UI test is only after XCUITest let go of the main thread.
public struct RunTiming: Sendable, Equatable {
    /// Who carried an effect out.
    public enum Part: String, Sendable, Codable, CaseIterable {
        /// `Effect.infer`.
        case model
        /// `Effect.observe` and `Effect.act`.
        case runner
        /// `Effect.callTool`.
        case tool
        /// `Effect.confirm`, `Effect.askUser` and `Effect.awaitOwner`: the owner's time to
        /// answer, or to do what only they can.
        case owner
        /// `Effect.awaitUnlock`.
        case unlock
        /// `Effect.finished`: nothing to carry out.
        case nobody
    }

    /// One effect: the core's step that produced it, then what it took to carry it out.
    public struct Entry: Sendable, Equatable {
        /// The driver's number of the effect, from 1.
        public var number: Int
        public var part: Part
        /// `JarvisSession.step`: reading the screen, deciding, the safety gate, the prompt.
        public var core: Duration
        public var io: Duration

        public init(number: Int, part: Part, core: Duration, io: Duration) {
            self.number = number
            self.part = part
            self.core = core
            self.io = io
        }
    }

    /// Every effect in order; as many as the run had (`DriverConfiguration.maxEffects` at most,
    /// and the polls of its unlock waits and of its waits for the owner).
    public private(set) var entries: [Entry] = []
    /// From the start of the run to the end of the first command that was carried out: how
    /// long the owner looks at a phone that does nothing. `nil` when nothing was sent.
    public private(set) var firstAction: Duration?

    public init() {}

    /// All of the core's steps.
    public var core: Duration { entries.reduce(.zero) { $0 + $1.core } }
    /// The slowest single step of the core.
    public var slowestCoreStep: Duration { entries.map(\.core).max() ?? .zero }

    /// The time `part` took in all.
    public func total(_ part: Part) -> Duration {
        entries.reduce(.zero) { $1.part == part ? $0 + $1.io : $0 }
    }

    mutating func add(_ effect: Effect, number: Int, core: Duration, io: Duration, sinceStart: Duration, sent: Bool) {
        entries.append(Entry(number: number, part: Self.part(effect), core: core, io: io))
        if sent, firstAction == nil { firstAction = sinceStart }
    }

    static func part(_ effect: Effect) -> Part {
        switch effect {
        case .infer: .model
        case .observe, .act: .runner
        case .callTool: .tool
        case .confirm, .askUser, .awaitOwner: .owner
        case .awaitUnlock: .unlock
        case .finished: .nobody
        }
    }

    /// One line for a transcript: `core 14 ms (slowest step 3 ms), model 41.2 s, runner 18.0 s,
    /// first action after 9.6 s`. Parts that took nothing are left out.
    public var summary: String {
        var parts = ["core \(Self.text(core)) (slowest step \(Self.text(slowestCoreStep)))"]
        for part in Part.allCases where total(part) > .zero {
            parts.append("\(part.rawValue) \(Self.text(total(part)))")
        }
        if let firstAction { parts.append("first action after \(Self.text(firstAction))") }
        return parts.joined(separator: ", ")
    }

    /// Milliseconds, as a number for tables and files.
    public static func milliseconds(_ duration: Duration) -> Double {
        let (seconds, attoseconds) = duration.components
        return Double(seconds) * 1_000 + Double(attoseconds) / 1e15
    }

    static func text(_ duration: Duration) -> String {
        let ms = milliseconds(duration)
        return ms < 1_000 ? "\(Int(ms.rounded())) ms" : String(format: "%.1f s", ms / 1_000)
    }
}
