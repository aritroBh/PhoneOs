import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// What the owner and two devices did before the phone was killed.
@MainActor
private final class DeviceLife {
    let r: RemoteHarness
    let desk: RemoteControllerModel
    let sofa: RemoteControllerModel
    let deskSecrets = InMemorySecretStore()
    let sofaSecrets = InMemorySecretStore()
    /// Every pairing code that was shown.
    var codes: [Redacted<String>] = []
    /// What the owner asked for, and which of it Jarvis carried out without being killed in it.
    var wantedConfirmed: Set<String> = [], confirmed: Set<String> = []
    var wantedRemoved: Set<String> = [], removed: Set<String> = []
    var permissionsSet = false
    var deskId: String?, sofaId: String?
    static let permissions = RemotePermissions.device(text: true, approve: true)

    init(_ r: RemoteHarness) {
        self.r = r
        r.autoConfirm = false
        desk = r.controller(secrets: deskSecrets)
        sofa = r.controller(secrets: sofaSecrets)
    }

    private struct Killed: Error {}

    /// Waits for `condition`, or finds that the phone was killed.
    private func until(_ what: String, _ condition: @MainActor () -> Bool) async throws {
        try await eventually(what) { condition() || r.secrets.isDead }
        if r.secrets.isDead { throw Killed() }
    }

    /// Something the owner does. `done` is told only when the phone lived through it.
    private func owner(_ act: () throws -> Void) throws {
        do { try act() } catch { if !r.secrets.isDead { throw error } }
        if r.secrets.isDead { throw Killed() }
    }

    private func pair(_ controller: RemoteControllerModel, _ keep: (String) -> Void) async throws {
        try owner { codes.append(try r.service.openPairing().code) }
        guard let code = codes.last else { return }
        _ = try? await controller.pair(code: code, address: .inProcess)
        try await until("the device that waits for the owner") { !r.service.pendingDevices.isEmpty }
        let id = try #require(r.service.pendingDevices.first?.device.id)
        keep(id)
        wantedConfirmed.insert(id)
        try owner { try r.service.confirm(deviceId: id) }
        confirmed.insert(id)
        try await until("the welcome") { controller.state.permissions != nil }
    }

    /// Two devices are paired, one runs a task, is renamed and removed. Returns whether the phone
    /// lived to the end.
    func run() async throws -> Bool {
        do {
            r.service.setEnabled(true)
            try await until("the listener") { r.transport.isListening }
            try await pair(desk) { deskId = $0 }
            let id = try #require(deskId)
            try owner { try r.service.setPermissions(deviceId: id, Self.permissions) }
            permissionsSet = true
            try await until("the permissions on the device") { desk.state.permissions == Self.permissions }
            try desk.startTask("Turn off Wi-Fi")
            try await until("the question") { desk.state.canAnswer }
            try desk.answer(approved: true, to: desk.state.question?.requestId)
            try await until("the end of the task") { !r.base.center.isBusy && !r.base.history.isEmpty }
            try owner { try r.service.rename(deviceId: id, to: "Desk") }
            try await pair(sofa) { sofaId = $0 }
            wantedRemoved.insert(id)
            try owner { try r.service.revoke(deviceId: id) }
            removed.insert(id)
            try await until("the device to hear that it was removed") { !desk.state.isConnected }
            return true
        } catch is Killed {
            r.kill()
            return false
        }
    }
}

@Suite("The phone is killed at a write of what remote control saves", .timeLimit(.minutes(2)))
@MainActor
struct RemoteKillTests {
    private func phone(_ name: String, after dead: RemoteHarness? = nil, clock: (@Sendable () -> UInt64)? = nil) -> RemoteHarness {
        RemoteHarness(name, rules: ScriptedOwner.Rules(approve: [], decline: [], yes: nil), clock: clock, relaunchOf: dead)
    }

    @Test("before and after every write: devices are as they were or as they became, nothing runs, no old code and no old answer counts, and the phone can be used")
    func everyWrite() async throws {
        let whole = DeviceLife(phone("remote-kill"))
        #expect(try await whole.run())
        let writes = whole.r.secrets.writes.withLock { $0 }
        whole.r.cleanUp()
        #expect(writes >= 8, "\(writes)")

        for at in 0..<writes {
            for afterwards in [false, true] {
                try await killed(at, afterwards: afterwards, of: writes)
            }
        }
    }

