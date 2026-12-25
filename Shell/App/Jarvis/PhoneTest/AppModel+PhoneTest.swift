import Foundation
import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

// The phone test in the app (docs/PHONE-TEST.md): its ports put together, and what the rest of the
// app has to know about it. What the test does and decides is in JarvisKit/PhoneTest.

/// What the screens show of the test: a copy, taken after every change.
struct PhoneTestState: Equatable {
    var phase = PhoneTest.Phase.idle
    var record: PhoneTestRecord?
    var problem: String?
    var pad = PhoneTestPad.Mode.hidden
    /// Goes up when the field has to be empty.
    var emptied = 0
    /// An alert of the test's own page.
    var alert = PhoneTestPad.Alert.none
    /// The test has ended and the owner has not closed its result yet.
    var showsResult = false

    var isRunning: Bool {
        switch phase {
        case .running, .waiting: true
        case .idle, .cutOff: false
        }
    }

    /// The test's own screen is over the app.
    var isShown: Bool { isRunning || phase == .cutOff || showsResult }
}

/// What the test keeps in the app.
@MainActor
final class PhoneTestParts {
    let device = PhoneTestDevice()
    var exits: PhoneTestExitCounter?
    /// The installed model, opened for the test. Kept as long as it is the same model.
    var model: PhoneTestModelLoad?
    /// Serves the empty page to Safari on this iPhone.
    var page: FormCaptureServer?
    var memoryWarnings: NSObjectProtocol?
}

extension AppModel {
    /// `-jarvis-phone-test-quick`: the simulator's UI test goes through the same steps with short
    /// times, and nobody is there to answer iOS's question about notifications.
    private var isQuick: Bool { launch.phoneTestQuick || launch.playground }

    func makePhoneTest() -> PhoneTest {
        let parts = phoneTestParts
        let device = parts.device
        let simulated = launch.playground
        let runner = ownRunner
        let ports = PhoneTestPorts(
            meters: PhoneTestDevice.meters,
            facts: device,
            screen: device,
            runner: PhoneTestRunner(
                simulated ? MissingRunner() as any PhoneRunner : runner,
                // The exact id of this installation, whatever it was signed with.
                own: Bundle.main.bundleIdentifier ?? "",
                hangUp: { await runner.disconnect() }
            ),
            sound: PhoneTestKeepAlive(background.keepAlive, audio: audioSession),
            notices: PhoneTestNotifications(),
            activity: PhoneTestLiveActivity(simulated ? SimulatedRunActivity() as any RunActivityPort : SystemRunActivity()) { [weak self] in
                self?.settings.liveActivity ?? false
            },
            appleModel: PhoneTestApple(simulated ? MissingAppleModel() as any AppleModelSource : AppleModel()),
            exits: parts.exits ?? PhoneTestExitCounter { [weak self] in self?.phoneTestExitsKnown() },
            model: { [weak self] in await self?.phoneTestModel() },
            page: { [weak parts] in
                // A new one each time: iOS closes the port of an app it had put to sleep.
                let page = try FormCaptureServer(formHTML: PhoneTestPage.html)
                parts?.page = page
                return page.baseURL
            },
            pageAsked: { [weak parts] in parts?.page?.log.contains { $0.hasPrefix("GET / ") } }
        )
        // The report is in the app's Documents folder, where a Mac can fetch it
        // (Shell/scripts/phone-test-report.sh).
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first ?? paths.directory
        let store = PhoneTestStore(folder: paths.directory.appendingPathComponent("PhoneTest", isDirectory: true),
                                   reports: simulated ? paths.directory : documents)
        return PhoneTest(ports: ports, store: store)
    }

