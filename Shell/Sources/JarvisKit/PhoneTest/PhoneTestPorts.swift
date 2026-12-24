import Foundation

// What the phone test needs from the iPhone, one small protocol per part. The app has a thin
// adapter for each (App/Jarvis/PhoneTest), the Linux tests a fake phone. A part that this
// version of Jarvis does not have yet answers `notInThisBuild`, and its step is left out.

/// Time, as the steps use it. The tests' clock goes on only when somebody sleeps.
public protocol PhoneTestClock: Sendable {
    /// Milliseconds since the iPhone was started, sleep included.
    func nowMs() -> UInt64
    func date() -> Date
    /// Throws `CancellationError` when the test is stopped.
    func sleep(for duration: Duration) async throws
}

public struct PhoneTestSystemClock: PhoneTestClock {
    public init() {}
    public func nowMs() -> UInt64 { RunnerUptimeClock.nowMs() }
    public func date() -> Date { Date() }
    public func sleep(for duration: Duration) async throws { try await Task.sleep(for: duration) }
}

/// Facts that do not change while the test runs.
@MainActor
public protocol PhoneTestFacts: AnyObject {
    /// Model, versions, how the app was signed, battery.
    func installation() async -> [PhoneTestReading]
    /// The instructions of the chip, and what the engine says it was built with.
    func chip() -> [PhoneTestReading]
    /// The entitlement for more memory is in the signature; `nil` when it cannot be read.
    func hasMemoryEntitlement() -> Bool?
}

/// The screen, the battery, and whether Jarvis is in front.
@MainActor
public protocol PhoneTestScreen: AnyObject {
    /// Jarvis is the app in front and can be touched.
    var isInFront: Bool { get }
    /// The iPhone is unlocked, as far as Jarvis itself can tell (its files are readable).
    var isUnlocked: Bool { get }
    /// 0 to 1.
    var brightness: Double { get set }
    /// The iPhone does not lock itself while Jarvis is in front.
    func stayAwake(_ on: Bool)
    /// 0 to 1; `nil` when unknown.
    var battery: Double? { get }
    var isCharging: Bool { get }
}

/// The silent sound that keeps Jarvis running behind another app.
@MainActor
public protocol PhoneTestSound: AnyObject {
    /// Starts it; `ok`, or a word for the error with its number in `code`.
    func start() async throws(PhoneTestProblem) -> PhoneTestSoundAnswer
    /// Stops it, and asks iOS for the seconds it gives an app to finish something, so that
    /// Jarvis is still there to start it again.
    func stop() async
    var isPlaying: Bool { get }
}

public struct PhoneTestSoundAnswer: Sendable, Equatable {
    public var isPlaying: Bool
    /// The error's number, 0 when there is none.
    public var code: Int

    public init(isPlaying: Bool, code: Int = 0) {
        self.isPlaying = isPlaying
        self.code = code
    }
}

/// Notifications of the test. None of them says anything about a task.
@MainActor
public protocol PhoneTestNotices: AnyObject {
    /// iOS's own question, when it was never asked; whether notifications are allowed.
    func ask() async -> Bool
    /// Shows "the phone test has stopped" by itself after `delay`, whatever happens to Jarvis
    /// until then; each call replaces the one before.
    func warn(after delay: Duration) async
    /// Takes the warning back.
    func cancelWarning() async
    /// A banner now, while another app is in front (step `banner`).
    func showBanner() async throws(PhoneTestProblem)
    func removeBanner() async
    /// The test needs the owner, or is done.
    func call(_ reason: PhoneTestCall) async
}

public enum PhoneTestCall: Sendable, Equatable, CaseIterable {
    case openJarvis
    case done

    public var title: String { "Phone test" }

    public var text: String {
        switch self {
        case .openJarvis: "Open Jarvis: the test needs you."
        case .done: "The test is done. The report is in Jarvis."
        }
    }

