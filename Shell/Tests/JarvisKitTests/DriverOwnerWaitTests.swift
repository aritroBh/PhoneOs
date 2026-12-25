import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

private let fullScreen = Rect(x: 0, y: 0, width: 393, height: 852)

private func node(_ role: Role, _ label: String?, _ frame: Rect, _ children: [UiNode] = []) -> UiNode {
    UiNode(role: role, label: label, value: nil, identifier: nil, placeholder: nil, frame: frame, enabled: true,
           visible: true, hittable: true, focused: false, selected: false, secure: false, children: children)
}

/// A phone with a sign-in form that has nothing saved: the owner types the password, a
/// character per look after `startsAfter` looks at the empty field, then stops.
final class SignInPhone: PhoneRunner {
    struct State {
        var focused = false
        var typed = 0
        var signedIn = false
        var looks = 0
        /// Whatever Jarvis typed.
        var typedByJarvis = 0
        var taps = 0
        /// How often it heard that Jarvis's silence means nothing now.
        var rests = 0
    }

    let state = Mutex(State())
    private let startsAfter: Int?
    private let length: Int

    /// `startsAfter: nil`: nobody types.
    init(startsAfter: Int? = 3, length: Int = 4) {
        self.startsAfter = startsAfter
        self.length = length
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let s = state.withLock { s -> State in
            if s.focused {
                s.looks += 1
                if let startsAfter, s.looks > startsAfter, s.typed < length { s.typed += 1 }
            }
            return s
        }
        let content: [UiNode]
        if s.signedIn {
            content = [node(.staticText, "Welcome", Rect(x: 16, y: 200, width: 361, height: 30))]
        } else {
            content = [
                UiNode(role: .secureTextField, label: "Password", value: nil, identifier: nil, placeholder: nil,
                       frame: Rect(x: 16, y: 200, width: 361, height: 44), enabled: true, visible: true, hittable: true,
                       focused: s.focused, selected: false, secure: true, children: [],
                       filled: s.typed == 0 ? nil : UiTreeBuilder.filledMark(length: s.typed)),
                node(.button, "Sign In", Rect(x: 16, y: 300, width: 361, height: 50)),
            ]
        }
        let root = node(.application, "Login", fullScreen, [node(.window, nil, fullScreen, content)])
        return RunnerObservation(root: root, appBundleId: "dev.jarvis.test.login", appName: "Login",
                                 screenSize: Size(width: 393, height: 852), lockState: .unlocked)
    }

    func jarvisRests() async { state.withLock { $0.rests += 1 } }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        state.withLock { s in
            switch command {
            case .typeText: s.typedByJarvis += 1
            case .tap(_, let y) where y >= 200 && y < 244:
                s.focused = true
                s.taps += 1
            case .tap(_, let y) where y >= 300 && y < 350:
                s.signedIn = true
                s.taps += 1
            default: break
            }
        }
        return RunnerResult(ok: true, error: nil)
    }
}

private let signInSteps: [ScriptStep] = [
    .type("", into: "Password", role: "SecureTextField"),
    .tap("Sign In", role: "Button"),
    .done("Signed in", when: ["Welcome"]),
]

private struct Ran {
    var result: RunResult
    var updates: [DriverUpdate]
    var gate: FakeGate
    var live: LiveRun
    var statuses: [LiveRun.Status]

    var waits: [(need: OwnerNeed, reason: String, waitedMs: UInt64)] {
        updates.compactMap { if case .awaitingOwner(let n, let r, let w) = $0 { (n, r, w) } else { nil } }
    }
    var ended: Int { updates.filter { $0 == .ownerWaitEnded }.count }
}

/// Runs a sign-in on `phone`; the clock moves 50 ms with every step of the core.
private func signIn(
    _ phone: any PhoneRunner, steps: [ScriptStep] = signInSteps, attention: RecordingAttention = RecordingAttention(),
    noticeAfter: Duration = .milliseconds(200), maxOwnerWaitMs: UInt64? = nil, maxEffects: Int = 2_000,
    whileRunning: (@Sendable (SessionDriver) async -> Void)? = nil
) async throws -> Ran {
    let model = ScriptedModel(steps: steps)
    let config = try SessionConfigBuilder.make(
        capabilities: model.capabilities, knownApps: DemoPhone.knownApps,
        adjustPolicy: { policy in
            policy.firstUseApproval = false
            if let maxOwnerWaitMs { policy.maxOwnerWaitMs = maxOwnerWaitMs }
        }
    )
    let gate = FakeGate()
    var configuration = DriverConfiguration(observeRetryDelay: .milliseconds(1), unlockPollInterval: .milliseconds(1),
                                            ownerPollInterval: .milliseconds(1), ownerNoticeAfter: noticeAfter, lockWatchInterval: nil)
    configuration.maxEffects = maxEffects
    let driver = try SessionDriver(
        config: config, task: TaskSpec(id: "sign-in", text: "Sign in"), memoryJSON: "",
        dependencies: DriverDependencies(runner: phone, model: model, tools: ToolRegistry(), human: gate, memory: RecordingMemory(),
                                         screenshots: ScreenshotStore(), attention: attention, clock: SteppingClock()),
        configuration: configuration
    )
    let collector = Task { () -> [DriverUpdate] in
        var all: [DriverUpdate] = []
        for await u in driver.updates { all.append(u) }
        return all
    }
    if let whileRunning { Task { await whileRunning(driver) } }
    let result = await driver.run()
    let updates = await collector.value
    var live = LiveRun()
    var statuses: [LiveRun.Status] = []
    for u in updates {
        live.apply(.update(u))
        if statuses.last != live.status { statuses.append(live.status) }
    }
    return Ran(result: result, updates: updates, gate: gate, live: live, statuses: statuses)
}

