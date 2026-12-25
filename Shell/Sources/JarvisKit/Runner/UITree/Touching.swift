import Foundation
import JarvisCore

/// How the runner touches, because XCTest's own touch is too short and its drag throws the page.
/// The numbers were measured by others on real iPhones and simulators
/// (docs/research/iphone/xcuitest-speed.md), and by this project's UI tests (`TouchTests`).
public enum Touching {
    /// Seconds a tap stays down. XCTest's tap stays for 0.067 s, and some switches miss that;
    /// 0.2 s registered 25 of 25 times. A long press begins at 0.5 s.
    public static let tap = 0.2

    /// Seconds the finger is down before a drag starts to move. Short, or it lifts a row.
    public static let grip = 0.05

    /// Seconds the finger rests at the end of a drag before it leaves. A finger that leaves
    /// while it moves throws the page, which then ran on by 112 to 714 points; with a rest ten
    /// drags out of ten stopped where the finger did. Sideways it leaves at once: a page that is
    /// pulled less than half way turns only when it is thrown.
    public static func rest(from: Point, to: Point) -> Double {
        abs(to.y - from.y) >= abs(to.x - from.x) ? 0.2 : 0
    }

    /// Where the finger is, `at` seconds after it touched.
    public struct Position: Sendable, Equatable {
        public var x: Double
        public var y: Double
        public var at: Double
    }

    /// Points a second, and over how many points the finger slows down.
    static let speed = 800.0
    static let slowing = 120.0
    /// Between two positions: a screen is asked for its touches 60 times a second.
    public static let step = 1.0 / 60

    /// The way of a finger that pulls a page and lets go of it where it stopped: it slows down
    /// until it stands, and stays for a moment. `nil` sideways, where a page has to be thrown,
    /// and for no way at all.
    ///
    /// A list throws its page with the speed it heard of last, and while a finger only rests it
    /// hears nothing: after XCTest's drag with a rest of 0.2 s one ran on by 147 points (iOS
    /// 26.5, run 51719784390).
    public static func pull(from: Point, to: Point) -> [Position]? {
        let (dx, dy) = (to.x - from.x, to.y - from.y)
        let way = (dx * dx + dy * dy).squareRoot()
        guard abs(dy) >= abs(dx), way.isFinite, way > 0 else { return nil }
        let slowing = min(Self.slowing, way / 2)
        let steady = (way - slowing) / speed
        // Slowing down evenly takes twice the time of the same way at full speed.
        let stopping = 2 * slowing / speed
        func position(_ done: Double, _ at: Double) -> Position {
            Position(x: from.x + dx * done / way, y: from.y + dy * done / way, at: grip + at)
        }
        var positions = [Position(x: from.x, y: from.y, at: 0), position(0, 0)]
        var at = step
        while at < steady + stopping {
            let left = 1 - (at - steady) / stopping
            positions.append(position(at <= steady ? at * speed : way - slowing * left * left, at))
            at += step
        }
        for rest in 0...6 {
            positions.append(Position(x: to.x, y: to.y, at: grip + steady + stopping + Double(rest) * step))
        }
        return positions
    }
}

/// An app that was closed shows its first page before it takes touches: 1.5 s after its start
/// none of three taps did anything, from 2.8 s on all of twelve did
/// (docs/research/iphone/what-it-means.md, section 2, "Runner").
public struct FreshApp: Sendable, Equatable {
    public static let pause: Duration = .milliseconds(2_800)

    private var app = ""
    private var sinceMs: UInt64 = 0

    public init() {}

    /// `app`, which was closed, is in front since `nowMs`.
    public mutating func opened(_ app: String, nowMs: UInt64) {
        self.app = app
        sinceMs = nowMs
    }

    /// How long a command for `app` has to wait. Only one that needs the app: Home, opening an
    /// app and a pause do not.
    public func wait(before command: RunnerCommand, in app: String, nowMs: UInt64) -> Duration {
        guard app == self.app, BannerGate.synthesizesEvent(command) else { return .zero }
        let past = nowMs &- min(nowMs, sinceMs)
        let pause = Self.pause.wholeMilliseconds
        return past < pause ? .milliseconds(Int64(pause - past)) : .zero
    }
}
