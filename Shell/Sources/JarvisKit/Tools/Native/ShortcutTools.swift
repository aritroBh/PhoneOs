import Foundation
import JarvisCore
import Synchronization

/// How a Shortcut's run ended, as Shortcuts told it.
public enum ShortcutAnswer: Sendable, Equatable {
    /// It ran; `text` is what it returned.
    case ran(text: String)
    case cancelled
    case failed(reason: String)
}

/// Waits for the links with which Shortcuts answers.
///
/// Jarvis hands Shortcuts three return links in its own URL scheme, each with a random token
/// made for that one run. A link counts only while that run waits, and once: an unknown, used
/// or late token is ignored. Whatever a link says is data: it can neither start a task nor
/// answer a question. This is the only kind of link the app takes in.
///
/// What this cannot prevent: iOS lets another app claim the same scheme, and then either app
/// may be given the link. Such an app could read one answer and send a false one while that
/// run waits. (A link only Jarvis can receive needs a web domain and a paid entitlement.)
public final class ShortcutReturns: Sendable {
    /// Jarvis's URL scheme (`CFBundleURLTypes` in project.yml).
    public static let scheme = "jarvis-return"
    static let host = "shortcut"

    enum Outcome: String, CaseIterable {
        case ran, cancelled, failed
    }

    private struct Waiting {
        var continuation: CheckedContinuation<ShortcutAnswer?, Never>?
        /// An answer that came before anyone waited for it.
        var early: ShortcutAnswer?
    }

    private let waiting = Mutex<[String: Waiting]>([:])

    public init() {}

    /// A new token for one run: 256 random bits.
    func begin() -> String {
        var generator = SystemRandomNumberGenerator()
        let token = (0..<4).map { _ in
            let part = String(generator.next() as UInt64, radix: 16)
            return String(repeating: "0", count: 16 - part.count) + part
        }.joined()
        waiting.withLock { $0[token] = Waiting() }
        return token
    }

    /// The link Shortcuts opens for `outcome`.
    static func link(_ token: String, _ outcome: Outcome) -> String {
        "\(scheme)://\(host)/\(token)/\(outcome.rawValue)"
    }

    /// The answer to the run of `token`, or `nil` when `limit` passes or the caller is
    /// cancelled first. The token is worth nothing afterwards.
    func answer(for token: String, within limit: Duration) async -> ShortcutAnswer? {
        let timer = Task { [weak self] in
            guard (try? await Task.sleep(for: limit)) != nil else { return }
            self?.giveUp(token)
        }
        defer { timer.cancel() }
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let now: ShortcutAnswer?? = waiting.withLock { all in
                    guard let entry = all[token] else { return .some(nil) }
                    if let early = entry.early {
                        all[token] = nil
                        return early
                    }
                    if Task.isCancelled || limit <= .zero {
                        all[token] = nil
                        return .some(nil)
                    }
                    all[token]?.continuation = continuation
                    return nil
                }
                if let now { continuation.resume(returning: now) }
            }
        } onCancel: {
            giveUp(token)
        }
    }

    /// Ends the wait for `token` without an answer: the time is up, or the task was stopped.
    /// Either may come before the wait has looked, so an answer that is there already stays
    /// for it.
    private func giveUp(_ token: String) {
        let continuation = waiting.withLock { all -> CheckedContinuation<ShortcutAnswer?, Never>? in
            guard all[token]?.early == nil else { return nil }
            return all.removeValue(forKey: token)?.continuation
        }
        continuation?.resume(returning: nil)
    }

    /// Ends the run of `token`: nothing was opened, so nobody waits for its answer.
    func forget(_ token: String) {
        waiting.withLock { $0.removeValue(forKey: token)?.continuation }?.resume(returning: nil)
    }

    /// Takes in a link iOS handed to the app. `true` when a run waited for it.
    @discardableResult
    public func receive(_ url: URL) -> Bool {
        guard let (token, answer) = Self.read(url) else { return false }
        let continuation: CheckedContinuation<ShortcutAnswer?, Never>?? = waiting.withLock { all in
            guard let entry = all[token], entry.early == nil else { return nil }
            guard let continuation = entry.continuation else {
                all[token]?.early = answer
                return .some(nil)
            }
            all[token] = nil
            return continuation
        }
        guard let continuation else { return false }
        continuation?.resume(returning: answer)
        return true
    }

    /// Longest answer read from a link; the core shows the model less.
    static let maxAnswer = 4_000

    /// The token and the answer of a return link; `nil` for any other link.
    static func read(_ url: URL) -> (token: String, answer: ShortcutAnswer)? {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme?.lowercased() == scheme, parts.host == host,
              parts.user == nil, parts.password == nil, parts.port == nil, parts.fragment == nil else { return nil }
        let path = parts.path.split(separator: "/", omittingEmptySubsequences: false)
        guard path.count == 3, path[0].isEmpty, path[1].count == 64, path[1].utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }),
              let outcome = Outcome(rawValue: String(path[2])) else { return nil }
        func value(_ name: String) -> String {
            // Shortcuts writes spaces as `%20`; a plus is a plus.
            String((parts.queryItems?.first { $0.name == name }?.value ?? "").prefix(maxAnswer))
        }
        let answer: ShortcutAnswer = switch outcome {
        case .ran: .ran(text: value("result"))
        case .cancelled: .cancelled
        case .failed: .failed(reason: value("errorMessage"))
        }
        return (String(path[1]), answer)
    }
}

