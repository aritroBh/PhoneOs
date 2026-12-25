import Foundation
import JarvisCore
import Synchronization

/// `PhoneRunner` for the LoopCtrl XCUITest runner's JSON-RPC surface (docs/RUNNER.md 2.1).
///
/// Not verified on a device: every LoopCtrl name it uses is in `LoopCtrlAPI` with its
/// evidence tag. Where the runner's shape is unknown it decodes leniently, records what it
/// assumed in `RunnerObservation.notes`, and throws `LoopCtrlError` when a field it cannot
/// do without is missing.
///
/// One observation is `device_info` (foreground app, orientation) and then `page_source` (text
/// tree, keyboard) of that app, plus `screenshot` when asked for.
///
/// The screen's size in points is that of the app in the tree's first line, at every look: the
/// owner turns the phone. LoopCtrl keeps a size of its own from its first use of it and leaves
/// out of the tree what lies outside (`visible_only`), so it is told to forget that size
/// (`reset`) before the first look and whenever the size has changed.
public final class LoopCtrlRunner: PhoneRunner {
    /// How `RunnerCommand.launchApp` is sent.
    public enum LaunchStrategy: Sendable, Equatable {
        /// `launch_app{bundle_id}`: resumes the app, does not relaunch [readme].
        case launchApp
        /// `activate_app{bundle_id}` [source: method name only].
        case activateApp
    }

    /// Connection and adapter settings.
    public struct Configuration: Sendable {
        /// Runner base URL; default `http://127.0.0.1:8300`.
        public var baseURL: URL
        /// Per-request HTTP timeout in seconds (a `wait` command adds its own duration).
        public var requestTimeout: TimeInterval
        /// Screen size in points for a tree that does not say one; when `nil`, such a tree costs
        /// a screenshot at every look.
        public var screenSize: Size?
        /// Display names by bundle id, for `RunnerObservation.appName`.
        public var appNames: [String: String]
        /// Method used for `LaunchApp`.
        public var launchStrategy: LaunchStrategy

        /// The defaults.
        public init(
            baseURL: URL = LoopCtrlAPI.defaultBaseURL,
            requestTimeout: TimeInterval = 15,
            screenSize: Size? = nil,
            appNames: [String: String] = [:],
            launchStrategy: LaunchStrategy = .launchApp
        ) {
            self.baseURL = baseURL
            self.requestTimeout = requestTimeout
            self.screenSize = screenSize
            self.appNames = appNames
            self.launchStrategy = launchStrategy
        }
    }

    /// The largest tree that is read, in lines: the bound of Jarvis's own runner
    /// (`jarvis_runner::MAX_TREE_NODES`). A tree of a million lines takes the core seconds and
    /// more than a gigabyte (measured on a server), which on a phone is the end of the app in
    /// the middle of a task. Refused, not cut: this format has no way to say that something is
    /// missing.
    static let maxTreeLines = 100_000

    private let configuration: Configuration
    private let client: LoopCtrlRPCClient
    /// The size the last tree was read with, which is the one LoopCtrl cuts with.
    private let treeSize = Mutex<Size?>(nil)

    /// A runner client. `transport` defaults to `URLSession`, `sealer` to no sealing.
    public init(
        configuration: Configuration = Configuration(),
        transport: (any HTTPTransport)? = nil,
        sealer: any RequestSealer = PlaintextSealer()
    ) {
        self.configuration = configuration
        self.client = LoopCtrlRPCClient(
            baseURL: configuration.baseURL,
            timeout: configuration.requestTimeout,
            transport: transport ?? URLSessionTransport(timeout: configuration.requestTimeout),
            sealer: sealer
        )
    }

    // MARK: - Observation