    /// The text of the warning that comes by itself.
    public static let stopped = "The test has stopped. Open Jarvis: it goes on by itself."
}

/// A Live Activity that shows a number.
@MainActor
public protocol PhoneTestActivity: AnyObject {
    /// Jarvis is in front.
    func start() async throws(PhoneTestProblem)
    func update(number: Int) async
    func end() async
}

/// Apple's own model.
@MainActor
public protocol PhoneTestAppleModel: AnyObject {
    /// `available`, or a word for the reason why not, and its window in tokens.
    func state() async throws(PhoneTestProblem) -> (word: PhoneTestWord, contextTokens: Int?)
    /// One small request: `answered`, or a word for the error.
    func ask() async -> PhoneTestWord
}

/// What iOS counted about the ends of this app.
@MainActor
public protocol PhoneTestExits: AnyObject {
    /// Everything counted in the days iOS still knows; `nil` when it has never said anything.
    func counts() async -> PhoneTestExitCounts?
}

/// Work for the processor: the installed model, or a fixed load.
public protocol PhoneTestLoad: Sendable {
    /// `model` or `fixed_load`.
    var kind: PhoneTestWord { get }
    /// Gets ready to work on `threads` threads (a model is opened for each number of them).
    func prepare(threads: Int) async throws
    /// Works without a pause on `threads` threads for about `duration`.
    func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork
    /// Gives back what `prepare` took.
    func finish() async
}

extension PhoneTestLoad {
    public func prepare(threads: Int) async throws {}
    public func finish() async {}
}

public struct PhoneTestWork: Sendable, Equatable {
    /// What was done: million multiplications, or tokens.
    public var units: Double
    /// While it was done, pauses not counted.
    public var seconds: Double
    /// Tokens of the prompt and of the reply per second, when a model did it.
    public var promptRate: Double?
    public var replyRate: Double?

    public init(units: Double, seconds: Double, promptRate: Double? = nil, replyRate: Double? = nil) {
        self.units = units
        self.seconds = seconds
        self.promptRate = promptRate
        self.replyRate = replyRate
    }

    var rate: Double { seconds > 0 ? units / seconds : 0 }
}

/// Everything the test works with.
@MainActor
public struct PhoneTestPorts {
    public var clock: any PhoneTestClock
    public var meters: PhoneTestMeters
    public var facts: any PhoneTestFacts
    public var screen: any PhoneTestScreen
    public var runner: PhoneTestRunner
    public var sound: any PhoneTestSound
    public var notices: any PhoneTestNotices
    public var activity: any PhoneTestActivity
    public var appleModel: any PhoneTestAppleModel
    public var exits: any PhoneTestExits
    /// The installed model when there is one the engine runs, else the fixed load.
    public var load: any PhoneTestLoad
    /// The fixed load: the limit steps need work whose length is known.
    public var fixedLoad: any PhoneTestLoad
    /// Serves the empty page for Safari on this iPhone and returns its address.
    public var page: () throws -> URL

    public init(
        clock: any PhoneTestClock = PhoneTestSystemClock(), meters: PhoneTestMeters, facts: any PhoneTestFacts,
        screen: any PhoneTestScreen, runner: PhoneTestRunner, sound: any PhoneTestSound, notices: any PhoneTestNotices,
        activity: any PhoneTestActivity, appleModel: any PhoneTestAppleModel, exits: any PhoneTestExits,
        load: any PhoneTestLoad, fixedLoad: any PhoneTestLoad = PhoneTestFixedLoad(), page: @escaping () throws -> URL
    ) {
        self.clock = clock
        self.meters = meters
        self.facts = facts
        self.screen = screen
        self.runner = runner
        self.sound = sound
        self.notices = notices
        self.activity = activity
        self.appleModel = appleModel
        self.exits = exits
        self.load = load
        self.fixedLoad = fixedLoad
        self.page = page
    }
}
