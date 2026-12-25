import Foundation
import JarvisCore
import Synchronization

/// The actuator: whatever drives the phone's UI (the XCUITest runner on the device, a
/// simulator, a fake in tests). `SessionDriver` calls one method at a time.
public protocol PhoneRunner: Sendable {
    /// Reads the foreground app's UI (the runner's text tree or a typed tree) plus what the
    /// core needs beside it, and a screenshot when `includeScreenshot` is true and the runner can
    /// take one. Throws when the UI could not be read.
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation

    /// Performs one command. Returns `RunnerResult(ok: false, …)` when the runner answered
    /// that it could not do it; throws when the runner could not be reached or its answer
    /// could not be read.
    func perform(_ command: RunnerCommand) async throws -> RunnerResult

    /// Performs one command planned on the app `expect` names (`Effect.act`'s `expect`;
    /// `nil` for commands that carry none). A runner that `verifiesFrontApp` compares
    /// `expect` with the app in front itself, next to the gesture, and answers
    /// `RunnerResult.stale` (nothing done) when another app is in front or the front app
    /// cannot be read. The default ignores `expect` and calls `perform(_:)`: for such
    /// runners `FrontAppGuard`'s check before the call is the only one, as before.
    func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult

    /// `true` when this runner can always tell which app is in front and checks `expect`
    /// itself in `perform(_:expect:)` (Jarvis's own runner, the in-process XCUITest
    /// runner). For such a runner a `frontBundleId()` that throws means the runner failed,
    /// not "cannot tell": `FrontAppGuard` then refuses the command (the error surfaces;
    /// nothing is sent) instead of sending it unchecked. Default `false`.
    var verifiesFrontApp: Bool { get }

    /// `true` when `perform` takes the `GesturePermit` directly before every event it sends to
    /// the phone. Only then does a permit that nobody took mean that nothing happened. Default
    /// `false`.
    var takesGesturePermit: Bool { get }

    /// `true` when `launchApp` brings an app that already runs to the front as it is. Only then
    /// may Jarvis open itself in the middle of a run: a runner that starts the app anew would end
    /// the run with it. Default `false`.
    var opensAppsAsTheyAre: Bool { get }

    /// The bundle id of the app a call of this runner is waiting for now (`nil`: none, or it
    /// cannot tell). Read from outside while that call hangs, so it must not wait for it.
    var waitsFor: String? { get }

    /// Brings another app to the front because a call of this runner has been waiting for the one
    /// there for too long. Called from outside while that call hangs, so it must not wait for it.
    /// The default does nothing.
    func leaveHungApp() async

    /// Whether the phone is locked now. `SessionDriver` polls it while the session waits for
    /// an unlock and while it waits for the model or the owner (a lock then interrupts the
    /// wait). Runners that cannot tell return `.unknown` (the default); the driver then
    /// relies on `RunnerObservation.deviceLocked` and `RunnerFailure.deviceLocked`.
    func lockState() async throws -> DeviceLockState

    /// `lockState()`, asked every few seconds while the model or a tool works for the task. A
    /// runner that can also keeps the phone from locking itself meanwhile: reading its screen is
    /// no use of it to iOS. The default only answers.
    func stayAwake() async throws -> DeviceLockState

    /// Jarvis's own work is over for now: it waits for the owner, or the run has ended. Jarvis's
    /// own runner opens a Jarvis that goes silent in the middle of its work (`RunnerHost`); from
    /// here on its silence means nothing. The default does nothing.
    func jarvisRests() async

    /// A screenshot for the Live view only ("Show real screen in Live view"): the screenshot
    /// call alone, no tree read. `SessionDriver` calls it best-effort after an observation
    /// the core asked no pixels for, with its own short deadline; every error is ignored and
    /// nothing of it reaches the core. Runners that cannot take one return `nil` (the
    /// default): the Live view shows the wireframe.
    func viewerScreenshot() async throws -> CapturedScreenshot?

    /// The text that a picture of the screen shows, read on the phone, for a control the tree
    /// does not name (`MissingControl`). `nil` when this runner cannot read pictures (the
    /// default).
    func textInPicture() async throws -> [PictureText]?

    /// The bundle id of the app in front now, read cheaply (no tree): what the stale-screen
    /// guard compares a command's `expect` with before sending it (`FrontAppGuard`).
    /// Runners that cannot tell return `nil` (the default): the command is sent, and the
    /// driver notes once that the check could not be made.
    func frontBundleId() async throws -> String?
}

