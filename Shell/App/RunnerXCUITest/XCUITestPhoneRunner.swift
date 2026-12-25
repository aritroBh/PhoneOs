import Foundation
import Synchronization
import UIKit
import XCTest
import JarvisCore
import JarvisKit

/// One observation as the runner saw it, for QA artifacts.
struct RunnerObservationRecord {
    /// 1-based observation number in this runner's life.
    var number: Int
    var bundleId: String
    var raw: RawElement
    var built: UiTreeBuilder.Result
    var screenshot: XCUIScreenshot?
    var notes: [String]
    /// Milliseconds the XCUITest snapshot took.
    var snapshotMs: Int
}

/// `PhoneRunner` over public XCUITest API, running inside a UI-test process: the
/// simulator QA harness (JarvisUITests), and the JarvisRunner bundle that serves it to the
/// app over the authenticated loopback protocol (docs/JARVIS-RUNNER.md).
///
/// ## Threading
/// XCUITest calls are synchronous and must run on the main thread: they block while
/// XCTest talks to the accessibility server and waits for the app to go idle. The class is
/// `@MainActor`; the two `PhoneRunner` requirements are `nonisolated async` and hop to the
/// main actor for the XCUITest part only. The `SessionDriver` actor awaits them, so its
/// executor is never blocked. This works because the test method that awaits
/// `SessionDriver.run()` is itself `@MainActor async`: while it is suspended, the main
/// actor is free to run these hops. Pauses (settle time, `wait`) are `Task.sleep` outside
/// the main actor, never a blocking sleep on it.
@MainActor
final class XCUITestPhoneRunner: PhoneRunner {
    struct Configuration: Sendable {
        /// Apps checked (in order) when the last activated app is no longer in front and the
        /// private path (`FrontProcess`) is off or does not tell: the public reading of
        /// before, kept so that a broken private path degrades to it (any other app in front
        /// is then the unidentified app, `FrontApp`).
        var knownBundleIds: [String]
        /// Ask the test framework's accessibility client which app is in front
        /// (`FrontProcess`, private API). Off: the public readings and the fail-closed rule
        /// only (the tests of part 1).
        var identifyFrontApp: Bool
        /// How the next snapshot after a command waits for the screen to stand still.
        var still: StillScreen
        /// So many seconds an app may take to answer one request for its tree. An app that hangs
        /// costs this much, one that is alive answers far sooner.
        var answerLimit: Double
        /// Longest wait for the software keyboard before typing.
        var keyboardWait: TimeInterval
        /// Longest wait for a launched app to reach the foreground.
        var launchWait: TimeInterval
        /// Put both raw lock readings in every observation's notes and in
        /// `lockSignalHistory` (the lock tests), not only when they change.
        var noteLockSignalsEveryObservation: Bool
        /// How long a gesture asked for while a notification banner is up waits for it to go
        /// before the stale answer (`BannerGate`; never more than `BannerGate.maxWait`). No
        /// event is sent either way; zero answers at once (the banner test checks the banner
        /// is still up after the refusal).
        var bannerWait: Duration

        init(
            knownBundleIds: [String] = XCUITestPhoneRunner.defaultKnownApps,
            identifyFrontApp: Bool = true,
            still: StillScreen = StillScreen(),
            answerLimit: Double = XCUITestPhoneRunner.answerLimit,
            keyboardWait: TimeInterval = 3,
            launchWait: TimeInterval = XCUITestPhoneRunner.launchWait,
            noteLockSignalsEveryObservation: Bool = false,
            bannerWait: Duration = BannerGate.maxWait
        ) {
            self.knownBundleIds = knownBundleIds
            self.identifyFrontApp = identifyFrontApp
            self.still = still
            self.answerLimit = answerLimit
            self.keyboardWait = keyboardWait
            self.launchWait = launchWait
            self.noteLockSignalsEveryObservation = noteLockSignalsEveryObservation
            self.bannerWait = min(max(bannerWait, .zero), BannerGate.maxWait)
        }
    }

    static let springboard = "com.apple.springboard"
    static let spotlight = TopLayer.spotlight
    /// A simulator on a busy Mac is slower than any iPhone.
    #if targetEnvironment(simulator)
    nonisolated static let answerLimit = 15.0
    nonisolated static let launchWait = 15.0
    #else
    nonisolated static let answerLimit = 5.0
    /// Jarvis hears of a command after 16 s at the latest (`JarvisRunnerTiming`).
    nonisolated static let launchWait = 13.0
    #endif
    /// The first tree after the runner's start gets longer: XCTest loads the accessibility of
    /// iOS for it.
    private static let firstAnswerLimit = 20.0
    /// The processes whose sheets are the owner's: the core's list, asked for once.
    private static let ownerSheetProcesses = systemSheetProcesses()
    nonisolated static let defaultKnownApps = [JarvisUnderTest.ids?.app].compactMap { $0 } + [
        "com.apple.Preferences", "com.apple.mobilesafari", "com.apple.MobileSMS",
        "com.apple.mobilenotes", "com.apple.mobilecal", "com.apple.reminders", "com.apple.mobileslideshow",
        "com.apple.Maps", "com.apple.DocumentsApp", "com.apple.MobileAddressBook", "com.apple.Health",
    ]

    nonisolated let configuration: Configuration
    /// Whether iOS still lets this process see the screen and tap.
    nonisolated let permission: AutomationPermission
    /// Observations taken so far (readable from any thread: the QA harness ties prompts to
    /// the observation they were built from).
    nonisolated let observationCounter = Mutex(0)
    /// Called on the main actor after every observation.
    var onObservation: ((RunnerObservationRecord) -> Void)?
    /// Called on the main actor after every command with its result.
    var onCommand: ((RunnerCommand, RunnerResult) -> Void)?

    private var lastActivated: String?
    private var applications: [String: XCUIApplication] = [:]
    private var settlePending = false
    /// How long a look that finds no app goes on looking.
    private var opening = OpeningWatch()
    /// What the last foreground reading said about the active applications.
    private var frontReading = OpeningWatch.Reading.unclear
    private var focusNoteGiven = false
    private var notifyToken: Int32?
    private var lastLockEvidence: String?
    private var pendingLockNotes: [String] = []
    /// Notes about the last commands for the next observation (a held gesture, `BannerGate`).
    private var pendingCommandNotes: [String] = []
    /// The last command typed a text: the next one goes on in the same field (`TypedParts`).
    private var typedLast = false
    /// When the current command's XCUITest event call began (after the keyboard wait for
    /// typing), for the held-gesture check (`BannerGate.heldNote`).
    private var eventStarted = ContinuousClock.now
    private let started = Date()
    /// The one judge for commands and for resume (JarvisKit, Linux-tested): staleness of the
    /// notify reading is decided by time, here, nowhere else.
    private let lockJudge = LockJudge()
    /// The banners (screen points) the last observation added to the front app's tree as
    /// covering nodes (`BannerCover`): what the next touch was planned with.
    private var reportedBanners: [Rect] = []
    /// The system surface the last observation reported (`SystemSurface`; `nil` when it
    /// reported none): what the next touch on the unidentified layer was planned with.
    private var reportedSurface: SystemSurface?
    /// Lock readings with the time since the runner was made: every change, and every
    /// reading with `noteLockSignalsEveryObservation` (for failure messages).
    private(set) var lockSignalHistory: [String] = []
    /// How the last foreground reading was made: the last launched app still in front, the
    /// private path (`FrontProcess.lastPath`), the known apps, or SpringBoard (for the notes
    /// and the QA records).
    private(set) var frontAppPath = "not read yet"
    /// The `frontAppPath` last put in an observation's notes (each change is noted once).
    private var notedFrontAppPath: String?
    /// How many of `XCTestHabits.missing` are noted.
    private var habitsNoted = 0
    /// The screen's size from the last tree read (for an observation that reads no tree).
    private var lastScreenSize: Size?
    /// XCTest's client of iOS's accessibility, for questions about processes and points.
    private lazy var accessibility = DirectTree(permission: permission)
    /// The same for trees; `nil` when this XCTest has no such request, or its answers lack
    /// something (`checkDirect`). Then they are read with `snapshot()`.
    private lazy var direct = accessibility
    private var directIsChecked = false
    /// What came of the last time limit for a tree, for the notes and the tests.
    private(set) var requestLimit: RequestLimit?
    private var limitIsNoted = false
    private var reader = BoundedReader()
    /// The app that was opened last, if it was closed before.
    private var fresh = FreshApp()
    /// What this process has computed, and when the phone was last used.
    private var pace = RunnerPace()
    private var awake = KeepAwake(nowMs: RunnerUptimeClock.nowMs())
    /// The app that was on top when Home was pressed last; `nil` when it was something of iOS's,
    /// which Home may close without leaving the app below.
    private var leftByHome: String?
    /// What to do when the app in front gives no tree, and which app that was last.
    private var hung = HungApp()
    private var treeless = "the app in front"
    /// The app XCTest is asking something now. Written on the main thread before it hangs with
    /// that app, read from others meanwhile.
    private nonisolated let asked = Mutex<String?>(nil)
    /// Whether the banner that is up has outlived a wait already (`BannerGate`).
    private nonisolated let bannerPatience = Mutex(BannerPatience())

