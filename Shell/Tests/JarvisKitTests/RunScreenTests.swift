import Foundation
import JarvisCore
import Observation
import Synchronization
import Testing
@testable import JarvisKit

/// Plays a SwiftUI view: draws (reads) once, and again after something it read was set. What is
/// set in one turn of the main actor makes one drawing.
@MainActor
private final class Drawn {
    private let read: @MainActor () -> Void
    private var isDirty = false
    private(set) var count = 0

    init(_ read: @escaping @MainActor () -> Void) {
        self.read = read
        draw()
    }

    private func draw() {
        withObservationTracking(read) { [weak self] in
            Task { @MainActor in self?.isDirty = true }
        }
    }

    /// The end of a turn: draws if something was set.
    func turn() async {
        // The change is reported in a task of its own.
        for _ in 0..<3 { await Task.yield() }
        guard isDirty else { return }
        isDirty = false
        count += 1
        draw()
    }
}

/// The events of a demo run, as the app gets them.
private func demoRun(_ text: String = "Turn off Wi-Fi") async throws -> [RunEvent] {
    let dir = scratchDirectory("run-screen")
    defer { try? FileManager.default.removeItem(at: dir) }
    let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
    let events = Mutex<[RunEvent]>([])
    let outcome = await coordinator.run(task: text, settings: JarvisSettings(), human: FakeGate()) { e in events.withLock { $0.append(e) } }
    guard case .finished = outcome else { throw InjectedError(message: "not started: \(outcome)") }
    return events.withLock { $0 }
}

@Suite("The run view: at most one drawing for an event, none that nobody sees", .timeLimit(.minutes(1)))
@MainActor
struct RunScreenTests {
    @Test("an event draws the run view once at most, one that changes nothing not at all, and a screen that shows no run never")
    func oneDrawingPerEvent() async throws {
        let events = try await demoRun()
        let screen = RunScreen()
        let run = Drawn { _ = (screen.live, screen.timeline, screen.viewer) }
        let other = Drawn { _ = screen.approvalTarget }
        screen.reset(to: LiveRun(task: "Turn off Wi-Fi", maxSteps: 40), viewer: LiveViewModel())
        await run.turn()
        #expect(run.count == 1)

        // What the run should look like after every event.
        var live = LiveRun(task: "Turn off Wi-Fi", maxSteps: 40)
        let viewer = LiveViewModel()
        var changes = 0
        for event in events {
            let before = (live, viewer.timeline)
            live.apply(event)
            viewer.apply(event)
            let changed = before.0 != live || before.1 != viewer.timeline
            changes += changed ? 1 : 0
            let drawn = run.count
            screen.apply(event)
            await run.turn()
            await other.turn()
            #expect(run.count == drawn + (changed ? 1 : 0), "\(event)")
            #expect(screen.live == live)
            #expect(screen.timeline == viewer.timeline)
            #expect(screen.approvalTarget == viewer.approvalTarget)
        }
        #expect(changes < events.count, "some events change nothing on the screen")
        #expect(screen.live.status == .done && screen.timeline.steps.count == 2)
        // The two questions of the run (first use), each shown and gone.
        #expect(other.count <= 4, "\(other.count)")
    }

    @Test("in the background nothing is drawn, whatever runs; back in front one drawing shows where it stands")
    func held() async throws {
        let events = try await demoRun()
        let screen = RunScreen(), seen = RunScreen()
        let run = Drawn { _ = (screen.live, screen.timeline, screen.approvalTarget, screen.viewer) }
        screen.hold()
        #expect(screen.isHeld)
        screen.reset(to: LiveRun(task: "x"), viewer: LiveViewModel())
        seen.reset(to: LiveRun(task: "x"), viewer: LiveViewModel())
        await run.turn()
        let started = run.count
        for event in events {
            screen.apply(event)
            seen.apply(event)
            await run.turn()
        }
        #expect(run.count == started, "drawn \(run.count - started) times for nobody")
        #expect(screen.live != seen.live)
        screen.release()
        await run.turn()
        #expect(run.count == started + 1)
        #expect(screen.live == seen.live && screen.timeline.steps == seen.timeline.steps)
        #expect(screen.live.status == .done)
        // Half a run while held, the rest in front.
        let half = RunScreen()
        half.reset(to: LiveRun(task: "x"), viewer: LiveViewModel())
        half.hold()
        for event in events.prefix(events.count / 2) { half.apply(event) }
        half.release()
        for event in events.dropFirst(events.count / 2) { half.apply(event) }
        #expect(half.live == seen.live && half.timeline.steps == seen.timeline.steps)
    }