extension PhoneRunner {
    /// Default: `expect` is not checked by the runner (see `FrontAppGuard`).
    public func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        try await perform(command)
    }

    /// Default: the runner may not be able to tell which app is in front.
    public var verifiesFrontApp: Bool { false }

    /// Default: `perform` does not ask before an event.
    public var takesGesturePermit: Bool { false }

    /// Default: nobody has seen that it does.
    public var opensAppsAsTheyAre: Bool { false }

    /// Default: the runner cannot tell.
    public var waitsFor: String? { nil }

    /// Default: the runner has no way past its own calls.
    public func leaveHungApp() async {}

    /// Default: the runner cannot tell.
    public func lockState() async throws -> DeviceLockState { .unknown }

    /// Default: the lock state alone.
    public func stayAwake() async throws -> DeviceLockState { try await lockState() }

    /// Default: nobody waits for a sign of life.
    public func jarvisRests() async {}

    /// Default: the runner cannot tell which app is in front.
    public func frontBundleId() async throws -> String? { nil }

    /// Default: the runner cannot read pictures.
    public func textInPicture() async throws -> [PictureText]? { nil }

    /// Default: no Live view screenshots.
    public func viewerScreenshot() async throws -> CapturedScreenshot? { nil }
}

/// The phone's lock state as a runner reports it.
public enum DeviceLockState: String, Sendable, Equatable {
    case locked
    case unlocked
    /// The runner has no way to tell.
    case unknown
}

extension RunnerResult {
    /// The runner refused because the phone is locked; nothing was carried out.
    public static func deviceLocked(_ message: String = "the device is locked") -> RunnerResult {
        RunnerResult(ok: false, error: message, failure: .deviceLocked)
    }

    /// A launch of an app this phone does not have; nothing was launched.
    public static func notInstalled(_ message: String) -> RunnerResult {
        RunnerResult(ok: false, error: message, failure: .notInstalled)
    }

    /// The command was refused because `front`, not the app it expected, is in front
    /// (stale-screen guard, layer 2); nothing was carried out.
    public static func stale(front: String, expected: String) -> RunnerResult {
        RunnerResult(
            ok: false,
            error: "not carried out: \(front) is in front, not \(expected), the app the command was planned on",
            failure: .stale
        )
    }

    /// No answer came (`why`: the deadline passed, the connection broke): the command may or
    /// may not have been carried out.
    public static func unanswered(_ why: String) -> RunnerResult {
        RunnerResult(ok: false, error: why, failure: .unanswered)
    }

    /// The command was refused because the app in front could not be read where the check
    /// has to be made (by a runner that checks `expect` itself); nothing was carried out.
    public static func staleUnreadable(expected: String) -> RunnerResult {
        RunnerResult(
            ok: false,
            error: "not carried out: the app in front could not be read, and the command was planned on \(expected)",
            failure: .stale
        )
    }
}

/// `PhoneRunner.perform` failed before anything of the command was sent to the phone, so it
/// certainly did not happen.
///
/// Every other error thrown out of `perform` leaves that open: the phone may have carried the
/// command out, and only the answer is missing. `SessionDriver` reports those as
/// `RunnerFailure.unanswered`.
public struct CommandNotSent: Error, CustomStringConvertible {
    /// What went wrong.
    public let underlying: any Error

    public init(_ underlying: any Error) {
        self.underlying = underlying
    }

    public var description: String { String(describing: underlying) }
}

/// Stale-screen guard, layer 2 (docs/ARCHITECTURE.md, *Stale-screen guard*): a gesture or
/// typing command says which app it was planned on (`Effect.act`'s `expect`), and is
/// refused (`RunnerFailure.stale`, nothing sent) when the runner reads another app in front
/// (`PhoneRunner.frontBundleId()`), so a tap planned on one app never lands on whatever
/// replaced it. The core treats the refusal like a locked one: the step is refunded, it
/// observes again and decides again.
///
/// - Same app (bundle ids compared ignoring case and surrounding spaces): sent.
/// - Another app: refused.
/// - Unknown (the runner returns `nil` or the read fails): sent, and the first such command
///   of the run returns a note saying the check could not be made (once per guard).
/// - No `expect` (launching an app, opening a link, waiting, Home): sent unchecked.
/// - A runner that `verifiesFrontApp` (twenty-first review): a read that throws refuses the
///   command (`CommandNotSent`), since for such a runner a throw is a failure, not
///   "cannot tell"; a `nil` reading sends it without a note. Either way the
///   command goes out with its `expect` (`perform(_:expect:)`) and the runner checks it
///   again next to the gesture, so a channel that fails between the two calls cannot make
///   an unchecked command.
///
/// `SessionDriver` runs every command through one guard, so every runner gets the check.
/// Limits: between the read and the synthesized touch a few milliseconds remain, and
/// overlays SpringBoard owns (banners, system alerts, the call screen) may not change the
/// front app.
public final class FrontAppGuard: Sendable {
    private let unknownNoted = Mutex(false)

