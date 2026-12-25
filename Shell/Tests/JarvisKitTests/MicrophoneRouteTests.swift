import Foundation
import Synchronization
import Testing
@testable import JarvisKit

/// Who gets the microphone's sound, and that the change from the wake-word engine to the
/// recogniser neither loses, repeats nor reorders any of it. The pieces are numbers here.
@Suite("Microphone route")
struct MicrophoneRouteTests {
    /// What one listener was given.
    final class Heard: Sendable {
        private let pieces = Mutex<[Int]>([])
        var all: [Int] { pieces.withLock { $0 } }
        func take(_ piece: Int) { pieces.withLock { $0.append(piece) } }
    }

    private let route = MicrophoneRoute<Int>(cut: { piece, _ in piece })
    private let engine = Heard()
    private let recogniser = Heard()

    private func deliver(_ pieces: ClosedRange<Int>, seconds: Double = 0.1) {
        for piece in pieces { route.deliver(piece, seconds: seconds) }
    }

    @Test func onlyWhoListensIsGivenSound() {
        deliver(1...3)
        #expect(!route.isWanted)
        route.startEngine(id: 1) { [engine] in engine.take($0) }
        #expect(route.isWanted)
        deliver(4...6)
        #expect(route.stopEngine(id: 1) == false, "nothing was heard, so nobody is waited for")
        deliver(7...8)
        // No phrase: the recogniser (push to talk) is given nothing said before it was asked.
        route.startRecogniser { [recogniser] in recogniser.take($0) }
        deliver(9...10)
        route.stop()
        deliver(11...12)
        #expect(engine.all == [4, 5, 6])
        #expect(recogniser.all == [9, 10])
        #expect(!route.isWanted)
    }

    @Test func aRequestInTheSameBreathIsNotCut() {
        route.startEngine(id: 1) { [engine] in engine.take($0) }
        deliver(1...20)
        // The phrase ended 1.75 s in, inside piece 18; the engine said so 0.25 s later.
        #expect(route.stopEngine(id: 1, hearFrom: 1.75))
        #expect(route.isWanted, "the microphone stays on for the recogniser")
        // The recogniser takes 0.3 s to start.
        deliver(21...23)
        route.startRecogniser { [recogniser] in recogniser.take($0) }
        deliver(24...26)
        #expect(recogniser.all == Array(18...26))
        #expect(engine.all == Array(1...20))
        #expect(route.secondsHeld == 0)
    }

    @Test func theFirstPieceBeginsAtTheAskedSecond() {
        final class Given: Sendable { let text = Mutex("") }
        // A piece is a text here, a letter for a hundredth of a second.
        let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcd"
        for asked in [0, 0.01, 0.1, 0.13, 0.19, 0.2, 0.25] {
            let route = MicrophoneRoute<String>(cut: { piece, seconds in
                String(piece.dropFirst(Int((seconds * 100).rounded())))
            })
            let given = Given()
            route.startEngine(id: 1) { _ in }
            route.deliver(String(letters.prefix(10)), seconds: 0.1)
            route.deliver(String(letters.dropFirst(10).prefix(10)), seconds: 0.1)
            route.stopEngine(id: 1, hearFrom: asked)
            route.deliver(String(letters.suffix(10)), seconds: 0.1)
            route.startRecogniser { piece in given.text.withLock { $0 += piece } }
            #expect(given.text.withLock { $0 } == String(letters.dropFirst(Int((asked * 100).rounded()))), "\(asked)")
        }
    }

    @Test func onlyTheLastSecondsAreKept() {
        route.startEngine(id: 1) { _ in }
        deliver(1...600)
        #expect(route.secondsHeld <= MicrophoneRoute<Int>.keptSeconds)
        #expect(route.secondsHeld > MicrophoneRoute<Int>.keptSeconds - 0.2)
        route.stopEngine(id: 1)
        #expect(route.secondsHeld == 0)
    }

    @Test func aPhraseNobodyAsksAboutIsDropped() {
        route.startEngine(id: 1) { _ in }
        deliver(1...20)
        #expect(route.stopEngine(id: 1, hearFrom: 1.9))
        var more = 20
        while route.isWanted, more < 200 {
            more += 1
            route.deliver(more, seconds: 0.1)
        }
        let waited = Double(more - 20) * 0.1
        #expect(waited > MicrophoneRoute<Int>.waitSeconds, "gave up after \(waited) s")
        #expect(waited < MicrophoneRoute<Int>.waitSeconds + MicrophoneRoute<Int>.keptSeconds + 0.3)
        #expect(route.secondsHeld == 0)
        route.startRecogniser { [recogniser] in recogniser.take($0) }
        route.deliver(999, seconds: 0.1)
        #expect(recogniser.all == [999])
    }

    @Test func anOlderArmingCannotStopANewerOne() {
        route.startEngine(id: 1) { _ in }
        route.startEngine(id: 2) { [engine] in engine.take($0) }
        #expect(route.stopEngine(id: 1, hearFrom: 0))
        deliver(1...2)
        #expect(engine.all == [1, 2])
        // Nor can it take the sound from the recogniser.
        route.startRecogniser { [recogniser] in recogniser.take($0) }
        #expect(route.stopEngine(id: 2))
        deliver(3...4)
        #expect(recogniser.all == [3, 4])
    }

    @Test func theChangeKeepsEveryPieceInOrderWhileSoundArrives() async {
        // Pieces of 0.1 ms, so that none is old enough to be dropped however slow this machine
        // is.
        let count = 5_000
        for round in 1...20 {
            let route = MicrophoneRoute<Int>(cut: { piece, _ in piece })
            let engine = Heard(), recogniser = Heard()
            let id = UInt64(round)
            route.startEngine(id: id) { engine.take($0) }
            let hardware = Task.detached {
                for piece in 1...count { route.deliver(piece, seconds: 0.0001) }
            }
            while engine.all.count < 100 { await Task.yield() }
            route.stopEngine(id: id, hearFrom: 0.005)
            await Task.yield()
            route.startRecogniser { recogniser.take($0) }
            await hardware.value
            let heard = recogniser.all
            #expect(heard.first == 51 || heard.first == 50, "\(heard.prefix(3))")
            #expect(heard == Array((heard.first ?? 0)...count), "a piece is missing, doubled or out of order")
        }
    }
}
