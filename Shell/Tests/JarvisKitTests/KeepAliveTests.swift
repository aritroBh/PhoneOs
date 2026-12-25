import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// `KeepAlive` over the simulated phone, with a clock and beats the test drives.
@MainActor
final class AwakeHarness {
    let phone = SimulatedAudioSession()
    let time = SimulatedBackgroundTime()
    let notices = SimulatedNotices()
    let clock = ManualClock()
    let audio: AudioSessionCoordinator
    let poster: OwnerNotices
    let awake: KeepAlive

    init() async {
        audio = AudioSessionCoordinator(port: phone, clock: clock)
        await audio.start()
        poster = OwnerNotices(port: notices)
        awake = KeepAlive(audio: audio, time: time, notices: poster, clock: clock, beats: false)
    }

    /// `seconds` go by with a beat in each, as while Jarvis runs.
    func run(_ seconds: Int) async throws {
        for _ in 0..<seconds {
            clock.advance(by: .seconds(1))
            awake.beat()
            try await settle()
        }
    }

    /// iOS suspends Jarvis for `duration`: no beat, no sound, nothing reported.
    func suspend(for duration: Duration) {
        phone.dropSilently()
        clock.advance(by: duration)
    }

    func settle() async throws {
        try await eventually("the calls to end") { poster.isSettled }
        // The audio calls: a few hops between the main actor and the coordinator.
        for _ in 0..<20 { await Task.yield(); _ = await audio.claims }
    }

    func until(_ state: KeepAlive.State) async throws {
        try await eventually("state \(state), now \(awake.state)") { awake.state == state }
        try await settle()
    }

    /// Goes to the background as iOS reports it.
    func leave() async throws {
        awake.setScene(.covered)
        awake.setScene(.background)
        phone.set { $0.inBackground = true }
        try await settle()
    }

    func open() async throws {
        phone.set { $0.inBackground = false }
        awake.setScene(.covered)
        awake.setScene(.front)
        try await settle()
    }

    var toldTimes: Int { notices.now.log.filter { $0 == "post interrupted" }.count }
}

@Suite("Staying awake", .timeLimit(.minutes(1)))
@MainActor
struct KeepAliveTests {
    @Test("with nothing to do there is no sound, no session, no timer, in front or not")
    func offByDefault() async throws {
        let h = await AwakeHarness()
        try await h.leave()
        try await h.run(5)
        try await h.open()
        #expect(h.phone.now.log.isEmpty, "\(h.phone.now.log)")
        #expect(h.time.asked == 0)
        #expect(h.awake.state == .off)
        #expect(h.toldTimes == 0)
    }

    @Test("on with the first reason, off within seconds after the last")
    func onAndOff() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        #expect(h.phone.now.keepsRunning)
        h.awake.set(.question, true)
        h.awake.set(.run, false)
        try await h.run(10)
        #expect(h.awake.state == .on, "a reason is left")