    public init() {}

    /// The note given (once) when the front app cannot be read.
    public static let unknownNote =
        "Stale-screen check: this runner cannot tell which app is in front, so commands are sent without checking it."

    /// What `perform` did: the runner's result (or the refusal) and a note to show, if any.
    public struct Outcome: Sendable, Equatable {
        public var result: RunnerResult
        public var note: String?
    }

    /// Whether `expect` holds for the reading `front`: `true` (send), `false` (refuse), `nil`
    /// (unknown: send).
    public static func holds(_ expect: CommandExpect, front: String?) -> Bool? {
        guard let front else { return nil }
        let want = expect.bundleId.trimmingCharacters(in: .whitespaces)
        return want.caseInsensitiveCompare(front.trimmingCharacters(in: .whitespaces)) == .orderedSame
    }

    /// Checks `expect` against `runner`'s front app, then sends `command` (or refuses it).
    public func perform(_ command: RunnerCommand, expect: CommandExpect?, on runner: any PhoneRunner) async throws -> Outcome {
        guard let expect else {
            return Outcome(result: try await runner.perform(command, expect: nil), note: nil)
        }
        let front: String?
        if runner.verifiesFrontApp {
            // A throw here is the runner failing: refuse (surface it), never send unchecked.
            do {
                front = try await runner.frontBundleId()
            } catch let error where error is CancellationError || error is CommandOutdated {
                throw error
            } catch {
                throw CommandNotSent(error)
            }
        } else {
            front = try? await runner.frontBundleId()
        }
        switch Self.holds(expect, front: front) {
        case false?:
            return Outcome(result: .stale(front: front ?? "", expected: expect.bundleId), note: nil)
        case true?:
            return Outcome(result: try await runner.perform(command, expect: expect), note: nil)
        case nil:
            // The runner checks `expect` itself next to the gesture: nothing to note.
            if runner.verifiesFrontApp {
                return Outcome(result: try await runner.perform(command, expect: expect), note: nil)
            }
            let first = unknownNoted.withLock { noted in
                defer { noted = true }
                return !noted
            }
            return Outcome(result: try await runner.perform(command, expect: expect), note: first ? Self.unknownNote : nil)
        }
    }

    /// For a runner that checks `expect` itself (`verifiesFrontApp`), in the same step as the
    /// gesture: the refusal to answer instead of acting when `front` (the reading taken right
    /// there) is another app or could not be read (`nil`); `nil` when the command may run
    /// (it carries no `expect`, or the app it was planned on is in front).
    public static func refusalNextToGesture(_ expect: CommandExpect?, front: String?) -> RunnerResult? {
        guard let expect else { return nil }
        switch holds(expect, front: front) {
        case true?: return nil
        case false?: return .stale(front: front ?? "", expected: expect.bundleId)
        case nil: return .staleUnreadable(expected: expect.bundleId)
        }
    }
}

/// The UI part of an observation: either the runner's text tree (parsed by the core) or a
/// typed tree the runner built itself.
public enum ObservedUI: Sendable, Equatable {
    /// The runner's raw text tree (LoopCtrl `page_source` format); the core parses it and
    /// assumes `enabled`, `visible`, `hittable` true and `focused`, `selected` false.
    case runnerText(String)
    /// A typed tree (root is normally the `Application` node). Keeps `enabled`,
    /// `focused`, `selected` and `secure`, which the text format cannot carry.
    case tree(UiNode)
}

