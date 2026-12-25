import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

@Suite("Shortcuts: the link out and the link back", .timeLimit(.minutes(1)))
struct ShortcutLinkTests {
    @Test("nothing in a name or a text can change the link")
    func linkOut() throws {
        let nasty = "Pay & log=1+1 100% #ok ?x=y / “é” 👍\n&x-success=evil://"
        let url = try #require(ShortcutRunner.link(name: nasty, text: nasty, token: "abc"))
        let parts = try #require(URLComponents(url: url, resolvingAgainstBaseURL: false))
        #expect(parts.scheme == "shortcuts" && parts.host == "x-callback-url" && parts.path == "/run-shortcut")
        let items = try #require(parts.queryItems)
        #expect(items.map(\.name) == ["name", "input", "text", "x-success", "x-cancel", "x-error"])
        #expect(items[0].value == nasty && items[1].value == "text" && items[2].value == nasty)
        #expect(items[3].value == "jarvis-return://shortcut/abc/ran")
        #expect(items[4].value == "jarvis-return://shortcut/abc/cancelled")
        #expect(items[5].value == "jarvis-return://shortcut/abc/failed")
        // A plus and a space must not be told apart by how a reader decodes them.
        #expect(!url.absoluteString.contains("+"))
        let plain = try #require(ShortcutRunner.link(name: "Log water", text: nil, token: "abc"))
        #expect(plain.absoluteString.hasPrefix("shortcuts://x-callback-url/run-shortcut?name=Log%20water&x-success="))
    }

    @Test("tokens are long, random and never the same")
    func tokens() {
        let returns = ShortcutReturns()
        let tokens = (0..<1_000).map { _ in returns.begin() }
        #expect(Set(tokens).count == tokens.count)
        #expect(tokens.allSatisfy { $0.count == 64 })
    }

    private func back(_ token: String, _ rest: String) -> URL { URL(string: "jarvis-return://shortcut/\(token)/\(rest)")! }

    @Test("a return link counts once, for the run that waits")
    func once() async {
        let returns = ShortcutReturns()
        let token = returns.begin()
        let other = returns.begin()
        async let answer = returns.answer(for: token, within: .seconds(20))
        #expect(returns.receive(back(token, "ran?result=250%20ml")))
        #expect(await answer == .ran(text: "250 ml"))
        // Used: the same link again, or another ending for the same run, is ignored.
        #expect(!returns.receive(back(token, "ran?result=again")))
        #expect(!returns.receive(back(token, "cancelled")))
        // The other run still waits for its own answer.
        async let second = returns.answer(for: other, within: .seconds(20))
        #expect(returns.receive(back(other, "failed?errorCode=5&errorMessage=No%20water")))
        #expect(await second == .failed(reason: "No water"))
    }

    @Test("an unknown token, a late one and a second early one are ignored")
    func ignored() async {
        let returns = ShortcutReturns()
        #expect(!returns.receive(back(String(repeating: "a", count: 64), "ran?result=x")))
        let late = returns.begin()
        #expect(await returns.answer(for: late, within: .milliseconds(5)) == nil)
        #expect(!returns.receive(back(late, "ran?result=late")))
        let forgotten = returns.begin()
        returns.forget(forgotten)
        #expect(!returns.receive(back(forgotten, "ran")))
        // The answer may come before anyone waits: the first one stands.
        let early = returns.begin()
        #expect(returns.receive(back(early, "ran?result=first")))
        #expect(!returns.receive(back(early, "ran?result=second")))
        #expect(await returns.answer(for: early, within: .seconds(20)) == .ran(text: "first"))
    }

    @Test("a caller that is cancelled stops waiting, and its token is worth nothing")
    func cancelled() async {
        let returns = ShortcutReturns()
        let token = returns.begin()
        let waiting = Task { await returns.answer(for: token, within: .seconds(50)) }
        waiting.cancel()
        #expect(await waiting.value == nil)
        #expect(!returns.receive(back(token, "ran")))
    }

