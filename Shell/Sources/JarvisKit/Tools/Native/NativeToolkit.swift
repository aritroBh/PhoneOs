import Foundation
import JarvisCore
import Synchronization

/// The native tools and the owner's Shortcuts, over what the app gives them to reach the
/// phone with. One per app; `host` makes what one run offers.
public final class NativeToolkit: Sendable {
    public let ports: NativePorts
    /// Waits for Shortcuts' answers; the app hands it every link it receives.
    public let returns: ShortcutReturns
    private let time: PhoneClock
    private let alarmBook: AlarmBook
    private let shortcutLimit: Duration
    /// The owner's connections as they were changed last; `nil` while nothing was changed.
    private let changed = Mutex<ConnectionSettings?>(nil)

    /// `alarms` is the file with the list of alarms Jarvis set.
    public init(ports: NativePorts, alarms: URL, time: PhoneClock = PhoneClock(), returns: ShortcutReturns = ShortcutReturns(),
                shortcutLimit: Duration = ShortcutRunner.defaultLimit) {
        self.ports = ports
        self.time = time
        self.returns = returns
        self.alarmBook = AlarmBook(fileURL: alarms)
        self.shortcutLimit = shortcutLimit
    }

    /// The tools of one run: `base` (the clock) and those of the groups that are on in
    /// `settings` and that iOS allows now. `runner` opens links while Jarvis is behind
    /// another app.
    public func host(base: any ToolHost, settings: ConnectionSettings, runner: (any PhoneRunner)?) -> any ToolHost {
        ConnectedToolHost(toolkit: self, base: base, settings: settings, runner: runner)
    }

    /// The owner touched a switch or the list of Shortcuts. What was taken away ends at once,
    /// also for a task that is running; what was added is offered from the next task on.
    public func ownerChanged(_ settings: ConnectionSettings) {
        changed.withLock { $0 = settings }
    }

    /// Whether the tools of `group` can be offered: on, and allowed by iOS.
    public func isOffered(_ group: ConnectionGroup, in settings: ConnectionSettings) async -> Bool {
        guard settings.isOn(group) else { return false }
        return await ports.permissions.state(of: group).allows
    }

    /// Runs a Shortcut once for the owner ("Run once to test"), without a task and its limit:
    /// five minutes, so that one that asks something can be answered.
    public func runOnce(_ shortcut: ListedShortcut, text: String?) async -> ShortcutRunner.Ending {
        await ShortcutRunner(returns: returns, openers: [ports.links], limit: .seconds(300))
            .run(shortcut, text: shortcut.takesText ? text : nil)
    }

    /// The alarms and timers Jarvis set that iOS still has, soonest first; none without the
    /// permission.
    public func alarmsSet() async -> [SetAlarm] {
        guard await ports.permissions.state(of: .alarms).allows else { return [] }
        return (try? await alarmTools.set()) ?? []
    }

    /// The owner cancels one of them; why it was not possible, if it was not.
    public func cancelAlarm(_ id: UUID) async -> String? {
        do {
            try await alarmTools.cancel(id: id)
            return nil
        } catch {
            return "It could not be cancelled: \(error)"
        }
    }

    private var alarmTools: AlarmTools { AlarmTools(port: ports.alarms, book: alarmBook, time: time) }

    private func shortcutRunner(_ runner: (any PhoneRunner)?) -> ShortcutRunner {
        ShortcutRunner(returns: returns, openers: [ports.links] + (runner.map { [RunnerLinkOpener(runner: $0)] } ?? []), limit: shortcutLimit)
    }

    // MARK: - Tools

    fileprivate struct Tool {
        var spec: ToolSpec
        var run: @Sendable (NativeArguments) async throws -> String
    }

    /// The tools of `group` under `settings`, whether it is on or not.
    fileprivate func tools(of group: ConnectionGroup, _ settings: ConnectionSettings, runner: (any PhoneRunner)?) -> [Tool] {
        typealias S = NativeToolSpecs
        switch group {
        case .calendar:
            let t = CalendarTools(port: ports.calendar, time: time)
            return [Tool(spec: S.calendarFind, run: t.find), Tool(spec: S.calendarAdd, run: t.add), Tool(spec: S.calendarDelete, run: t.delete)]
        case .reminders:
            let t = ReminderTools(port: ports.reminders, time: time)
            return [Tool(spec: S.remindersFind, run: t.find), Tool(spec: S.remindersAdd, run: t.add), Tool(spec: S.remindersDone, run: t.done)]
        case .contacts:
            let permissions = ports.permissions
            let t = ContactTools(port: ports.contacts, onlyChosen: { await permissions.state(of: .contacts) == .partly })
            return [Tool(spec: S.contactsFind, run: t.find)]
        case .alarms:
            let t = alarmTools
            return [Tool(spec: S.alarmSet, run: t.setAlarm), Tool(spec: S.timerSet, run: t.setTimer),
                    Tool(spec: S.alarmsList, run: t.list), Tool(spec: S.alarmCancel, run: t.cancel)]
        case .music:
            let t = MusicTools(port: ports.music)
            return [Tool(spec: S.musicPlay, run: t.play), Tool(spec: S.musicControl, run: t.control)]
        case .location:
            return [Tool(spec: S.locationNow, run: LocationTools(port: ports.location).now)]
        case .device:
            return [Tool(spec: S.deviceStatus, run: DeviceTools(port: ports.device).status)]
        case .shortcuts:
            let t = ShortcutTools(runner: shortcutRunner(runner))
            return settings.shortcuts.map { shortcut in
                Tool(spec: ShortcutTools.spec(shortcut), run: { try await t.run(shortcut, $0) })
            }
        }
    }

