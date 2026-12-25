import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// SEC-15. What the owner allowed in advance (a yes to a Shortcut, a question switched off) speaks
/// for what they ask for themselves. Nobody can tell from a voice, or from a paired device, whose
/// request it is, so a task that was only heard or that a device sent asks again. With the real core.
@Suite("Whose request it is", .timeLimit(.minutes(1)))
struct WhoseRequestTests {
    /// The last: a step of the owner's workflow whose phrase only the microphone heard (GAP-9).
    private static let notTheOwners: [TaskOrigin] = [
        .voice, .remote(taskId: 1, deviceId: "d", deviceName: "Mac"),
        .workflow(WorkflowRunTag(runId: "r", workflowId: "w", name: "Evening", step: 0, startedByVoice: true)),
    ]
    private static let step = TaskOrigin.workflow(WorkflowRunTag(runId: "r", workflowId: "w", name: "Evening", step: 0))

    @Test("the questions that are switched off are asked again; what Jarvis must never do, the apps and the limits stay as set")
    func rules() throws {
        var settings = JarvisSettings(firstUseApproval: false, denyCategories: [.purchase], maxSteps: 12, maxMinutes: 3,
                                      appTrust: [AppTrust(bundleIdPrefix: "com.example.shop", name: "Shop", level: .trusted)])
        for category in [RiskCategoryOption.call, .delete, .sendMessage] { settings.setAsksBefore(category, false) }
        func policy(_ origin: TaskOrigin) throws -> Policy {
            var policy = try defaultPolicy()
            settings.forTask(of: origin).apply(to: &policy)
            return policy
        }
        let owners = try policy(.owner)
        #expect(!owners.confirm.contains(.call) && !owners.confirm.contains(.delete) && !owners.confirm.contains(.sendMessage))
        #expect(!owners.firstUseApproval)
        #expect(try policy(Self.step) == owners, "a workflow is the owner's own words and keeps their settings")
        for origin in Self.notTheOwners {
            var asking = try policy(origin)
            #expect(try asking.confirm == defaultPolicy().confirm, "\(origin)")
            #expect(asking.firstUseApproval, "\(origin)")
            asking.confirm = owners.confirm
            asking.firstUseApproval = owners.firstUseApproval
            #expect(asking == owners, "\(origin): nothing else changes")
        }
    }

    @Test("a Shortcut that runs unasked for the owner asks every time for a voice and for a paired device", arguments: [true, false])
    func shortcut(firstUse: Bool) async throws {
        let home = Home()
        defer { home.cleanUp() }
        var settings = JarvisSettings(firstUseApproval: firstUse)
        settings.connections = ConnectionSettings(on: [.shortcuts], shortcuts: [ListedShortcut(name: "Garage", asksEveryTime: false)])
        let task = "Run my Garage shortcut"
        // The owner uses it: one question the first time, then none.
        #expect(try await home.asked(task, settings, .owner, answer: true).count == (firstUse ? 1 : 0))
        #expect(try await home.asked(task, settings, .owner, answer: false).isEmpty)
        #expect(home.opened == 2)
        for origin in Self.notTheOwners {
            let before = home.opened
            let declined = try await home.asked(task, settings, origin, answer: false)
            #expect(declined.count == 1 && declined.allSatisfy { $0.phoneOnly && $0.summary.contains("Garage") }, "\(origin): \(declined)")
            #expect(home.opened == before, "\(origin): nothing runs before the yes")
            #expect(try await home.asked(task, settings, origin, answer: true).count == 1, "\(origin)")
            #expect(home.opened == before + 1, "\(origin)")
            // That yes was for the one run.
            #expect(try await home.asked(task, settings, origin, answer: false).count == 1, "\(origin)")
        }
        #expect(try await home.asked(task, settings, Self.step, answer: false).isEmpty, "a step of the owner's workflow")
    }