/// One observation of the phone, before the driver hands it to the core.
public struct RunnerObservation: Sendable, Equatable {
    /// The UI tree, as text or typed.
    public var ui: ObservedUI
    /// Bundle id of the foreground app (the deny list is checked against it).
    public var appBundleId: String
    /// Display name of the foreground app, when known.
    public var appName: String?
    /// Screen size in points.
    public var screenSize: Size
    /// Whether the software keyboard is up.
    public var keyboardVisible: Bool
    /// Interface orientation.
    public var orientation: Orientation
    /// The screenshot, when one was requested and taken.
    public var screenshot: CapturedScreenshot?
    /// The runner reports the phone locked: the tree is of the lock screen and the core
    /// ignores it and waits for an unlock.
    public var deviceLocked: Bool
    /// The lock state the runner read for this observation: `.unlocked` only when the
    /// runner positively reported the phone unlocked (LoopCtrl's `device_info`), `.unknown`
    /// when it cannot tell (the default). The Live view takes real-screen pixels only for a
    /// known-unlocked observation (`isKnownUnlocked`).
    public var lockState: DeviceLockState
    /// Things the runner adapter had to assume or default (shown in the driver's updates,
    /// so nothing is guessed silently).
    public var notes: [String]
    /// Review pass 31 (L1): the typed tree was cut at the core's depth bound
    /// (`UiTreeBuilder.maxDepth`, `jarvis_proto::MAX_TREE_DEPTH`) by the first copy or the
    /// builder (`UiTreeBuilder.Result.treeCut`), or by the runner wire. The core reads such a
    /// screen as incomplete (every action that touches it asks; Home works). Never set for
    /// runner text (the core's parser cuts and flags that itself).
    public var treeCut: Bool

    /// Not locked, and the runner said so.
    public var isKnownUnlocked: Bool { !deviceLocked && lockState == .unlocked }

    /// An observation carrying the runner's text tree.
    public init(
        source: String,
        appBundleId: String,
        appName: String? = nil,
        screenSize: Size,
        keyboardVisible: Bool = false,
        orientation: Orientation = .portrait,
        screenshot: CapturedScreenshot? = nil,
        deviceLocked: Bool = false,
        notes: [String] = [],
        lockState: DeviceLockState? = nil
    ) {
        self.init(
            ui: .runnerText(source), appBundleId: appBundleId, appName: appName, screenSize: screenSize,
            keyboardVisible: keyboardVisible, orientation: orientation, screenshot: screenshot,
            deviceLocked: deviceLocked, notes: notes, lockState: lockState
        )
    }

    /// An observation carrying a typed tree.
    public init(
        root: UiNode,
        appBundleId: String,
        appName: String? = nil,
        screenSize: Size,
        keyboardVisible: Bool = false,
        orientation: Orientation = .portrait,
        screenshot: CapturedScreenshot? = nil,
        deviceLocked: Bool = false,
        notes: [String] = [],
        lockState: DeviceLockState? = nil,
        treeCut: Bool = false
    ) {
        self.init(
            ui: .tree(root), appBundleId: appBundleId, appName: appName, screenSize: screenSize,
            keyboardVisible: keyboardVisible, orientation: orientation, screenshot: screenshot,
            deviceLocked: deviceLocked, notes: notes, lockState: lockState, treeCut: treeCut
        )
    }

    /// An observation from its parts.
    public init(
        ui: ObservedUI,
        appBundleId: String,
        appName: String?,
        screenSize: Size,
        keyboardVisible: Bool,
        orientation: Orientation,
        screenshot: CapturedScreenshot?,
        deviceLocked: Bool = false,
        notes: [String],
        lockState: DeviceLockState? = nil,
        treeCut: Bool = false
    ) {
        self.treeCut = treeCut
        self.lockState = lockState ?? (deviceLocked ? .locked : .unknown)
        self.ui = ui
        self.appBundleId = appBundleId
        self.appName = appName
        self.screenSize = screenSize
        self.keyboardVisible = keyboardVisible
        self.orientation = orientation
        self.screenshot = screenshot
        self.deviceLocked = deviceLocked
        self.notes = notes
    }

    /// The runner text, when this observation carries text.
    public var source: String? {
        if case .runnerText(let text) = ui { return text }
        return nil
    }

    /// The typed root, when this observation carries a typed tree.
    public var root: UiNode? {
        if case .tree(let root) = ui { return root }
        return nil
    }

    /// The core event for this observation, with the stored screenshot's handle:
    /// `Event.observedRunnerText` for text, `Event.observed` for a typed tree. The one
    /// place a `RunnerSnapshot` / `Screen` is built from an observation, so a regenerated
    /// binding with more fields needs one edit.
    func event(screenshot ref: ImageRef?) -> Event {
        switch ui {
        case .runnerText(let source):
            return .observedRunnerText(snapshot: RunnerSnapshot(
                source: source,
                appBundleId: appBundleId,
                appName: appName,
                size: screenSize,
                keyboardVisible: keyboardVisible,
                orientation: orientation,
                screenshot: ref,
                deviceLocked: deviceLocked
            ))
        case .tree(let root):
            return .observed(observation: ScreenObservation(
                screen: Screen(
                    appBundleId: appBundleId,
                    appName: appName,
                    size: screenSize,
                    root: root,
                    keyboardVisible: keyboardVisible,
                    orientation: orientation,
                    treeCut: treeCut
                ),
                screenshot: ref,
                deviceLocked: deviceLocked
            ))
        }
    }
}

