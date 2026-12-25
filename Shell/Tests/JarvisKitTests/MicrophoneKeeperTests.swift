import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// The microphone's hardware (IPH-14): when it is on, when it is off, and what happens when it
/// stops by itself. `FakeMicrophone` keeps iOS's rules, the clock is the test's.
@Suite("Microphone keeper", .timeLimit(.minutes(1)))
struct MicrophoneKeeperTests {
    /// What one listener was given and told.
    private final class Ear: Sendable {
        let pieces = Mutex<[UInt8]>([])
        let failures = Mutex<[String]>([])
        var heard: [UInt8] { pieces.withLock { $0 } }
        var told: [String] { failures.withLock { $0 } }
    }

    /// What the keeper told voice.
    private final class Lost: Sendable {
        private let all = Shared<[MicrophoneEvent]>([])
        private let reader: Task<Void, Never>
        init(_ keeper: MicrophoneKeeper<FakeMicrophone>) {
            let (events, all) = (keeper.events(), all)
            reader = Task { for await event in events { all.change { $0.append(event) } } }
        }
        deinit { reader.cancel() }
        var events: [MicrophoneEvent] { all.now }
    }

    private let phone = FakeMicrophone()
    private let clock = ManualClock()
    private let keeper: MicrophoneKeeper<FakeMicrophone>

    init() {
        keeper = MicrophoneKeeper(hardware: phone, clock: clock, watches: false, authorize: { true }, converter: { { $0.data } })
    }

    private func wake(_ id: UInt64) throws -> Ear {
        let ear = Ear()
        try keeper.startWake(id: id, sound: { data in ear.pieces.withLock { $0.append(data[0]) } },
                             failed: { why in ear.failures.withLock { $0.append(why) } })
        return ear
    }

    private func recogniser() throws -> Ear {
        let ear = Ear()
        try keeper.startRecogniser(ObjectIdentifier(ear), { piece in ear.pieces.withLock { $0.append(piece.mark) } },
                                   failed: { why in ear.failures.withLock { $0.append(why) } })
        return ear
    }

    /// Sound comes for so long, and the keeper looks after its microphone every second.
    private func pass(_ seconds: Double) async {
        for tenth in 1...Int(seconds * 10) {
            clock.advance(by: .milliseconds(100))
            phone.sounds()
            if tenth % 10 == 0 {
                await keeper.settle()
                keeper.look()
            }
        }
        await keeper.settle()
    }

    // MARK: - On and off

    @Test func itIsOnWhileSomebodyListensAndForNobodyElse() async throws {
        #expect(!phone.now.isRunning && keeper.now == MicrophoneNow(isOn: false, hears: false))
        let first = try wake(1)
        #expect(phone.now.isRunning && keeper.now == MicrophoneNow(isOn: true, hears: false), "nothing has come yet")
        phone.sounds(7)
        await keeper.settle()
        #expect(first.heard == [7] && keeper.now == MicrophoneNow(isOn: true, hears: true))
        keeper.stopWake(id: 1, hearFrom: nil)
        #expect(!phone.now.isRunning && keeper.now == MicrophoneNow(isOn: false, hears: false))
        let second = try recogniser()
        #expect(phone.now.starts == 2)
        keeper.stopRecogniser(ObjectIdentifier(second))
        #expect(!phone.now.isRunning)
        #expect(first.told.isEmpty && second.told.isEmpty)
    }

    @Test func keptOnItGivesItsSoundToNobodyBetweenTwoListens() async throws {
        let first = try wake(1)
        keeper.keepOn(true)
        phone.sounds(1)
        await keeper.settle()
        keeper.stopWake(id: 1, hearFrom: nil)
        #expect(phone.now.isRunning && phone.now.receive == nil, "nobody listens, and the sound still comes")
        #expect(keeper.now == MicrophoneNow(isOn: true, hears: false))
        await pass(60)
        #expect(phone.now.isRunning && keeper.secondsHeld == 0)
        phone.set { $0.isBehind = true }
        keeper.setBehindAnotherApp(true)
        let second = try recogniser()
        phone.sounds(2)
        await keeper.settle()
        #expect(first.heard == [1] && second.heard == [2], "words from before are given to the next listener")
        keeper.stopRecogniser(ObjectIdentifier(second))
        #expect(phone.now.starts == 1 && phone.now.isRunning)
        // Not wanted any more: it goes off, though nobody stops listening now.
        keeper.keepOn(false)
        await keeper.settle()
        #expect(!phone.now.isRunning && !keeper.now.isOn)
    }