@Suite("SessionDriver waits for what only the owner can do (real core)", .timeLimit(.minutes(1)))
struct DriverOwnerWaitTests {
    /// The runner opens a Jarvis that goes silent in the middle of its work (`RunnerHost`). Here it
    /// would do so while the owner types their password.
    @Test("the runner hears once when a wait for the owner begins, and when the run is over")
    func silenceMeansNothing() async throws {
        let phone = SignInPhone()
        #expect(try await signIn(phone).result.outcome.status == .success)
        try await eventually("the runner to hear of it") { phone.state.withLock { $0.rests } == 2 }
    }

    /// Ten minutes of looks, one every 2 s, are 600 effects, and a run may wait several times: the
    /// 2,000 it may have would end it as "Cancelled by the owner."
    @Test("a long wait for the owner does not use up the effects a run may have")
    func longWaitForTheOwner() async throws {
        let ran = try await signIn(SignInPhone(startsAfter: 60), maxEffects: 40)
        #expect(ran.result.endReason == .sessionFinished)
        #expect(ran.result.outcome.status == .success, "\(ran.result.outcome.summary)")
        #expect(ran.result.effectCount > 40, "every effect is still counted: \(ran.result.effectCount)")
    }

    @Test("a password with nothing saved: nobody is asked to answer, the run goes on when it is typed")
    func typedByTheOwner() async throws {
        let phone = SignInPhone()
        let attention = RecordingAttention()
        let ran = try await signIn(phone, attention: attention)

        #expect(ran.result.outcome.status == .success, "\(ran.result.outcome.summary)")
        #expect(ran.gate.questions.isEmpty && ran.gate.confirms.isEmpty)
        #expect(phone.state.withLock { $0.typedByJarvis } == 0)
        // It did not go on between two characters.
        #expect(phone.state.withLock { $0.typed } == 4)
        #expect(ran.waits.allSatisfy { $0.need == .password })
        #expect(ran.waits.map(\.waitedMs) == ran.waits.map(\.waitedMs).sorted(), "waited time only grows")
        #expect(ran.waits.first?.reason
            == "Please enter the password in Login. iOS shows nothing to fill in above the keyboard: check that this is the right place.")
        #expect(ran.ended == 1)
        #expect(attention.log == ["owner", "owner ended"], "the owner is told once per wait")
        #expect(ran.result.modelCalls == 3, "no model call for the wait")
        // What the run view shows.
        #expect(ran.statuses.contains(.needsYou))
        #expect(ran.live.ownerReason == nil && ran.live.status == .done)
    }

    @Test("a sheet that is the owner's: the run view says what is needed and where, then goes on by itself")
    func sheet() async throws {
        let phone = DemoPhone(ownerLooks: 6)
        let attention = RecordingAttention()
        let ran = try await signIn(phone, steps: DemoPhone.wifiOffScript, attention: attention)

        #expect(ran.result.outcome.status == .success, "\(ran.result.outcome.summary)")
        #expect(ran.waits.count == 6)
        #expect(ran.waits.allSatisfy { $0.need == .identity })
        #expect(ran.waits.first?.reason.hasPrefix("Face ID or your passcode is needed in Demo Settings.") == true, "\(ran.waits)")
        #expect(ran.gate.questions.isEmpty)
        #expect(attention.log == ["owner", "owner ended"])
        #expect(phone.commands.count == 2, "each tap once, none on the sheet: \(phone.commands)")
        // While it waits it only looks, and its own looks do not end the wait for the app: the
        // update that says it is over comes right after the effect that ends it.
        let first = try #require(ran.updates.firstIndex { if case .awaitingOwner = $0 { true } else { false } })
        let end = try #require(ran.updates.firstIndex(of: .ownerWaitEnded))
        let effects = ran.updates[first..<end].compactMap { u -> Effect? in if case .effect(let e, _) = u { e } else { nil } }
        let names = effects.map(Transcript.effectName)
        #expect(names.dropLast() == Array(Array(repeating: ["observe", "await_owner"], count: 6).joined().dropLast()), "\(names)")
        #expect(names.last != "observe" && names.last != "await_owner", "\(names)")
    }

    @Test("Face ID that takes a moment needs no notice")
    func shortWait() async throws {
        let attention = RecordingAttention()
        let ran = try await signIn(DemoPhone(ownerLooks: 1), steps: DemoPhone.wifiOffScript, attention: attention, noticeAfter: .seconds(5))
        #expect(ran.result.outcome.status == .success, "\(ran.result.outcome.summary)")
        #expect(ran.waits.count == 1 && ran.ended == 1)
        #expect(attention.log.isEmpty)
    }

    @Test("nobody there: Interrupted after the limit, with a sentence that says for what and where")
    func nobodyThere() async throws {
        let attention = RecordingAttention()
        let ran = try await signIn(SignInPhone(startsAfter: nil), attention: attention, maxOwnerWaitMs: 2_000)
        #expect(ran.result.outcome.status == .interrupted, "\(ran.result.outcome)")
        #expect(ran.result.outcome.summary.contains("for you in Login, for the password"), "\(ran.result.outcome.summary)")
        #expect(ran.result.endReason == .sessionFinished)
        #expect(attention.log == ["owner", "owner ended"], "the notice does not stay behind")
        #expect(ran.live.status == .stopped)
    }

    @Test("Stop while waiting for the owner stops the run at once and takes the notice back")
    func cancel() async throws {
        let attention = RecordingAttention()
        let ran = try await signIn(SignInPhone(startsAfter: nil), attention: attention, whileRunning: { driver in
            try? await waitUntil { attention.log.contains("owner") }
            await driver.cancel()
        })
        #expect(ran.result.endReason == .cancelled && ran.result.outcome.status == .cancelled)
        #expect(ran.ended == 1)
        #expect(attention.log == ["owner", "owner ended"])
    }

    /// The Live view keeps no picture of Face ID, a purchase, or a password being typed.
    @Test("no picture of the screen while it waits")
    func noPicture() async throws {
        #expect(!SessionDriver.viewerFrameSurvives(answer: .awaitOwner(need: .identity, app: "com.example.acme", place: "Acme", reason: "", waitedMs: 0)))
        let phone = PicturePhone(DemoPhone(ownerLooks: 6))
        let frames = ViewerFrameStore()
        frames.isEnabled = true
        let model = ScriptedModel(steps: DemoPhone.wifiOffScript)
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, knownApps: DemoPhone.knownApps,
                                                   adjustPolicy: { $0.firstUseApproval = false })
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "frames", text: "Turn off Wi-Fi"), memoryJSON: "",
            dependencies: DriverDependencies(runner: phone, model: model, tools: ToolRegistry(), human: FakeGate(), memory: RecordingMemory(),
                                             screenshots: ScreenshotStore(), clock: SteppingClock(), viewerFrames: frames),
            configuration: DriverConfiguration(ownerPollInterval: .milliseconds(1), lockWatchInterval: nil, viewerScreenshots: true)
        )
        let result = await driver.run()
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        // The first look at the sheet cannot be known before it; the looks after it take none.
        #expect(phone.ofTheSheet.withLock { $0 } <= 1)
        #expect(phone.pictures.withLock { $0 } > 0, "the other looks have one")
    }

    /// What the shell shows and stores of a wait is the core's sentence, nothing of the screen.
    @Test("the transcript names the need")
    func transcript() async throws {
        let t = Transcript(name: "wait")
        t.record(.awaitingOwner(need: .purchase, reason: "A purchase needs your confirmation in Arcade.", waitedMs: 4_000))
        t.record(.ownerWaitEnded)
        #expect(t.timeline().contains("owner: waiting for the owner: purchase (waited 4000 ms)"), "\(t.timeline())")
        #expect(Transcript.effectName(.awaitOwner(need: .purchase, app: "com.example.arcade", place: "Arcade", reason: "", waitedMs: 0)) == "await_owner")
    }
}

/// A demo phone that counts the pictures taken for the Live view, and those taken while the
/// owner's sheet was up.
private final class PicturePhone: PhoneRunner {
    private let phone: DemoPhone
    let pictures = Mutex(0)
    let ofTheSheet = Mutex(0)
    private let sheetUp = Mutex(false)

    init(_ phone: DemoPhone) { self.phone = phone }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let o = try await phone.snapshot(includeScreenshot: includeScreenshot)
        sheetUp.withLock { $0 = o.appBundleId != DemoPhone.bundleId }
        return o
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await phone.perform(command) }
    func lockState() async throws -> DeviceLockState { .unlocked }

    func viewerScreenshot() async throws -> CapturedScreenshot? {
        pictures.withLock { $0 += 1 }
        if sheetUp.withLock({ $0 }) { ofTheSheet.withLock { $0 += 1 } }
        return CapturedScreenshot(data: Data([1]), mimeType: "image/png", pixelWidth: 393, pixelHeight: 852)
    }
}
