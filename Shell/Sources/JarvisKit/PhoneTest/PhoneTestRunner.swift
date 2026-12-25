import Foundation
import JarvisCore
import Synchronization

/// The page Safari shows in the phone test: nothing on it does anything.
public enum PhoneTestPage {
    static let title = "Jarvis phone test"

    public static let html = """
    <!doctype html>
    <html lang="en"><head><meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>\(title)</title>
    <style>body { font: 20px -apple-system, sans-serif; margin: 24px; min-height: 90vh; } h1 { font-size: 22px; }</style></head>
    <body><h1>\(title)</h1><p>This page is empty on purpose. You can close it when the test is done.</p></body></html>
    """
}

/// The runner, as far as the phone test may use it.
///
/// A test that taps by itself for a quarter of an hour must not be able to touch anything that
/// matters. So the steps never hold the runner: they hold this, and it can do only what is
/// written here. It opens Settings, Jarvis, the test's own page in Safari and the Home Screen.
/// It touches and types on Jarvis's own test page, in the search field of Settings (which it must
/// have seen just before) and on the test's own page in Safari (the same). The only texts it types
/// are `sentence` and the deleting of it. Every touch names the app it is meant for, and the
/// runner refuses it when another one is in front.
///
/// What it reads stays inside: a `Look` holds counts, times and yes or no.
public final class PhoneTestRunner: Sendable {
    static let settings = "com.apple.Preferences"
    static let safari = "com.apple.mobilesafari"
    /// Forty characters: capitals, figures, a comma, a full stop, double letters.
    public static let sentence = "Jarvis types 40 characters, all of them."

    enum Place: String, Sendable {
        case jarvis, settings
        /// The test's own page in Safari.
        case page
        case home
        /// One of iOS's own questions is up.
        case question
        /// The app in front could not be named, or it is one the test did not open.
        case other
    }

    /// How the runner found out which app is in front.
    enum NamedBy: String, Sendable {
        /// The app it opened itself is still in front.
        case opened
        /// The test framework named it.
        case framework
        /// It tried the apps it knows one after the other.
        case knownApps
        case unknown

        var word: PhoneTestWord {
            switch self {
            case .opened: "opened"
            case .framework: "framework"
            case .knownApps: "known_apps"
            case .unknown: "unknown"
            }
        }
    }

    /// One reading of the screen, in numbers.
    struct Look: Sendable, Equatable {
        var place: Place
        var milliseconds: Double
        /// Counts the looks.
        var number = 0
        var elements = 0
        var depth = 0
        /// Of every label, value and placeholder.
        var characters = 0
        var width = 0.0
        var height = 0.0
        var keyboard = false
        var isLocked = false
        /// The tree was too deep and was cut.
        var isCut = false
        /// A notification banner covers a part of it.
        var banner = false
        var namedBy: NamedBy?
        var signals: Signals?
        /// Settings has its search field on the screen.
        var hasSearchField = false
        /// How the text in that field differs from `sentence`.
        var typed: Typed?
        /// The highest number of the test's Live Activity on the screen, and the element that
        /// shows it: what it is and where.
        var activityNumber: Int?
        var activityRole: PhoneTestWord?
        var activityFrame: Rect?
        /// The deepest level of the test's own deep page that was read.
        var level: Int?
        /// The requests the tree came in, when one was not enough, and the levels of each.
        var requests: Int?
        var levels: Int?
        /// What the runner says about itself.
        var facts: RunnerFacts?

        /// The milliseconds of processor time one look has cost the runner since `earlier`, with
        /// what it did in between. iOS limits them like Jarvis's.
        func cost(since earlier: Look) -> Double? {
            guard number > earlier.number, let before = earlier.facts?.processorMs, let after = facts?.processorMs, after >= before else { return nil }
            return Double(after - before) / Double(number - earlier.number)
        }
    }

    /// The two signals the runner judges the lock by (`LockSignals`).
    struct Signals: Sendable, Equatable {
        /// iOS's notification says locked.
        var notification: Bool?
        /// The lock screen is there.
        var lockScreen: Bool?
    }

    /// What became of `sentence`.
    struct Typed: Sendable, Equatable {
        /// Characters that did not arrive.
        var missing: Int
        /// Characters that are there and should not be.
        var extra: Int