/// Runs a listed Shortcut and waits for its answer.
public struct ShortcutRunner: Sendable {
    let returns: ShortcutReturns
    /// Tried in order: the app itself (while it is in front), then the runner.
    let openers: [any LinkOpener]
    /// For the opening and the answer together. The driver gives a tool 30 seconds in all; this
    /// ends first, with a reason.
    let limit: Duration

    public static let defaultLimit: Duration = .seconds(25)

    public init(returns: ShortcutReturns, openers: [any LinkOpener], limit: Duration = defaultLimit) {
        self.returns = returns
        self.openers = openers
        self.limit = limit
    }

    /// Longest text handed to a Shortcut.
    static let maxInput = 4_000

    /// The link that runs `name` and names where Shortcuts answers.
    static func link(name: String, text: String?, token: String) -> URL? {
        var query = ["name=\(encoded(name))"]
        if let text { query += ["input=text", "text=\(encoded(text))"] }
        query += [
            "x-success=\(encoded(ShortcutReturns.link(token, .ran)))",
            "x-cancel=\(encoded(ShortcutReturns.link(token, .cancelled)))",
            "x-error=\(encoded(ShortcutReturns.link(token, .failed)))",
        ]
        return URL(string: "shortcuts://x-callback-url/run-shortcut?" + query.joined(separator: "&"))
    }

    /// Everything but unreserved characters is escaped, so no name or text can add a
    /// parameter (`&`, `=`) or change one (`+`, `%`, `#`).
    private static func encoded(_ text: String) -> String {
        let plain = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
        return text.addingPercentEncoding(withAllowedCharacters: plain) ?? ""
    }

    /// How a run went: Shortcuts' answer, or why there is none.
    public enum Ending: Sendable, Equatable {
        case answered(ShortcutAnswer)
        /// Shortcuts was never opened: nothing ran.
        case notOpened(reason: String)
        /// It was opened, or may have been, and did not answer in time: it may have run, or be
        /// running still.
        case noAnswer
    }

    public func run(_ shortcut: ListedShortcut, text: String?) async -> Ending {
        let end = ContinuousClock.now.advanced(by: limit)
        let token = returns.begin()
        guard let url = Self.link(name: shortcut.name, text: text, token: token) else {
            returns.forget(token)
            return .notOpened(reason: "its name cannot be written in a link")
        }
        var reasons: [String] = []
        for opener in openers {
            switch await opener.open(url) {
            // Also when nobody can say whether it was opened: then its answer tells, and another
            // opener could start it a second time.
            case .opened, .unclear:
                let left = max(.zero, ContinuousClock.now.duration(to: end))
                guard let answer = await returns.answer(for: token, within: left) else { return .noAnswer }
                return .answered(answer)
            case .refused(let why):
                reasons.append(why)
            }
        }
        returns.forget(token)
        return .notOpened(reason: reasons.isEmpty ? "nothing on this phone can open it" : reasons.joined(separator: "; "))
    }
}

