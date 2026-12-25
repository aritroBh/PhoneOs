import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// The controller of another phone against the real phone side (`RemoteHarness`: the real
/// service, hub and client, no network).
extension RemoteHarness {
    /// Reconnects within a few tens of milliseconds, a handful of times.
    static let quickReconnects = ControllerReconnectPolicy(initialDelayMs: 20, maxDelayMs: 80, maxAttempts: 4, maxRefusals: 2)

    /// A driver that notices a lock and its end within milliseconds.
    static let quickLockChecks = DriverConfiguration(unlockPollInterval: .milliseconds(10), lockWatchInterval: .milliseconds(10))
    /// While the run waits for the owner it looks this often.
    static let quickOwnerLooks = DriverConfiguration(ownerPollInterval: .milliseconds(10), lockWatchInterval: nil)

    func controller(secrets: any SecretStore = InMemorySecretStore(), dialer: (any RemoteDialer)? = nil,
                    policy: ControllerReconnectPolicy = quickReconnects, heartbeat: RemoteHeartbeat = .never,
                    handshakeTimeout: Duration = .seconds(5)) -> RemoteControllerModel {
        RemoteControllerModel(secrets: secrets, random: GeneratorRandomSource(),
                              dialer: dialer ?? InMemoryRemoteDialer(transport: transport), deviceName: "Controller",
                              policy: policy, heartbeat: heartbeat, handshakeTimeout: handshakeTimeout)
    }

    /// Pairs `controller` with the phone and returns its device id there, once the phone told
    /// it what it may do.
    @discardableResult
    func pair(_ controller: RemoteControllerModel, address: RemotePhoneAddress = .inProcess) async throws -> String {
        if !service.isOn { service.setEnabled(true) }
        try await eventually("the listener") { transport.isListening }
        let before = Set(service.devices.map(\.id))
        let offer = try service.openPairing()
        try await controller.pair(code: offer.code, address: address)
        try await eventually("the device to be kept") { service.devices.count > before.count }
        try await eventually("the welcome") { controller.state.permissions != nil }
        return try #require(service.devices.first { !before.contains($0.id) }?.id)
    }

    /// Sets what the device may do, on the phone, and waits until the controller was told.
    func allow(_ controller: RemoteControllerModel, _ id: String, _ permissions: RemotePermissions) async throws {
        try service.setPermissions(deviceId: id, permissions)
        try await eventually("the new permissions on the controller") { controller.state.permissions == permissions }
    }

    /// The owner starts a task on the phone.
    @discardableResult
    func ownerStarts(_ text: String = "Turn off Wi-Fi") throws -> Task<TaskRunOutcome, Never> {
        try base.center.start(text).get()
    }

    /// Every progress the controller was sent since message `mark`.
    static func progress(_ controller: RemoteControllerModel, after mark: Int = 0) -> [RemoteControllerModel.Progress] {
        controller.received.dropFirst(mark).compactMap { message in
            guard case .progress(let step, let phase, let app, let action, let text, let waiting) = message else { return nil }
            return .init(step: step, phase: phase, app: app, lastAction: action, screenText: text, waitingForUnlock: waiting)
        }
    }
}

extension RemoteHeartbeat {
    /// No ping falls due and no answer is late while a test runs.
    static let never = RemoteHeartbeat(pingIntervalMs: 3_600_000, maxUnansweredPings: 2, answerTimeoutMs: 3_600_000,
                                       phoneIdleTimeoutMs: 3_600_000)
}

extension RemotePermissions {
    /// The new-device permissions, with these changes.
    static func device(start: Bool = true, progress: Bool = true, text: Bool = false, approve: Bool = false) -> RemotePermissions {
        RemotePermissions(startTasks: start, seeProgress: progress, seeScreenText: text, approve: approve)
    }
}

/// The phone's Live view as the app keeps it: a fresh one per task, every event of a run
/// through the service, and a fresh one when the owner dismisses the run.
@MainActor
final class FedPhoneViewer {
    private(set) var viewer = LiveViewModel()
    private let service: RemoteControlService

    init(_ r: RemoteHarness) {
        service = r.service
        r.base.center.observe { [weak self] event in
            guard let self else { return }
            switch event {
            case .sessionStarted: self.fresh()
            case .session(_, let runEvent): self.service.feedLiveView(self.viewer, runEvent)
            default: break
            }
        }
    }

    func dismiss() { fresh() }

    private func fresh() {
        viewer = LiveViewModel()
        service.resetLiveView(to: viewer)
    }
}