    @Test("a press the owner has switched the question off for is asked about when a voice or a device wants it")
    func switchedOff() async throws {
        let home = Home(front: { DemoPhone() })
        defer { home.cleanUp() }
        var settings = JarvisSettings(firstUseApproval: false)
        for category in [RiskCategoryOption.delete, .accountChange] { settings.setAsksBefore(category, false) }
        for origin in [TaskOrigin.owner, Self.step] {
            #expect(try await home.asked("Delete my account", settings, origin, answer: false).isEmpty, "\(origin)")
            #expect((home.phone as? DemoPhone)?.page == .deleted, "\(origin)")
        }
        for origin in Self.notTheOwners {
            let asked = try await home.asked("Delete my account", settings, origin) { $0.category == .firstUse }
            #expect(asked.map(\.category).contains { $0 == .delete || $0 == .accountChange }, "\(origin): \(asked)")
            #expect((home.phone as? DemoPhone)?.page == .home, "\(origin): nothing was deleted")
        }
    }
}

/// One phone and one Jarvis over several tasks: what the owner approved in one is remembered in the
/// next. Unless told otherwise Jarvis's own page is in front, which it does not read: so a call has
/// nothing to pass on, and no other question hides whether the Shortcut itself is asked about.
private final class Home {
    private let directory = scratchDirectory("whose-request")
    private let native: InMemoryNativePhone
    private let coordinator: JarvisCoordinator
    private let shown = Shown()

    init(front: @escaping @Sendable () -> any PhoneRunner = { PhoneWithApps(front: PhoneWithApps.jarvis) }) {
        let returns = ShortcutReturns()
        native = InMemoryNativePhone(onOpen: { NativeToolsDemo.answer($0, as: "it is open", to: returns) })
        let paths = JarvisPaths(directory: directory)
        coordinator = JarvisCoordinator(
            paths: paths, selection: .demo, agentBundleIds: [PhoneWithApps.jarvis.id], tools: nil,
            native: NativeToolkit(ports: native.ports, alarms: paths.alarms, returns: returns), configuration: DriverConfiguration(),
            demoDelay: .zero, demoLockedPolls: 0, maxLockedWaitOverrideMs: nil, viewerFrames: ViewerFrameStore(),
            approvalFrames: ApprovalFrameStore(), demoRunner: { [shown] _, _ in shown.show(front()) }
        )
    }

    /// How many Shortcuts were opened so far.
    var opened: Int { native.now.opened.count }
    /// The phone the last task ran on.
    var phone: (any PhoneRunner)? { shown.phone.withLock { $0 } }

    /// Runs `task` to its end; every question gets the answer `answer` gives, by touch. What was asked.
    func asked(_ task: String, _ settings: JarvisSettings, _ origin: TaskOrigin,
               answer: @escaping @Sendable (ConfirmRequest) -> Bool) async throws -> [ConfirmRequest] {
        let owner = Owner(answer)
        let outcome = await coordinator.run(task: task, settings: settings, origin: origin, human: owner) { _ in }
        guard case .finished = outcome else { throw InjectedError(message: "\(outcome)") }
        return owner.asked.withLock { $0 }
    }

    func asked(_ task: String, _ settings: JarvisSettings, _ origin: TaskOrigin, answer: Bool) async throws -> [ConfirmRequest] {
        try await asked(task, settings, origin) { _ in answer }
    }

    func cleanUp() { try? FileManager.default.removeItem(at: directory) }

    private final class Shown: Sendable {
        let phone = Mutex<(any PhoneRunner)?>(nil)
        func show(_ next: any PhoneRunner) -> any PhoneRunner {
            phone.withLock { $0 = next }
            return next
        }
    }

    private final class Owner: HumanGate {
        let asked = Mutex<[ConfirmRequest]>([])
        private let rule: @Sendable (ConfirmRequest) -> Bool
        init(_ rule: @escaping @Sendable (ConfirmRequest) -> Bool) { self.rule = rule }
        func confirm(_ request: ConfirmRequest) async throws -> Bool { try await decide(request).approved }
        func decide(_ request: ConfirmRequest) async throws -> OwnerDecision {
            asked.withLock { $0.append(request) }
            return OwnerDecision(approved: rule(request), byPhone: true)
        }
        func answer(_ question: String) async throws -> String { "" }
    }
}