    /// Between the wake phrase and the recogniser it runs in any case.
    @Test func afterAPhraseItWaitsForTheRecogniserAndNotForEver() async throws {
        _ = try wake(1)
        await pass(2)
        phone.sounds(1)
        await keeper.settle()
        keeper.stopWake(id: 1, hearFrom: 2.05)
        #expect(phone.now.isRunning)
        phone.sounds(5)
        await keeper.settle()
        let next = try recogniser()
        #expect(next.heard == [1, 5] && phone.now.starts == 1)
        keeper.stopRecogniser(ObjectIdentifier(next))

        _ = try wake(2)
        await pass(1)
        keeper.stopWake(id: 2, hearFrom: 0.9)
        await pass(6)
        #expect(!phone.now.isRunning, "nobody came, and it is still on")
        #expect(keeper.secondsHeld == 0)
    }

    @Test func whoListensNoLongerSwitchesNothingOff() async throws {
        let old = try recogniser()
        let new = try wake(1)
        keeper.stopRecogniser(ObjectIdentifier(old))
        #expect(phone.now.isRunning)
        phone.sounds(4)
        await keeper.settle()
        #expect(old.heard.isEmpty && new.heard == [4])
    }

    // MARK: - The lock, and the end of the audio session

    @Test func theLockSwitchesItOffWhoeverListens() async throws {
        let ear = try wake(1)
        keeper.keepOn(true)
        keeper.setLocked(true)
        await keeper.settle()
        #expect(!phone.now.isRunning && !keeper.now.isOn)
        phone.sounds(9)
        #expect(throws: MicrophoneRefusal.locked) { try wake(2) }
        // Nor by looking after it.
        phone.set { $0.isLocked = true }
        await pass(5)
        keeper.hardwareChanged()
        await keeper.settle()
        #expect(phone.now.starts == 1 && phone.now.refusals == 0 && ear.heard.isEmpty && ear.told.isEmpty)
        phone.set { $0.isLocked = false }
        keeper.setLocked(false)
        _ = try wake(3)
        #expect(phone.now.isRunning)
    }

    /// The core hears of the lock a moment later, and may just be asking for somebody to listen.
    @Test func whoAsksAtTheMomentOfTheLockIsRefusedOrSwitchedOff() async throws {
        for round in 1...200 as ClosedRange<UInt64> {
            keeper.setLocked(false)
            async let asked: Void = Task.detached { _ = try? wake(round) }.value
            if round.isMultiple(of: 3) { await Task.yield() }
            keeper.setLocked(true)
            await asked
            await keeper.settle()
            #expect(!phone.now.isRunning, "round \(round)")
        }
    }

    @Test func closedItIsOffForWhoeverListensAndOnAgainForWhoeverAsksLater() async throws {
        let ear = try wake(1)
        keeper.keepOn(true)
        keeper.close()
        // At once: what is asked for after `close` is not closed by it.
        let next = try wake(2)
        await keeper.settle()
        #expect(phone.now.isRunning && phone.now.starts == 2)
        phone.sounds(3)
        await keeper.settle()
        #expect(ear.heard.isEmpty && next.heard == [3] && ear.told.isEmpty)
    }

    @Test func aRestartOfTheAudioServiceNeedsANewOne() async throws {
        _ = try wake(1)
        keeper.keepOn(true)
        keeper.servicesWereReset()
        #expect(phone.now.renewals == 1 && !keeper.now.isOn)
        await pass(5)
        #expect(phone.now.starts == 1, "nobody has asked for it")
        _ = try wake(2)
        #expect(phone.now.starts == 2)
    }

    @Test func whatCannotStartIsOffAndSaysSo() throws {
        phone.set { $0.isTaken = true }
        #expect(throws: FakeMicrophone.Refused.self) { try wake(1) }
        #expect(!keeper.now.isOn)
        phone.set { $0.isTaken = false }
        _ = try wake(2)
        #expect(phone.now.isRunning)
    }