        /// Compared character by character in order (the longest common part).
        init(_ text: String) {
            let wanted = Array(PhoneTestRunner.sentence), got = Array(text.prefix(400))
            var row = [Int](repeating: 0, count: got.count + 1)
            for a in wanted {
                var diagonal = 0
                for (j, b) in got.enumerated() {
                    let above = row[j + 1]
                    row[j + 1] = a == b ? diagonal + 1 : max(above, row[j])
                    diagonal = above
                }
            }
            missing = wanted.count - row[got.count]
            extra = got.count - row[got.count]
        }
    }

    /// What a touch came to.
    enum Touch: Sendable, Equatable {
        case done(milliseconds: Double)
        /// The runner did not send it, because something else was on top.
        case heldBack(milliseconds: Double)
    }

    /// What Apple's test framework does not have on this iPhone, of the private ways the runner
    /// uses it. The runner says each once (App/RunnerXCUITest: `XCTestHabits`,
    /// `XCUITestPhoneRunner`), in a sentence that begins like this.
    enum Lack: String, Sendable, CaseIterable {
        /// It may answer an alert.
        case alertSwitch = "XCTest may answer an alert by itself"
        /// It waits until nothing moves.
        case idleSwitch = "XCTest waits for apps to be idle"
        /// A question about an element is not given up after ten seconds.
        case answerLimit = "a question about an element can take 30 s"
        /// A tree is asked for as a whole, and without a time limit.
        case directTree = "the direct request for a tree is not used"
        /// It is asked for in parts, but an app that hangs may hold the runner for longer.
        case treeLimit = "the time limit for a tree may not hold"

        var word: PhoneTestWord {
            switch self {
            case .alertSwitch: "lacks_alert_switch"
            case .idleSwitch: "lacks_idle_switch"
            case .answerLimit: "lacks_answer_limit"
            case .directTree: "lacks_direct_tree"
            case .treeLimit: "lacks_tree_limit"
            }
        }
    }

    /// How the connection did so far.
    struct Contact: Sendable, Equatable {
        var lacks: Set<Lack> = []
        var losses = 0
        var firstMs: UInt64?
        var lastMs: UInt64?
        /// Up to the last end of Jarvis.
        var earlierMinutes = 0.0
        /// It said that iOS no longer lets it see the screen and tap, and has not seen it since.
        var permissionGone = false

        var minutes: Double {
            guard let firstMs, let lastMs, lastMs >= firstMs else { return earlierMinutes }
            return max(earlierMinutes, Double(lastMs - firstMs) / 60_000)
        }
    }

    private struct State {
        var contact = Contact()
        var looks = 0
        var answersNow = false
        /// Where the search field of Settings was in the last look.
        var searchField: Rect?
        /// Where the page was in the last look.
        var page: Rect?
    }

    private let runner: any PhoneRunner
    private let own: String
    private let clock: any PhoneTestClock
    private let hangUp: @Sendable () async -> Void
    private let state = Mutex(State())

    /// - `own`: the bundle id of this Jarvis, a fact of its own package.
    /// - `hangUp`: closes the connection; the next call opens a new one.
    public init(_ runner: any PhoneRunner, own: String, clock: any PhoneTestClock = PhoneTestSystemClock(),
                hangUp: @escaping @Sendable () async -> Void) {
        self.runner = runner
        self.own = own
        self.clock = clock
        self.hangUp = hangUp
    }

    var contact: Contact { state.withLock { $0.contact } }

    /// Counts on from an earlier start of Jarvis (the clock is the iPhone's own).
    func goOn(losses: Int, minutes: Double) {
        let now = clock.nowMs()
        state.withLock { s in
            s.contact.losses = losses
            s.contact.earlierMinutes = minutes
            s.contact.firstMs = minutes > 0 ? now &- min(now, UInt64(minutes * 60_000)) : nil
        }
    }

    // MARK: - Questions

    /// Whether it answers now, and how long the answer took. A runner nobody has used for a while
    /// looks at the screen before it answers this, so that iOS having taken its permission away
    /// shows (`AutomationPermission.prove`); the question about the lock says nothing about that.
    func answers() async -> Double? { try? await ask() }

    /// Whether it still works, asked as `answers` does; `nil`: it does.
    func trouble() async -> PhoneTestProblem? {
        do throws(PhoneTestProblem) {
            _ = try await ask()
            return nil
        } catch {
            return error
        }
    }