    private func killed(_ at: Int, afterwards: Bool, of writes: Int) async throws {
        let when = "killed \(afterwards ? "after" : "before") write \(at) of \(writes)"
        let first = phone("remote-kill")
        first.secrets.end.withLock { $0 = .init(at: at, afterwards: afterwards) }
        let life = DeviceLife(first)
        _ = try await life.run()
        #expect(first.secrets.isDead, "\(when): it was not")
        // What the devices show: the phone is gone, there is nothing to stop and nothing to answer.
        for controller in [life.desk, life.sofa] {
            try await eventually("\(when): the devices to notice") { !controller.state.isConnected }
            #expect(!controller.state.canStop && !controller.state.canAnswer, "\(when)")
            controller.disconnect()
        }

        // Jarvis is opened again.
        let time = Mutex(UInt64(Date().timeIntervalSince1970 * 1_000))
        let r = phone("remote-kill-next", after: first, clock: { time.withLock { $0 } })
        r.autoConfirm = false
        defer { r.cleanUp() }
        r.service.setEnabled(true)
        try await eventually("\(when): the listener") { r.transport.isListening }

        // Nothing goes on by itself.
        #expect(!r.base.center.isBusy && r.base.center.broker.pending == nil && r.service.pairing == nil, "\(when)")
        #expect(r.base.history.count <= 1 && r.base.history.allSatisfy { $0.status == .success || $0.status == .interrupted }, "\(when): \(r.base.history)")

        // The devices are the ones the owner left.
        let devices = Set(r.service.devices.map(\.id)), pending = Set(r.service.pendingDevices.map(\.device.id))
        #expect(devices.isSubset(of: life.wantedConfirmed), "\(when): a device nobody confirmed")
        #expect(life.confirmed.subtracting(life.wantedRemoved).isSubset(of: devices), "\(when): a device was lost")
        #expect(devices.isDisjoint(with: life.removed), "\(when): a removed device is back")
        #expect(devices.isDisjoint(with: pending), "\(when)")
        if life.permissionsSet, let desk = r.service.devices.first(where: { $0.id == life.deskId }) {
            #expect(desk.permissions == DeviceLife.permissions, "\(when): \(desk.permissions)")
        }
        #expect(devices.isEmpty || r.service.hasDeviceNews, "\(when): a device came in and Ask does not say so")

        // No code that was shown before opens the phone.
        for code in life.codes {
            await #expect(throws: (any Error).self, "\(when): an old code works") {
                try await r.controller().pair(code: code, address: .inProcess)
            }
        }

        // Each device finds the phone again if the phone has it, and says so if not.
        for (secrets, seen) in [(life.deskSecrets, life.deskId), (life.sofaSecrets, life.sofaId)] {
            let controller = r.controller(secrets: secrets)
            controller.activate()
            guard controller.state.isPaired else { continue }
            // Killed right after the phone kept the device: nobody saw it in the list before.
            if let id = seen ?? pending.first, devices.contains(id) || pending.contains(id) {
                try await eventually("\(when): the device comes back") { controller.state.isConnected }
                if pending.contains(id) {
                    try await eventually("\(when): it still waits for the owner") { controller.state.awaitingConfirmation != nil }
                    #expect(!controller.state.canStartTask, "\(when)")
                } else {
                    try await eventually("\(when): it may do what it might") { controller.state.permissions != nil }
                }
            } else {
                try await eventually("\(when): the device hears that it is not known") {
                    if case .disconnected(let why) = controller.state.phase { why.reason == .notAccepted || why.reason == .refused } else { false }
                }
            }
            controller.disconnect()
        }

        // One the owner never confirmed is gone after its ten minutes.
        time.withLock { $0 += 11 * 60_000 }
        r.service.tick()
        #expect(r.service.pendingDevices.isEmpty, "\(when)")

        // And a new device can be paired.
        let new = r.controller()
        try await new.pair(code: try r.service.openPairing().code, address: .inProcess)
        try await eventually("\(when): the new device waits") { r.service.pendingDevices.count == 1 }
        try r.service.confirm(deviceId: try #require(r.service.pendingDevices.first?.device.id))
        try await eventually("\(when): the new device may do something") { new.state.canStartTask }
        new.disconnect()
    }
}

