import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Pairing by scanning the code instead of typing it, and the row of a phone that waits for its
// code (docs/reviews/2026-12-24/product-gaps.md, GAP-10). The phone's side is the real one.

@Suite("Pairing by the camera", .timeLimit(.minutes(1)))
@MainActor
struct PairingScanTests {
    /// The phone's clock, moved by hand.
    private final class Time: Sendable {
        private let ms = Mutex<UInt64>(1_790_000_000_000)
        var now: UInt64 { ms.withLock { $0 } }
        func pass(seconds: UInt64) { ms.withLock { $0 += seconds * 1_000 } }
    }

    private func phone(_ name: String, _ time: Time = Time()) async throws -> RemoteHarness {
        let r = RemoteHarness(name, clock: { time.now })
        r.autoConfirm = false
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        return r
    }

    @Test("what the phone shows is taken once, as it would be typed, and pairs")
    func ours() async throws {
        let r = try await phone("scan-ours")
        defer { r.cleanUp() }
        let offer = try r.service.openPairing()
        var scan = PairingScan()
        #expect(scan.saw("https://example.org/menu") == nil && scan.stranger == .notJarvis)
        let read = scan.saw(offer.qrPayload.reveal())
        let code = try #require(read)
        #expect(code == offer.code, "as the phone shows it to be typed")
        #expect(scan.stranger == nil)
        #expect(scan.saw(offer.qrPayload.reveal()) == nil, "the camera reads it many times a second")

        let c = r.controller()
        try await c.pair(code: code, address: .inProcess)
        try await eventually("the phone's question to its owner") { c.state.awaitingConfirmation != nil }
        #expect(r.service.pendingDevices.count == 1)
    }

    @Test("any other QR code only gets a sentence that repeats nothing of it", arguments: [
        "", "https://example.org/menu", "WIFI:S:Guest;T:WPA;P:secret;;", "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567",
        "jarvis-remote:2:", "jarvis-remote:2:HELLO", "jarvis-return://x", "jarvis-remote:2:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567?address=203.0.113.9",
    ])
    func strangers(_ text: String) {
        var scan = PairingScan()
        #expect(scan.saw(text) == nil && scan.stranger == .notJarvis)
        #expect(text.isEmpty || !(scan.stranger?.text ?? "").contains(text))
    }

    @Test("a code of another version is told as such")
    func otherVersion() {
        var scan = PairingScan()
        #expect(scan.saw("jarvis-remote:3:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567") == nil && scan.stranger == .otherVersion)
    }

    @Test("a code whose time ran out, that was used, or that was withdrawn is told as such; a wrong one as before")
    func late() async throws {
        let time = Time()
        let r = try await phone("scan-late", time)
        defer { r.cleanUp() }
        func refusal(_ code: Redacted<String>) async -> String? {
            let c = r.controller()
            await #expect(throws: RemoteControllerError.self) { try await c.pair(code: code, address: .inProcess) }
            #expect(c.state.phase == .notPaired)
            return c.state.lastError
        }
        let expired = try r.service.openPairing().code
        time.pass(seconds: 300)
        #expect(await refusal(expired) == RemoteControllerModel.codeOver)

        let used = try r.service.openPairing().code
        try await r.controller().pair(code: used, address: .inProcess)
        #expect(await refusal(used) == RemoteControllerModel.codeOver)

        let withdrawn = try r.service.openPairing().code
        r.service.cancelPairing()
        #expect(await refusal(withdrawn) == RemoteControllerModel.codeOver)
        // Another code is on the phone's screen: this one is wrong, not late.
        try r.service.openPairing()
        #expect(r.service.pairingFailedAttempts == 0, "a late code counts as no wrong try")
        #expect(await refusal(withdrawn)?.contains("did not accept the code") == true)
        #expect(r.service.pairingFailedAttempts == 1)
    }

    /// Most phones are called "iPhone": the one that was tapped shows no code, the other one still does.
    @Test("a code tried on another phone is told as such, counts as no wrong try, and still pairs with its own")
    func anotherPhone() async throws {
        let a = try await phone("scan-a"), b = try await phone("scan-b")
        defer { a.cleanUp(); b.cleanUp() }
        let code = try a.service.openPairing().code
        let wrong = b.controller()
        await #expect(throws: RemoteControllerError.self) { try await wrong.pair(code: code, address: .inProcess) }
        #expect(wrong.state.lastError == RemoteControllerModel.codeOver)
        #expect(RemoteControllerModel.codeOver.contains("you tapped a different phone here"))
        #expect(b.service.pairingFailedAttempts == 0 && b.service.pendingDevices.isEmpty)

        let right = a.controller()
        try await right.pair(code: code, address: .inProcess)
        try await eventually("its own phone's question to its owner") { right.state.awaitingConfirmation != nil }
        #expect(a.service.pairingFailedAttempts == 0)
    }