        h.awake.set(.question, false)
        try await h.run(2)
        #expect(h.phone.now.keepsRunning, "the end of a run is still written down")
        try await h.run(2)
        #expect(h.awake.state == .off)
        #expect(!h.phone.now.isActive && !h.phone.now.playsSilence)
        #expect(await h.audio.claims.isEmpty)
    }

    /// What a run waits for before it leaves the front.
    @Test("the wait for the silence ends when it plays, when nothing needs it, and after a second without it")
    func silencePlays() async throws {
        let h = await AwakeHarness()
        await h.awake.silencePlays()

        h.awake.set(.run, true)
        await h.awake.silencePlays()
        #expect(h.awake.state == .on)
        #expect(h.phone.now.keepsRunning)

        h.phone.interrupt()
        try await h.until(.interrupted)
        let began = h.clock.nowMs()
        let waiting = Task { @MainActor in
            await h.awake.silencePlays()
            return h.clock.nowMs() - began
        }
        for _ in 0..<20 {
            h.clock.advance(by: .milliseconds(100))
            try await h.settle()
        }
        #expect(await waiting.value >= 1_000)
        #expect(h.awake.state == .interrupted, "the run goes on without it")
    }

    @Test("a new reason in the last seconds keeps the session without a break")
    func handOver() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        h.phone.set { $0.log = [] }
        h.awake.set(.run, false)
        try await h.run(2)
        h.awake.set(.run, true)
        try await h.run(10)
        #expect(h.phone.now.keepsRunning)
        #expect(h.phone.now.log.isEmpty, "\(h.phone.now.log)")
    }

    /// Away mode and listening in the background will need Jarvis awake too.
    @Test("another feature adds a reason of its own")
    func ownReason() async throws {
        let h = await AwakeHarness()
        let away = KeepAlive.Reason("away mode")
        h.awake.set(away, true)
        try await h.until(.on)
        h.awake.set(.run, true)
        h.awake.set(.run, false)
        try await h.run(10)
        #expect(h.awake.reasons == [away])
        #expect(h.phone.now.keepsRunning)
        h.awake.set(away, false)
        try await h.run(4)
        #expect(!h.phone.now.isActive)
    }

    /// Before: given back 5 s after the silence took over, and asked for again when a loss of the
    /// sound was reported. Now: held all the time, because a loss that nobody reports leaves
    /// about 5 s without them and about 30 s with them.
    @Test("the granted seconds are held as long as Jarvis is needed and not in front, never older than 10 s")
    func theSwitch() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        #expect(h.time.asked == 0, "in front nothing is needed")
        try await h.leave()
        for second in 1...40 {
            try await h.run(1)
            #expect(h.time.running.count == 1, "second \(second)")
        }
        #expect(h.time.asked == 1 + 4, "renewed every 10 s")
        #expect(h.time.mostAtOnce == 1, "given back first: a second one beside the first brings no new time")
        // Only a look at Control Centre: asked for and given back.
        try await h.open()
        #expect(h.time.running.isEmpty)
        h.awake.setScene(.covered)
        #expect(h.time.running.count == 1)
        h.awake.setScene(.front)
        #expect(h.time.running.isEmpty)
        // The run is over behind another app: a background task that is never ended gets Jarvis killed.
        try await h.leave()
        h.awake.set(.run, false)
        try await h.run(4)
        #expect(h.awake.state == .off)
        #expect(h.time.running.isEmpty)
    }

    /// Without the silence they are all there is: iOS counts from the loss on.
    @Test("while the sound is gone the granted seconds are not given back for new ones; refused or used up, they are asked for again")
    func heldWhileLost() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        h.time.refuses = true
        try await h.leave()
        #expect(h.time.running.isEmpty)
        h.time.refuses = false
        try await h.run(1)
        let held = h.time.asked
        #expect(h.time.running.count == 1, "asked for again with the next beat")

        // Old enough to be renewed at the moment the call takes the sound.
        h.clock.advance(by: .seconds(9))
        h.phone.interrupt()
        try await h.until(.interrupted)
        h.clock.advance(by: .seconds(2))
        try await h.run(20)
        #expect(h.time.asked == held, "the same ones for the whole call")
        h.time.expire()
        try await h.run(1)
        #expect(h.time.asked == held + 1)
        h.phone.endInterruption()
        try await h.until(.on)
        try await h.run(12)
        #expect(h.time.running.count == 1)
        #expect(h.time.mostAtOnce == 1)
    }

    @Test("a run that starts in the background is covered too")
    func startedInTheBackground() async throws {
        let h = await AwakeHarness()
        try await h.leave()
        #expect(h.time.asked == 0)
        h.awake.set(.run, true)
        #expect(h.time.running.count == 1)
        try await h.until(.on)
        #expect(h.phone.now.keepsRunning)
    }

    @Test("after a call Jarvis takes the session back at once")
    func interruptionEnds() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(6)
        h.phone.interrupt()
        try await h.until(.interrupted)
        #expect(h.time.running.count == 1, "without the silence the granted seconds are all there is")
        try await h.run(3)
        #expect(h.awake.state == .interrupted)
        h.phone.endInterruption(shouldResume: false)
        try await h.until(.on)
        #expect(h.phone.now.keepsRunning)
        #expect(h.toldTimes == 0, "nothing was lost, so there is nothing to tell")
    }

    /// Every 2 s (5 s at first): iOS leaves Jarvis about half a minute after the sound is lost,
    /// and right after a call or an alarm the first tries can fail.
    @Test("an end iOS never reports: tried again every few seconds")
    func endNotReported() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        h.phone.interrupt()
        try await h.until(.interrupted)
        try await h.run(6)
        let tries = h.phone.now.log.filter { $0 == "activate" }.count
        #expect(KeepAlive.retry == .seconds(2))
        #expect(tries == 1 + 3, "one start, and one try every 2 s of the call: \(h.phone.now.log)")
        h.phone.endInterruption(reported: false)
        try await h.run(5)
        #expect(h.awake.state == .on)
        #expect(h.phone.now.keepsRunning)
    }

    /// A player can stop and the session go without any report.
    @Test("silence that is gone without a word is back within a beat")
    func silentlyGone() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        h.phone.dropSilently()
        #expect(!h.phone.now.keepsRunning)
        try await h.run(1)
        #expect(h.phone.now.keepsRunning)
        #expect(h.toldTimes == 0)
    }

    /// After headphones or a car were left the player can go on saying that it plays.
    @Test("a player that only says it plays is replaced within two beats")
    func deafPlayer() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.phone.set { $0.log = [] }
        try await h.run(20)
        #expect(!h.phone.now.log.contains("silence on"), "one that plays is left alone: \(h.phone.now.log)")
        h.phone.set { $0.playerIsDeaf = true }
        #expect(h.phone.isPlayingSilence)
        try await h.run(2)
        #expect(h.phone.now.keepsRunning)
        #expect(h.awake.state == .on)
        #expect(h.phone.now.log.filter { $0 == "silence on" }.count == 1)
    }

    /// The first beat after waking starts a new one: nobody waits to see whether the old one moves.
    @Test("after a suspension the player from before is not trusted")
    func deafAfterSuspension() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        // It went on for a moment after the last look, so it has moved since then.
        h.phone.set { $0.isActive = false; $0.playerIsDeaf = true; $0.position += 0.5 }
        h.clock.advance(by: .seconds(30))
        #expect(h.phone.isPlayingSilence, "it says that it plays")
        try await h.run(1)
        #expect(h.phone.now.keepsRunning, "\(h.phone.now.log)")
    }

    @Test("nothing claims the session back once the run has ended during the call")
    func endedDuringTheCall() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        h.phone.interrupt()
        try await h.until(.interrupted)
        h.awake.set(.run, false)
        try await h.run(4)
        h.phone.endInterruption()
        try await h.run(10)
        #expect(h.awake.state == .off)
        #expect(!h.phone.now.isActive)
    }

    @Test("a notification waits ahead only while something runs in the background, and moves on in time")
    func waitingNotice() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.run(5)
        #expect(h.notices.now.waiting.isEmpty, "Jarvis is in front")
        try await h.leave()
        #expect(h.notices.now.waiting[.interrupted] == KeepAlive.noticeAfter)
        try await h.run(100)
        // Moved on every 20 s, so it never came closer than 40 s.
        let moves = h.notices.now.log.filter { $0.hasPrefix("post interrupted in") }.count
        #expect((5...6).contains(moves), "\(h.notices.now.log)")
        try await h.open()
        #expect(h.notices.now.waiting.isEmpty)
        try await h.leave()
        h.awake.set(.run, false)
        try await h.settle()
        #expect(h.notices.now.waiting.isEmpty, "the run has ended")
        #expect(h.notices.now.shown.isEmpty)
    }

    @Test("suspended for good: iOS shows the notification; Jarvis does not repeat it when it wakes")
    func iOSTells() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.suspend(for: .seconds(600))
        h.notices.timePasses()
        #expect(h.notices.now.shown == [.interrupted])
        try await h.run(10)
        #expect(h.toldTimes == 0)
        #expect(h.notices.now.shown == [.interrupted])
        #expect(h.notices.now.waiting.isEmpty, "told once, until Jarvis is opened")
        #expect(h.phone.now.keepsRunning, "the session was taken back on waking")
        try await h.open()
        #expect(h.notices.now.shown.isEmpty)
        // The next one is told again.
        try await h.leave()
        #expect(h.notices.now.waiting[.interrupted] != nil)
    }

    @Test("woken before iOS told it: said once, at once")
    func jarvisTells() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.suspend(for: .seconds(30))
        try await h.run(1)
        #expect(h.toldTimes == 0, "it may be the owner who opens Jarvis right now")
        try await h.run(20)
        #expect(h.toldTimes == 1)
        #expect(h.notices.now.shown == [.interrupted])
        #expect(h.notices.now.waiting.isEmpty)
        h.suspend(for: .seconds(30))
        try await h.run(10)
        #expect(h.toldTimes == 1, "one notification, not one for each suspension")
    }

    /// The waiting one is due 60 s after Jarvis left. Jarvis runs again 1.5 s before that, and
    /// would tell it itself 2 s after waking.
    @Test("woken right before iOS tells it: the phone sounds once")
    func bothTell() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.suspend(for: .milliseconds(55_500))
        h.awake.beat()
        try await h.run(1)
        #expect(h.notices.now.waiting[.interrupted] != nil, "it stays: iOS may suspend Jarvis again before the 2 s are over")
        h.clock.advance(by: .milliseconds(500))
        h.notices.timePasses()
        try await h.run(20)
        #expect(h.notices.now.alerts == [.interrupted], "\(h.notices.now.log)")
        #expect(h.notices.now.shown == [.interrupted])
        #expect(h.notices.now.waiting.isEmpty)
        // It is this Jarvis's own, and goes with its run.
        h.awake.set(.run, false)
        try await h.settle()
        #expect(h.notices.now.shown.isEmpty)
    }

    /// The owner opens the App Switcher or taps the notification and goes back at once.
    @Test("a half opening takes the notification away, and the next suspension is told again", arguments: [false, true])
    func halfOpened(foundUnderCover: Bool) async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.suspend(for: .seconds(600))
        h.notices.timePasses()
        if foundUnderCover {
            // Jarvis finds the suspension only now, and stays half open for a while.
            h.awake.setScene(.covered)
            try await h.run(5)
        } else {
            try await h.run(5)
            #expect(h.notices.now.shown == [.interrupted])
            h.awake.setScene(.covered)
        }
        h.awake.setScene(.background)
        try await h.settle()
        #expect(h.notices.now.shown.isEmpty)
        #expect(h.notices.now.waiting[.interrupted] != nil, "\(h.notices.now.log)")
        try await h.run(30)
        h.suspend(for: .seconds(600))
        h.notices.timePasses()
        #expect(h.notices.now.shown == [.interrupted])
    }

    @Test("woken by the owner opening Jarvis: nothing to tell")
    func ownerWakes() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        try await h.run(3)
        h.suspend(for: .seconds(30))
        h.awake.beat()
        try await h.open()
        try await h.run(5)
        #expect(h.toldTimes == 0)
        #expect(h.notices.now.shown.isEmpty && h.notices.now.waiting.isEmpty)
        #expect(h.phone.now.keepsRunning)
    }

    /// iOS ended Jarvis in the middle of a run and showed the notification; then a Shortcut starts
    /// Jarvis in the background before the owner has looked at the phone.
    @Test("started again in the background, Jarvis leaves what the last one had to say, also after a run of its own; opened, it goes")
    func leftByTheLastOne() async throws {
        let h = await AwakeHarness()
        h.notices.leftBehind(.interrupted)
        h.awake.setScene(.background)
        try await h.settle()
        #expect(h.notices.now.shown == [.interrupted])
        // Its own, waiting for a run of its own, goes with that run.
        h.awake.set(.run, true)
        try await h.run(5)
        #expect(h.notices.now.waiting[.interrupted] != nil)
        h.awake.set(.run, false)
        try await h.settle()
        #expect(h.notices.now.waiting.isEmpty)
        #expect(h.notices.now.shown == [.interrupted], "\(h.notices.now.log)")
        try await h.open()
        #expect(h.notices.now.shown.isEmpty)
    }

    @Test("a suspension when nothing ran is nobody's business")
    func suspendedIdle() async throws {
        let h = await AwakeHarness()
        try await h.leave()
        h.suspend(for: .seconds(3_600))
        h.awake.set(.run, true)
        try await h.run(5)
        #expect(h.toldTimes == 0, "\(h.notices.now.log)")
    }

    @Test("the granted seconds run out during a call: given back, and the owner hears from iOS")
    func secondsRunOut() async throws {
        let h = await AwakeHarness()
        h.awake.set(.run, true)
        try await h.until(.on)
        try await h.leave()
        h.phone.interrupt()
        try await h.until(.interrupted)
        try await h.run(8)
        #expect(h.time.running.count == 1, "kept while the silence does not play")
        h.time.expire()
        #expect(h.notices.now.waiting[.interrupted] != nil)
        h.suspend(for: .seconds(120))
        h.notices.timePasses()
        #expect(h.notices.now.shown == [.interrupted])
    }

    @Test("the real timer beats and stops by itself")
    func realTimer() async throws {
        let phone = SimulatedAudioSession()
        let audio = AudioSessionCoordinator(port: phone)
        let awake = KeepAlive(audio: audio, time: SimulatedBackgroundTime(), notices: OwnerNotices(port: SimulatedNotices()))
        var beats = 0
        awake.onBeat = { beats += 1 }
        awake.set(.run, true)
        try await eventually("two beats") { beats >= 2 && awake.state == .on }
        awake.set(.run, false)
        try await eventually("the session given back") { awake.state == .off }
        #expect(!phone.now.isActive)
        let last = beats
        // The time in which it would have gone on, measured by another timer with the same beat.
        // (Before: until its next beat, at most 2 s. One further beat is allowed, so a timer that
        // never ended passed.)
        let others = Mutex(0)
        let clock = StrictTimer("test.clock", every: .seconds(1)) { others.withLock { $0 += 1 } }
        try await eventually("four beats of the other timer") { others.withLock { $0 } >= 4 }
        clock.cancel()
        #expect(beats <= last + 1, "\(beats - last) beats with nothing to do")
        // And the next run has one again.
        awake.set(.run, true)
        try await eventually("two beats") { beats >= last + 3 }
        awake.set(.run, false)
    }
}