    @Test("an approval that opened in the background is there when Jarvis comes to the front")
    func approvalAfterBackground() async throws {
        let events = try await demoRun("Delete my account")
        let screen = RunScreen()
        screen.reset(to: LiveRun(task: "x"), viewer: LiveViewModel())
        screen.hold()
        let question = try #require(events.lastIndex { if case .update(.confirmationPending) = $0 { true } else { false } })
        for event in events[...question] { screen.apply(event) }
        #expect(screen.approvalTarget == nil)
        screen.release()
        let target = try #require(screen.approvalTarget, "the sheet would open without its picture")
        guard case .update(.confirmationPending(let request)) = events[question] else { return }
        #expect(target.request == request)
        #expect(screen.live.status == .needsYou)
    }

    @Test("a new run has a Live view of its own, and leaving the run view empties it")
    func reset() async throws {
        let screen = RunScreen()
        let first = ObjectIdentifier(screen.viewer)
        for event in try await demoRun() { screen.apply(event) }
        #expect(!screen.timeline.steps.isEmpty)
        screen.reset(viewer: LiveViewModel())
        #expect(ObjectIdentifier(screen.viewer) != first)
        #expect(screen.live == LiveRun() && screen.timeline.steps.isEmpty && screen.approvalTarget == nil)
        // Before, a workflow's run view went without its Live view (`set`): devices that watch
        // kept a run the owner had dismissed (VIEW-4). Every view now goes with it, by `reset`.
    }

    @Test("feeding goes through what the app passes in: once an event, held or not")
    func feed() async throws {
        let events = try await demoRun()
        let screen = RunScreen()
        var fed = 0
        for (n, event) in events.enumerated() {
            if n == 5 { screen.hold() }
            if n == 15 { screen.release() }
            screen.apply(event) { viewer, event in
                fed += 1
                return viewer.apply(event)
            }
        }
        #expect(fed == events.count, "the devices that watch get every event")
    }

    @Test("the outline of a screen lies in the same place for every frame of the animation over it")
    func outlineStays() async throws {
        let viewer = LiveViewModel()
        var placements: [UInt32: [ScreenPlacement]] = [:]
        var cursors: Set<[Double]> = []
        var now = 0.0
        for event in try await demoRun() {
            viewer.apply(event)
            // A tenth of a second at 60 frames a second after every event.
            for _ in 0..<6 {
                now += 1_000 / 60
                guard let scene = viewer.scene(CoreSceneQuery(nowMs: now, reduceMotion: false, viewWidth: 300, viewHeight: 650)),
                      let id = scene.screenId else { continue }
                if placements[id]?.last != scene.placement { placements[id, default: []].append(scene.placement) }
                cursors.insert([scene.cursorInView.x, scene.cursorInView.y])
                let frame = Rect(x: 10, y: 20, width: 100, height: 40)
                #expect(scene.viewRect(frame) == scene.placement.viewRect(frame))
            }
        }
        #expect(cursors.count > 5, "the cursor moved")
        #expect(!placements.isEmpty)
        #expect(placements.values.allSatisfy { $0.count == 1 }, "drawn again for the same screen: \(placements.mapValues(\.count))")
    }
}

@Suite("A session of 50 tasks keeps what it says and nothing else", .timeLimit(.minutes(2)))
@MainActor
struct LongSessionTests {
    /// The demo phone; the test counts how many are alive.
    private final class Phone: PhoneRunner {
        static let alive = Mutex(0)
        private let inner = DemoPhone(picture: { _, _ in
            CapturedScreenshot(data: Data(count: 500_000), mimeType: "image/png", pixelWidth: 393, pixelHeight: 852)
        })
        init() { Self.alive.withLock { $0 += 1 } }
        deinit { Self.alive.withLock { $0 -= 1 } }
        func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { try await inner.snapshot(includeScreenshot: includeScreenshot) }
        func perform(_ command: RunnerCommand) async throws -> RunnerResult { try await inner.perform(command) }
        func lockState() async throws -> DeviceLockState { try await inner.lockState() }
        func viewerScreenshot() async throws -> CapturedScreenshot? { try await inner.viewerScreenshot() }
    }

