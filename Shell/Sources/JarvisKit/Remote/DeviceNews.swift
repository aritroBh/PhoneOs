import Foundation
import JarvisCore

/// Which devices were let in or may do more, and since when: what Ask says until the owner has
/// looked at Remote control (`RemoteControlService.hasDeviceNews`). Whoever did it holds the phone
/// at that moment and could end the line by looking there at once, so a look counts only
/// `staysMs` later.
@MainActor
final class DeviceNews {
    static let secretKey = "remote-device-news"
    /// Not "the next day": midnight can be a minute away.
    static let staysMs: UInt64 = 12 * 3_600_000

    private let secrets: any SecretStore
    /// By device, on the phone's clock.
    private var since: [String: UInt64] = [:]

    init(secrets: any SecretStore) {
        self.secrets = secrets
    }

    var isEmpty: Bool { since.isEmpty }

    /// Adds what an earlier launch saved.
    func load() {
        guard let text = try? secrets.read(Self.secretKey),
              let saved = try? JSONDecoder().decode([String: UInt64].self, from: Data(text.utf8)) else { return }
        since.merge(saved) { max($0, $1) }
    }

    /// `device` gets what `call` gives it. Saved before that, so that no kill leaves a device
    /// behind of which Ask does not speak.
    func add(_ device: String, at nowMs: UInt64, _ call: () throws -> Void) rethrows {
        let before = since
        set(before.merging([device: nowMs]) { $1 })
        do {
            try call()
        } catch {
            set(before)
            throw error
        }
    }

    /// Devices that are gone are no news.
    func keep(_ devices: Set<String>) {
        set(since.filter { devices.contains($0.key) })
    }

    /// The owner looks at Remote control.
    func seen(at nowMs: UInt64) {
        set(since.filter { nowMs < $0.value || nowMs - $0.value < Self.staysMs })
    }

    private func set(_ new: [String: UInt64]) {
        guard new != since else { return }
        since = new
        // What cannot be saved holds for this launch.
        if new.isEmpty {
            try? secrets.delete(Self.secretKey)
        } else if let json = try? JSONEncoder().encode(new) {
            try? secrets.write(Self.secretKey, String(decoding: json, as: UTF8.self))
        }
    }
}

extension RemotePermissions {
    /// Whether these allow something that `old` does not.
    func adds(to old: RemotePermissions?) -> Bool {
        guard let old else { return true }
        // (A permission the core adds later does not compile here before somebody has seen it.)
        return self != RemotePermissions(startTasks: startTasks && old.startTasks, seeProgress: seeProgress && old.seeProgress,
                                         seeScreenText: seeScreenText && old.seeScreenText, approve: approve && old.approve)
    }
}