    private func ask() async throws(PhoneTestProblem) -> Double {
        try await timed { _ = try await $0.frontBundleId() }.milliseconds
    }

    /// The time for a new connection and one question over it.
    func connect() async throws(PhoneTestProblem) -> Double {
        await hangUp()
        return try await ask()
    }

    func lockState() async throws(PhoneTestProblem) -> DeviceLockState {
        try await timed { try await $0.lockState() }.value
    }

    func look() async throws(PhoneTestProblem) -> Look {
        let (seen, milliseconds) = try await timed { try await $0.snapshot(includeScreenshot: false) }
        let lacks = Lack.allCases.filter { lack in seen.notes.contains { $0.hasPrefix(lack.rawValue) } }
        let number = state.withLock { s in
            s.contact.permissionGone = false
            s.contact.lacks.formUnion(lacks)
            s.looks += 1
            return s.looks
        }
        guard let root = seen.root else { throw .failed }
        let place = place(of: seen, root)
        var look = Look(place: place, milliseconds: milliseconds, number: number)
        look.width = seen.screenSize.width
        look.height = seen.screenSize.height
        look.keyboard = seen.keyboardVisible
        look.isLocked = seen.deviceLocked
        look.isCut = seen.treeCut
        read(notes: seen.notes, into: &look)
        var fields: [UiNode] = []
        var pages: [Rect] = []
        var stack: [(node: UiNode, depth: Int)] = [(root, 1)]
        while let (node, depth) = stack.popLast() {
            look.elements += 1
            look.depth = max(look.depth, depth)
            for text in [node.label, node.value, node.placeholder] { look.characters += text?.count ?? 0 }
            if case .searchField = node.role { fields.append(node) }
            if case .webView = node.role { pages.append(node.frame) }
            if place == .jarvis, let level = PhoneTestPad.namedLevels.last(where: { PhoneTestPad.levelText($0) == node.label }) {
                look.level = max(look.level ?? level, level)
            }
            if place == .home, let number = Self.activityNumber(in: node.label) ?? Self.activityNumber(in: node.value) {
                if number >= look.activityNumber ?? number { (look.activityRole, look.activityFrame) = (Self.word(node.role), node.frame) }
                look.activityNumber = max(look.activityNumber ?? number, number)
            }
            for child in node.children { stack.append((child, depth + 1)) }
        }
        // More than one search field is not the first page of Settings.
        let field = place == .settings && fields.count == 1 ? fields[0] : nil
        look.hasSearchField = field.map { Self.canBeTouched($0.frame, in: seen.screenSize) } ?? false
        if let field, look.hasSearchField {
            let text = field.value ?? ""
            // An empty field reports its placeholder as its value.
            look.typed = Typed(text == field.placeholder || text == field.label ? "" : text)
        }
        state.withLock { s in
            s.searchField = look.hasSearchField ? field?.frame : nil
            s.page = place == .page ? pages.first { Self.canBeTouched($0, in: seen.screenSize) } : nil
        }
        return look
    }

    // MARK: - Opening

    func openJarvis() async throws(PhoneTestProblem) -> Double { try await send(.launchApp(bundleId: own)) }

    func openSettings() async throws(PhoneTestProblem) -> Double { try await send(.launchApp(bundleId: Self.settings)) }

    /// `address`: this iPhone's own (`PhoneTestPorts.page`); any other is refused.
    func openPage(_ address: URL) async throws(PhoneTestProblem) -> Double {
        guard address.scheme == "http", address.host() == "127.0.0.1" else { throw .refused }
        return try await send(.openUrl(url: address.absoluteString))
    }

    func goHome() async throws(PhoneTestProblem) -> Double { try await send(.pressKey(key: .home)) }

    // MARK: - Touching and typing

    /// A point on Jarvis's own test page, in points of the screen.
    func touchJarvis(x: Double, y: Double) async throws(PhoneTestProblem) -> Touch {
        try await touch(x: x, y: y, on: own)
    }

    func typeInJarvis() async throws(PhoneTestProblem) -> Double {
        try await send(.typeText(text: Self.sentence), on: own)
    }

    /// The search field of Settings, where the last look saw it.
    func touchSearchField() async throws(PhoneTestProblem) -> Touch {
        guard let field = state.withLock({ $0.searchField }) else { throw .notThere }
        return try await touch(field, on: Self.settings)
    }