    fileprivate func arguments(_ given: ToolArguments) -> NativeArguments { NativeArguments(given, time: time) }

    /// Why the owner does not want the tool `name` of `group` used now, by a task that was
    /// started with `settings`; `nil` when nothing was taken away.
    fileprivate func ownersRefusal(_ group: ConnectionGroup, _ name: String, startedWith settings: ConnectionSettings) -> String? {
        let now = changed.withLock { $0 } ?? settings
        guard settings.isOn(group), now.isOn(group) else { return "\(group.title) is switched off in Jarvis's Connections." }
        // The question rules of the task know the Shortcut as it was listed at its start.
        if group == .shortcuts, let given = settings.shortcuts.first(where: { ShortcutTools.toolName($0) == name }), !now.shortcuts.contains(given) {
            return "The owner changed the list of Shortcuts while this task ran; “\(given.name)” is not for it any more."
        }
        return nil
    }
}

/// What one run offers and calls: the groups and Shortcuts that were on when it started. Before
/// every call it is read again whether the owner still wants it (`NativeToolkit.ownerChanged`)
/// and iOS still allows it, because both can be taken away at any moment. Neither listing nor
/// calling a tool ever asks for a permission.
struct ConnectedToolHost: ToolHost {
    let toolkit: NativeToolkit
    let base: any ToolHost
    let settings: ConnectionSettings
    let runner: (any PhoneRunner)?

    func toolSpecs() async -> [ToolSpec] {
        var specs = await base.toolSpecs()
        for group in ConnectionGroup.allCases where await toolkit.isOffered(group, in: settings) {
            specs += toolkit.tools(of: group, settings, runner: runner).map(\.spec)
        }
        return specs
    }

    func execute(_ call: ToolCall) async -> ToolResult {
        for group in ConnectionGroup.allCases {
            guard let tool = toolkit.tools(of: group, settings, runner: runner).first(where: { $0.spec.name == call.name }) else { continue }
            if let why = await refusal(group, call.name) { return ToolResult(ok: false, output: "", error: why) }
            // A registry of its own checks the arguments and turns errors into results.
            let registry = ToolRegistry()
            let toolkit = toolkit
            registry.register(tool.spec) { try await tool.run(toolkit.arguments($0)) }
            return await registry.execute(call)
        }
        return await base.execute(call)
    }

    /// Why the tool `name` of `group` cannot be called now, `nil` when it can.
    private func refusal(_ group: ConnectionGroup, _ name: String) async -> String? {
        if let why = toolkit.ownersRefusal(group, name, startedWith: settings) { return why }
        return switch await toolkit.ports.permissions.state(of: group) {
        case .notNeeded, .allowed, .partly: nil
        case .notAsked: "iOS has not been asked to let Jarvis use \(group.title). The owner can do that in Jarvis's Connections."
        case .denied: "iOS does not let Jarvis use \(group.title). The owner can allow it in Settings."
        case .restricted: "\(group.title) is restricted on this iPhone (Screen Time or a profile)."
        }
    }
}

/// Switches groups on and off for the owner. Switching on is the one moment iOS may ask for a
/// permission.
public struct ConnectionSwitch: Sendable {
    let permissions: any PermissionPort

    public init(permissions: any PermissionPort) {
        self.permissions = permissions
    }

    /// What the owner has to be told after a switch.
    public enum Result: Sendable, Equatable {
        case done
        /// iOS does not allow it: the group stays off.
        case notAllowed(ConnectionPermission)
    }

    /// Sets `group` in `settings`. On asks iOS first, when iOS has not asked before, and the
    /// group goes on only if iOS allows it.
    public func set(_ group: ConnectionGroup, on: Bool, in settings: inout ConnectionSettings) async -> Result {
        guard on else {
            settings.set(group, on: false)
            return .done
        }
        var state = await permissions.state(of: group)
        if state == .notAsked { state = await permissions.request(group) }
        guard state.allows else { return .notAllowed(state) }
        settings.set(group, on: true)
        return .done
    }
}