@Suite("The saved list of paired devices cannot be used", .timeLimit(.minutes(1)))
@MainActor
struct RemoteRefusedStateTests {
    /// A phone with one paired device, closed; returns it with what it saved.
    private func closedPhone(_ name: String) async throws -> (RemoteHarness, saved: String, device: InMemorySecretStore) {
        let r = RemoteHarness(name)
        let device = InMemorySecretStore()
        try await r.pair(r.controller(secrets: device))
        r.kill()
        return (r, try #require(try r.secrets.inner.read(RemoteControlService.secretKey)), device)
    }

    private func isProblem(_ r: RemoteHarness) -> Bool { if case .storeProblem = r.service.status { true } else { false } }

    @Test("damaged, or from a newer Jarvis: nothing listens until the owner starts again without it; the list is kept, and devices can be paired",
          arguments: ["cut off", "not JSON", "newer"])
    func refused(how: String) async throws {
        let (dead, saved, device) = try await closedPhone("remote-refused")
        let bad = switch how {
        case "cut off": String(saved.prefix(saved.count / 2))
        case "not JSON": "\u{0}\u{0}\u{0}"
        default: #"{"schema_version":999,"devices":[]}"#
        }
        try dead.secrets.inner.write(RemoteControlService.secretKey, bad)

        let r = RemoteHarness("remote-refused-next", relaunchOf: dead)
        defer { r.cleanUp() }
        r.service.setEnabled(true)
        #expect(isProblem(r) && r.service.savedStateRefused && !r.service.isOn && !r.transport.isListening)
        // Reading it again changes nothing, and nobody loses it by trying.
        #expect(!r.service.ensureListening())
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        #expect(isProblem(r) && r.service.savedStateRefused)
        #expect(try r.secrets.inner.read(RemoteControlService.secretKey) == bad)

        // The Keychain does not take it: as before, with the reason.
        r.secrets.failWrites.withLock { $0 = true }
        #expect(throws: RemoteControlError.self) { try r.service.startAgainWithoutDevices() }
        #expect(isProblem(r) && r.service.savedStateRefused)
        #expect(try r.secrets.inner.read(RemoteControlService.secretKey) == bad)
        r.secrets.failWrites.withLock { $0 = false }

        try r.service.startAgainWithoutDevices()
        try await eventually("the listener") { r.transport.isListening }
        #expect(r.service.devices.isEmpty && r.service.pendingDevices.isEmpty && !r.service.savedStateRefused)
        #expect(try r.secrets.inner.read(RemoteControlService.refusedKey) == bad, "the list was thrown away")
        #expect(r.service.audit.entries.contains { $0.isWarning && $0.text.contains("without the paired devices") })
        // The old device is a stranger now; it is paired like a new one.
        let old = r.controller(secrets: device)
        old.activate()
        try await eventually("the old device is refused") { if case .disconnected(let why) = old.state.phase { why.reason == .notAccepted } else { false } }
        old.disconnect()
        try await r.pair(r.controller(secrets: device))
        #expect(r.service.devices.count == 1)
        // Pressed again (a double tap): nothing is taken away.
        try r.service.startAgainWithoutDevices()
        #expect(r.service.devices.count == 1 && r.service.isOn)
    }

    @Test("killed while the owner starts again without it: the damaged list is there, and the owner is asked again or it is done")
    func killedWhileStartingAgain() async throws {
        for at in 0..<2 {
            for afterwards in [false, true] {
                let (dead, _, _) = try await closedPhone("remote-refused-kill")
                try dead.secrets.inner.write(RemoteControlService.secretKey, "damaged")
                let first = RemoteHarness("remote-refused-first", relaunchOf: dead)
                first.service.setEnabled(true)
                first.secrets.end.withLock { $0 = .init(at: at, afterwards: afterwards) }
                #expect(throws: (any Error).self) { try first.service.startAgainWithoutDevices() }
                first.kill()

                let r = RemoteHarness("remote-refused-second", relaunchOf: first)
                defer { r.cleanUp() }
                r.service.setEnabled(true)
                let kept = [RemoteControlService.secretKey, RemoteControlService.refusedKey].compactMap { try? r.secrets.inner.read($0) }
                #expect(kept.contains("damaged"), "write \(at), \(afterwards ? "after" : "before")")
                #expect(r.service.savedStateRefused || (r.service.isOn && r.service.devices.isEmpty))
            }
        }
    }

    @Test("not readable at the start (before the first unlock): it starts with its devices when Jarvis is opened, and never after the owner switched it off")
    func readLater() async throws {
        let (dead, _, device) = try await closedPhone("remote-later")
        let r = RemoteHarness("remote-later-next", relaunchOf: dead)
        defer { r.cleanUp() }
        r.secrets.failReads.withLock { $0 = true }
        r.service.setEnabled(true)
        #expect(isProblem(r) && !r.service.savedStateRefused)
        #expect(!r.service.ensureListening(), "it cannot be read yet")
        // Nothing is thrown away because it could not be read.
        try r.service.startAgainWithoutDevices()
        #expect(r.service.devices.isEmpty && !r.service.isOn)

        r.secrets.failReads.withLock { $0 = false }
        r.service.setEnabled(false)
        #expect(!r.service.ensureListening() && !r.service.isOn, "it came on although the owner switched it off")

        r.secrets.failReads.withLock { $0 = true }
        r.service.setEnabled(true)
        r.secrets.failReads.withLock { $0 = false }
        #expect(r.service.ensureListening())
        try await eventually("the listener") { r.transport.isListening }
        #expect(r.service.devices.count == 1)
        let c = r.controller(secrets: device)
        c.activate()
        try await eventually("its device") { c.state.isConnected }
    }
}