    /// Types into it. The last look must have shown it.
    func typeInSearchField() async throws(PhoneTestProblem) -> Double {
        guard state.withLock({ $0.searchField }) != nil else { throw .notThere }
        return try await send(.typeText(text: Self.sentence), on: Self.settings)
    }

    /// Leaves the field as empty as it was.
    func emptySearchField() async throws(PhoneTestProblem) -> Double {
        guard state.withLock({ $0.searchField }) != nil else { throw .notThere }
        // `XCUIKeyboardKey.delete` is this character.
        return try await send(.typeText(text: String(repeating: "\u{8}", count: Self.sentence.count)), on: Self.settings)
    }

    /// The middle of the test's own page, after a look that shows that it is in front.
    func touchPage() async throws(PhoneTestProblem) -> (look: Look, touch: Touch) {
        let look = try await look()
        guard let page = state.withLock({ $0.page }) else { throw .notThere }
        return (look, try await touch(page, on: Self.safari))
    }

    // MARK: - Inside

    private func touch(_ frame: Rect, on app: String) async throws(PhoneTestProblem) -> Touch {
        try await touch(x: frame.x + frame.width / 2, y: frame.y + frame.height / 2, on: app)
    }

    private func touch(x: Double, y: Double, on app: String) async throws(PhoneTestProblem) -> Touch {
        let (result, milliseconds) = try await timed {
            try await $0.perform(.tap(x: x, y: y), expect: CommandExpect(bundleId: app))
        }
        if result.ok { return .done(milliseconds: milliseconds) }
        // A banner that stays until it is swiped away is held back for as well.
        if [.stale, .bannerStays].contains(result.failure) { return .heldBack(milliseconds: milliseconds) }
        throw refusal(result)
    }

    /// A command other than a touch; returns how long it took, in milliseconds.
    private func send(_ command: RunnerCommand, on app: String? = nil) async throws(PhoneTestProblem) -> Double {
        let (result, milliseconds) = try await timed {
            try await $0.perform(command, expect: app.map { CommandExpect(bundleId: $0) })
        }
        guard result.ok else { throw result.failure == .stale ? .notThere : refusal(result) }
        return milliseconds
    }

    /// What the runner says when iOS no longer lets it see or tap: its one sentence that is
    /// understood here, as `RunnerReadiness` does.
    private static let gone = AutomationPermission.Missing().description

    private func refusal(_ result: RunnerResult) -> PhoneTestProblem {
        guard result.error == Self.gone else { return result.failure == .unanswered ? .tookTooLong : .refused }
        state.withLock { $0.contact.permissionGone = true }
        return .permissionGone
    }

    /// Makes one call, times it, and keeps count of the connection.
    private func timed<T: Sendable>(
        _ call: @Sendable (any PhoneRunner) async throws -> T
    ) async throws(PhoneTestProblem) -> (value: T, milliseconds: Double) {
        let began = clock.nowMs()
        do {
            let value = try await call(runner)
            let now = clock.nowMs()
            state.withLock { s in
                s.answersNow = true
                if s.contact.firstMs == nil { s.contact.firstMs = now }
                s.contact.lastMs = now
            }
            return (value, Double(now &- min(began, now)))
        } catch {
            let problem = Self.problem(error)
            state.withLock { s in
                s.searchField = nil
                s.page = nil
                if problem == .permissionGone { s.contact.permissionGone = true }
                guard problem == .noRunner || problem == .tookTooLong else { return }
                if s.answersNow { s.contact.losses += 1 }
                s.answersNow = false
            }
            throw problem
        }
    }

    /// The error without its words: they can quote the screen.
    private static func problem(_ error: any Error) -> PhoneTestProblem {
        if error is CancellationError { return .stopped }
        // A command that never left Jarvis says so around the reason.
        return switch ((error as? CommandNotSent)?.underlying ?? error) as? JarvisRunnerError {
        case .notProvisioned, .unreachable, .turnedAway, .unauthenticated: .noRunner
        case .timedOut, .busy: .tookTooLong
        case .runnerFailed(let why): why == gone ? .permissionGone : .refused
        case .protocolError, nil: .failed
        }
    }