    /// `permission`: hears the issues XCTest records too, when the test passes them on.
    init(configuration: Configuration = Configuration(), permission: AutomationPermission = AutomationPermission()) {
        self.configuration = configuration
        self.permission = permission
    }

    /// Tells the runner which app the test launched itself.
    func noteActivated(_ bundleId: String) {
        lastActivated = bundleId
    }

    // MARK: - PhoneRunner

    /// Before every look and every command.
    private nonisolated func getReady() async throws {
        permission.working()
        let pause = await pauseBeforeWork()
        if pause > .zero { try await Task.sleep(for: pause) }
    }

    /// The rest that iOS's limit for an app in the background asks for (`RunnerPace`; there is
    /// none in a simulator), and the wait for a keyboard that the last Shift hid.
    private func pauseBeforeWork() -> Duration {
        let now = RunnerUptimeClock.nowMs()
        #if targetEnvironment(simulator)
        let rest = Duration.zero
        #else
        let rest = pace.rest(nowMs: now, used: ProcessorTime.used())
        if rest > .zero { pendingCommandNotes.append("rested \(rest): the runner had used the processor too much") }
        #endif
        return max(rest, awake.wait(nowMs: now))
    }

    nonisolated func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        try await getReady()
        if await takeSettle() {
            try await standStill()
        }
        let first = try await see(includeScreenshot: includeScreenshot)
        // An app Jarvis cannot identify may be one that is opening or closing: watch the app in
        // front for a while (off the main actor, `OpeningWatch`) before reporting it. The look
        // after the watch decides.
        guard FrontApp.isUnidentified(first.appBundleId) else { return first }
        let patience = await openingPatience()
        let named = try await OpeningWatch.watch(for: patience) { await self.frontHasName() }
        await openingEnded(named: named)
        // The app has just come to the front: the same pause its launch gets.
        if named, patience > OpeningWatch.secondLook { try await standStill() }
        return try await see(includeScreenshot: includeScreenshot)
    }

    /// One look, with what helps when the app in front gives no tree (`HungApp`).
    private nonisolated func see(includeScreenshot: Bool) async throws -> RunnerObservation {
        let beganMs = RunnerUptimeClock.nowMs()
        while true {
            let why: TreeRequestFailure
            do {
                let seen = try await observe(includeScreenshot: includeScreenshot)
                await gotTree()
                return seen
            } catch let failure as TreeRequestFailure {
                why = failure
            }
            let (step, report) = await gotNoTree(why, lookBeganMs: beganMs)
            switch step {
            case .lookAgain:
                try await Task.sleep(for: HungApp.pause)
            case .report:
                throw report
            case .goHome:
                await goHome()
                try await standStill()
            case .openSettings:
                Self.open(insteadOf: await treeless)
                try await standStill()
            }
        }
    }

    private func gotTree() { hung.gaveTree() }

    private func gotNoTree(_ why: TreeRequestFailure, lookBeganMs: UInt64) -> (HungApp.Step, HungApp.Report) {
        let now = RunnerUptimeClock.nowMs()
        let step = hung.gaveNoTree(treeless, why, lookBeganMs: lookBeganMs, nowMs: now)
        let report = hung.report(why, nowMs: now)
        switch step {
        case .goHome: pendingCommandNotes.append("\(report); Jarvis's runner goes to the Home Screen")
        case .openSettings: pendingCommandNotes.append("\(report); Jarvis's runner opens Settings")
        case .lookAgain, .report: break
        }
        return (step, report)
    }

    private func goHome() {
        _ = XCTestHabits.withoutIdleWait { press(.home, in: application(Self.springboard)) }
    }

    nonisolated func leaveHungApp() async {
        Self.open(insteadOf: waitsFor)
    }

    /// Opens Settings, because every iPhone has it and nothing happens on its first page; Jarvis
    /// when it is Settings that hangs.
    private nonisolated static func open(insteadOf app: String?) {
        let settings = "com.apple.Preferences"
        _ = WayOut.open(app == settings ? JarvisUnderTest.ids?.app ?? settings : settings)
    }

    /// How long to watch after the look that was just taken (`OpeningWatch.patience`).
    private func openingPatience() -> Duration {
        opening.patience(surface: reportedSurface, reading: frontReading)
    }

    private func frontHasName() -> Bool {
        !FrontApp.isUnidentified(frontOnMain())
    }

    private func openingEnded(named: Bool) {
        opening.ended(named: named)
    }

    nonisolated func lockState() async throws -> DeviceLockState {
        permission.working()
        return await lockStateOnMain()
    }

    nonisolated func stayAwake() async throws -> DeviceLockState {
        let state = try await lockState()
        if state == .unlocked { await useThePhone() }
        return state
    }

    /// Presses Shift when it is due (`KeepAwake`). Not over a keyboard in Jarvis itself: there
    /// it is the owner who writes.
    private func useThePhone() {
        // A simulator does not lock itself, and ignores the key.
        #if !targetEnvironment(simulator)
        let ownerWrites = awake.keyboard && lastActivated == JarvisUnderTest.ids?.app
        guard !ownerWrites, awake.isDue(nowMs: RunnerUptimeClock.nowMs()), GesturePermit.isOpen else { return }
        if let missing = JarvisPressShift() { XCTestHabits.note("the phone may lock itself while the model computes: \(missing)") }
        #endif
    }

    /// Stale-screen guard (`FrontAppGuard`): the top layer, by the same decision the
    /// observations and the check next to a gesture use (`TopLayer`: a SpringBoard alert,
    /// else Spotlight in front, else the last activated app while it is in front, else the
    /// app the private path names (`FrontProcess`), else a known app in front, else
    /// SpringBoard while it shows its Home Screen or the lock screen, else
    /// `FrontApp.unidentified`). These are queries, and they answer "nothing there" also when
    /// iOS no longer lets the runner look. So outside a task, when Jarvis asks this to know
    /// whether its runner works, SpringBoard's tree is read first: that fails then
    /// (`AutomationPermission`).
    nonisolated func frontBundleId() async throws -> String? {
        try await proveSight()
        return await frontOnMain()
    }

    private func proveSight() throws {
        try XCTestHabits.withoutIdleWait {
            try permission.prove { checkDirect(try application(Self.springboard).snapshot()) }
        }
    }

    /// The runner checks a command's `expect` itself, in the same main-actor step as the
    /// gesture, and can always read the app in front (`FrontAppGuard`).
    nonisolated var verifiesFrontApp: Bool { true }

    /// `launchApp` activates (`XCUIApplication.activate()`).
    nonisolated var opensAppsAsTheyAre: Bool { true }

    /// Every event goes through `send`, which asks.
    nonisolated var takesGesturePermit: Bool { true }

    nonisolated var waitsFor: String? { asked.withLock { $0 } }

    /// `work` waits for the app `bundleId`; meanwhile `waitsFor` says so.
    private func asking<T>(_ bundleId: String, _ work: () throws -> T) rethrows -> T {
        let before = asked.withLock { a -> String? in
            defer { a = bundleId }
            return a
        }
        defer { asked.withLock { $0 = before } }
        return try work()
    }

    nonisolated func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        try await perform(command, expect: nil)
    }

    nonisolated func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        try await getReady()
        if case .wait(let ms) = command {
            try await Task.sleep(for: .milliseconds(Int(min(ms, 30_000)))) // capped: no UI-test wait over 30 s
            return RunnerResult(ok: true, error: nil)
        }
        if case .typeText = command {
            // Give a keyboard that is still animating in time to appear (off the main actor).
            if !(await keyboardIsUp()) { try await Task.sleep(for: .milliseconds(500)) }
        }
        // Each step can have waited for a hung app. When the caller has given up meanwhile,
        // XCTest is asked nothing more.
        try Task.checkCancellation()
        if await commandLockState() == .locked {
            await noteRefusal(command)
            return .deviceLocked("the device is locked; \(Transcript.describe(command)) was not performed")
        }
        // No event while a notification banner is up (`BannerGate`, run 138: XCUITest holds
        // the event until the banner goes, up to 15 s, then sends it onto whatever is on the
        // screen): wait for the banner to go (bounded, off the main actor), then answer that
        // nothing was done either way; the caller looks again. One that stays until it is swiped
        // away is waited for once (`BannerPatience`). A system surface or an alert comes first (run
        // 139: Notification Centre's rows have the banner's identifier): no wait, the check
        // next to the gesture decides at once.
        try Task.checkCancellation()
        if BannerGate.synthesizesEvent(command) {
            guard await bannerOnlyIsUp() else {
                bannerPatience.withLock { $0.noBanner() }
                return await act(command, expect: expect)
            }
            let clock = ContinuousClock()
            let start = clock.now
            var left = false
            let most = bannerPatience.withLock { $0.wait(configuration.bannerWait) }
            while clock.now - start < most {
                try await Task.sleep(for: BannerGate.pollInterval)
                if !(await bannerIsUp()) {
                    left = true
                    break
                }
            }
            bannerPatience.withLock { [left] in $0.waited(left: left) }
            let refusal = BannerGate.refusal(waited: clock.now - start, bannerLeft: left)
            await noteCommand(command, refusal)
            return refusal
        }
        let pause = await freshAppPause(before: command)
        if pause > .zero { try await Task.sleep(for: pause) }
        let result = await act(command, expect: expect)
        guard result.ok, case .pressKey(.home) = command, let app = await leftByHome else { return result }
        return try await isAway(from: app) ? result : await swipeHome(from: app)
    }

    private func freshAppPause(before command: RunnerCommand) -> Duration {
        guard let app = lastActivated else { return .zero }
        return fresh.wait(before: command, in: app, nowMs: RunnerUptimeClock.nowMs())
    }

    /// Whether Home took `app` off the screen, within 2 s.
    private nonisolated func isAway(from app: String) async throws -> Bool {
        for _ in 0..<8 {
            if await frontOnMain() != app { return true }
            try await Task.sleep(for: OpeningWatch.pause)
        }
        return false
    }

    /// Home the way a finger does it, for when the button did nothing. Only on an iPhone without
    /// a Home button, which all have a screen more than twice as high as wide: on the others the
    /// same swipe opens Control Centre.
    private func swipeHome(from app: String) async throws -> RunnerResult {
        guard let size = lastScreenSize, size.height > size.width * 2 else { return fail("Home did nothing: \(app) is still in front") }
        pendingCommandNotes.append("Home did nothing; swiped up from the lower edge instead")
        let swiped = XCTestHabits.withoutIdleWait {
            send {
                drag(application(Self.springboard), from: Point(x: size.width / 2, y: size.height - 3),
                     to: Point(x: size.width / 2, y: size.height * 0.45), speed: .fast, rest: 0)
                lastActivated = nil
            }
        }
        guard swiped.ok else { return swiped }
        return try await isAway(from: app) ? ok : fail("Home did nothing: \(app) is still in front")
    }

    /// Whether a notification banner is up with neither a system surface nor an alert
    /// (`SystemLayers`: one existence query on SpringBoard, its snapshot only when it says
    /// yes): the case the banner gate waits for.
    private func bannerOnlyIsUp() -> Bool {
        let layers = XCTestHabits.withoutIdleWait { systemLayers().layers }
        return layers.surface == nil && !layers.alert && !layers.banners.isEmpty
    }

    /// Whether SpringBoard shows a notification banner now (`.exists` on the banner's
    /// identifier query on SpringBoard; no snapshot): the poll while the gate waits.
    private func bannerIsUp() -> Bool {
        XCTestHabits.withoutIdleWait {
            application(Self.springboard).descendants(matching: .any)
                .matching(identifier: BannerCover.identifier).firstMatch.exists
        }
    }

    private func noteCommand(_ command: RunnerCommand, _ result: RunnerResult) {
        onCommand?(command, result)
    }

    /// After a command: the notify state alone (cheap, and it flips about 0.3 s before the
    /// front app does). A command that "succeeded" while the phone locked under it is
    /// reported as locked (`RunnerResult.checkedAfterCommand`), so the core re-observes
    /// after the unlock instead of trusting it.
    private func lockedAfterCommand() -> DeviceLockState {
        // Same judge as everywhere else. While the notify state says unlocked (or cannot be
        // read) no lock screen reading is taken, which is what keeps this cheap; once it says
        // locked, the full reading (with an app in front, SpringBoard's tree for the lock
        // screen: an unchecked reading never lets the notify state go stale, so without it a
        // stale notify state would report every command as locked).
        let notify = notifyLockState()
        if notify == true { return judgedLockState() }
        let signals = LockSignals(notify: notify, lockScreen: nil, front: .app(lastActivated ?? Self.springboard))
        let verdict = lockJudge.judge(signals, at: lockClockNow())
        record(signals, verdict, everyTime: false)
        return verdict.state
    }

    // MARK: - Observation (main actor)

    private func takeSettle() -> Bool {
        defer { settlePending = false }
        return settlePending
    }

    /// Off the main actor but for the pictures.
    private nonisolated func standStill() async throws {
        _ = try await configuration.still.wait(picture: { await self.thumbnail() })
    }

    /// The screen as `StillScreen` compares it: 32 × 64 fields of brightness, compared with the
    /// next ones and forgotten.
    private func thumbnail() -> ScreenThumbnail? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let (columns, rows) = (ScreenThumbnail.columns, ScreenThumbnail.rows)
        var fields = [UInt8](repeating: 0, count: columns * rows)
        let drawn = fields.withUnsafeMutableBytes { bytes -> Bool in
            guard let small = CGContext(data: bytes.baseAddress, width: columns, height: rows, bitsPerComponent: 8, bytesPerRow: columns,
                                        space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
            small.interpolationQuality = .medium
            small.draw(image, in: CGRect(x: 0, y: 0, width: columns, height: rows))
            return true
        }
        return drawn ? ScreenThumbnail(fields: fields) : nil
    }

    private func observe(includeScreenshot: Bool) throws -> RunnerObservation {
        try XCTestHabits.withoutIdleWait {
            let seen = try look(includeScreenshot: includeScreenshot)
            // A picture shows the app the look names only when that app was in front before it
            // and after it. Otherwise it can be the screen of an app Jarvis must not show.
            guard seen.screenshot != nil, topNow().top.bundleId != seen.appBundleId else { return seen }
            var again = try look(includeScreenshot: includeScreenshot)
            guard again.screenshot != nil, topNow().top.bundleId != again.appBundleId else { return again }
            again.screenshot = nil
            again.notes.append("the app in front changed while the picture was taken, twice; it was thrown away")
            return again
        }
    }

    private func look(includeScreenshot: Bool) throws -> RunnerObservation {
        var notes: [String] = []
        let foreground = foregroundBundleId(notes: &notes)
        noteFrontAppPath(&notes)
        noteHabits(&notes)
        // SpringBoard's tree (the OS's process, not a look at any app), taken at most once per
        // observation: the observation itself when SpringBoard is the top layer, the lock
        // screen check, what SpringBoard draws over the app (`SystemLayers`: an alert, a
        // system surface, banners) and whether it shows its Home Screen (`FrontApp`, part 1).
        var board: RawElement?
        var boardMs = 0
        func springBoardTree() throws -> RawElement {
            if let board { return board }
            let start = Date()
            let copy = try tree(of: Self.springboard)
            boardMs = (Date().timeIntervalSince(start) * 1_000).clampedInt
            board = copy
            return copy
        }

        // 1. The lock readings keep their meaning: they are of the foreground reading (the app
        // in front, else SpringBoard), whatever the top layer is. With SpringBoard the
        // foreground reading, SpringBoard's tree is checked for the lock screen; with an app
        // in front, also once the notify state says locked (audit C6: the locked app still
        // reads as in front for seconds after the lock).
        let notify = notifyLockState()
        let lockScreen: Bool?
        var notificationCentre = false
        if foreground == Self.springboard || notify == true {
            let tree = try? springBoardTree()
            lockScreen = tree.map(LockScreenSignature.matches)
            // Run 139: Notification Centre pulled down on an unlocked phone sets the notify
            // state; the same tree tells it from the lock screen (`LockJudge`).
            notificationCentre = tree.map { SystemSurface.up(inSpringBoard: $0) == .notificationCentre } ?? false
        } else {
            lockScreen = nil
        }
        let signals = LockSignals(
            notify: notify,
            lockScreen: lockScreen,
            front: foreground == Self.springboard ? .springBoard : .app(foreground),
            notificationCentre: notificationCentre
        )
        let verdict = lockJudge.judge(signals, at: lockClockNow())
        record(signals, verdict, everyTime: configuration.noteLockSignalsEveryObservation)
        // One verdict for commands and resume (`LockJudge`).
        if verdict.state == .locked {
            // Nothing behind the lock screen is read or passed on: no snapshot of the app, no
            // tree, no pixels (the lock screen shows notifications).
            notes.append("the phone is locked: no tree and no screenshot were taken (nothing behind the lock screen is read)")
            return emptyObservation(bundleId: Self.springboard, screen: board?.frame, notes: notes, lock: .locked,
                                    includeScreenshot: false)
        }

        // 2. What SpringBoard draws over the foreground reading (`SystemLayers`): from the tree
        // already taken, else one existence query (and SpringBoard's tree only when it says
        // yes, kept for the steps below).
        let layers: SystemLayers
        if let board {
            layers = SystemLayers.read(springBoard: board)
        } else {
            let read = systemLayers()
            layers = read.layers
            if let tree = read.tree {
                board = tree
                boardMs = read.ms
            }
        }
        let alertUp = layers.alert
        let sheet = alertUp || layers.surface != nil ? nil : ownerSheetUp(over: foreground)
        let spotlightUp = !alertUp && layers.surface == nil && sheet == nil && spotlightInFront()

        // 3. The top layer (`TopLayer.decide`): an alert, else a system surface (the
        // unidentified layer, named), else a sheet only the owner may act on, else Spotlight;
        // with SpringBoard the foreground reading and none of these up, SpringBoard must show
        // its Home Screen; else an app Jarvis cannot identify is in front.
        var shows = TopLayer.SpringBoardShows.other
        if foreground == Self.springboard, !alertUp, layers.surface == nil, sheet == nil, !spotlightUp {
            shows = FrontApp.homeScreenShowing(try springBoardTree()) ? .homeScreen : .other
        }
        let top = TopLayer.decide(systemAlertUp: alertUp, systemSurface: layers.surface, systemSheet: sheet,
                                  spotlightInFront: spotlightUp, foreground: foreground, springBoard: shows)
        if let note = top.note { notes.append(note) }
        let bundleId = top.bundleId
        if FrontApp.isUnidentified(bundleId) {
            // Never SpringBoard's tree, never "the Home Screen", nothing of a system surface
            // (no notification text, no control names): the application node only.
            reportedBanners = []
            reportedSurface = top.surface
            return emptyObservation(bundleId: FrontApp.unidentified, screen: board?.frame, notes: notes,
                                    lock: verdict.state, includeScreenshot: includeScreenshot)
        }
        reportedSurface = nil
        if top.ownerSheet {
            // The owner's part of a sign-in or a purchase: the process is named, and nothing on
            // its sheet is read or pictured.
            reportedBanners = []
            return emptyObservation(bundleId: bundleId, screen: board?.frame, notes: notes,
                                    lock: verdict.state, includeScreenshot: false)
        }

        // 4. The top layer's tree: SpringBoard's own snapshot reused when it is the top layer.
        let raw: RawElement
        let snapshotMs: Int
        if bundleId == Self.springboard {
            raw = try springBoardTree()
            snapshotMs = boardMs
        } else {
            let start = Date()
            raw = try tree(of: bundleId)
            snapshotMs = (Date().timeIntervalSince(start) * 1_000).clampedInt
        }
        let rootFrame = raw.frame.sanitized
        var size = Size(width: rootFrame.width, height: rootFrame.height)
        if size.width <= 0 || size.height <= 0 {
            size = screenshotSize()
            notes.append("the application element has no frame; screen size taken from a screenshot (\(size.width.compactText)x\(size.height.compactText))")
        }
        lastScreenSize = size
        var built = UiTreeBuilder.build(raw, screenSize: size)
        // A notification banner over an app or Spotlight is SpringBoard's: one covering node
        // per banner, with no text (`BannerCover`), from the reading of step 2 (no query of
        // its own). On SpringBoard the banner is in the tree.
        reportedBanners = []
        if bundleId != Self.springboard {
            let banners = layers.banners
            if !banners.isEmpty {
                built.root = BannerCover.covering(built.root, banners: banners)
                reportedBanners = banners
                notes.append("a notification banner (SpringBoard's) is up: \(banners.count) covering node(s) with no text added at its frame")
            }
        }
        notes += pendingLockNotes
        pendingLockNotes = []
        notes += pendingCommandNotes
        pendingCommandNotes = []
        if built.treeCut {
            notes.append("parts of the tree were not read; the core treats the screen as incomplete")
        }
        if built.sanitizedFrames > 0 {
            notes.append("\(built.sanitizedFrames) element frame(s) were non-finite, huge or negative and were sanitised (raw values in the tree dump)")
        }
        if raw.subtreeFocus == nil, !focusNoteGiven {
            focusNoteGiven = true
            notes.append("keyboard focus is not readable from snapshots on this iOS; focused flags are false")
        }
        awake.looked(keyboardVisible: built.keyboardVisible, nowMs: RunnerUptimeClock.nowMs())
        // A picture costs processor time, and iOS ends a runner that uses too much of it.
        let shot = includeScreenshot || onObservation != nil ? XCUIScreen.main.screenshot() : nil
        let number = nextObservationNumber()
        onObservation?(RunnerObservationRecord(
            number: number, bundleId: bundleId, raw: raw, built: built, screenshot: shot,
            notes: notes, snapshotMs: snapshotMs
        ))
        return RunnerObservation(
            root: built.root,
            appBundleId: bundleId,
            appName: raw.label.isEmpty ? nil : raw.label,
            screenSize: size,
            keyboardVisible: built.keyboardVisible,
            orientation: orientation(),
            screenshot: includeScreenshot ? shot.flatMap { captured($0) } : nil,
            deviceLocked: false,
            notes: notes,
            lockState: verdict.state,
            treeCut: built.treeCut
        )
    }

    /// Whether trees come from the direct request (`requestLimit`: whether its time limit holds).
    /// For the tests and the notes: `false` until the first tree.
    var readsDirectly: Bool { directIsChecked && direct != nil }

    /// The tree of an app that is there. Throws a `TreeRequestFailure` when it gives none.
    func tree(of bundleId: String) throws -> RawElement {
        try asking(bundleId) {
            let app = application(bundleId)
            if !directIsChecked, let board = try? permission.checking({ try application(Self.springboard).snapshot() }) { checkDirect(board) }
            // Only an answer to `snapshot()` shows that iOS lets the runner see again.
            if let direct, !permission.isMissing, let place = direct.place(of: app) {
                do {
                    return try read(bundleId, place, direct)
                } catch let failure as TreeRequestFailure {
                    if permission.isMissing { throw AutomationPermission.Missing() }
                    switch failure {
                    case .noAnswer, .notThere, .tooDeep:
                        // `snapshot()` would hang, or fail as well.
                        treeless = bundleId
                        throw failure
                    case .empty, .other:
                        pendingCommandNotes.append("the direct request for the tree: \(failure); read with snapshot()")
                    }
                }
            }
            return try permission.checking { SnapshotCopy.copy(try app.snapshot()) }
        }
    }

    private func read(_ bundleId: String, _ place: NSObject, _ direct: DirectTree) throws -> RawElement {
        // XCTest can set the limit itself, so it is set before every tree. Without one the
        // request is still the better way: it reads what `snapshot()` cannot, and an app that
        // hangs is left from outside (`leaveHungApp`).
        let (limit, undo) = direct.endRequests(after: directIsChecked ? configuration.answerLimit : Self.firstAnswerLimit)
        defer { undo() }
        requestLimit = limit
        if let note = limit.note, !limitIsNoted {
            limitIsNoted = true
            pendingCommandNotes.append(note)
        }
        let reading = try reader.read(bundleId, at: place, from: direct.source)
        if reading.requests > 1 { pendingCommandNotes.append("the tree came in \(reading.requests) requests of \(reading.levels) levels") }
        return reading.root
    }

    /// Compares the direct request with `snapshot()` once, on SpringBoard, which always answers
    /// both. The names of what is asked are XCTest's own and can change.
    private func checkDirect(_ snapshot: any XCUIElementSnapshot) {
        guard !directIsChecked, let tried = direct else { return }
        let why: String
        do {
            guard let place = tried.place(of: application(Self.springboard)) else { throw TreeRequestFailure.notThere }
            let lacks = try read(Self.springboard, place, tried).lacks(SnapshotCopy.copy(snapshot))
            directIsChecked = true
            if lacks.isEmpty { return }
            why = "lacks " + lacks.joined(separator: ", ")
        } catch TreeRequestFailure.noAnswer {
            return // It says nothing about the answers; the next tree tries again.
        } catch {
            why = String(describing: error)
        }
        direct = nil
        pendingCommandNotes.append("the direct request for a tree is not used (\(why)); snapshot() has no time limit")
    }

    /// An observation that reads no app's tree: the application node only (`FrontApp.emptyRaw`)
    /// at `screen` (SpringBoard's frame when it was read, else the last size seen, else a
    /// screenshot's), for a locked phone or an app Jarvis cannot identify.
    private func emptyObservation(bundleId: String, screen: Rect?, notes: [String], lock: DeviceLockState,
                                  includeScreenshot: Bool) -> RunnerObservation {
        var notes = notes
        let size: Size
        if let screen, screen.sanitized.width > 0, screen.sanitized.height > 0 {
            size = Size(width: screen.sanitized.width, height: screen.sanitized.height)
        } else if let last = lastScreenSize {
            size = last
        } else {
            size = screenshotSize()
        }
        lastScreenSize = size
        awake.looked(keyboardVisible: false, nowMs: RunnerUptimeClock.nowMs())
        let raw = FrontApp.emptyRaw(screen: Rect(x: 0, y: 0, width: size.width, height: size.height))
        let built = UiTreeBuilder.build(raw, screenSize: size)
        notes += pendingLockNotes
        pendingLockNotes = []
        notes += pendingCommandNotes
        pendingCommandNotes = []
        let shot = includeScreenshot ? XCUIScreen.main.screenshot() : nil
        let number = nextObservationNumber()
        onObservation?(RunnerObservationRecord(
            number: number, bundleId: bundleId, raw: raw, built: built, screenshot: shot,
            notes: notes, snapshotMs: 0
        ))
        return RunnerObservation(
            root: built.root,
            appBundleId: bundleId,
            appName: nil,
            screenSize: size,
            keyboardVisible: false,
            orientation: orientation(),
            screenshot: shot.flatMap { captured($0) },
            deviceLocked: lock == .locked,
            notes: notes,
            lockState: lock
        )
    }

    private func nextObservationNumber() -> Int {
        observationCounter.withLock { n -> Int in
            n += 1
            return n
        }
    }

    /// A picture for the Live view: nothing else is read. None while the phone is locked, for the
    /// lock screen shows messages.
    nonisolated func viewerScreenshot() async throws -> CapturedScreenshot? {
        permission.working()
        return await viewerPicture()
    }

    private func viewerPicture() -> CapturedScreenshot? {
        guard judgedLockState() == .unlocked else { return nil }
        return captured(XCUIScreen.main.screenshot())
    }

    /// The picture upright, like the tree and the touches: on a turned phone XCTest gives the
    /// pixels as the upright phone has them, and a note on how to turn them. As JPEG, because
    /// putting a PNG of this size together takes the runner far more processor time, and iOS
    /// ends a runner that uses too much of it.
    private func captured(_ shot: XCUIScreenshot) -> CapturedScreenshot? {
        let image = shot.image
        let quality = 0.8
        let data: Data?
        if image.imageOrientation == .up {
            data = image.jpegData(compressionQuality: quality)
        } else {
            let format = UIGraphicsImageRendererFormat()
            format.scale = image.scale
            format.opaque = true
            format.preferredRange = .standard
            data = UIGraphicsImageRenderer(size: image.size, format: format).jpegData(withCompressionQuality: quality) { _ in
                image.draw(at: .zero)
            }
        }
        guard let data else { return nil }
        return CapturedScreenshot(
            data: data,
            mimeType: "image/jpeg",
            pixelWidth: Double(image.size.width * image.scale).clampedUInt32,
            pixelHeight: Double(image.size.height * image.scale).clampedUInt32,
            scale: Double(image.scale)
        )
    }

    /// The screen's size in points from a screenshot (pixels / scale; UIScreen.main is
    /// deprecated): no app's code runs for it.
    private func screenshotSize() -> Size {
        let image = XCUIScreen.main.screenshot().image
        return Size(width: Double(image.size.width).finiteClamped(Rect.coordinateLimit),
                    height: Double(image.size.height).finiteClamped(Rect.coordinateLimit))
    }

    /// Puts `frontAppPath` in the notes when it changed since it was last noted.
    private func noteFrontAppPath(_ notes: inout [String]) {
        guard frontAppPath != notedFrontAppPath else { return }
        notedFrontAppPath = frontAppPath
        notes.append("front app: \(frontAppPath)")
    }

    /// Puts each thing that XCTest still does by itself in the notes, once.
    private func noteHabits(_ notes: inout [String]) {
        notes += XCTestHabits.missing.dropFirst(habitsNoted)
        habitsNoted = XCTestHabits.missing.count
    }

    /// The app in front: the last activated one while it is in front; else the private path
    /// (`FrontProcess`, when `identifyFrontApp`); else the first known app in front; else
    /// SpringBoard (which counts as "in front" under every app, so it is checked last — and
    /// then must show its Home Screen, `TopLayer.decide`).
    private func foregroundBundleId(notes: inout [String]) -> String {
        frontReading = .unclear
        if let id = lastActivated, application(id).state == .runningForeground, isOnScreen(id) {
            frontAppPath = "the last launched app (\(id)) is in front (its application state)"
            return id
        }
        if configuration.identifyFrontApp {
            let answer = FrontProcess.bundleId()
            if let id = answer, !FrontApp.isUnidentified(id) {
                frontAppPath = FrontProcess.lastPath
                if TopLayer.isSpringBoard(id) {
                    frontReading = .springBoardAlone
                    if let gone = lastActivated {
                        notes.append("\(gone) is no longer in front; reading SpringBoard")
                    }
                    lastActivated = nil
                    return Self.springboard
                }
                if let previous = lastActivated, previous != id { notes.append("foreground changed to \(id)") }
                lastActivated = id
                return id
            }
            frontAppPath = FrontProcess.lastPath + "; then the known apps"
        } else {
            frontAppPath = "identification off: the known apps"
        }
        for id in configuration.knownBundleIds where id != Self.springboard && id != lastActivated {
            if application(id).state == .runningForeground {
                if lastActivated != nil { notes.append("foreground changed to \(id)") }
                frontAppPath += " (\(id) is in front)"
                lastActivated = id
                return id
            }
        }
        frontAppPath += " (none in front: SpringBoard, which must show its Home Screen)"
        if let id = lastActivated {
            notes.append("\(id) is no longer in front (state \(application(id).state.rawValue)); reading SpringBoard")
        }
        lastActivated = nil
        return Self.springboard
    }

    /// Whether the app is really there: iOS can call it "foreground" for seconds after the Home
    /// Screen is up (`PointOwner`).
    private func isOnScreen(_ bundleId: String) -> Bool {
        guard let screen = lastScreenSize else { return true }
        return PointOwner.isOnScreen(screen) { owner(atX: $0, y: $1, of: bundleId) }
    }

    /// Whose element lies at a point, as seen from the app `bundleId`.
    private func owner(atX x: Double, y: Double, of bundleId: String) -> PointOwner {
        // A point is one of the upright screen here, and of the turned one in an app that lies
        // on its side.
        guard let accessibility, let screen = lastScreenSize, screen.height > screen.width else { return .unknown }
        func process(_ app: String) -> Int32? {
            accessibility.place(of: application(app)).flatMap { PrivateCalls.process(of: $0) }
        }
        let hit = accessibility.process(atX: x, y: y)
        return PointOwner(hit: hit, app: process(bundleId), springBoard: process(Self.springboard)) { accessibility.activeProcesses }
    }

    /// The top layer now, read cheaply (queries on the OS's processes; SpringBoard's snapshot
    /// only while it draws something over the app): what `frontBundleId()` reports and what
    /// the check next to a gesture compares `expect` with.
    private func frontOnMain() -> String {
        XCTestHabits.withoutIdleWait { topNow().top.bundleId }
    }

    /// The top layer now, with the reading of what SpringBoard draws over the app it was
    /// decided from (`SystemLayers`), for the check next to a gesture (the banners).
    private func topNow() -> (top: TopLayer.Decision, layers: SystemLayers) {
        var notes: [String] = []
        let foreground = foregroundBundleId(notes: &notes)
        let read = systemLayers()
        let layers = read.layers
        let sheet = layers.alert || layers.surface != nil ? nil : ownerSheetUp(over: foreground)
        let spotlightUp = !layers.alert && layers.surface == nil && sheet == nil && spotlightInFront()
        var shows = TopLayer.SpringBoardShows.other
        if foreground == Self.springboard, !layers.alert, layers.surface == nil, sheet == nil, !spotlightUp {
            shows = springBoardShows(tree: read.tree)
        }
        let top = TopLayer.decide(systemAlertUp: layers.alert, systemSurface: layers.surface, systemSheet: sheet,
                                  spotlightInFront: spotlightUp, foreground: foreground, springBoard: shows)
        return (top, layers)
    }

    /// The one existence query for what SpringBoard draws over the app: an alert (its element
    /// type), a notification banner or a system surface (their identifiers,
    /// `SystemLayers.triggerIdentifiers`). Nothing up: that one query, no snapshot
    /// (`SystemLayers.nothing`). Something up: SpringBoard's snapshot, decided there
    /// (`SystemLayers.read`); the tree is returned for reuse. A snapshot that fails falls back
    /// to one query per kind (no banner frames then, as before).
    private func systemLayers() -> (layers: SystemLayers, tree: RawElement?, ms: Int) {
        let board = application(Self.springboard)
        var parts = [NSPredicate(format: "elementType == %lu", XCUIElement.ElementType.alert.rawValue)]
        parts += SystemLayers.triggerIdentifiers.map { NSPredicate(format: "identifier == %@", $0) }
        // Run 146 (P15): the open folder's name field (`<name>, Folder name`): more terms of
        // the same one query.
        parts += SystemLayers.triggerSuffixes.map { NSPredicate(format: "identifier ENDSWITH %@", $0) }
        let any = NSCompoundPredicate(orPredicateWithSubpredicates: parts)
        guard board.descendants(matching: .any).matching(any).firstMatch.exists else { return (.nothing, nil, 0) }
        let start = Date()
        if let tree = try? tree(of: Self.springboard) {
            let ms = (Date().timeIntervalSince(start) * 1_000).clampedInt
            return (SystemLayers.read(springBoard: tree), tree, ms)
        }
        let alert = board.alerts.firstMatch.exists
        let surface = SystemSurface.allCases.first { s in
            let match = s.identifierIsSuffix
                ? NSPredicate(format: "identifier ENDSWITH %@", s.identifier)
                : NSPredicate(format: "identifier == %@", s.identifier)
            return board.descendants(matching: .any).matching(match).firstMatch.exists
        }
        return (SystemLayers(alert: alert, surface: surface, banners: []), nil, 0)
    }

    /// Whether Spotlight runs in the foreground showing its search field (its application
    /// state, then `.exists` on the field's query, made only while it is in the foreground).
    private func spotlightInFront() -> Bool {
        let spotlight = application(Self.spotlight)
        return spotlight.state == .runningForeground
            && spotlight.textFields[TopLayer.spotlightFieldIdentifier].firstMatch.exists
    }

    /// The system process whose sheet is up that only the owner may act on (Face ID, a
    /// purchase): one of the core's list (`systemSheetProcesses()`) that is the foreground
    /// reading itself, or that is in the foreground and has a window. The state alone would not
    /// do: such a process may live on when its sheet is closed, and Jarvis would wait for the
    /// owner over nothing. With none up that is one state query for each process of the list.
    private func ownerSheetUp(over foreground: String) -> String? {
        if let id = TopLayer.ownerSheet(inFront: [foreground]) { return id }
        return Self.ownerSheetProcesses.first { id in
            let service = application(id)
            return service.state == .runningForeground && service.windows.firstMatch.exists
        }
    }

    /// What SpringBoard shows: from its tree when one was just taken (`tree`, the same
    /// identifiers as the queries), else by queries (`springBoardShowsByQuery`).
    private func springBoardShows(tree: RawElement?) -> TopLayer.SpringBoardShows {
        guard let tree else { return springBoardShowsByQuery() }
        if FrontApp.homeScreenShowing(tree) { return .homeScreen }
        let signals = LockSignals(notify: notifyLockState(), lockScreen: LockScreenSignature.matches(tree), front: .springBoard)
        let verdict = lockJudge.judge(signals, at: lockClockNow())
        record(signals, verdict, everyTime: false)
        return verdict.state == .locked ? .lockScreen : .other
    }

    /// What SpringBoard shows, by queries on SpringBoard (the same identifiers
    /// `FrontApp.homeScreenShowing` and `LockScreenSignature` read from its tree): its Home
    /// Screen; else the lock screen when the lock verdict (notify state and the lock screen
    /// query, `LockJudge`) is locked; else neither (an app Jarvis cannot identify is in front).
    private func springBoardShowsByQuery() -> TopLayer.SpringBoardShows {
        let board = application(Self.springboard)
        let home = NSPredicate(format: "identifier == %@ OR identifier BEGINSWITH %@",
                               FrontApp.homeScreenIdentifier, FrontApp.homeScreenIdentifierPrefix)
        if board.descendants(matching: .any).matching(home).firstMatch.exists { return .homeScreen }
        let lockParts = LockScreenSignature.identifierFragments.map { NSPredicate(format: "identifier CONTAINS %@", $0) }
            + LockScreenSignature.labels.map { NSPredicate(format: "label == %@", $0) }
        let lock = NSCompoundPredicate(orPredicateWithSubpredicates: lockParts)
        let lockScreen = board.descendants(matching: .any).matching(lock).firstMatch.exists
        let signals = LockSignals(notify: notifyLockState(), lockScreen: lockScreen, front: .springBoard)
        let verdict = lockJudge.judge(signals, at: lockClockNow())
        record(signals, verdict, everyTime: false)
        return verdict.state == .locked ? .lockScreen : .other
    }

    private func application(_ bundleId: String) -> XCUIApplication {
        if let app = applications[bundleId] { return app }
        let app = XCUIApplication(bundleIdentifier: bundleId)
        XCTestHabits.leaveAlertsAlone(app)
        applications[bundleId] = app
        return app
    }

    private func orientation() -> Orientation {
        switch XCUIDevice.shared.orientation {
        case .portraitUpsideDown: return .portraitUpsideDown
        case .landscapeLeft: return .landscapeLeft
        case .landscapeRight: return .landscapeRight
        default: return .portrait
        }
    }

    private func keyboardIsUp() -> Bool {
        let top = frontOnMain()
        // An app Jarvis cannot identify has no application to ask (typing there is refused).
        if FrontApp.isUnidentified(top) { return false }
        return asking(top) { XCTestHabits.withoutIdleWait { application(top).keyboards.count > 0 } }
    }

    // MARK: - Lock state (main actor)
    //
    // Two readings, combined by `LockSignals` (JarvisKit, Linux-tested):
    // 1. Darwin notify state of "com.apple.springboard.lockstate" (non-zero = locked),
    //    looked up with dlsym so nothing here depends on how the SDK exposes notify.h;
    //    whether the simulator's notifyd publishes it to the test runner is [unverified].
    // 2. SpringBoard's tree showing the lock screen (`LockScreenSignature`, from the
    //    run-16 probe trees): checked whenever SpringBoard is the foreground reading, and with
    //    an app in front once the notify state says locked (audit C6, run 137: right after
    //    the lock the locked app still read as in front for about 8 s).
    // `LockJudge` turns them into ONE verdict (the notify reading counts as stale after 12 s,
    // and only on readings whose check showed no lock screen), used for refusing commands,
    // for `lockState()` (unlock polls and the lock watch) and for observations: the answers
    // cannot contradict.
    // Every change of the readings goes into the next observation's notes.

    private func lockStateOnMain() -> DeviceLockState {
        judgedLockState()
    }

    /// Both readings now, judged (the same verdict `lockState()` gives). For test
    /// preconditions ("did the simulator lock?"); recorded in `lockSignalHistory` on change.
    func commandLockState() -> DeviceLockState {
        judgedLockState()
    }

    /// Time for the judge: seconds since the runner was made.
    private func lockClockNow() -> Duration {
        Duration.seconds(Date().timeIntervalSince(started))
    }

    /// Reads both signals now and judges them.
    private func judgedLockState() -> DeviceLockState {
        let signals = XCTestHabits.withoutIdleWait { lockSignals() }
        let verdict = lockJudge.judge(signals, at: lockClockNow())
        record(signals, verdict, everyTime: false)
        return verdict.state
    }

    /// Reads both signals now.
    private func lockSignals() -> LockSignals {
        var notes: [String] = []
        let front = foregroundBundleId(notes: &notes)
        let notify = notifyLockState()
        // SpringBoard's tree for the lock screen: with SpringBoard in front, and with an app in
        // front once the notify state says locked (the OS's process, not a look at the app).
        // The same tree tells Notification Centre on an unlocked phone (run 139: it sets the
        // notify state) from the lock screen.
        var lockScreen: Bool?
        var notificationCentre = false
        if front == Self.springboard || notify == true, let tree = try? tree(of: Self.springboard) {
            lockScreen = LockScreenSignature.matches(tree)
            notificationCentre = SystemSurface.up(inSpringBoard: tree) == .notificationCentre
        }
        return LockSignals(notify: notify, lockScreen: lockScreen,
                           front: front == Self.springboard ? .springBoard : .app(front),
                           notificationCentre: notificationCentre)
    }

    private func record(_ signals: LockSignals, _ verdict: LockVerdict, everyTime: Bool) {
        let evidence = "\(signals) \(verdict)"
        // Change detection ignores the running "notify true for" time.
        let key = "\(signals) \(verdict.state.rawValue)"
        let changed = key != lastLockEvidence
        lastLockEvidence = key
        if let note = verdict.staleNote {
            pendingLockNotes.append(note)
            let seconds = String(format: "%.1f", Date().timeIntervalSince(started))
            lockSignalHistory.append("t+\(seconds)s \(note)")
        }
        guard changed || everyTime else { return }
        pendingLockNotes.append(evidence)
        let seconds = String(format: "%.1f", Date().timeIntervalSince(started))
        lockSignalHistory.append("t+\(seconds)s \(evidence)")
    }

    private func notifyLockState() -> Bool? {
        typealias Register = @convention(c) (UnsafePointer<CChar>?, UnsafeMutablePointer<Int32>?) -> UInt32
        typealias GetState = @convention(c) (Int32, UnsafeMutablePointer<UInt64>?) -> UInt32
        guard let handle = dlopen(nil, RTLD_NOW),
              let registerSymbol = dlsym(handle, "notify_register_check"),
              let getSymbol = dlsym(handle, "notify_get_state") else { return nil }
        let register = unsafeBitCast(registerSymbol, to: Register.self)
        let getState = unsafeBitCast(getSymbol, to: GetState.self)
        if notifyToken == nil {
            var token: Int32 = 0
            let status = "com.apple.springboard.lockstate".withCString { register($0, &token) }
            guard status == 0 else { return nil }
            notifyToken = token
        }
        guard let token = notifyToken else { return nil }
        var state: UInt64 = 0
        guard getState(token, &state) == 0 else { return nil }
        return state != 0
    }

    private func noteRefusal(_ command: RunnerCommand) {
        onCommand?(command, .deviceLocked())
    }

    // MARK: - Commands (main actor)

    private func act(_ command: RunnerCommand, expect: CommandExpect?) -> RunnerResult {
        XCTestHabits.withoutIdleWait { checkAndSend(command, expect: expect) }
    }

    private func checkAndSend(_ command: RunnerCommand, expect: CommandExpect?) -> RunnerResult {
        // The checks before this one can have waited for a hung app until the caller gave up.
        guard GesturePermit.isOpen else {
            onCommand?(command, tooLate)
            return tooLate
        }
        // Stale-screen check next to the gesture: the top layer is read in this same
        // main-actor step, with no suspension before `execute` acts on it.
        let (decision, layers) = topNow()
        let top = decision.bundleId
        if let refusal = FrontAppGuard.refusalNextToGesture(expect, front: top) {
            onCommand?(command, refusal)
            return refusal
        }
        // On the unidentified layer: planned on another system surface (or on none, or on one
        // that has gone) is stale too (the same bundle id both ways, `SystemSurface`).
        if let refusal = SystemSurface.staleRefusal(expect: expect, top: top, planned: reportedSurface, now: decision.surface) {
            onCommand?(command, refusal)
            return refusal
        }
        // Banners, in this same main-actor step as the event, from the same reading as the
        // top layer (one existence query on SpringBoard, its snapshot only when something is
        // up), for a command that synthesizes an event.
        let banners = BannerGate.synthesizesEvent(command) ? layers.banners : []
        // A banner that came up since the look and holds the point the command touches (the
        // special case, with its own message).
        if let expect, top != Self.springboard, let p = BannerCover.touchPoint(command),
           BannerCover.refuses(x: p.x, y: p.y, banners: banners, planned: reportedBanners) {
            let refusal = RunnerResult.staleBanner(expected: expect.bundleId)
            onCommand?(command, refusal)
            return refusal
        }
        // Any banner up: no event at all (`BannerGate`; the wait was in `perform`, this is the
        // check next to the event).
        if !BannerGate.mayProceed(command, bannersUp: !banners.isEmpty) {
            let refusal = BannerGate.refusal(waited: .zero, bannerLeft: false)
            onCommand?(command, refusal)
            return refusal
        }
        // The last question before the event, and believed over everything above: what lies
        // under the finger.
        if let p = BannerCover.touchPoint(command),
           let refusal = owner(atX: p.x, y: p.y, of: top).refusal(for: top, y: p.y, screen: lastScreenSize) {
            onCommand?(command, refusal)
            return refusal
        }
        settlePending = true
        opening.commandSent()
        leftByHome = TopLayer.isSpringBoard(top) || top == Self.spotlight || FrontApp.isUnidentified(top) ? nil : top
        eventStarted = ContinuousClock.now
        let executed = allowed(asking(top) { execute(command, in: top) })
        // The window XCUITest leaves open: a banner or an alert that came up after the checks
        // above makes XCUITest hold the event; a call that took longer than a held event
        // explains is said in the next observation's notes (the core looks again after every
        // touch).
        if executed.ok, let held = BannerGate.heldNote(command, elapsed: ContinuousClock.now - eventStarted) {
            pendingCommandNotes.append("\(Transcript.describe(command)): \(held)")
        }
        let result = executed.checkedAfterCommand(command, lockedAfter: lockedAfterCommand())
        onCommand?(command, result)
        return result
    }

    /// XCTest returns from a tap iOS refused as from any other; the issue it recorded has told
    /// `permission`. Such a command was not carried out.
    private func allowed(_ result: RunnerResult) -> RunnerResult {
        guard permission.isMissing, result.ok || result.failure == .unanswered else { return result }
        return fail(AutomationPermission.Missing().description)
    }

    /// The last check before XCUITest types into `app` (after the keyboard wait, which can
    /// take seconds): no SpringBoard alert over it, no system surface and no banner up, else
    /// no event (one reading, `SystemLayers`).
    private func typingBlocked(_ app: XCUIApplication) -> RunnerResult? {
        let layers = systemLayers().layers
        if app !== application(Self.springboard), layers.alert {
            return RunnerResult(ok: false, error: "not carried out: a system alert (SpringBoard's) came up before typing; nothing was typed", failure: .stale)
        }
        if let surface = layers.surface {
            return RunnerResult(ok: false, error: "not carried out: \(surface.name) came up before typing; nothing was typed", failure: .stale)
        }
        if !layers.banners.isEmpty { return BannerGate.refusal(waited: .zero, bannerLeft: false) }
        return nil
    }

    /// Carries out `command` on the top layer `bundleId` (the app whose coordinates and
    /// keyboard it uses: Spotlight's keyboard is in Spotlight's tree).
    private func execute(_ command: RunnerCommand, in bundleId: String) -> RunnerResult {
        // An app Jarvis cannot identify has no application of its own here: touches use
        // SpringBoard's coordinate space (the screen's), typing and keys other than Home are
        // refused (XCUITest types only into an application it can name).
        let unidentified = FrontApp.isUnidentified(bundleId)
        if unidentified {
            switch command {
            case .typeText, .touchKey:
                return fail("not typed: an app Jarvis cannot identify is in front, and XCUITest types only into an app it can name")
            case .pressKey(let key):
                if case .home = key { break }
                return fail("not typed: an app Jarvis cannot identify is in front, and XCUITest types only into an app it can name")
            default:
                break
            }
        }
        let app = application(unidentified ? Self.springboard : bundleId)
        let goesOn = typedLast
        typedLast = false
        // XCTest asks the app of a coordinate for its frame before every touch, and SpringBoard
        // answers when the app in front hangs. Its points are those of the upright screen, so
        // an app that lies on its side is asked itself.
        let isUpright = lastScreenSize.map { $0.height > $0.width } ?? false
        let ground = isUpright ? application(Self.springboard) : app
        switch command {
        case .tap(let x, let y):
            return send { point(ground, x, y).press(forDuration: Touching.tap) }
        case .longPress(let x, let y, let ms):
            return send { point(ground, x, y).press(forDuration: Double(ms) / 1_000) }
        case .swipe(let from, let to, _):
            // The requested duration is not honoured.
            var problem: String?
            let sent = send { problem = isUpright ? pull(ground, from: from, to: to) : throwPage(ground, from: from, to: to) }
            return problem.map { RunnerResult.unanswered($0) } ?? sent
        case .typeText(let text):
            return typeText(text, goesOn: goesOn, in: app)
        case .pressKey(let key):
            return press(key, in: app)
        case .launchApp(let id):
            // Already there, with nothing over it.
            return id == bundleId ? ok : open(id)
        case .openUrl(let text):
            guard let url = URL(string: text) else { return fail("not a URL: \(text)") }
            // The handling app is found on the next observation.
            return send {
                XCUIDevice.shared.system.open(url)
                lastActivated = nil
            }
        case .wait:
            return ok // handled before the main-actor hop
        case .touchKey(let key, let x, let y):
            return touchKey(key, x, y, of: app, on: ground)
        }
    }

    /// Activating an app that is not installed records a test failure, which would end a
    /// test or be lost in the runner's log; that one failure is taken here as the answer, and
    /// any other is recorded as before.
    ///
    /// iOS says at once that the app is not there. XCTest goes on all the same: it waits for the
    /// app's process, its front and its accessibility, each time as long as an app may take to
    /// open. That held the runner for three minutes (RUN-25), so those waits end at that answer.
    private func notInstalledFailure(activating target: XCUIApplication) -> String? {
        final class Box: @unchecked Sendable { var text: String? }
        let box = Box()
        let usual = Self.openingLimit()?.read()
        defer { if let usual { Self.openingLimit()?.set(usual) } }
        let options = XCTExpectedFailure.Options()
        options.isStrict = false
        options.issueMatcher = { issue in
            // What it reports after that is only what follows from it.
            if box.text != nil { return true }
            guard Self.saysNotInstalled(issue.compactDescription) else { return false }
            box.text = issue.compactDescription
            Self.openingLimit()?.set(0.1)
            return true
        }
        XCTExpectFailure("the app may not be installed", options: options) { target.activate() }
        return box.text
    }

    /// So long XCTest waits for an app to change its state.
    private nonisolated static func openingLimit() -> (read: () -> Double, set: (Double) -> Void)? {
        PrivateCalls.limit("_XCTApplicationStateTimeout", "_XCTSetApplicationStateTimeout")
    }

    /// Whether XCTest's message says the app is not there, not merely that it did not start.
    nonisolated static func saysNotInstalled(_ message: String) -> Bool {
        let text = message.lowercased()
        return ["not installed", "returned nil", "unknown to frontboard", "not found"].contains(where: text.contains)
    }

    /// Opens an app and waits until it, or what iOS puts before it, can be looked at.
    private func open(_ id: String) -> RunnerResult {
        let clock = ContinuousClock()
        let began = clock.now
        var opening = AppOpening(limit: .seconds(configuration.launchWait))
        let target = application(id)
        let wasClosed = target.state == .notRunning
        var missing: String?
        let sent = send { missing = notInstalledFailure(activating: target) }
        if let missing, target.state != .runningForeground {
            return .notInstalled("\(id) is not installed: \(missing)")
        }
        // A problem that XCTest reports is no end yet: there is another way.
        guard sent.ok || sent.failure == .unanswered else { return sent }
        lastActivated = id
        while true {
            let isInFront = target.wait(for: .runningForeground, timeout: 0.5)
            switch opening.next(isInFront: isInFront, front: isInFront ? nil : FrontProcess.bundleId(),
                                alert: !isInFront && systemLayers().layers.alert, waited: clock.now - began) {
            case .isThere:
                if wasClosed { fresh.opened(id, nowMs: RunnerUptimeClock.nowMs()) }
                return ok
            case .wait:
                break
            case .otherWay:
                guard GesturePermit.take() else { return tooLate }
                if WayOut.open(id) { pendingCommandNotes.append("\(id) did not open for XCTest; opened past it") }
            case .giveUp:
                return fail("\(id) did not reach the foreground within \(configuration.launchWait) s (state \(target.state.rawValue))")
            }
        }
    }

    private func press(_ key: Key, in app: XCUIApplication) -> RunnerResult {
        switch key {
        case .home:
            return send {
                XCUIDevice.shared.press(.home)
                lastActivated = nil
            }
        case .`return`:
            return typeKey("\n", app)
        case .delete:
            return typeKey(XCUIKeyboardKey.delete.rawValue, app)
        case .tab:
            return typeKey("\t", app)
        case .space:
            return typeKey(" ", app)
        case .escape:
            return typeKey(XCUIKeyboardKey.escape.rawValue, app)
        }
    }

    /// Types `text`, the first character alone (`TypedParts`).
    private func typeText(_ text: String, goesOn: Bool, in app: XCUIApplication) -> RunnerResult {
        if let refusal = typingRefusal(app) { return refusal }
        let hasKeys = app.keyboards.firstMatch.exists
        if hasKeys { waitForKeys(app) }
        for (index, part) in TypedParts.of(text, goesOn: goesOn).enumerated() {
            if index > 0 {
                if hasKeys { waitForKeys(app) }
                // The wait can have taken a second. What came up meanwhile keeps the rest back,
                // and the answer must not say that nothing was typed.
                if let blocked = typingBlocked(app) {
                    return fail("only the first character was typed; then: \(blocked.error ?? "something came up over the app")")
                }
            }
            let result = send { app.typeText(part) }
            guard result.ok else { return result }
        }
        typedLast = true
        return ok
    }

    /// Longest wait for a key that can be touched. iOS 27 hides the keyboard at every `typeText`
    /// and shows it again 1 to 1.4 s later (docs/research/iphone/xcuitest-speed.md, rule 19).
    private static let keysWait: TimeInterval = 2

    /// Waits until a key of the keyboard can be touched: what is typed while the keyboard still
    /// slides in can be lost, though the field has the focus already.
    private func waitForKeys(_ app: XCUIApplication) {
        let key = app.keyboards.keys.firstMatch
        let end = Date().addingTimeInterval(Self.keysWait)
        XCTestHabits.withoutIdleWait {
            while !(key.exists && key.isHittable), Date() < end {
                RunLoop.current.run(until: Date().addingTimeInterval(0.1))
            }
        }
    }

    /// Touches the key `name` of `app`'s keyboard, once a reading in this same step shows that it
    /// still lies there (`KeyboardKey`).
    private func touchKey(_ name: String, _ x: Double, _ y: Double, of app: XCUIApplication, on ground: XCUIApplication) -> RunnerResult {
        let keyboard = app.keyboards.firstMatch
        guard keyboard.exists, let seen = try? keyboard.snapshot(),
              KeyboardKey.lies(name, atX: x, y: y, in: SnapshotCopy.copy(seen)) else { return .keyGone }
        return send { point(ground, x, y).press(forDuration: Touching.tap) }
    }

    private func typeKey(_ text: String, _ app: XCUIApplication) -> RunnerResult {
        typingRefusal(app) ?? send { app.typeText(text) }
    }

    /// `typeText` without keyboard focus is an XCTest failure, not an error, so check first:
    /// refuse when there is neither a keyboard nor a focused element. When focus cannot be
    /// read at all, typing is attempted (a hardware-keyboard simulator shows no keyboard).
    private func typingRefusal(_ app: XCUIApplication) -> RunnerResult? {
        if app.keyboards.firstMatch.waitForExistence(timeout: configuration.keyboardWait) { return typingBlocked(app) }
        guard let snapshot = try? app.snapshot() else { return typingBlocked(app) }
        let raw = SnapshotCopy.copy(snapshot)
        switch raw.subtreeFocus {
        case true?, nil:
            return typingBlocked(app)
        case false?:
            return fail("no software keyboard and no focused element in \(app.identifierDescription); tap a text field first")
        }
    }

    /// Pulls the page and lets go of it where the finger stopped (`Touching.pull`). XCTest can do
    /// that and has no public name for it; without it, and sideways, its own drag is taken.
    /// Returns what went wrong after the event was sent.
    private func pull(_ app: XCUIApplication, from: Point, to: Point) -> String? {
        let limit = Rect.coordinateLimit
        func clamped(_ p: Point) -> Point { Point(x: p.x.finiteClamped(limit), y: p.y.finiteClamped(limit)) }
        guard let way = Touching.pull(from: clamped(from), to: clamped(to)) else { return throwPage(app, from: from, to: to) }
        var why: NSString?
        switch JarvisMoveFinger(way.flatMap { [$0.x, $0.y, $0.at] }, way.count, &why) {
        case .done:
            return nil
        case .failed:
            return "the drag was reported as failed (\(why ?? "no reason given"))"
        default:
            XCTestHabits.note("a list may run on after a drag (\(why ?? "no reason given"))")
            return throwPage(app, from: from, to: to)
        }
    }

    /// XCTest's own drag at its own speed.
    private func throwPage(_ app: XCUIApplication, from: Point, to: Point) -> String? {
        drag(app, from: from, to: to, speed: .default, rest: Touching.rest(from: from, to: to))
        return nil
    }

    private func drag(_ app: XCUIApplication, from: Point, to: Point, speed: XCUIGestureVelocity, rest: Double) {
        point(app, from.x, from.y).press(forDuration: Touching.grip, thenDragTo: point(app, to.x, to.y),
                                         withVelocity: speed, thenHoldForDuration: rest)
    }

    private func point(_ app: XCUIApplication, _ x: Double, _ y: Double) -> XCUICoordinate {
        // The core sends absolute screen points; the app's frame origin is the screen origin
        // in portrait, so offset from the normalised (0, 0) corner.
        // Never hand XCTest a non-finite or absurd offset (the core computes points from
        // sanitised frames, but this is the last line before the event synthesiser).
        let limit = Rect.coordinateLimit
        return app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0))
            .withOffset(CGVector(dx: x.finiteClamped(limit), dy: y.finiteClamped(limit)))
    }

    /// The one way an event goes to the phone. `GesturePermit` is asked here, in the same step:
    /// every check before can have waited for a hung app, and a command whose caller has given
    /// up must not happen any more.
    private func send(_ event: () -> Void) -> RunnerResult {
        guard GesturePermit.take() else { return tooLate }
        eventStarted = ContinuousClock.now
        awake.touched(nowMs: RunnerUptimeClock.nowMs())
        let issues = permission.issues
        event()
        // XCTest returns from a failed event as from any other, and only records an issue.
        return permission.issues == issues ? ok : .unanswered("XCTest reported a problem with it")
    }

    private var tooLate: RunnerResult { fail("not carried out: it was given up before it began") }

    private var ok: RunnerResult { RunnerResult(ok: true, error: nil) }

    private func fail(_ why: String) -> RunnerResult { RunnerResult(ok: false, error: why) }
}

private extension XCUIApplication {
    /// A short description for messages (XCUIApplication has no public bundle id).
    var identifierDescription: String {
        let label = (try? snapshot().label) ?? ""
        return label.isEmpty ? "the foreground app" : "\"\(label)\""
    }
}