    // MARK: - It stops by itself

    @Test func theWakeWordGoesOnWithANewInputAndARecognitionEnds() async throws {
        for keeps in [false, true] {
            keeper.keepOn(keeps)
            let ear = try wake(1)
            phone.breaksDown()
            keeper.hardwareChanged()
            await keeper.settle()
            phone.sounds(6)
            await keeper.settle()
            #expect(ear.heard == [6] && ear.told.isEmpty && phone.now.isRunning)

            let words = try recogniser()
            let starts = phone.now.starts
            phone.breaksDown()
            // Found by the look every second as well.
            await pass(1)
            #expect(words.told == ["The microphone stopped."])
            #expect(phone.now.isRunning == keeps && phone.now.starts == starts + (keeps ? 1 : 0))
            await pass(3)
            #expect(words.told.count == 1)
            keeper.close()
            await keeper.settle()
        }
    }

    @Test func keptOnForNobodyItStartsAgainToo() async throws {
        _ = try wake(1)
        keeper.keepOn(true)
        keeper.stopWake(id: 1, hearFrom: nil)
        phone.breaksDown()
        #expect(keeper.now.isOn, "not looked yet")
        await pass(1)
        #expect(phone.now.isRunning && phone.now.receive == nil && phone.now.starts == 2)
    }

    /// In front the core tries again, and says why when that does not help.
    @Test func inFrontWhoListensIsTold() async throws {
        let ear = try wake(1)
        phone.breaksDown(taken: true)
        await pass(1)
        #expect(ear.told == ["The microphone stopped."] && !keeper.now.isOn)
    }

    // MARK: - Lost behind another app

    private func behind() throws -> (ear: Ear, lost: Lost) {
        let lost = Lost(keeper)
        let ear = try wake(1)
        keeper.keepOn(true)
        phone.set { $0.isBehind = true }
        keeper.setBehindAnotherApp(true)
        return (ear, lost)
    }

    @Test func behindAnotherAppItIsLostWhenItDoesNotStartAgain() async throws {
        let (ear, lost) = try behind()
        phone.breaksDown()
        await pass(2)
        #expect(!keeper.now.isOn && lost.events.isEmpty, "a call that is the reason is reported in this time")
        await pass(3)
        try await eventually("lost") { lost.events == [.lost(reason: "The microphone stopped.")] }
        let asked = phone.now.refusals
        await pass(60)
        #expect(phone.now.refusals == asked && lost.events.count == 1, "it goes on asking")
        #expect(ear.told.isEmpty, "the core hears of it once, from voice")
        // In front it is there again.
        phone.set { $0.isBehind = false }
        keeper.setBehindAnotherApp(false)
        _ = try wake(2)
        #expect(phone.now.isRunning)
    }

    @Test func aCallThatIsReportedIsNoLoss() async throws {
        let (_, lost) = try behind()
        phone.breaksDown(taken: true)
        await pass(2)
        keeper.close()
        await pass(20)
        #expect(lost.events.isEmpty)
        // It is over, and iOS lets the microphone go on.
        phone.set { ($0.isTaken, $0.mayComeBack) = (false, true) }
        let ear = try wake(2)
        phone.sounds(4)
        await keeper.settle()
        #expect(ear.heard == [4])
    }

    @Test func itMayStartAgainThereWhenIOSLetsIt() async throws {
        let (ear, lost) = try behind()
        phone.breaksDown()
        await pass(1)
        phone.set { $0.mayComeBack = true }
        await pass(1)
        phone.sounds(8)
        await keeper.settle()
        #expect(ear.heard.last == 8 && ear.told.isEmpty && lost.events.isEmpty)
    }

    // MARK: - It runs and hears nothing

    @Test func inFrontAMicrophoneThatGivesOnlyZerosFails() async throws {
        let ear = try wake(1)
        await pass(20)
        #expect(ear.told.isEmpty && keeper.now.hears)
        phone.set { $0.isDeaf = true }
        await pass(3)
        #expect(ear.told == ["Another app has the microphone."])
        #expect(!keeper.now.isOn, "the orange dot stays on for nothing")
        // And one that gives nothing at all.
        phone.set { $0.isDeaf = false }
        let next = try wake(2)
        for _ in 1...3 {
            clock.advance(by: .seconds(1))
            keeper.look()
        }
        #expect(next.told == ["Another app has the microphone."])
    }

