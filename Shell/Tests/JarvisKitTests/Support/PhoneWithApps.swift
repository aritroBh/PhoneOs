import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

/// A phone with a few apps, one of them in front: what a run meets that did not begin in Jarvis.
/// Every app shows its own words, so a prompt that holds them shows that the app was read.
final class PhoneWithApps: PhoneRunner, Sendable {
    struct App: Sendable, Equatable {
        var id: String
        var name: String
        var words: String
    }

    static let jarvis = App(id: "dev.jarvis.app", name: "Jarvis", words: "The key is under the mat")
    static let messages = App(id: "com.apple.MobileSMS", name: "Messages", words: "Mom: see you at eight")
    static let bank = App(id: "com.example.bank", name: "Bank", words: "Balance 1,204.50")
    static let weather = App(id: "com.apple.weather", name: "Weather", words: "12 degrees and rain")
    static let music = App(id: "com.apple.Music", name: "Music", words: "My playlist")
    /// Where the Home button leads.
    static let home = App(id: "com.apple.springboard", name: "Home", words: "Dock")
    static let all = [jarvis, messages, bank, weather, music]

    /// What happens to a launch of Jarvis's own app.
    enum OwnLaunch: Sendable { case works, fails, isIgnored, hangs(Latch) }

    enum Call: Sendable, Equatable {
        case look(String), command(RunnerCommand), told(UnaskedRun)
    }

    private struct State {
        var front: App
        var locked = false
        var ownLaunch = OwnLaunch.works
        var calls: [Call] = []
        var lockPolls = 0
        var knowsItsLock = true
        var unlocksWhenAsked = false
    }

    private let state: Mutex<State>
    /// Called with the id of an app that opens, right before it is in front.
    private let onLaunch: (@Sendable (String) -> Void)?
    let opensAppsAsTheyAre: Bool
    let verifiesFrontApp = true

    init(front: App = messages, locked: Bool = false, ownLaunch: OwnLaunch = .works, opensAppsAsTheyAre: Bool = true,
         knowsItsLock: Bool = true, onLaunch: (@Sendable (String) -> Void)? = nil) {
        self.opensAppsAsTheyAre = opensAppsAsTheyAre
        self.onLaunch = onLaunch
        state = Mutex(State(front: front, locked: locked, ownLaunch: ownLaunch, knowsItsLock: knowsItsLock))
    }

    /// Looks, commands and what the owner was told, in order.
    var calls: [Call] { state.withLock { $0.calls } }
    var commands: [RunnerCommand] { calls.compactMap { if case .command(let c) = $0 { c } else { nil } } }
    var launches: [String] { commands.compactMap { if case .launchApp(let id) = $0 { id } else { nil } } }
    /// The apps that a look read.
    var read: [String] { calls.compactMap { if case .look(let name) = $0 { name } else { nil } } }

    func note(_ call: Call) { state.withLock { $0.calls.append(call) } }
    func setLocked(_ locked: Bool) { state.withLock { $0.locked = locked } }
    /// The owner unlocks it in the moment after it was asked for its lock.
    func unlockWhenAsked() { state.withLock { $0.unlocksWhenAsked = true } }
    func setOwnLaunch(_ ownLaunch: OwnLaunch) { state.withLock { $0.ownLaunch = ownLaunch } }
    func isInFront(_ app: App) -> Bool { state.withLock { !$0.locked && $0.front == app } }
    /// The owner opens an app.
    func open(_ app: App) { state.withLock { $0.front = app } }

    /// How often it was asked for its lock while it was locked.
    var lockPolls: Int { state.withLock { $0.lockPolls } }

    func lockState() async throws -> DeviceLockState {
        state.withLock { s in
            if s.locked { s.lockPolls += 1 }
            defer { if s.unlocksWhenAsked { s.locked = false } }
            return s.knowsItsLock ? (s.locked ? .locked : .unlocked) : .unknown
        }
    }

    func frontBundleId() async throws -> String? { state.withLock { $0.locked ? "com.apple.springboard" : $0.front.id } }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let (front, locked) = state.withLock { s -> (App, Bool) in
            s.calls.append(.look(s.locked ? "the lock screen" : s.front.name))
            return (s.front, s.locked)
        }
        let size = DemoPhone.screenSize
        let whole = Rect(x: 0, y: 0, width: size.width, height: size.height)
        if locked {
            return RunnerObservation(root: DemoPhone.node(.application, "SpringBoard", whole), appBundleId: "com.apple.springboard",
                                     screenSize: size, deviceLocked: true)
        }
        var page = DemoPhone.node(.application, front.name, whole)
        page.children = [
            DemoPhone.node(.staticText, front.words, Rect(x: 16, y: 120, width: 361, height: 20)),
            DemoPhone.node(.button, "Go on in \(front.name)", Rect(x: 16, y: 200, width: 361, height: 44)),
        ]
        return RunnerObservation(root: page, appBundleId: front.id, appName: front.name, screenSize: size, lockState: .unlocked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        let own = state.withLock { s -> OwnLaunch? in
            if s.locked { return nil }
            s.calls.append(.command(command))
            if case .launchApp(let id) = command, id == Self.jarvis.id { return s.ownLaunch }
            return .works
        }
        guard let own else { return .deviceLocked() }
        switch own {
        case .works: break
        case .fails: return RunnerResult(ok: false, error: "it did not open")
        case .isIgnored: return RunnerResult(ok: true, error: nil)
        case .hangs(let latch): await latch.hang()
        }
        if case .pressKey(key: .home) = command { state.withLock { $0.front = Self.home } }
        if case .launchApp(let id) = command {
            guard let app = Self.all.first(where: { $0.id == id }) else { return RunnerResult(ok: false, error: "no such app") }
            onLaunch?(id)
            state.withLock { $0.front = app }
        }
        return RunnerResult(ok: true, error: nil)
    }
}

/// What the models of a test were shown: the part of every prompt that changes from step to step.
final class PromptLog: Sendable {
    private let seen = Mutex<[String]>([])
    var all: [String] { seen.withLock { $0 } }
    func add(_ prompt: String) { seen.withLock { $0.append(prompt) } }
}

/// A model that opens an app and says it is done.
final class OpeningModel: ModelProvider, Sendable {
    private let script: ScriptedModel
    private let log: PromptLog
    var capabilities: ModelCapabilities { script.capabilities }

    init(opens app: PhoneWithApps.App?, says summary: String = "Done", log: PromptLog = PromptLog()) {
        script = ScriptedModel(steps: (app.map { [.openApp($0.id)] } ?? []) + [.done(summary)])
        self.log = log
    }

    func generate(_ request: ModelRequest) async throws -> String {
        log.add(request.user)
        return try await script.generate(request)
    }
}