    @Test("wherever the camera cannot look the sentence says that typing can, and only the owner's No leads to Settings")
    func camera() {
        for state in PairingCameraState.allCases {
            #expect(state.opensSettings == (state == .denied), "\(state)")
            #expect([.asking, .looking, .paused].contains(state) || state.text.lowercased().contains("type the code"), "\(state)")
        }
    }

    @Test("the camera is open only while the owner looks at the page, no task runs here and nothing is asked")
    func mayLook() {
        for inFront in [true, false] {
            for taskRuns in [true, false] {
                for asks in [true, false] {
                    #expect(PairingCameraState.mayLook(inFront: inFront, taskRuns: taskRuns, asks: asks) == (inFront && !taskRuns && !asks),
                            "in front \(inFront), task \(taskRuns), question \(asks)")
                }
            }
        }
    }

    /// With the code at 60 % of the picture's width the camera has to be no nearer than it sees sharp.
    @Test("the camera zooms in as far as its nearest sharp distance asks for, and never out")
    func zoom() {
        let view = 73.0
        #expect(PairingCameraState.zoom(nearest: -1, view: view) == 1, "unknown")
        #expect(PairingCameraState.zoom(nearest: 0, view: view) == 1)
        #expect(PairingCameraState.zoom(nearest: 20, view: view) == 1, "it could go nearer than anybody holds it")
        for strange in [0.0, -1, 180, 400] { #expect(PairingCameraState.zoom(nearest: 200, view: strange) == 1) }
        for nearest in [120, 150, 200, 240] {
            let zoom = PairingCameraState.zoom(nearest: nearest, view: view)
            #expect(zoom > 1 && zoom < 4, "\(nearest) mm: \(zoom)")
            // What it sees across there, and how much of that a code of 40 mm takes.
            let across = 2 * Double(nearest) * tan(view / 2 * .pi / 180) * 9 / 16 / zoom
            #expect(abs(40 / across - 0.6) < 0.001, "\(nearest) mm: \(40 / across)")
        }
    }

    @Test("the white button says what it waits for, and nothing once it works")
    func form() {
        for listed in [true, false] {
            #expect(PairingForm.missing(hasCode: true, hasAddress: true, listed: listed) == nil)
            #expect(PairingForm.missing(hasCode: false, hasAddress: true, listed: listed)?.contains("code") == true)
        }
        #expect(PairingForm.missing(hasCode: true, hasAddress: false, listed: true)?.hasPrefix("Tap the phone in the list") == true)
        #expect(PairingForm.missing(hasCode: true, hasAddress: false, listed: false)?.contains("address and port") == true)
        #expect(PairingForm.missing(hasCode: false, hasAddress: false, listed: true)?.contains("Tap the phone") == true)
        let nothing = PairingForm.missing(hasCode: false, hasAddress: false, listed: false) ?? ""
        #expect(nothing.contains("address and port") && nothing.contains("code"))
    }

    @Test("a found phone says what it needs, and is grey only while a pairing runs")
    func rows() {
        let mine = RemotePhoneAddress.service(name: "iPhone"), other = RemotePhoneAddress.service(name: "iPhone (2)")
        var state = RemoteControllerModel.State()
        #expect(FoundPhoneRow(mine, hasCode: false, state: state) == .scan)
        #expect(FoundPhoneRow(mine, hasCode: true, state: state) == .pair)
        state.phase = .pairing
        state.address = mine
        #expect(FoundPhoneRow(mine, hasCode: true, state: state) == .pairing)
        #expect(FoundPhoneRow(other, hasCode: true, state: state) == .waiting)
        #expect(FoundPhoneRow.scan.isEnabled && FoundPhoneRow.pair.isEnabled)
        for grey in [FoundPhoneRow.pairing, .waiting] { #expect(!grey.isEnabled && !grey.detail.isEmpty) }
    }

    @Test("the paired phone's row says how it stands with it, not only its name")
    func pairedPhone() {
        var state = RemoteControllerModel.State()
        #expect(state.phoneLine == nil)
        state.phoneName = "Kitchen"
        state.phase = .connected
        #expect(state.phoneLine == "Kitchen \u{00B7} Connected")
        state.phase = .disconnected(.init(reason: .gaveUp, retrying: false, attempts: 4))
        #expect(state.phoneLine == "Kitchen \u{00B7} Disconnected")
    }
}