    private final class Weak { weak var viewer: LiveViewModel?; init(_ v: LiveViewModel) { viewer = v } }

    @Test("pictures, events, runs and Live views of the tasks before are gone; the history has every task")
    func fiftyTasks() async throws {
        let dir = scratchDirectory("fifty")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(
            paths: JarvisPaths(directory: dir), selection: .demo, agentBundleIds: [], tools: nil, configuration: DriverConfiguration(),
            demoDelay: .zero, demoLockedPolls: 0, maxLockedWaitOverrideMs: nil, viewerFrames: ViewerFrameStore(),
            approvalFrames: ApprovalFrameStore(), demoRunner: { _, _ in Phone() })
        var settings = JarvisSettings()
        settings.liveViewScreenshots = true
        settings.firstUseApproval = false
        let center = TaskCenter(coordinator: coordinator, broker: ScriptedOwner().broker, settings: { settings })
        let screen = RunScreen()
        var viewers: [Weak] = []
        coordinator.viewerFrames.show(true, by: UUID())
        center.observe { event in
            switch event {
            case .sessionStarted(let session):
                screen.reset(to: LiveRun(task: session.text), viewer: LiveViewModel(framesEnabled: true))
                viewers.append(Weak(screen.viewer))
            case .session(_, let event): screen.apply(event)
            default: break
            }
        }
        var most = 0
        for n in 0..<50 {
            guard case .success(let task) = center.start("Turn off Wi-Fi") else { Issue.record("refused"); return }
            _ = try await value(of: task, "task \(n)")
            #expect(screen.live.status == .done && screen.live.steps.count == 2)
            most = max(most, coordinator.viewerFrames.byteCount)
        }
        #expect(most > 0 && most <= coordinator.viewerFrames.maxBytes)
        #expect(coordinator.viewerFrames.count <= 5, "the pictures are the last run's: \(coordinator.viewerFrames.count)")
        #expect(coordinator.approvalFrames.count == 0)
        #expect(viewers.count == 50)
        try await eventually("the runs before to go") { viewers.filter { $0.viewer != nil }.count == 1 && Phone.alive.withLock { $0 } == 0 }
        #expect(coordinator.ledger.records().count == 50)
        #expect(try FileManager.default.contentsOfDirectory(atPath: coordinator.paths.running.path).isEmpty)
        // The run view goes, and the pictures with it.
        screen.reset(viewer: LiveViewModel())
        coordinator.viewerFrames.removeAll()
        #expect(coordinator.viewerFrames.byteCount == 0)
        try await eventually("the last Live view to go") { viewers.allSatisfy { $0.viewer == nil } }
    }
}

@Suite("The app model tells each view about its own properties only")
struct AppModelSourceTests {
    /// The app itself compiles on a Mac only; what makes every view draw for every change is
    /// one word, so it is looked for here.
    @Test("no @Published in the app model, and every lazy or private store in it is left out of the observation")
    func observed() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("App/Jarvis")
        let names = try FileManager.default.contentsOfDirectory(atPath: app.path).filter { $0.hasPrefix("AppModel") && $0.hasSuffix(".swift") }
        #expect(names.contains("AppModel.swift"))
        for name in names {
            let source = try String(contentsOf: app.appendingPathComponent(name), encoding: .utf8)
            for (n, line) in source.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
                let code = line.trimmingCharacters(in: .whitespaces)
                guard !code.hasPrefix("//") else { continue }
                #expect(!code.contains("@Published"),
                        "\(name):\(n + 1): a plain `var` is observed (the class is @Observable); @Published does not compile there")
                #expect(!code.contains("objectWillChange"), "\(name):\(n + 1): this draws every view of the app; make what changed @Observable")
                if code.contains(" lazy var ") {
                    #expect(code.hasPrefix("@ObservationIgnored"), "\(name):\(n + 1): a lazy var needs @ObservationIgnored to compile")
                }
            }
        }
        let model = try String(contentsOf: app.appendingPathComponent("AppModel.swift"), encoding: .utf8)
        #expect(model.contains("@Observable\nfinal class AppModel: ObservableObject {"))
    }
}
