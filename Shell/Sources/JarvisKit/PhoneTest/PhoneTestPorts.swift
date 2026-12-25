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

/// Facts about this iPhone and this installation.
@MainActor
public protocol PhoneTestFacts: AnyObject {
    /// Model, versions, how the app was signed.
    func installation() async -> [PhoneTestReading]
    /// The instructions of the chip, and what the engine says it was built with.
    func chip() -> [PhoneTestReading]
    /// The most memory iOS gives an app on this iPhone, without and with Apple's entitlement, and
    /// whether this installation was signed with it.
    func memoryLimits() -> [PhoneTestReading]
    /// The share of a processor a busy thread gets in `duration` after iOS was asked to hold it to
    /// one half; `nil` when iOS does not take that.
    func heldShare(for duration: Duration) async -> Double?
}

/// The screen, the battery, and where Jarvis is.
@MainActor
public protocol PhoneTestScreen: AnyObject {
    /// Where Jarvis is when the test begins or goes on; from then on `PhoneTest.moved(to:)` says it.
    var scene: AppScene { get }
    /// The iPhone is unlocked, as far as Jarvis itself can tell (its files are readable).
    var isUnlocked: Bool { get }
    /// iOS tells Jarvis that the screen is being recorded or mirrored.
    var isCaptured: Bool { get }
    /// 0 to 1.
    var brightness: Double { get set }
    /// The iPhone does not lock itself while Jarvis is in front.
    func stayAwake(_ on: Bool)
    /// 0 to 1; `nil` when unknown.
    var battery: Double? { get }
    var isCharging: Bool { get }
}

/// Notifications of the test. None of them says anything about a task.
@MainActor
public protocol PhoneTestNotices: AnyObject {
    /// iOS's own question whether Jarvis may post any, when it was never asked.
    func ask() async
    /// A banner now, while another app is in front (step `banner`).
    func showBanner() async throws(PhoneTestProblem)
    func removeBanner() async
    /// The test needs the owner, or is done.
    func call(_ reason: PhoneTestCall) async
}

public enum PhoneTestCall: Sendable, Equatable, CaseIterable {
    case openJarvis
    case done

    public static let title = "Phone test"

    public var text: String {
        switch self {
        case .openJarvis: "Open Jarvis: the test needs you."
        case .done: "The test is done. The report is in Jarvis."
        }
    }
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
    /// `available`, or a word for the reason why not, and the tokens the core would plan with.
    func state() async -> (word: PhoneTestWord, plannedTokens: Int?)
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
    /// Behind another app it stays under iOS's limit by itself, as during a task: the engine does.
    var restsByItself: Bool { get }
    /// Where Jarvis is, at every change and before the first work.
    func setInFront(_ inFront: Bool)
    /// What the engine says about itself once it is open.
    func facts() -> [PhoneTestReading]
    /// Gets ready to work on `threads` threads (a model is opened for each number of them).
    func prepare(threads: Int) async throws
    /// Works without a pause on `threads` threads for about `duration`.
    func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork
    /// Gives back what `prepare` took, and the threads that worked: the next work gets new ones.
    func finish() async
}

extension PhoneTestLoad {
    public var restsByItself: Bool { false }
    public func setInFront(_ inFront: Bool) {}
    public func facts() -> [PhoneTestReading] { [] }
    public func prepare(threads: Int) async throws {}
    public func finish() async {}
}

public struct PhoneTestWork: Sendable, Equatable {
    /// What was done: million multiplications, or tokens.
    public var units: Double
    /// While it was done, pauses not counted.
    public var seconds: Double
    /// The seconds it rested in between by itself.
    public var rested: Double
    /// Tokens of the prompt and of the reply per second, when a model did it.
    public var promptRate: Double?
    public var replyRate: Double?
    /// How often a reply had to wait for storage, because a page of the model was not in memory.
    public var pageReads: Double?
    /// What each reply took, as it is kept with the steps of a task; none when no model did it.
    public var costs: [ModelCost]

    public init(units: Double, seconds: Double, rested: Double = 0, promptRate: Double? = nil, replyRate: Double? = nil,
                pageReads: Double? = nil, costs: [ModelCost] = []) {
        self.units = units
        self.seconds = seconds
        self.rested = rested
        self.promptRate = promptRate
        self.replyRate = replyRate
        self.pageReads = pageReads
        self.costs = costs
    }

    var rate: Double { seconds > 0 ? units / seconds : 0 }

    /// What all replies took together: how many there were, tokens read, kept and written,
    /// milliseconds for the prompts, for the replies and at rest, and waits for storage.
    var costNumbers: [Double] {
        guard let first = costs.first else { return [] }
        let all = costs.dropFirst().reduce(first, +)
        return [costs.count, all.newTokens, all.keptTokens, all.replyTokens, all.promptMs, all.replyMs, all.waitedMs, all.pageReads].map(Double.init)
    }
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
    /// The model tasks run on, when there is one in this build and on this iPhone. The same object
    /// as long as it is the same model: it stays open from one step to the next.
    public var model: @MainActor () async -> (any PhoneTestLoad)?
    /// Work of a known length, for the limit steps and where there is no model.
    public var fixedLoad: any PhoneTestLoad
    public var waits: any PhoneTestWaits
    /// Serves the empty page for Safari on this iPhone and returns its address.
    public var page: @MainActor () throws -> URL
    /// Whether Safari fetched that page; `nil`: nobody counts.
    public var pageAsked: @MainActor () -> Bool?

    public init(
        clock: any PhoneTestClock = PhoneTestSystemClock(), meters: PhoneTestMeters, facts: any PhoneTestFacts,
        screen: any PhoneTestScreen, runner: PhoneTestRunner, sound: any PhoneTestSound, notices: any PhoneTestNotices,
        activity: any PhoneTestActivity, appleModel: any PhoneTestAppleModel, exits: any PhoneTestExits,
        model: @escaping @MainActor () async -> (any PhoneTestLoad)?, fixedLoad: any PhoneTestLoad = PhoneTestFixedLoad(),
        waits: any PhoneTestWaits = PhoneTestSystemWaits(), page: @escaping @MainActor () throws -> URL,
        pageAsked: @escaping @MainActor () -> Bool? = { nil }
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
        self.model = model
        self.fixedLoad = fixedLoad
        self.waits = waits
        self.page = page
        self.pageAsked = pageAsked
    }
}