    /// At the end of `init`. `byRunner`: the runner started this Jarvis and gave it its key.
    func startPhoneTest(byRunner: Bool) {
        if !launch.playground {
            phoneTestParts.exits = PhoneTestExitCounter { [weak self] in self?.phoneTestExitsKnown() }
        }
        phoneTest.onChange = { [weak self] in self?.mirrorPhoneTest() }
        phoneTest.pad.onChange = { [weak self] in self?.mirrorPhoneTest() }
        phoneTestParts.memoryWarnings = NotificationCenter.default.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.phoneTest.memoryWarning() }
        }
        phoneTest.launched(byRunner: byRunner)
        mirrorPhoneTest()
        phoneTestExitsKnown()
    }

    /// iOS may have counted the reason for an end by now.
    private func phoneTestExitsKnown() { Task { [phoneTest] in await phoneTest.explainEndings() } }

    private func mirrorPhoneTest() {
        let wasRunning = phoneTestState.isRunning
        var state = phoneTestState
        state.phase = phoneTest.phase
        state.record = phoneTest.record
        state.problem = phoneTest.problem
        state.pad = phoneTest.pad.mode
        state.emptied = phoneTest.pad.emptied
        state.alert = phoneTest.pad.alert
        if wasRunning, !state.isRunning { state.showsResult = true }
        if state.isRunning { state.showsResult = false }
        // Only a change redraws the screen, which costs the processor time that is measured.
        if state != phoneTestState { phoneTestState = state }
        // "Hey Jarvis" uses the microphone and the same audio session.
        if wasRunning != state.isRunning {
            voiceSettingsChanged()
            followProblem()
        }
    }

    /// From RootView (`PhoneTestScene`).
    func phoneTestSceneChanged(_ phase: ScenePhase) {
        switch phase {
        case .active:
            phoneTest.moved(to: .front)
            PhoneTestNotifications.removeCall()
        case .background: phoneTest.moved(to: .background)
        case .inactive: phoneTest.moved(to: .covered)
        @unknown default: phoneTest.moved(to: .covered)
        }
    }

    /// The model tasks run on: `nil` when there is none on this iPhone, or it is a server or Apple's.
    private var phoneTestModelInUse: (id: String, model: UsableModel)? {
        guard !launch.playground, localModelsBuiltIn(), settings.modelBackend == .onDevice, let id = settings.onDeviceModel,
              let model = phoneModels.library.usable(id) else { return nil }
        return (id, model)
    }

    /// Whether the test can measure how fast Jarvis thinks.
    var phoneTestHasModel: Bool { phoneTestModelInUse != nil }

    private func phoneTestModel() async -> (any PhoneTestLoad)? {
        guard let (id, model) = phoneTestModelInUse else { return nil }
        // Two copies of it do not fit into the memory.
        await phoneModels.runtime.letGo(id)
        if let load = phoneTestParts.model, load.id == id { return load }
        let load = PhoneTestModelLoad(model, memory: ProcessMemory())
        phoneTestParts.model = load
        return load
    }

    // MARK: - The owner's touches

    /// Why the test cannot start now. (`isRunning` says the same a moment later, and a screen that
    /// asked hears of it.)
    var phoneTestObstacle: String? {
        isRunning || center.isBusy ? "Jarvis is working on a task. Start the test when it is done." : nil
    }

    /// The last test's report. A screen that asked hears when the record behind it changed.
    var phoneTestReport: String? { phoneTestState.record == nil ? nil : phoneTest.report }

    func startPhoneTest(ticked: Set<String>) {
        guard phoneTestObstacle == nil else { return }
        if awayPhase != .off { exitAway() }
        phoneTest.start(ticked: ticked, quick: isQuick)
    }

    func closePhoneTestResult() { phoneTestState.showsResult = false }
}

/// Playground: there is no runner, as on an iPhone where it was not started.
private struct MissingRunner: PhoneRunner {
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation { throw JarvisRunnerError.notProvisioned }
    func perform(_ command: RunnerCommand) async throws -> RunnerResult { throw JarvisRunnerError.notProvisioned }
    func frontBundleId() async throws -> String? { throw JarvisRunnerError.notProvisioned }
}

private struct MissingAppleModel: AppleModelSource {
    func availability() -> AppleModelAvailability { .notSupported }
    func makeProvider() -> any ModelProvider { AppleModel().makeProvider() }
}

/// What RootView passes on: where Jarvis is, and the test's own screen over everything while it
/// runs, also right after a start in the middle of one.
struct PhoneTestScene: ViewModifier {
    @EnvironmentObject private var model: AppModel
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        let isShown = model.phoneTestState.isShown
        return content
            .onChange(of: scenePhase, initial: true) { _, phase in model.phoneTestSceneChanged(phase) }
            .fullScreenCover(isPresented: Binding(get: { isShown }, set: { _ in })) {
                PhoneTestRunView()
                    .environmentObject(model)
                    .preferredColorScheme(.dark)
            }
    }
}
