import Foundation
import Network
import XCTest
import JarvisCore
import JarvisKit

/// Remote control over real sockets and Bonjour, the phone and its device both in this
/// process: what the in-memory network of the package's tests cannot show. The app's own
/// transport and dialer (`App/RemoteNetwork`) with the real service, hub and client. A
/// paired device finds the phone again after Jarvis was started again there, and when
/// another app has taken its port. (docs/reviews/2026-12-24/remote.md, REM-1.)
final class RemoteNetworkTests: XCTestCase {
    /// The phone's side with a memory instead of the Keychain; it lives as long as the test.
    @MainActor
    private final class Phone {
        let secrets = InMemorySecretStore()
        let service: RemoteControlService
        private let directory = FileManager.default.temporaryDirectory.appendingPathComponent("remote-network-\(UUID().uuidString)")

        private struct Silent: WorkflowNotifier {
            func post(_ note: WorkflowNote, workflow: String) async throws {}
        }

        init() {
            let paths = JarvisPaths(directory: directory)
            let center = TaskCenter(coordinator: JarvisCoordinator(paths: paths, selection: .demo, demoDelay: .zero),
                                    broker: HumanPromptBroker(), settings: { JarvisSettings() })
            let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills))
            service = RemoteControlService(
                secrets: secrets, random: GeneratorRandomSource(), transport: { NetworkRemoteTransport() }, phoneName: "Test phone",
                center: center, runner: WorkflowRunner(library: library, center: center, notifier: Silent()),
                owner: OwnerCheck(port: PhoneWithoutPasscode()), notices: SimulatedNotices()
            )
            // The owner confirms every device that pairs.
            service.onChange = { [weak service] in
                guard let service, let waiting = service.pendingDevices.first else { return }
                try? service.confirm(deviceId: waiting.device.id)
            }
        }

        /// The port the listener has (it is stored when the listener is ready).
        var port: UInt16? {
            guard case .listening = service.status else { return nil }
            return (try? secrets.read(RemoteControlService.portKey)).flatMap { UInt16($0) }
        }

        func end() {
            service.setEnabled(false)
            try? FileManager.default.removeItem(at: directory)
        }
    }

    /// Checks `condition` until it holds or `seconds` have passed.
    @MainActor
    private func wait(_ what: String, seconds: Int = 60, _ condition: () -> Bool) async throws {
        for _ in 0..<(seconds * 20) {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        throw NotReached(what: what)
    }

    private struct NotReached: Error, CustomStringConvertible {
        var what: String
        var description: String { "waited in vain for \(what)" }
    }

    /// A phone that listens, and a device paired with it at the loopback address, as an owner
    /// types it.
    @MainActor
    private func pair() async throws -> (Phone, RemoteControllerModel, UInt16) {
        let phone = Phone()
        phone.service.setEnabled(true)
        try await wait("the listener (\(phone.service.status))") { phone.port != nil }
        let port = try XCTUnwrap(phone.port)
        let device = RemoteControllerModel(
            secrets: InMemorySecretStore(), random: GeneratorRandomSource(), dialer: NetworkRemoteDialer(), deviceName: "Test device",
            policy: ControllerReconnectPolicy(initialDelayMs: 200, maxDelayMs: 1_000, maxAttempts: 30, maxRefusals: 30),
            handshakeTimeout: .seconds(5)
        )
        try await device.pair(code: try phone.service.openPairing().code, address: .host("127.0.0.1", port: port))
        try await wait("the phone's welcome") { device.state.permissions != nil }
        XCTAssertEqual(device.state.address, .host("127.0.0.1", port: port))
        return (phone, device, port)
    }

    @MainActor
    func testPhoneListensWhereItDidAfterJarvisStartsAgain() async throws {
        executionTimeAllowance = 180
        let (phone, device, port) = try await pair()
        defer { device.disconnect(); phone.end() }
        for round in 1...2 {
            phone.service.setEnabled(false)
            try await wait("the loss, round \(round)") { !device.state.isConnected }
            phone.service.setEnabled(true)
            try await wait("the listener again, round \(round)") { phone.port != nil }
            XCTAssertEqual(phone.port, port, "the port changed, round \(round)")
            try await wait("the device back, round \(round)") { device.state.isConnected }
        }
        XCTAssertEqual(phone.service.devices.count, 1)
    }

    @MainActor
    func testPhoneIsFoundByItsAnnouncementWhenItsPortIsTaken() async throws {
        executionTimeAllowance = 180
        let (phone, device, port) = try await pair()
        defer { device.disconnect(); phone.end() }
        phone.service.setEnabled(false)
        try await wait("the loss") { !device.state.isConnected }

        // Another app listens there now, and hangs up on everyone.
        let taken = try NWListener(using: .tcp, on: XCTUnwrap(NWEndpoint.Port(rawValue: port)))
        let ready = expectation(description: "the other app listens")
        taken.stateUpdateHandler = { if case .ready = $0 { ready.fulfill() } }
        taken.newConnectionHandler = { $0.cancel() }
        taken.start(queue: DispatchQueue(label: "dev.jarvis.tests.taken"))
        defer { taken.cancel() }
        await fulfillment(of: [ready], timeout: 30)

        phone.service.setEnabled(true)
        try await wait("a new port") { phone.port != nil && phone.port != port }
        let new = try XCTUnwrap(phone.port)
        try await wait("the device back (\(device.state.entries.map(\.text).suffix(5)))") { device.state.isConnected }
        guard case .host(_, let reached)? = device.state.address else { return XCTFail("address \(String(describing: device.state.address))") }
        XCTAssertEqual(reached, new)
        XCTAssertEqual(phone.service.devices.count, 1, "no second pairing")
    }

    /// The list of phones to pair with leaves this phone itself out by the mark it announces
    /// (`RemoteAnnouncement.others`): what arrives over the network is the mark it knows.
    @MainActor
    func testPhoneKnowsItsOwnAnnouncement() async throws {
        executionTimeAllowance = 120
        let phone = Phone()
        defer { phone.end() }
        phone.service.setEnabled(true)
        try await wait("the listener (\(phone.service.status))") { phone.port != nil }
        let mark = try XCTUnwrap(phone.service.announcedMark)
        let found = await NetworkRemoteDialer().find(for: .seconds(30)) { $0 == mark }
        XCTAssertNotNil(found, "this phone's announcement was not seen, or with another mark")
    }

    /// A search for a phone that is not there ends by itself, and takes nobody else's.
    @MainActor
    func testSearchTakesNoOtherPhone() async throws {
        executionTimeAllowance = 120
        let (phone, device, _) = try await pair()
        defer { device.disconnect(); phone.end() }
        let found = await NetworkRemoteDialer().find(for: .seconds(3)) { _ in false }
        XCTAssertNil(found)
    }
}
