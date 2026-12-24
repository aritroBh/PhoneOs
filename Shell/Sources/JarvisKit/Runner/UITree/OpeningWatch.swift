import Foundation

/// How long the runner goes on looking while an app is opening.
///
/// After a tap on an icon, `open_url` or a link into another app there is a time when
/// SpringBoard has taken its icons away and the app that opens is not in front yet: only
/// SpringBoard is active, and it shows neither its Home Screen nor a system surface. A look
/// then ends in `FrontApp.unidentified`: the model gets an empty screen and the owner may be
/// asked about an app that is not there. Real case, first UI test run on iOS 27 (run
/// 51668506539, iPhone 18 Pro Max simulator, iOS 27.2): Settings and Safari were still opening
/// 2.7 s after the tap, when the runner took its second and last look; XCUITest's own launch of
/// Settings took 9 s there.
///
/// So a look that ends in the unidentified layer is followed by a watch: the app in front is
/// read every `pause` until it has a name, for at most `patience`. A watch that ended in vain
/// is not repeated before the next command, so an app that really has no name costs its time
/// once and not at every look.
public struct OpeningWatch: Sendable, Equatable {
    /// The longest watch: nothing but SpringBoard is active. With the settling pauses and the
    /// looks around it an observation stays under the runner's own deadline for a read
    /// (`JarvisRunnerTiming.serverRead`, 16 s).
    public static let limit: Duration = .seconds(10)
    /// The watch when the reading does not say that SpringBoard is alone: an app may be in
    /// front that the runner cannot name, and looking on does not change that.
    public static let unclearLimit: Duration = .seconds(3)
    /// The watch over a system surface (it may be closing), and after one that ended in vain.
    public static let secondLook: Duration = .milliseconds(700)
    /// Between two readings of the app in front.
    public static let pause: Duration = .milliseconds(250)

    /// What the accessibility client's active applications said (`FrontApp.choose`).
    public enum Reading: Sendable, Equatable {
        /// SpringBoard and nothing else: no app is in front. One is opening or closing, or
        /// SpringBoard shows something of its own that has no name here.
        case springBoardAlone
        /// No answer, or none was asked for: an app may be in front.
        case unclear
    }

    private var inVain = false

    public init() {}

    /// How long to go on reading the app in front after a look that ended in the unidentified
    /// layer (`surface`: the system surface that look named, if any).
    public func patience(surface: SystemSurface?, reading: Reading) -> Duration {
        if inVain || surface != nil { return Self.secondLook }
        return reading == .springBoardAlone ? Self.limit : Self.unclearLimit
    }

    /// A command was sent to the phone: an app may open or close again.
    public mutating func commandSent() {
        inVain = false
    }

    /// The watch is over; `named`: the app in front has a name now.
    public mutating func ended(named: Bool) {
        inVain = !named
    }

    /// Reads every `pause` until `named` answers yes (`true`) or `patience` is over (`false`).
    /// The first reading comes after one pause: a look was just taken. Runs where the caller runs.
    public static func watch(for patience: Duration, every pause: Duration = Self.pause,
                             isolation: isolated (any Actor)? = #isolation,
                             until named: () async throws -> Bool) async throws -> Bool {
        let clock = ContinuousClock()
        let end = clock.now + patience
        while clock.now < end {
            try await Task.sleep(for: min(pause, end - clock.now))
            if try await named() { return true }
        }
        return false
    }
}