/// The runner as a way to open a link while Jarvis is behind another app.
struct RunnerLinkOpener: LinkOpener {
    let runner: any PhoneRunner

    /// Refused only when nothing can have been opened. A runner that does not answer in time may
    /// open the link all the same, and one that says "locked" may have opened it before.
    func open(_ url: URL) async -> LinkOpening {
        do {
            let result = try await runner.perform(.openUrl(url: url.absoluteString))
            if result.ok { return .opened }
            let why = "the runner did not open it: \(result.error ?? "no reason given")"
            switch result.failure {
            case .deviceLocked, .unanswered: return .unclear(why)
            case .stale, .bannerStays, .notInstalled, .other, nil: return .refused(why)
            }
        } catch let error where error is CommandNotSent || error is CommandOutdated {
            return .refused("the runner did not open it: \(error)")
        } catch {
            return .unclear("the runner did not say whether it opened it: \(error)")
        }
    }
}

extension ToolSpec {
    /// This tool as a task of `origin` gets it. A Shortcut can do anything, open a door too, and a
    /// call of it need not hold one word that would show whose request it is. So a task that was
    /// only heard, or came from a paired device, and a workflow that a voice started ask before
    /// every run, on the phone, also where the owner switched "Ask me every time" off. The owner's
    /// list is not touched: a run whose entry is not the one on the list is refused
    /// (`NativeToolkit.ownersRefusal`).
    func offered(toTaskOf origin: TaskOrigin) -> ToolSpec {
        guard tier == .shortcut, !origin.isOwnersRequest else { return self }
        var asking = self
        asking.alwaysAsk = true
        return asking
    }
}

/// The tools of the owner's list: one per Shortcut, so each has its own first use, its own
/// "ask every time" and its own place in the core's flow rule.
struct ShortcutTools {
    let runner: ShortcutRunner

    static func toolName(_ shortcut: ListedShortcut) -> String { shortcutToolPrefix() + shortcut.name }

    static func spec(_ shortcut: ListedShortcut) -> ToolSpec {
        let purpose = PlainText.line(shortcut.purpose, max: ListedShortcut.maxPurpose)
        return ToolSpecs.spec(
            name: toolName(shortcut),
            description: purpose.isEmpty ? "Runs the owner's Shortcut of this name." : purpose,
            params: shortcut.takesText ? [ToolSpecs.param("text", .string, required: false, "The text it works with.")] : [],
            tier: .shortcut,
            app: NativeToolSpecs.shortcutsApp,
            alwaysAsk: shortcut.asksEveryTime,
            keywords: ["shortcut"]
        )
    }

    func run(_ shortcut: ListedShortcut, _ arguments: NativeArguments) async throws -> String {
        let text = shortcut.takesText ? try arguments.text("text", max: ShortcutRunner.maxInput) : nil
        let name = "The Shortcut “\(PlainText.line(shortcut.name, max: ListedShortcut.maxName))”"
        switch await runner.run(shortcut, text: text) {
        case .answered(.ran(let answer)):
            let said = PlainText.line(answer, max: 800)
            return "\(name) ran\(text == nil ? "" : " with your text")." + (said.isEmpty ? " It gave no answer." : " Its answer: \(said)")
        case .answered(.cancelled):
            throw ToolError.failed("\(name) was cancelled before it ended. What it did until then stays.")
        case .answered(.failed(let reason)):
            let why = PlainText.line(reason, max: 300)
            throw ToolError.failed("\(name) stopped with an error\(why.isEmpty ? "" : ": \(why)"). What it did until then stays.")
        case .notOpened(let reason):
            throw ToolError.failed("\(name) did not run: \(PlainText.line(reason, max: 300)).")
        case .noAnswer:
            throw ToolError.unanswered("\(name) has not answered within \(runner.limit.components.seconds) seconds. It may have run or be running still; do not start it again before looking whether it did.")
        }
    }
}