    /// Nothing but the exact return link is taken in: a link into Jarvis can neither start a
    /// task nor answer a question.
    @Test("any other link into the app is nothing")
    func otherLinks() {
        let returns = ShortcutReturns()
        let token = returns.begin()
        for link in [
            "jarvis-return://task/\(token)/ran?result=x", "jarvis-return://shortcut/\(token)", "jarvis-return://shortcut/\(token)/",
            "jarvis-return://shortcut/\(token)/approve", "jarvis-return://shortcut/\(token)/ran/more", "jarvis-return://shortcut//\(token)/ran",
            "jarvis-return://user@shortcut/\(token)/ran", "jarvis-return://shortcut:80/\(token)/ran", "jarvis-return://shortcut/\(token)/ran#x",
            "jarvis://shortcut/\(token)/ran", "https://shortcut/\(token)/ran", "jarvis-return:\(token)/ran", "jarvis-return://shortcut/\(token.uppercased())x/ran",
            "jarvis-return://ask?task=Send%20money", "jarvis-return://approve", "jarvis-return://",
        ] {
            if let url = URL(string: link) { #expect(!returns.receive(url), "\(link)") }
        }
        // And the real one still counts.
        #expect(returns.receive(back(token, "ran")))
    }
}

@Suite("Shortcuts: the tools", .timeLimit(.minutes(1)))
struct ShortcutToolTests {
    private let listed = [
        ListedShortcut(name: "Log water", purpose: "Adds a glass of water to the health log."),
        ListedShortcut(name: "Say it", takesText: true, asksEveryTime: false),
    ]

    private func kit(answer: String? = "250 ml", limit: Duration = .seconds(10)) -> (InMemoryNativePhone, any ToolHost) {
        let returns = ShortcutReturns()
        let phone = InMemoryNativePhone(onOpen: { url in
            if let answer { NativeToolsDemo.answer(url, as: answer, to: returns) }
        })
        let toolkit = NativeToolkit(ports: phone.ports, alarms: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString),
                                    returns: returns, shortcutLimit: limit)
        return (phone, toolkit.host(base: ToolRegistry(), settings: ConnectionSettings(on: [.shortcuts], shortcuts: listed), runner: nil))
    }

    @Test("each listed Shortcut is its own tool, asked about every time unless switched off")
    func specs() async throws {
        let specs = await kit().1.toolSpecs()
        #expect(specs.map(\.name) == ["shortcut_run:Log water", "shortcut_run:Say it"])
        #expect(specs.map(\.alwaysAsk) == [true, false])
        #expect(specs.map(\.description) == ["Adds a glass of water to the health log.", "Runs the owner's Shortcut of this name."])
        #expect(specs[0].params.isEmpty && specs[1].params.map(\.name) == ["text"])
        for spec in specs {
            let selfContained = spec.selfContained
            #expect(spec.tier == .shortcut && spec.app == "com.apple.shortcuts" && !selfContained)
        }
    }

