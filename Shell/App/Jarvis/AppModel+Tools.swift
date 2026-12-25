import Foundation
import UIKit
import JarvisCore
import JarvisKit

// The app's side of the native tools and the owner's Shortcuts (JarvisKit/Tools/Native): which
// groups are on, what iOS allows, and the links Shortcuts answers with.

/// What the Connections screen shows beside the settings.
struct ConnectionsScreen: Equatable {
    /// iOS's permissions as they were read last; a group that is missing was not read yet.
    var permissions: [ConnectionGroup: ConnectionPermission] = [:]
    /// Groups about which iOS asks the owner now.
    var asking: Set<ConnectionGroup> = []
    /// Groups that stayed off because iOS did not allow them, until the next touch.
    var refused: Set<ConnectionGroup> = []
    /// The alarms and timers Jarvis set that have not rung yet.
    var alarms: [SetAlarm] = []
    /// Why the last touch on Cancel did nothing.
    var alarmProblem: String?
}

extension AppModel {
    /// The playground gets a phone in memory: no permission is asked for and nothing of the
    /// owner's is read, unless a test wants the simulator's own (`-jarvis-real-connections`).
    static func makeNativeToolkit(_ launch: LaunchOptions, _ paths: JarvisPaths) -> NativeToolkit {
        if launch.playground, !launch.realConnections {
            // The demo's Shortcuts answers through iOS, so its links come in as real ones do.
            return NativeToolsDemo.toolkit(alarms: paths.alarms, used: launch.seedConnections, device: launch.gallery.device) { link in
                Task { @MainActor in await UIApplication.shared.open(link) }
            }
        }
        return NativeToolkit(ports: NativeToolAdapters.ports(), alarms: paths.alarms)
    }

    /// What iOS allows now, for the Connections screen: when it appears, and when the owner is
    /// back from Settings.
    func readConnections() async {
        var permissions: [ConnectionGroup: ConnectionPermission] = [:]
        for group in ConnectionGroup.allCases { permissions[group] = await native.ports.permissions.state(of: group) }
        if permissions != connections.permissions { connections.permissions = permissions }
        await readAlarms()
    }

    private func readAlarms() async {
        let alarms = await native.alarmsSet()
        if alarms != connections.alarms { connections.alarms = alarms }
    }

    /// The owner cancels an alarm Jarvis set.
    func cancelAlarm(_ id: UUID) {
        Task {
            let problem = await native.cancelAlarm(id)
            if problem != connections.alarmProblem { connections.alarmProblem = problem }
            await readAlarms()
        }
    }

    /// The tools a task would get now (the Apps screen shows them).
    func readToolSpecs() async {
        let specs = await coordinator.toolSpecs(settings.connections)
        if specs != toolSpecs { toolSpecs = specs }
    }

    // MARK: - Switches

    /// The owner's touch on a switch. Turning a group on is the one moment iOS asks for its
    /// permission; without it the group stays off.
    func setConnection(_ group: ConnectionGroup, on: Bool) {
        guard !connections.asking.contains(group) else { return }
        connections.refused.remove(group)
        guard on else {
            settings.connections.set(group, on: false)
            return
        }
        connections.asking.insert(group)
        Task {
            // On a copy: iOS may ask for a while, and the settings can change meanwhile.
            var changed = settings.connections
            let result = await ConnectionSwitch(permissions: native.ports.permissions).set(group, on: true, in: &changed)
            connections.permissions[group] = await native.ports.permissions.state(of: group)
            connections.asking.remove(group)
            if result == .done { settings.connections.set(group, on: true) } else { connections.refused.insert(group) }
        }
    }

    /// What the owner should know about `group` now; `nil` when it does what its switch says.
    func connectionNotice(_ group: ConnectionGroup) -> ConnectionNotice? {
        guard !connections.asking.contains(group) else { return nil }
        return ConnectionNotice(group, isOn: settings.connections.isOn(group), permission: connections.permissions[group],
                                wasRefused: connections.refused.contains(group))
    }

    /// "3 on" or "Off", for the row in Control and in Apps.
    var connectionsDetail: String {
        let on = ConnectionGroup.allCases.filter(settings.connections.isOn)
        return on.isEmpty ? "Off" : "\(on.count) on"
    }

    func openPhoneSettings() {
        guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
        UIApplication.shared.open(url)
    }

    // MARK: - Shortcuts

    /// Saves a Shortcut in the list; the reason when it cannot be listed.
    func saveShortcut(_ shortcut: ListedShortcut) -> ListedShortcut.Problem? {
        var changed = settings.connections
        do throws(ListedShortcut.Problem) {
            try changed.save(shortcut)
        } catch {
            return error
        }
        settings.connections = changed
        return nil
    }

    func removeShortcut(_ id: UUID) {
        settings.connections.removeShortcut(id: id)
    }

    /// "Run once to test": the owner's own touch, not a task.
    func runShortcutOnce(_ shortcut: ListedShortcut, text: String) async -> ShortcutRunner.Ending {
        await native.runOnce(shortcut, text: text)
    }
}
