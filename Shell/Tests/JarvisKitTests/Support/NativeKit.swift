import Foundation
import JarvisCore
@testable import JarvisKit

/// The native tools over an in-memory phone whose clock stands still, with every group on.
struct NativeKit {
    let phone: InMemoryNativePhone
    let toolkit: NativeToolkit
    let clock: PhoneClock
    var settings: ConnectionSettings
    let directory: URL

    /// Thursday, 24 December 2026, 20:13 in Berlin unless said otherwise.
    init(_ local: String = "2026-12-24T20:13", zone: String = "Europe/Berlin", settings: ConnectionSettings? = nil,
         shortcutLimit: Duration = .seconds(5), _ fill: (inout InMemoryNativePhone.State, PhoneClock) -> Void = { _, _ in }) {
        clock = JarvisKitTests.clock(local, zone)
        var state = InMemoryNativePhone.State()
        for group in ConnectionGroup.allCases where state.permissions[group] == nil { state.permissions[group] = .allowed }
        fill(&state, clock)
        let returns = ShortcutReturns()
        phone = InMemoryNativePhone(state)
        directory = FileManager.default.temporaryDirectory.appendingPathComponent("native-\(UUID().uuidString)")
        toolkit = NativeToolkit(ports: phone.ports, alarms: directory.appendingPathComponent("alarms.json"), time: clock, returns: returns, shortcutLimit: shortcutLimit)
        self.settings = settings ?? ConnectionSettings(on: Set(ConnectionGroup.allCases))
    }

    func host(runner: (any PhoneRunner)? = nil) -> any ToolHost {
        toolkit.host(base: ToolRegistry(), settings: settings, runner: runner)
    }

    func call(_ name: String, _ arguments: [String: JSONValue] = [:]) async -> ToolResult {
        await host().execute(ToolCall(name: name, argsJson: JSONValue.object(arguments).text))
    }

    /// The answer of a call that must work.
    func said(_ name: String, _ arguments: [String: JSONValue] = [:]) async -> String {
        let result = await call(name, arguments)
        return result.ok ? result.output : "FAILED: \(result.error ?? "")"
    }

    /// The error of a call that must not.
    func refused(_ name: String, _ arguments: [String: JSONValue] = [:]) async -> String {
        let result = await call(name, arguments)
        return result.ok ? "WORKED: \(result.output)" : result.error ?? ""
    }

    func date(_ local: String) -> Date { try! clock.moment(local).date }

    func event(_ title: String, _ start: String, _ end: String, place: String? = nil, notes: String? = nil, calendar: String = "Home",
               repeats: Bool = false, canChange: Bool = true) -> CalendarEvent {
        Self.event(clock, title, start, end, place: place, notes: notes, calendar: calendar, repeats: repeats, canChange: canChange)
    }

    static func event(_ clock: PhoneClock, _ title: String, _ start: String, _ end: String, place: String? = nil, notes: String? = nil,
                      calendar: String = "Home", repeats: Bool = false, canChange: Bool = true) -> CalendarEvent {
        CalendarEvent(id: "\(title)@\(start)", title: title, start: try! clock.moment(start).date, end: try! clock.moment(end).date,
                      place: place, notes: notes, calendar: calendar, repeats: repeats, canChange: canChange)
    }
}

extension JSONValue {
    /// The value as JSON text.
    var text: String { String(decoding: try! JSONEncoder().encode(self), as: UTF8.self) }
}

extension NativeToolsDemo {
    /// Shortcuts' answer to the run that `link` started, taken in at once.
    static func answer(_ link: URL, as text: String, to returns: ShortcutReturns) {
        if let back = answer(to: link, text) { returns.receive(back) }
    }
}