/// Encoded screenshot bytes as the runner returned them. Pixels never go to the core: the
/// driver keeps them in a `ScreenshotStore` and passes an `ImageRef`.
public struct CapturedScreenshot: Sendable, Equatable {
    /// The encoded image (JPEG or PNG).
    public var data: Data
    /// MIME type of `data`, e.g. `image/jpeg`.
    public var mimeType: String
    /// Width in pixels.
    public var pixelWidth: UInt32
    /// Height in pixels.
    public var pixelHeight: UInt32
    /// Pixels per point, when the runner reported it.
    public var scale: Double?

    /// Creates a screenshot value.
    public init(data: Data, mimeType: String, pixelWidth: UInt32, pixelHeight: UInt32, scale: Double? = nil) {
        self.data = data
        self.mimeType = mimeType
        self.pixelWidth = pixelWidth
        self.pixelHeight = pixelHeight
        self.scale = scale
    }
}

extension RunnerResult {
    /// The result to report for `command` when the lock reading right after it is
    /// `lockedAfter`. A command that failed on a phone that is locked now was refused by the
    /// lock: nothing happened, and the core decides again after the unlock. One that was
    /// carried out stays carried out, wherever it landed. (It was reported as refused too, and
    /// the core sent it a second time after the unlock: one more glass of water, a switch
    /// turned back.) The look after it meets the lock, and the core then tells the model that
    /// the result could not be checked. Waits and results already marked locked are kept;
    /// `.unknown` changes nothing.
    public func checkedAfterCommand(_ command: RunnerCommand, lockedAfter: DeviceLockState) -> RunnerResult {
        guard !ok, lockedAfter == .locked, failure != .deviceLocked else { return self }
        if case .wait = command { return self }
        return .deviceLocked("the phone locked before \(Transcript.describe(command)) could run")
    }
}

/// Wraps a runner that can read the lock state cheaply (LoopCtrl's `device_info`) and checks
/// it before and after every command.
///
/// - **Before**: model inference sits between the observation and the command and can take
///   many seconds, so the phone may have locked meanwhile. When the runner reports
///   `.locked`, the command is not sent and the result is the runner's own locked refusal
///   (`RunnerResult.deviceLocked`, `RunnerFailure.deviceLocked`: nothing ran), so the core
///   waits for the unlock, observes again and chooses the action again. `.unknown` or a
///   failed read sends the command as before.
/// - **After**: `RunnerResult.checkedAfterCommand` (a command that failed because the phone
///   locked is reported as locked). A failed lock read changes nothing.
///
/// Waits (`.wait`) are not checked. Observations and lock polls pass through.
public final class LockCheckingRunner: PhoneRunner {
    public let inner: any PhoneRunner

    public init(_ inner: any PhoneRunner) {
        self.inner = inner
    }

    public func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        try await inner.snapshot(includeScreenshot: includeScreenshot)
    }

    public func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        try await perform(command, expect: nil)
    }

    public func perform(_ command: RunnerCommand, expect: CommandExpect?) async throws -> RunnerResult {
        if case .wait = command { return try await inner.perform(command, expect: expect) }
        if (try? await inner.lockState()) == .locked {
            return .deviceLocked("the phone is locked; \(Transcript.describe(command)) was not sent")
        }
        let result = try await inner.perform(command, expect: expect)
        let after = (try? await inner.lockState()) ?? .unknown
        return result.checkedAfterCommand(command, lockedAfter: after)
    }

    public var verifiesFrontApp: Bool { inner.verifiesFrontApp }
    public var opensAppsAsTheyAre: Bool { inner.opensAppsAsTheyAre }

    public func lockState() async throws -> DeviceLockState {
        try await inner.lockState()
    }

    public func stayAwake() async throws -> DeviceLockState {
        try await inner.stayAwake()
    }

    public func jarvisRests() async { await inner.jarvisRests() }

    public func viewerScreenshot() async throws -> CapturedScreenshot? {
        try await inner.viewerScreenshot()
    }

    public func frontBundleId() async throws -> String? {
        try await inner.frontBundleId()
    }
}