    private func place(of seen: RunnerObservation, _ root: UiNode) -> Place {
        func has(_ id: String) -> Bool {
            seen.appBundleId.trimmingCharacters(in: .whitespaces).caseInsensitiveCompare(id) == .orderedSame
        }
        if has(own) { return .jarvis }
        if has(Self.settings) { return .settings }
        if has(Self.safari) { return Self.showsPage(root) ? .page : .other }
        if TopLayer.isSpringBoard(seen.appBundleId), !seen.deviceLocked { return Self.showsQuestion(root) ? .question : .home }
        return .other
    }

    /// The page's heading is inside a web page (a tab's name is not).
    private static func showsPage(_ root: UiNode) -> Bool {
        var stack: [(node: UiNode, inside: Bool)] = [(root, false)]
        while let (node, inside) = stack.popLast() {
            if inside, node.label == PhoneTestPage.title { return true }
            let within: Bool = if case .webView = node.role { true } else { inside }
            for child in node.children { stack.append((child, within)) }
        }
        return false
    }

    private static func showsQuestion(_ root: UiNode) -> Bool {
        var stack = [root]
        while let node = stack.popLast() {
            if case .alert = node.role { return true }
            stack.append(contentsOf: node.children)
        }
        return false
    }

    private static func canBeTouched(_ frame: Rect, in screen: Size) -> Bool {
        frame.width >= 20 && frame.height >= 10 && frame.x >= 0 && frame.y >= 0
            && frame.x + frame.width / 2 < screen.width && frame.y + frame.height / 2 < screen.height
    }

    /// The runner's notes are sentences, some with the name of the app in front. Only what is
    /// known here is taken from them, as yes or no.
    private func read(notes: [String], into look: inout Look) {
        for note in notes {
            if let named = Self.namedBy(note) { look.namedBy = named }
            if let signals = Self.signals(note) { look.signals = signals }
            if note.hasPrefix(Self.bannerNote) { look.banner = true }
            if let facts = RunnerFacts(note: note) { look.facts = facts }
            if let (requests, levels) = Self.requests(note) { (look.requests, look.levels) = (requests, levels) }
        }
    }

    static let requestsNote = ("the tree came in ", " requests of ", " levels")

    static func requests(_ note: String) -> (requests: Int, levels: Int)? {
        let (start, middle, end) = requestsNote
        guard note.hasPrefix(start), note.hasSuffix(end), let between = note.range(of: middle) else { return nil }
        let from = note.index(note.startIndex, offsetBy: start.count), to = note.index(note.endIndex, offsetBy: -end.count)
        guard from <= between.lowerBound, between.upperBound <= to, let requests = Int(note[from..<between.lowerBound]),
              let levels = Int(note[between.upperBound..<to]), (1...9_999).contains(requests), (1...9_999).contains(levels) else { return nil }
        return (requests, levels)
    }

    static let bannerNote = "a notification banner (SpringBoard's) is up"

    static func namedBy(_ note: String) -> NamedBy? {
        let start = "front app: "
        guard note.hasPrefix(start) else { return nil }
        let text = note.dropFirst(start.count)
        if text.hasPrefix("the last launched app") { return .opened }
        if text.contains("the known apps") { return .knownApps }
        if text.hasPrefix("private path (") { return .framework }
        return .unknown
    }

    static func signals(_ note: String) -> Signals? {
        guard note.hasPrefix("lock signals: ") else { return nil }
        func answer(after name: String) -> Bool? {
            guard let range = note.range(of: name) else { return nil }
            let rest = note[range.upperBound...]
            return rest.hasPrefix("true") ? true : rest.hasPrefix("false") ? false : nil
        }
        return Signals(notification: answer(after: "lockstate)="), lockScreen: answer(after: "lock screen="))
    }

    private static func word(_ role: Role) -> PhoneTestWord {
        switch role {
        case .button: "button"
        case .staticText: "static_text"
        case .image: "image"
        case .other: "other"
        default: "another_role"
        }
    }

    /// The run of the test's Live Activity. Under this name, and no other, the activity's small
    /// form lets the runner read the number (App/JarvisActivity/RunLiveActivity.swift).
    public static let activityRun = "phone-test"
    /// What it can be read as there, for step `number`.
    public static func activityText(_ number: Int) -> String { "Test \(number)" }

    /// The number in a label that holds `activityText`.
    static func activityNumber(in text: String?) -> Int? {
        guard let text, let range = text.range(of: "Test ") else { return nil }
        let digits = text[range.upperBound...].prefix { $0.isASCII && $0.isNumber }
        return digits.count <= 4 ? Int(digits) : nil
    }
}