    public func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        var notes: [String] = []
        // device_info first: when the screen is locked the tree is the lock screen's and the
        // core ignores it, so page_source is not read at all.
        let info = try await deviceInfo(notes: &notes)
        if info.locked == true {
            return RunnerObservation(
                source: "",
                appBundleId: info.bundleID,
                appName: info.name,
                screenSize: treeSize.withLock({ $0 }) ?? configuration.screenSize ?? Size(width: 0, height: 0),
                orientation: info.orientation,
                deviceLocked: true,
                notes: notes,
                lockState: .locked
            )
        }
        let (bundleID, reportedName, orientation) = (info.bundleID, info.name, info.orientation)
        let last = treeSize.withLock { $0 }
        if last == nil { try await forgetSize() }
        var page = try await pageSource(of: bundleID, notes: &notes)
        if let last, page.size != last {
            // The phone was turned: this tree was cut with the size from before.
            try await forgetSize()
            page = try await pageSource(of: bundleID, notes: &notes)
        }
        treeSize.withLock { $0 = page.size }

        var screenshot: CapturedScreenshot?
        if includeScreenshot {
            screenshot = try await takeScreenshot(notes: &notes).0
        }
        return RunnerObservation(
            source: page.source,
            appBundleId: bundleID,
            appName: reportedName ?? configuration.appNames[bundleID],
            screenSize: page.size,
            keyboardVisible: page.keyboardVisible,
            orientation: orientation,
            screenshot: screenshot,
            notes: notes,
            // `device_info` was read for this observation: unlocked only when it said so.
            lockState: info.locked == false ? .unlocked : .unknown
        )
    }

    /// The Live view's screenshot: the `screenshot` call only (no `device_info`, no
    /// `page_source`).
    public func viewerScreenshot() async throws -> CapturedScreenshot? {
        var notes: [String] = []
        return try await takeScreenshot(notes: &notes).0
    }

    /// `reset`. When it fails there is no look: the next tree could be cut with a size that is
    /// not the screen's, and nothing in it would say that half of the screen is missing.
    private func forgetSize() async throws {
        _ = try await client.result(LoopCtrlAPI.Method.reset)
    }

    /// The size of the app in the tree's first line, `Application, …, {{0, 0}, {w, h}}`, read by
    /// the core's own parser. `nil` when that line is something else or its frame is no screen.
    static func appSize(_ source: String) -> Size? {
        guard let first = source.split(separator: "\n", maxSplits: 1).first else { return nil }
        let line = RunnerSnapshot(source: String(first), appBundleId: "", appName: nil, size: Size(width: 0, height: 0),
                                  keyboardVisible: false, orientation: .portrait, screenshot: nil)
        guard let root = try? parseRunnerTextToScreen(snapshot: line).root, root.role == .application,
              root.frame.x == 0, root.frame.y == 0 else { return nil }
        return screenSize(root.frame.width, root.frame.height)
    }

    /// Longest side of a screen this adapter believes, in points. The largest iPad has 1,376.
    static let longestSide = 5_000.0

    private static func screenSize(_ width: Double, _ height: Double) -> Size? {
        let sides = 1...longestSide
        return sides.contains(width) && sides.contains(height) ? Size(width: width, height: height) : nil
    }

    private struct Page {
        var source: String
        var keyboardVisible: Bool
        var size: Size
    }

    /// The tree of `app`. By its id: read as "whatever is in front", it could be the tree of an
    /// app that came to the front since `device_info`, under the name of the one before.
    private func pageSource(of app: String, notes: inout [String]) async throws -> Page {
        typealias K = LoopCtrlAPI.PageSource
        let method = LoopCtrlAPI.Method.pageSource
        let page = try await client.result(method, LoopCtrlAPI.pageSourceParams(app: app))
        guard let sourceValue = page[K.source] else {
            throw LoopCtrlError.missingField(method: method, field: K.source)
        }
        guard let source = sourceValue.stringValue else {
            throw LoopCtrlError.unexpectedValue(method: method, field: K.source, found: sourceValue.typeName)
        }
        // One element per line. The count stops one past the limit, so it costs nothing.
        guard source.utf8.lazy.filter({ $0 == UInt8(ascii: "\n") }).prefix(Self.maxTreeLines + 1).count <= Self.maxTreeLines else {
            throw LoopCtrlError.unexpectedValue(method: method, field: K.source, found: "more than \(Self.maxTreeLines) elements")
        }
        switch page[K.format] {
        case .string(K.textFormat)?:
            break
        case nil:
            notes.append("page_source: no '\(K.format)' key; treating 'source' as the text tree")
        case let other?:
            throw LoopCtrlError.unexpectedValue(method: method, field: K.format, found: Self.short(other))
        }
        let size: Size
        if let said = Self.appSize(source) ?? configuration.screenSize {
            size = said
        } else {
            guard let seen = try await takeScreenshot(notes: &notes).1 else {
                throw LoopCtrlError.missingField(method: LoopCtrlAPI.Method.screenshot, field: LoopCtrlAPI.Screenshot.pointWidth)
            }
            notes.append("page_source: the first line gives no screen size; \(seen.width)x\(seen.height) pt taken from a screenshot")
            size = seen
        }
        if let visible = page[K.keyboard]?[K.keyboardVisible]?.boolValue {
            return Page(source: source, keyboardVisible: visible, size: size)
        }
        let sniffed = source.split(separator: "\n").contains {
            $0.drop(while: { $0 == " " }).hasPrefix(LoopCtrlAPI.keyboardLinePrefix)
        }
        let found = page[K.keyboard].map(Self.short) ?? "absent"
        notes.append("page_source: '\(K.keyboard).\(K.keyboardVisible)' unavailable (\(K.keyboard): \(found)); keyboard \(sniffed ? "visible" : "hidden") judged from the tree")
        return Page(source: source, keyboardVisible: sniffed, size: size)
    }

    private struct Info {
        var bundleID: String
        var name: String?
        var orientation: Orientation
        /// `system.screen_locked`, when reported.
        var locked: Bool?
    }

    /// `device_info.system.screen_locked` (`nil` when the runner does not report it).
    private static func screenLocked(_ info: [String: JSONValue]) -> Bool? {
        info[LoopCtrlAPI.DeviceInfo.system]?[LoopCtrlAPI.DeviceInfo.screenLocked]?.boolValue
    }

    /// The app in front, from `device_info` (one call, no tree). `nil` while the phone
    /// reports itself locked (the lock check handles that) or when the field is missing.
    public func frontBundleId() async throws -> String? {
        var notes: [String] = []
        let info = try await deviceInfo(notes: &notes)
        return info.locked == true ? nil : info.bundleID
    }

    public func lockState() async throws -> DeviceLockState {
        let info = try await client.result(LoopCtrlAPI.Method.deviceInfo)
        switch Self.screenLocked(info) {
        case true?: return .locked
        case false?: return .unlocked
        case nil: return .unknown
        }
    }

    private func deviceInfo(notes: inout [String]) async throws -> Info {
        typealias K = LoopCtrlAPI.DeviceInfo
        let method = LoopCtrlAPI.Method.deviceInfo
        let info = try await client.result(method)
        let locked = Self.screenLocked(info)
        let field = "\(K.system).\(K.foregroundApp)"
        guard let foreground = info[K.system]?[K.foregroundApp] else {
            if locked == true {
                notes.append("device_info: locked and no '\(field)'; reporting SpringBoard")
                return Info(bundleID: "com.apple.springboard", name: nil, orientation: .portrait, locked: true)
            }
            throw LoopCtrlError.missingField(method: method, field: field)
        }
        let bundleID: String
        var name: String?
        switch foreground {
        case .string(let id) where !id.isEmpty:
            bundleID = id
        case .object(let app):
            guard let id = app[K.foregroundAppBundleID]?.stringValue, !id.isEmpty else {
                throw LoopCtrlError.unexpectedValue(method: method, field: field, found: Self.short(foreground))
            }
            bundleID = id
            name = app[K.foregroundAppName]?.stringValue
        default:
            throw LoopCtrlError.unexpectedValue(method: method, field: field, found: Self.short(foreground))
        }
        let orientation: Orientation
        switch info[K.orientation] {
        case .string(let raw)?:
            if let known = LoopCtrlAPI.orientations[raw.lowercased()] {
                orientation = known
            } else {
                notes.append("device_info: unknown orientation '\(raw)'; assuming portrait")
                orientation = .portrait
            }
        case nil:
            notes.append("device_info: no '\(K.orientation)'; assuming portrait")
            orientation = .portrait
        case let other?:
            notes.append("device_info: orientation is \(other.typeName); assuming portrait")
            orientation = .portrait
        }
        return Info(bundleID: bundleID, name: name, orientation: orientation, locked: locked)
    }

    /// The picture and, when it says one, the screen's size in points.
    private func takeScreenshot(notes: inout [String]) async throws -> (CapturedScreenshot, Size?) {
        typealias K = LoopCtrlAPI.Screenshot
        let method = LoopCtrlAPI.Method.screenshot
        let shot = try await client.result(method)
        guard let encoded = shot[K.data] else {
            throw LoopCtrlError.missingField(method: method, field: K.data)
        }
        guard let base64 = encoded.stringValue, let data = Data(base64Encoded: base64, options: .ignoreUnknownCharacters), !data.isEmpty else {
            throw LoopCtrlError.unexpectedValue(method: method, field: K.data, found: "not base64 (\(encoded.typeName))")
        }
        guard let pixelWidth = Self.dimension(shot, K.pixelWidth, fallback: K.width, notes: &notes),
              let pixelHeight = Self.dimension(shot, K.pixelHeight, fallback: K.height, notes: &notes)
        else {
            throw LoopCtrlError.missingField(method: method, field: K.pixelWidth)
        }
        let scale = shot[K.scale]?.numberValue
        var size: Size?
        if let w = shot[K.pointWidth]?.numberValue, let h = shot[K.pointHeight]?.numberValue {
            size = Self.screenSize(w, h)
        }
        if size == nil, let scale, scale > 0 {
            // Point equals pixel divided by scale [readme: SKILL.md].
            size = Self.screenSize(Double(pixelWidth) / scale, Double(pixelHeight) / scale)
            notes.append("screenshot: no point size; derived from pixels / scale")
        }
        let mimeType: String
        switch shot[K.format]?.stringValue?.lowercased() {
        case "jpeg"?, "jpg"?:
            mimeType = "image/jpeg"
        case "png"?:
            mimeType = "image/png"
        default:
            guard let sniffed = Self.sniffImageType(data) else {
                throw LoopCtrlError.unexpectedValue(method: method, field: K.format, found: shot[K.format].map(Self.short) ?? "absent, and the bytes are neither JPEG nor PNG")
            }
            mimeType = sniffed
        }
        return (CapturedScreenshot(data: data, mimeType: mimeType, pixelWidth: pixelWidth, pixelHeight: pixelHeight, scale: scale), size)
    }

    // MARK: - Commands

    public func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        guard let (method, params, extra) = Self.request(for: command, launch: configuration.launchStrategy) else {
            return RunnerResult(ok: false, error: "not carried out: this runner cannot look for a key of the keyboard before it touches it")
        }
        let reply: RPCReply
        do {
            reply = try await client.call(method, params, extraTimeout: extra, isCommand: true)
        } catch let error as LoopCtrlError {
            // Refused before it was looked at: nothing happened. Any other error may be the
            // answer that got lost, not the command.
            if case .authenticationRequired = error { throw CommandNotSent(error) }
            throw error
        }
        switch reply {
        case .result:
            // Success is a result dictionary (usually with `message`) [source].
            return RunnerResult(ok: true, error: nil)
        case .failure(let code, let message):
            let text = "\(message) (\(method) error \(code))"
            let lowered = message.lowercased()
            // The words alone are not enough: a refusal can mention a lock as one of several
            // reasons ("... or the device may be locked"), or contain them in "blocked". Taken
            // for a lock, it cost no step and no failure, and the same command was sent for ten
            // minutes. A runner that cannot say whether the phone is locked is believed.
            if LoopCtrlAPI.lockedRefusalWords.contains(where: lowered.contains), (try? await lockState()) != .unlocked {
                return .deviceLocked(text)
            }
            // The wording of a launch of a missing app was not seen from this runner; only a
            // message that says so is read that way.
            if case .launchApp = command, lowered.contains("not installed") {
                return .notInstalled(text)
            }
            // The runner stopped waiting for its own gesture or typing: it may go on.
            if LoopCtrlAPI.timeoutWords.contains(where: lowered.contains) {
                return .unanswered(text)
            }
            return RunnerResult(ok: false, error: text)
        }
    }

    /// The JSON-RPC method and params for a command (RUNNER.md 3.1), and extra HTTP timeout.
    /// `nil` for a key of the keyboard: this runner can only tap a point, whatever is there by now.
    static func request(for command: RunnerCommand, launch: LaunchStrategy) -> (String, [String: JSONValue], TimeInterval)? {
        typealias M = LoopCtrlAPI.Method
        typealias P = LoopCtrlAPI.Param
        switch command {
        case .tap(let x, let y):
            return (M.tap, [P.x: .number(x), P.y: .number(y)], 0)
        case .longPress(let x, let y, let durationMs):
            return (M.longPress, [P.x: .number(x), P.y: .number(y), P.duration: LoopCtrlAPI.durationValue(milliseconds: durationMs)], Double(durationMs) / 1_000)
        case .swipe(let from, let to, let durationMs):
            return (M.drag, [
                P.fromX: .number(from.x), P.fromY: .number(from.y),
                P.toX: .number(to.x), P.toY: .number(to.y),
                P.duration: LoopCtrlAPI.durationValue(milliseconds: durationMs),
            ], Double(durationMs) / 1_000)
        case .typeText(let text):
            return (M.type, [P.text: .string(text)], 0)
        case .pressKey(let key):
            switch LoopCtrlAPI.command(for: key) {
            case .method(let method, let params):
                return (method, params, 0)
            }
        case .launchApp(let bundleID):
            return (launch == .launchApp ? M.launchApp : M.activateApp, [P.bundleID: .string(bundleID)], 0)
        case .openUrl(let url):
            return (M.openURL, [P.url: .string(url)], 0)
        case .wait(let ms):
            return (M.wait, [P.duration: LoopCtrlAPI.durationValue(milliseconds: ms)], Double(ms) / 1_000)
        case .touchKey:
            return nil
        }
    }

    // MARK: - Decoding helpers

    private static func dimension(_ object: [String: JSONValue], _ key: String, fallback: String, notes: inout [String]) -> UInt32? {
        if let n = object[key]?.numberValue, n > 0, n < Double(UInt32.max) { return UInt32(n) }
        if let n = object[fallback]?.numberValue, n > 0, n < Double(UInt32.max) {
            notes.append("screenshot: no '\(key)'; used '\(fallback)' as pixels")
            return UInt32(n)
        }
        return nil
    }

    private static func sniffImageType(_ data: Data) -> String? {
        let head = [UInt8](data.prefix(4))
        if head.starts(with: [0xFF, 0xD8]) { return "image/jpeg" }
        if head.starts(with: [0x89, 0x50, 0x4E, 0x47]) { return "image/png" }
        return nil
    }

    /// A short rendering of an unexpected value for error messages.
    private static func short(_ value: JSONValue) -> String {
        let text = (try? value.encoded()).map { String(decoding: $0, as: UTF8.self) } ?? value.typeName
        return text.count > 80 ? String(text.prefix(80)) + "…" : text
    }
}