    @Test func behindAnotherAppItWaitsForTheOtherAppAndNotForEver() async throws {
        let (ear, lost) = try behind()
        phone.set { $0.isDeaf = true }
        await pass(3)
        #expect(keeper.now == MicrophoneNow(isOn: true, hears: false), "says that it hears")
        await pass(20)
        // A voice message is done.
        phone.set { $0.isDeaf = false }
        await pass(1)
        #expect(keeper.now.hears && phone.now.starts == 1 && ear.told.isEmpty)
        // A film is not.
        phone.set { $0.isDeaf = true }
        await pass(29)
        #expect(lost.events.isEmpty && keeper.now.isOn)
        await pass(3)
        try await eventually("lost") { lost.events == [.lost(reason: "Another app has the microphone.")] }
        #expect(!keeper.now.isOn && !phone.now.isRunning)
        #expect(phone.now.refusals == 1, "one try to start it anew")
    }

    // MARK: - Whatever happens

    /// Random days for the hardware alone.
    @Test(arguments: 1...12) func itIsNeverOnWithoutAReason(seed: Int) async throws {
        var random = SeededLuck(state: UInt64(seed))
        var ears: [(ear: Ear, id: UInt64?)] = []
        var (locked, keeps, id) = (false, false, UInt64(0))
        for step in 1...250 {
            var told = ""
            switch Int.random(in: 0..<14, using: &random) {
            case 0, 1, 2:
                id += 1
                told = "wake \(id)"
                if let ear = try? wake(id) { ears.append((ear, id)) } else { ears = [] }
            case 3, 4:
                told = "recogniser"
                if let ear = try? recogniser() { ears.append((ear, nil)) } else { ears = [] }
            case 5, 6:
                told = "stops"
                if let last = ears.last {
                    if let id = last.id { keeper.stopWake(id: id, hearFrom: nil) } else { keeper.stopRecogniser(ObjectIdentifier(last.ear)) }
                    ears = []
                }
            case 7:
                locked.toggle()
                told = "locked \(locked)"
                keeper.setLocked(locked)
                if locked { ears = [] }
            case 8:
                keeps = Int.random(in: 0..<2, using: &random) == 0
                told = "keeps \(keeps)"
                keeper.keepOn(keeps)
            case 9:
                told = "closed"
                keeper.close()
                ears = []
            case 10:
                let behind = Int.random(in: 0..<2, using: &random) == 0
                told = "behind \(behind)"
                phone.set { $0.isBehind = behind }
                keeper.setBehindAnotherApp(behind)
            case 11:
                told = "stopped by itself"
                phone.breaksDown(taken: Int.random(in: 0..<2, using: &random) == 0)
            case 12:
                told = "given back"
                phone.set { ($0.isTaken, $0.isDeaf, $0.mayComeBack) = (false, Int.random(in: 0..<4, using: &random) == 0, Int.random(in: 0..<2, using: &random) == 0) }
            default:
                told = "time"
                await pass(Double(1 + Int.random(in: 0..<40, using: &random)))
            }
            await keeper.settle()
            // Whoever was told of a failure listens no longer, and so does nobody after a loss.
            if !phone.now.isRunning || ears.last?.ear.told.isEmpty == false { await pass(5) }
            if ears.last?.ear.told.isEmpty == false || !keeper.now.isOn { ears = [] }
            let now = phone.now
            #expect(now.isRunning == keeper.now.isOn, "\(step) \(told): says something else than the hardware")
            if locked { #expect(!now.isRunning, "\(step) \(told): on while locked") }
            if now.isRunning { #expect(!ears.isEmpty || keeps, "\(step) \(told): on for nobody") }
            #expect((now.receive != nil) == !ears.isEmpty, "\(step) \(told): sound for nobody, or none for whoever listens")
            #expect(!ears.isEmpty || keeper.secondsHeld == 0, "\(step) \(told): sound is held")
        }
    }
}
