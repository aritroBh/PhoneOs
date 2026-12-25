import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Stop, the lock and the time limit end the wait for a tool at once, while the tool may still
/// wait for iOS. What it finds then must not be written, played or deleted any more (SEC-18).
@Suite("A tool whose task was stopped", .timeLimit(.minutes(1)))
struct StoppedToolTests {
    struct Call: Sendable, CustomTestStringConvertible {
        var tool: String
        var arguments: [String: JSONValue]
        var testDescription: String { tool }
    }

    /// Every tool that changes something, each with a call that works.
    static let calls = [
        Call(tool: "calendar_add", arguments: ["title": "Dinner with Sam", "start": "2026-12-25T19:00"]),
        Call(tool: "calendar_delete", arguments: ["title": "Dentist", "day": "2026-12-28"]),
        Call(tool: "reminders_add", arguments: ["title": "Water the plants"]),
        Call(tool: "reminders_done", arguments: ["title": "Milk"]),
        Call(tool: "alarm_set", arguments: ["time": "2026-12-25T06:30", "title": "Work"]),
        Call(tool: "timer_set", arguments: ["length": "00:10:00"]),
        Call(tool: "alarm_cancel", arguments: ["title": "Gym"]),
        Call(tool: "music_play", arguments: ["name": "Kind of Blue"]),
        Call(tool: "music_control", arguments: ["action": "pause"]),
    ]

    @Test("changes nothing any more, though iOS was still reading when it was stopped", arguments: calls)
    func stopped(_ call: Call) async {
        #expect(await changes(call, stop: false), "it changed nothing without a stop either: this test would notice nothing")
        #expect(await !changes(call, stop: true), "it went on after the stop")
    }

    @Test("no tool that changes something is missing here")
    func complete() async {
        let reading: Set = ["calendar_find", "reminders_find", "contacts_find", "alarms_list", "location_now", "device_status"]
        let all = Set(await NativeKit().host().toolSpecs().map(\.name))
        #expect(all.subtracting(reading) == Set(Self.calls.map(\.tool)))
    }

    /// Whether `call` changed anything on the phone, given that iOS answers only after its task
    /// was stopped (or not).
    private func changes(_ call: Call, stop: Bool) async -> Bool {
        let kit = NativeKit { state, clock in
            state.events = [NativeKit.event(clock, "Dentist", "2026-12-28T09:00", "2026-12-28T10:00")]
            state.reminders = [ReminderItem(id: "1", title: "Milk", list: "Groceries")]
            state.library = [MusicItem(id: "1", kind: .album, name: "Kind of Blue", artist: "Miles Davis")]
            state.playing = NowPlaying(title: "So What", artist: "Miles Davis", playing: true)
        }
        _ = await kit.said("alarm_set", ["time": "2026-12-25T07:00", "title": "Gym"])
        let slow = SlowPhone(kit.phone)
        var ports = kit.phone.ports
        (ports.calendar, ports.reminders, ports.alarms, ports.music) = (slow, slow, slow, slow)
        let toolkit = NativeToolkit(ports: ports, alarms: kit.directory.appendingPathComponent("alarms.json"), time: kit.clock)
        let host = toolkit.host(base: ToolRegistry(), settings: kit.settings, runner: nil)
        let before = await Self.everything(on: kit)

        let task = Task { await host.execute(ToolCall(name: call.tool, argsJson: JSONValue.object(call.arguments).text)) }
        await slow.untilAsked()
        if stop { task.cancel() }
        slow.letGo()
        let result = await task.value
        #expect(result.ok != stop, "\(result.error ?? result.output)")
        return await Self.everything(on: kit) != before
    }

    /// What a tool can change, and what Jarvis's own list says of the alarms.
    private static func everything(on kit: NativeKit) async -> [String] {
        let now = kit.phone.now
        return [now.events.map(\.title), now.reminders.map(\.title), now.done.map(\.title), now.alarms.keys.map(\.uuidString).sorted()].map(\.description)
            + [String(describing: now.playing), await kit.said("alarms_list")]
    }
}

/// iOS that takes its time to read, and goes on with it also when nobody waits any more, as
/// EventKit does with the reminders.
private final class SlowPhone: CalendarPort, RemindersPort, AlarmsPort, MusicPort {
    private let phone: InMemoryNativePhone
    /// The reads that are held back; `nil` once they were let go.
    private let held = Mutex<[CheckedContinuation<Void, Never>]?>([])
    private let asked = AsyncStream<Void>.makeStream()

    init(_ phone: InMemoryNativePhone) { self.phone = phone }

    private func read() async {
        asked.continuation.yield()
        await withCheckedContinuation { continuation in
            let isFree = held.withLock { waiting in
                waiting?.append(continuation)
                return waiting == nil
            }
            if isFree { continuation.resume() }
        }
    }

    func untilAsked() async {
        for await _ in asked.stream { return }
    }

    func letGo() {
        let waiting = held.withLock { waiting in
            defer { waiting = nil }
            return waiting ?? []
        }
        for continuation in waiting { continuation.resume() }
    }

    func events(from start: Date, to end: Date) async throws -> [CalendarEvent] {
        await read()
        return try await phone.events(from: start, to: end)
    }
    func calendars() async throws -> [String] { try await phone.calendars() }
    func add(_ event: NewCalendarEvent) async throws -> CalendarEvent { try await phone.add(event) }
    func delete(_ event: CalendarEvent) async throws { try await phone.delete(event) }

    func open() async throws -> [ReminderItem] {
        await read()
        return try await phone.open()
    }
    func lists() async throws -> [String] { try await phone.lists() }
    func add(title: String, due: ReminderItem.Due?, list: String?, notes: String?) async throws -> ReminderItem {
        try await phone.add(title: title, due: due, list: list, notes: notes)
    }
    func complete(_ reminder: ReminderItem) async throws { try await phone.complete(reminder) }

    func scheduled() async throws -> Set<UUID> {
        await read()
        return try await phone.scheduled()
    }
    func schedule(id: UUID, title: String, when: AlarmWhen) async throws { try await phone.schedule(id: id, title: title, when: when) }
    func cancel(id: UUID) async throws { try await phone.cancel(id: id) }

    func items(_ kind: MusicKind, containing word: String?) async throws -> [MusicItem] {
        await read()
        return try await phone.items(kind, containing: word)
    }
    func nowPlaying() async throws -> NowPlaying? {
        await read()
        return try await phone.nowPlaying()
    }
    func play(_ item: MusicItem, shuffled: Bool) async throws { try await phone.play(item, shuffled: shuffled) }
    func control(_ action: MusicAction) async throws { try await phone.control(action) }
}