@Suite("Notifications with fixed words", .timeLimit(.minutes(1)))
@MainActor
struct OwnerNoticesTests {
    @Test("the words say nothing about the task")
    func words() {
        #expect(OwnerNotice.needsYourOK.text == "Jarvis needs your OK.")
        // It said "Open it to go on.": a run that iOS has ended does not go on (START-3).
        #expect(OwnerNotice.interrupted.text == "Jarvis was interrupted. Open it to see how far it got.")
        #expect(Set(OwnerNotice.allCases.map(\.identifier)).count == OwnerNotice.allCases.count)
    }

    /// The system's calls take a moment: a removal must not overtake the post it is for.
    @Test("a question answered while its notification is being posted leaves none behind")
    func order() async throws {
        let port = SimulatedNotices(delay: .milliseconds(5))
        let notices = OwnerNotices(port: port)
        for _ in 0..<20 {
            notices.post(.needsYourOK)
            await Task.yield()
            notices.remove(.needsYourOK)
        }
        try await eventually("the calls to end") { notices.isSettled }
        #expect(port.now.shown.isEmpty, "\(port.now.log)")
        notices.post(.needsYourOK)
        notices.post(.interrupted, after: .seconds(60))
        try await eventually("the calls to end") { notices.isSettled }
        #expect(port.now.shown == [.needsYourOK])
        #expect(port.now.waiting == [.interrupted: .seconds(60)])
    }

    @Test("removing what is gone is free, but for the first time after launch")
    func freeRemoval() async throws {
        let port = SimulatedNotices()
        let notices = OwnerNotices(port: port)
        for _ in 0..<5 { notices.remove(.interrupted) }
        try await eventually("the calls to end") { notices.isSettled }
        #expect(port.now.log == ["remove interrupted"])
    }
}