    @Test("running one opens Shortcuts and gives back its answer")
    func runs() async throws {
        let (phone, host) = kit()
        #expect(await host.execute(ToolCall(name: "shortcut_run:Log water", argsJson: "{}"))
            == ToolResult(ok: true, output: "The Shortcut “Log water” ran. Its answer: 250 ml", error: nil))
        #expect(phone.now.opened.count == 1)
        #expect(await host.execute(ToolCall(name: "shortcut_run:Say it", argsJson: #"{"text":"Good night"}"#)).output
            == "The Shortcut “Say it” ran with your text. Its answer: 250 ml")
        let link = try #require(phone.now.opened.last?.absoluteString)
        #expect(link.contains("name=Say%20it&input=text&text=Good%20night&"))
        // The one that takes no text is given none.
        #expect(await host.execute(ToolCall(name: "shortcut_run:Log water", argsJson: #"{"text":"x"}"#)).error == "invalid arguments: the tool has no parameter 'text'")
        #expect(phone.now.opened.count == 2)
    }

    @Test("a Shortcut that is not on the list is refused and nothing is opened")
    func notListed() async {
        let (phone, host) = kit()
        for name in ["shortcut_run:Movie night", "shortcut_run:log water", "shortcut_run:", "shortcut_run", "Log water"] {
            #expect(await host.execute(ToolCall(name: name, argsJson: "{}")).error == "unknown tool '\(name)'")
        }
        #expect(phone.now.opened.isEmpty)
    }

    @Test("how a run ended is said")
    func endings() async {
        let quiet = await kit(answer: "").1.execute(ToolCall(name: "shortcut_run:Log water", argsJson: "{}"))
        #expect(quiet.output == "The Shortcut “Log water” ran. It gave no answer.")
        #expect(!quiet.unanswered)
        let silent = await kit(answer: nil, limit: .milliseconds(5)).1.execute(ToolCall(name: "shortcut_run:Log water", argsJson: "{}"))
        #expect(silent.error == "The Shortcut “Log water” has not answered within 0 seconds. It may have run or be running still; do not start it again before looking whether it did.")
        // Nobody knows whether it ran: the core asks the owner before it starts it a second time.
        #expect(silent.unanswered)
        for (outcome, want) in [("cancelled", "was cancelled before it ended"), ("failed?errorMessage=Not%20allowed", "stopped with an error: Not allowed.")] {
            let returns = ShortcutReturns()
            let phone = InMemoryNativePhone(onOpen: { url in
                let token = url.absoluteString.components(separatedBy: "shortcut%2F")[1].prefix(64)
                returns.receive(URL(string: "jarvis-return://shortcut/\(token)/\(outcome)")!)
            })
            let runner = ShortcutTools(runner: ShortcutRunner(returns: returns, openers: [phone]))
            let arguments = NativeArguments(ToolArguments([:]), time: PhoneClock())
            await #expect { _ = try await runner.run(listed[0], arguments) } throws: { "\($0)".contains(want) }
        }
    }

    /// iOS lets an app open a link only while it is in front. Behind another app the runner
    /// opens it; with neither, the result says that nothing ran.
    @Test("from the background the runner opens it, or it is said that nothing could")
    func background() async throws {
        let returns = ShortcutReturns()
        let phone = InMemoryNativePhone()
        phone.change { $0.opening = .refused("Jarvis is not in front, and iOS lets only the app in front open a Shortcut") }
        let toolkit = NativeToolkit(ports: phone.ports, alarms: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString), returns: returns)
        let settings = ConnectionSettings(on: [.shortcuts], shortcuts: listed)
        let call = ToolCall(name: "shortcut_run:Log water", argsJson: "{}")
        let runner = LinkRunner { NativeToolsDemo.answer($0, as: "done", to: returns) }
        #expect(await toolkit.host(base: ToolRegistry(), settings: settings, runner: runner).execute(call).output == "The Shortcut “Log water” ran. Its answer: done")
        #expect(runner.opened.withLock { $0 }.count == 1)
        let alone = await toolkit.host(base: ToolRegistry(), settings: settings, runner: nil).execute(call).error
        #expect(alone == "The Shortcut “Log water” did not run: Jarvis is not in front, and iOS lets only the app in front open a Shortcut.")
        let broken = LinkRunner(works: false) { _ in }
        let both = await toolkit.host(base: ToolRegistry(), settings: settings, runner: broken).execute(call).error
        #expect(both?.hasSuffix("; the runner did not open it: no such app.") == true, "\(both ?? "")")
    }

    /// Before, each of these was "did not run", also with the Shortcut's own answer in hand: the
    /// owner, told that nothing had happened, let it run (and pay) a second time.
    @Test("a runner that cannot say whether it opened the Shortcut never makes it one that did not run")
    func unclear() async throws {
        let call = ToolCall(name: "shortcut_run:Log water", argsJson: "{}")
        let unclear: [(String, @Sendable () throws -> RunnerResult)] = [
            ("the client's time limit", { throw JarvisRunnerError.timedOut(operation: "perform", after: .seconds(18)) }),
            ("the server's time limit", { throw JarvisRunnerError.runnerFailed("act did not answer (timed out after 16.0 seconds)") }),
            ("the connection", { throw JarvisRunnerError.unreachable("the connection closed") }),
            ("the lock", { .deviceLocked("the phone locked as open_url ran") }),
            ("no answer", { .unanswered("no answer") }),
        ]
        for (what, ending) in unclear {
            for answers in [true, false] {
                let returns = ShortcutReturns()
                let runner = LinkRunner(ending: ending) { if answers { NativeToolsDemo.answer($0, as: "20 EUR sent", to: returns) } }
                let result = await host(returns, limit: .milliseconds(answers ? 5_000 : 30), runner).execute(call)
                if answers {
                    #expect(result.output == "The Shortcut “Log water” ran. Its answer: 20 EUR sent", "\(what): \(result)")
                } else {
                    #expect(!result.ok && result.unanswered && result.error?.contains("It may have run") == true, "\(what): \(result)")
                }
                #expect(runner.opened.withLock { $0 }.count == 1, "\(what)")
            }
        }
        // Only what certainly never left the phone's own side "did not run".
        for certain in [CommandNotSent(JarvisRunnerError.unreachable("no connection")), CommandOutdated()] as [any Error] {
            let result = await host(ShortcutReturns(), limit: .seconds(5), LinkRunner(ending: { throw certain }) { _ in }).execute(call)
            #expect(result.error?.contains("did not run") == true && !result.unanswered, "\(result)")
        }
    }

    /// Opening and answer share one limit, shorter than the 30 seconds the driver gives a tool.
    @Test("the time the opening takes is taken from the wait for the answer")
    func oneLimit() async throws {
        let returns = ShortcutReturns()
        // Opening takes the whole limit. An answer after that comes too late: before, the wait
        // began anew with the opening done, and the driver gave the tool up in the middle of it.
        let slow = SlowOpener(delay: .milliseconds(300)) { link in
            Task {
                try await Task.sleep(for: .milliseconds(450))
                NativeToolsDemo.answer(link, as: "late", to: returns)
            }
        }
        #expect(await ShortcutRunner(returns: returns, openers: [slow], limit: .milliseconds(300)).run(listed[0], text: nil) == .noAnswer)
        // An answer that came while it was still opening is used, however long that took.
        let answered = SlowOpener(delay: .milliseconds(300)) { NativeToolsDemo.answer($0, as: "done", to: returns) }
        #expect(await ShortcutRunner(returns: returns, openers: [answered], limit: .milliseconds(100)).run(listed[0], text: nil) == .answered(.ran(text: "done")))
    }

    /// The time can be up, or the task stopped, before the wait has looked for an answer. Of the
    /// two only the stop comes first every time, so the test uses that; both end the wait in the
    /// same way.
    @Test("an answer that is there already is not lost with the end of the wait")
    func answerAtTheEnd() async {
        let returns = ShortcutReturns()
        let token = returns.begin()
        #expect(returns.receive(Self.answer(token, "done")))
        let stopped = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await returns.answer(for: token, within: .seconds(5))
        }
        #expect(await stopped.value == .ran(text: "done"))
        // The token is worth nothing afterwards.
        #expect(!returns.receive(Self.answer(token, "again")))
        // Without an answer a stopped task does not wait for one.
        let other = returns.begin()
        let nothing = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await returns.answer(for: other, within: .seconds(60))
        }
        #expect(await nothing.value == nil)
        #expect(!returns.receive(Self.answer(other, "late")))
    }

    private static func answer(_ token: String, _ text: String) -> URL {
        URL(string: ShortcutReturns.link(token, .ran) + "?result=\(text)")!
    }

    private func host(_ returns: ShortcutReturns, limit: Duration, _ runner: any PhoneRunner) -> any ToolHost {
        let phone = InMemoryNativePhone()
        phone.change { $0.opening = .refused("Jarvis is not in front") }
        let toolkit = NativeToolkit(ports: phone.ports, alarms: URL(fileURLWithPath: "/dev/null"), returns: returns, shortcutLimit: limit)
        return toolkit.host(base: ToolRegistry(), settings: ConnectionSettings(on: [.shortcuts], shortcuts: listed), runner: runner)
    }
}

/// Opens a link and says so only after `delay`.
private struct SlowOpener: LinkOpener {
    var delay: Duration
    var onOpen: @Sendable (URL) -> Void = { _ in }

    func open(_ url: URL) async -> LinkOpening {
        onOpen(url)
        try? await Task.sleep(for: delay)
        return .opened
    }
}

/// A runner that only opens links.
private final class LinkRunner: PhoneRunner {
    let opened = Mutex<[URL]>([])
    private let works: Bool
    private let onOpen: @Sendable (URL) -> Void
    /// What it says of a link that it has opened.
    private let ending: @Sendable () throws -> RunnerResult

    init(works: Bool = true, ending: @escaping @Sendable () throws -> RunnerResult = { RunnerResult(ok: true, error: nil) },
         onOpen: @escaping @Sendable (URL) -> Void) {
        self.works = works
        self.ending = ending
        self.onOpen = onOpen
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw InjectedError(message: "no screen") }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        guard works, case .openUrl(let text) = command, let url = URL(string: text) else { return RunnerResult(ok: false, error: "no such app") }
        opened.withLock { $0.append(url) }
        onOpen(url)
        return try ending()
    }
}
