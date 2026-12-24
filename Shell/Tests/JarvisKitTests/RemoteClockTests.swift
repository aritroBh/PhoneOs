import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The phone's clock, as somebody sets it. The hub goes by it, so a pairing code, a pause
/// after wrong codes and the dates of the log have to stand every change of it.
private final class PhoneTime: Sendable {
    private let ms = Mutex<UInt64>(1_790_000_000_000)

    var now: UInt64 { ms.withLock { $0 } }
    var date: Date { Date(timeIntervalSince1970: Double(now) / 1_000) }
    func pass(_ seconds: UInt64) { ms.withLock { $0 += seconds * 1_000 } }
    func jump(_ seconds: Int64) { ms.withLock { $0 = UInt64(Int64($0) + seconds * 1_000) } }
}

private let hour: Int64 = 3_600
private let day: Int64 = 24 * hour

@Suite("Remote control while the phone's clock is changed", .timeLimit(.minutes(1)))
@MainActor
struct RemoteClockTests {
    private func on(_ name: String, _ time: PhoneTime) async throws -> RemoteHarness {
        let r = RemoteHarness(name, clock: { time.now })
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        return r
    }

    /// What the pairing sheet counts down.
    private func secondsLeft(_ r: RemoteHarness) -> Int {
        guard let offer = r.service.pairing else { return 0 }
        return Int(offer.expiresAtMs) / 1_000 - Int(r.service.nowMs()) / 1_000
    }

    @Test("set back during a pairing: the code still ends after its five minutes, and the sheet counts them", arguments: [-1, -hour, -day, -365 * day])
    func setBack(by jump: Int64) async throws {
        let time = PhoneTime()
        let r = try await on("clock-back", time)
        defer { r.cleanUp() }
        let offer = try r.service.openPairing()
        #expect(secondsLeft(r) == 300)
        time.pass(60)
        r.service.tick()
        #expect(secondsLeft(r) == 240)

        time.jump(jump)
        r.service.tick()
        #expect(secondsLeft(r) == 240, "the sheet promises \(secondsLeft(r)) seconds")
        time.pass(239)
        r.service.tick()
        #expect(secondsLeft(r) == 1)
        time.pass(1)
        r.service.tick()
        #expect(r.service.pairing == nil, "the code outlived its time")
        await #expect(throws: (any Error).self) {
            _ = try await InProcessRemote.pair(code: offer.code, name: "Late", over: r.transport, timeout: .milliseconds(200))
        }
        #expect(r.service.devices.isEmpty)
    }

    @Test("set forward during a pairing: the code ends at once, and the next one has its five minutes", arguments: [hour, day, 365 * day])
    func setForward(by jump: Int64) async throws {
        let time = PhoneTime()
        let r = try await on("clock-forward", time)
        defer { r.cleanUp() }
        try r.service.openPairing()
        time.jump(jump)
        r.service.tick()
        #expect(r.service.pairing == nil)

        // Corrected again: the hub's clock stays ahead, and nothing of that is seen.
        time.jump(-jump)
        r.service.tick()
        try r.service.openPairing()
        #expect(secondsLeft(r) == 300)
        time.pass(120)
        r.service.tick()
        #expect(secondsLeft(r) == 180)
        let device = try await r.pairDevice()
        #expect(r.service.devices.map(\.name) == ["Test Mac"])
        device.close()
    }

    @Test("after a correction of the clock the log has the phone's dates, and a pause is as long as it is")
    func datesAndPause() async throws {
        let time = PhoneTime()
        let r = try await on("clock-log", time)
        defer { r.cleanUp() }
        // The clock was a day ahead, and is corrected while remote control is on.
        time.jump(-day)
        r.service.tick()
        let device = try await r.pairDevice()
        defer { device.close() }
        let entries = r.service.audit.entries
        #expect(entries.contains { $0.text.hasPrefix("Paired") })
        for entry in entries where entry.text.hasPrefix("Paired") || entry.text == "Connected" {
            #expect(abs(entry.at.timeIntervalSince(time.date)) < 1, "\(entry.text) at \(entry.at), the phone says \(time.date)")
        }

        let right = try r.service.openPairing().code.reveal()
        let wrong = Redacted(String(right.first == "A" ? "B" : "A") + right.dropFirst())
        for _ in 1...5 {
            await #expect(throws: RemoteControllerError.self) { try await r.controller().pair(code: wrong, address: .inProcess) }
        }
        let until = r.service.pairingLockedUntilMs
        try #require(until > 0, "five wrong codes did not pause pairing: \(r.service.audit.entries.map(\.text))")
        #expect(until > r.service.nowMs() && until - r.service.nowMs() <= 30_000, "a pause of \(Int64(until) - Int64(r.service.nowMs())) ms")
        let end = time.date.addingTimeInterval(Double(until - r.service.nowMs()) / 1_000).formatted(date: .omitted, time: .standard)
        #expect(r.service.audit.entries.contains { $0.text == "Too many failed tries: paused until \(end)" },
                "\(end) is not in \(r.service.audit.entries.map(\.text))")
    }
}
