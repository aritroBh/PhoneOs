import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// GAP-4: a schedule, an automation or a paired device took the phone out of the owner's hand
/// without a word. `BeforeRun` over the real driver and core, on a phone with a few apps; a clock
/// and beats the test drives.
@Suite("Before a run nobody touched the phone for: the owner is told and can stop it", .timeLimit(.minutes(1)))
@MainActor
struct BeforeRunTests {
    private typealias App = PhoneWithApps

    /// Behind Messages, unless `front` says otherwise.
    private func harness(_ name: String, _ phone: PhoneWithApps, rules: ScriptedOwner.Rules = ScriptedOwner.Rules(),
                         delay: Duration = .zero, away: AwayModeController? = nil) -> BackgroundHarness {
        let h = BackgroundHarness("before-" + name, rules: rules, delay: delay, demoRunner: { _, _ in phone },
                                  demoModel: { _ in OpeningModel(opens: App.weather) }, away: away,
                                  configuration: DriverConfiguration(unlockPollInterval: .milliseconds(5), lockWatchInterval: .milliseconds(5)))
        if phone.isInFront(App.jarvis) { h.open() } else { h.leave() }
        return h
    }

    /// What the schedule, the automation or the paired device starts, and how it ended.
    private func begin(_ h: BackgroundHarness, _ why: UnaskedRun?) throws -> Task<Bool, Never> {
        if why == .device || why == .next {
            let origin = why == .device ? TaskOrigin.remote(taskId: 1, deviceId: "d", deviceName: "Mac") : .owner
            let run = try h.app.center.start("Check the weather", origin: origin, unasked: why).get()
            return Task { await run.value.outcome.status == .success }
        }
        let steps = [StepDraft(kind: .runTask, text: "Check the weather")]
        let run = try h.app.runner.start(id: try h.app.library.save(WorkflowDraft(name: "Morning", steps: steps)).id, unasked: why).get()
        return Task { await run.value.status == .succeeded }
    }

    private func posts(_ h: BackgroundHarness, _ notice: OwnerNotice) -> Int {
        h.notices.now.log.filter { $0 == "post \(notice)" }.count
    }

    /// Time passes until the owner is told.
    private func told(_ h: BackgroundHarness, _ notice: OwnerNotice) async throws {
        while h.notices.now.shown != [notice] { try await h.beat() }
    }

    @Test("the words are these, whatever runs")
    func words() {
        #expect(OwnerNotice.startsSoon.text == "Jarvis starts a task in 10 seconds. Open it to stop it.")
        #expect(OwnerNotice.goesOnSoon.text == "Jarvis goes on with its task in 10 seconds. Open it to stop it.")
        #expect(BeforeRun.notice == .seconds(10), "the words say so")
    }

    @Test("behind another app: a notification, ten seconds in which nothing happens, then Jarvis's own page; the notification is gone by then",
          arguments: [UnaskedRun.schedule, .shortcut, .device, .next])
    func behindAnotherApp(why: UnaskedRun) async throws {
        let opening = Latch()
        let phone = PhoneWithApps(front: App.messages, ownLaunch: .hangs(opening))
        let h = harness("told-\(why)", phone)
        defer { opening.release(); h.cleanUp() }
        let run = try begin(h, why)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        #expect(h.running.startsAt != nil)
        try await h.beat(9)
        #expect(h.running.startsAt != nil && phone.calls.isEmpty, "Jarvis did not wait: \(phone.calls)")
        try await h.beat()
        try await eventually("Jarvis to be opened") { opening.entered == 1 }
        #expect(h.notices.now.shown.isEmpty && h.running.startsAt == nil)
        opening.release()
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        #expect(try await value(of: run, "the run"))
        // What the owner typed themselves ends with its answer on Jarvis's page.
        let answers = why == .next
        #expect(phone.launches == [App.jarvis.id, App.weather.id] + (answers ? [App.jarvis.id] : []))
        #expect(posts(h, .startsSoon) == 1)
        try await h.expectReleased("a run that was announced", told: answers ? nil : .done)
    }

    @Test("the owner opens Jarvis to stop it: there is time for that, and nothing has happened on the phone")
    func stopped() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("stopped", phone)
        defer { h.cleanUp() }
        // What the page counted down from, whenever that changed.
        var countdowns: [Int?] = []
        h.running.onStartsAt = { countdowns.append($0.map { Int($0.timeIntervalSinceNow.rounded()) }) }
        let run = try begin(h, .schedule)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        try await h.beat(9)
        phone.open(App.jarvis)
        h.open()
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        // The ten seconds are over. Five on Jarvis's page are not.
        try await h.beat(4)
        #expect(countdowns == [10, 5])
        #expect(h.app.center.isBusy && phone.calls.isEmpty)
        h.app.runner.cancel()
        #expect(try await !value(of: run, "the run"))
        #expect(phone.calls.isEmpty, "\(phone.calls)")
        #expect(h.running.startsAt == nil)
        try await h.expectReleased("a run that was stopped before it began")
    }

    @Test("Stop from the notification itself")
    func stoppedFromTheNotification() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("stop-button", phone)
        defer { h.cleanUp() }
        let run = try begin(h, .schedule)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        let id = try #require(h.notices.now.stops[.startsSoon])
        #expect(id == h.running.currentRun)
        #expect(!h.running.stop(run: "another"))
        #expect(h.running.stop(run: id))
        #expect(try await !value(of: run, "the run"))
        #expect(phone.calls.isEmpty)
        try await h.expectReleased("a run stopped from its notification", told: .stopped)
        #expect(!h.running.stop(run: id), "pressed twice")
    }

    @Test("Jarvis is in front: no notification, five seconds with Stop on the screen, and nothing is opened that is there",
          arguments: [UnaskedRun.schedule, .shortcut, .device])
    func inFront(why: UnaskedRun) async throws {
        let phone = PhoneWithApps(front: App.jarvis)
        let h = harness("front-\(why)", phone)
        defer { h.cleanUp() }
        let run = try begin(h, why)
        try await eventually("the countdown") { h.running.startsAt != nil }
        try await h.beat(4)
        #expect(h.running.startsAt != nil && phone.calls.isEmpty)
        try await h.beat()
        #expect(try await value(of: run, "the run"))
        #expect(phone.launches == [App.weather.id])
        #expect(posts(h, .startsSoon) == 0)
    }

    @Test("the owner leaves Jarvis while the time runs down there: from then on it is as behind any other app, each time")
    func leavesThePage() async throws {
        let phone = PhoneWithApps(front: App.jarvis)
        let h = harness("leaves", phone)
        defer { h.cleanUp() }
        let run = try begin(h, .schedule)
        try await eventually("the countdown") { h.running.startsAt != nil }
        for _ in 0..<2 {
            try await h.beat(2)
            phone.open(App.messages)
            h.leave()
            try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
            #expect(h.notices.now.stops[.startsSoon] == h.running.currentRun)
            try await h.beat(9)
            #expect(phone.calls.isEmpty, "the phone was taken out of their hand: \(phone.calls)")
            phone.open(App.jarvis)
            h.open()
            try await eventually("the notification to go") { h.notices.now.shown.isEmpty }
        }
        try await h.beat(5)
        #expect(try await value(of: run, "the run"))
        #expect(phone.launches == [App.weather.id])
    }

    /// The runner sees the unlock before iOS says which app is in front, so the first word goes
    /// into a notification that is taken back in the same moment.
    @Test("a schedule came due on the locked phone, and the owner unlocks it only to go to another app: they are told there")
    func unlockedForAnotherApp() async throws {
        let phone = PhoneWithApps(front: App.jarvis, locked: true)
        let h = harness("unlocked-for", phone)
        defer { h.cleanUp() }
        let run = try begin(h, .schedule)
        try await eventually("the lock") { phone.read == ["the lock screen"] }
        phone.setLocked(false)
        try await eventually("the first word") { h.running.startsAt != nil }
        h.open()
        try await h.beat(2)
        phone.open(App.messages)
        h.leave()
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        try await h.beat(9)
        #expect(phone.commands.isEmpty, "the phone was taken out of their hand: \(phone.commands)")
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        try await h.beat()
        #expect(try await value(of: run, "the run"))
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
    }

    @Test("Away mode, and Jarvis in front: nobody has the phone in their hand, so nobody is waited for")
    func inAwayMode() async throws {
        let phone = PhoneWithApps(front: App.jarvis)
        let away = AwayModeController(display: DarkDisplay(), acknowledged: true, clock: ManualClock())
        away.request()
        let h = harness("away", phone, away: away)
        defer { h.cleanUp() }
        #expect(try await value(of: begin(h, .schedule), "the run"))
        #expect(posts(h, .startsSoon) == 0)
    }

    @Test("whoever knows is not kept waiting: a touch, a voice that Jarvis has answered, Siri on its way to Jarvis",
          arguments: [UnaskedRun?.none, .voice, .siri])
    func whoKnows(why: UnaskedRun?) async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("knows-\(why.map { "\($0)" } ?? "touch")", phone, rules: .init(approve: [.firstUse, .none]))
        defer { h.cleanUp() }
        let run = try h.app.center.start("Check the weather", origin: why == .voice ? .voice : .owner, unasked: why).get()
        if why == .siri { h.open() }
        #expect(try await value(of: run, "the run").outcome.status == .success)
        #expect(posts(h, .startsSoon) == 0 && h.running.startsAt == nil)
    }

    /// GAP-16: it was typed on Jarvis's page while another task ran.
    @Test("the next request that waited, and Jarvis in front: it begins like a task that was just typed")
    func nextInFront() async throws {
        let phone = PhoneWithApps(front: App.jarvis)
        let h = harness("next-front", phone)
        defer { h.cleanUp() }
        #expect(try await value(of: begin(h, .next), "the run"))
        #expect(posts(h, .startsSoon) == 0 && h.running.startsAt == nil)
        #expect(phone.launches == [App.weather.id])
    }

    @Test("Siri says that Jarvis comes, and it does not: the notification after all")
    func siriWithoutJarvis() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("siri", phone, rules: .init(approve: [.firstUse, .none]))
        defer { h.cleanUp() }
        let run = try h.app.center.start("Check the weather", unasked: .siri).get()
        try await told(h, .startsSoon)
        #expect(phone.calls.isEmpty)
        try await h.beat(10)
        #expect(try await value(of: run, "the run").outcome.status == .success)
    }

    @Test("a run goes on after the unlock: the owner unlocked the phone for something else, perhaps")
    func goesOn() async throws {
        let phone = PhoneWithApps(front: App.messages, locked: true)
        let h = harness("goes-on", phone, rules: .init(approve: [.firstUse, .none]))
        defer { h.cleanUp() }
        let run = try h.app.center.start("Check the weather", unasked: nil).get()
        try await eventually("the lock") { phone.read == ["the lock screen"] }
        phone.setLocked(false)
        try await told(h, .goesOnSoon)
        #expect(phone.commands.isEmpty)
        try await h.beat(10)
        #expect(try await value(of: run, "the run").outcome.status == .success)

        // With Jarvis in front they unlocked it for this.
        let own = PhoneWithApps(front: App.jarvis, locked: true)
        let other = harness("goes-on-front", own)
        defer { other.cleanUp() }
        let second = try other.app.center.start("Check the weather", unasked: nil).get()
        try await eventually("the lock") { own.read == ["the lock screen"] }
        own.setLocked(false)
        other.open()
        #expect(try await value(of: second, "the run").outcome.status == .success)
        #expect(posts(other, .goesOnSoon) == 0)
    }

    @Test("Jarvis was suspended and is in front again: the runner may have opened it, so the page counts the time down first")
    func openedAfterASuspension() async throws {
        let phone = PhoneWithApps(front: App.jarvis, locked: true)
        let h = harness("after-suspension", phone)
        defer { h.cleanUp() }
        let run = try h.app.center.start("Check the weather", unasked: nil).get()
        try await eventually("the lock") { phone.read == ["the lock screen"] }
        h.clock.advance(by: .seconds(600))
        phone.setLocked(false)
        h.open()
        try await eventually("the countdown") { h.running.startsAt != nil }
        try await h.beat(4)
        #expect(h.running.startsAt != nil && phone.commands.isEmpty)
        try await h.beat()
        #expect(try await value(of: run, "the run").outcome.status == .success)
        #expect(posts(h, .goesOnSoon) == 0)
    }

    @Test("the phone locks meanwhile: the notification goes, and comes again after the unlock")
    func locked() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("locked", phone)
        defer { h.cleanUp() }
        let run = try begin(h, .schedule)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        phone.setLocked(true)
        try await eventually("the notification to go") { h.notices.now.shown.isEmpty && h.running.startsAt == nil }
        try await h.beat(20)
        #expect(phone.commands.isEmpty)
        phone.setLocked(false)
        try await eventually("the notification again") { h.notices.now.shown == [.startsSoon] }
        #expect(phone.commands.isEmpty)
        try await h.beat(10)
        #expect(try await value(of: run, "the run"))
        #expect(posts(h, .startsSoon) == 2)
    }

    @Test("the owner unlocks the phone between the question for its lock and the first look: what they are at is not the run's to read, and they are told first")
    func unlockedMeanwhile() async throws {
        let phone = PhoneWithApps(front: App.messages, locked: true)
        phone.unlockWhenAsked()
        let prompts = PromptLog()
        let h = BackgroundHarness("before-meanwhile", demoRunner: { _, _ in phone }, demoModel: { _ in OpeningModel(opens: App.weather, log: prompts) })
        defer { h.cleanUp() }
        h.leave()
        let run = try begin(h, .schedule)
        try await eventually("the notification, or a model that was asked") { h.notices.now.shown == [.startsSoon] || !prompts.all.isEmpty }
        #expect(h.notices.now.shown == [.startsSoon] && phone.commands.isEmpty, "the run began without a word: \(phone.calls)")
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        try await h.beat(10)
        #expect(try await value(of: run, "the run"))
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
        #expect(!prompts.all.contains { $0.contains(App.messages.words) }, "the model was shown the owner's messages")
    }

    @Test("iOS suspends Jarvis meanwhile: the ten seconds were over long ago, so the owner is told again")
    func suspended() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("suspended", phone)
        defer { h.cleanUp() }
        let run = try begin(h, .schedule)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        h.clock.advance(by: .seconds(600))
        // The first thing that runs again is a timer.
        try await h.beat()
        try await eventually("the notification again") { posts(h, .startsSoon) == 2 && h.notices.now.shown.contains(.startsSoon) }
        #expect(phone.commands.isEmpty, "Jarvis took the phone in the moment it woke up")
        try await h.beat(10)
        #expect(try await value(of: run, "the run"))
    }

    @Test("no notification can be seen: Jarvis's own page comes first and tells, for ten seconds")
    func noNotifications() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("no-banners", phone)
        defer { h.cleanUp() }
        h.notices.turnBannersOff()
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        let run = try begin(h, .schedule)
        try await eventually("Jarvis with the countdown") { phone.launches == [App.jarvis.id] && h.running.startsAt != nil }
        try await h.beat(9)
        #expect(h.running.startsAt != nil && phone.launches == [App.jarvis.id], "a page that came by itself takes longer to understand")
        try await h.beat()
        #expect(try await value(of: run, "the run"))
        #expect(posts(h, .startsSoon) == 0)
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
    }

    /// It went on the moment its page was there: that page had come by itself.
    @Test("no notification can be seen, and a run goes on after an unlock: its page tells for ten seconds, too")
    func goesOnWithoutNotifications() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("goes-on-no-banners", phone)
        defer { h.cleanUp() }
        h.notices.turnBannersOff()
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        let run = try h.app.center.start("Check the weather", unasked: nil).get()
        try await eventually("the question about leaving Messages") { h.app.owner.broker.pending != nil }
        phone.setLocked(true)
        try await eventually("the lock") { h.app.owner.broker.pending == nil }
        h.app.owner.rules.withLock { $0.approve.insert(.none) }
        phone.setLocked(false)
        // Half a minute, or until the run has gone on without a word.
        for _ in 0..<30 where h.running.startsAt == nil && h.app.center.isBusy { try await h.beat() }
        try #require(h.running.startsAt != nil, "nobody was told: \(phone.calls)")
        #expect(phone.launches == [App.jarvis.id])
        try await h.beat(9)
        #expect(h.running.startsAt != nil && phone.launches == [App.jarvis.id])
        try await h.beat()
        #expect(try await value(of: run, "the run").outcome.status == .success)
        #expect(posts(h, .goesOnSoon) == 0)
    }

    @Test("and when Jarvis cannot come to the front either, the run goes on: the owner allows no notifications")
    func nothingTells() async throws {
        let phone = PhoneWithApps(front: App.messages, ownLaunch: .fails)
        let h = harness("no-way", phone, rules: .init(approve: [.firstUse, .none]))
        defer { h.cleanUp() }
        h.notices.turnBannersOff()
        let run = try begin(h, .schedule)
        try await eventually("Jarvis not to come") { phone.launches == [App.jarvis.id] }
        try await h.beat(4)
        #expect(try await value(of: run, "the run"))
        #expect(posts(h, .startsSoon) == 0)
    }

    @Test("before it leaves its own page the run has its Live Activity and its sound: iOS gives both from the front only")
    func activityAndSound() async throws {
        let seen = Mutex<[String]>([])
        let screen = Mutex<SimulatedRunActivity?>(nil)
        let sound = SimulatedAudioSession()
        let phone = PhoneWithApps(front: App.messages, onLaunch: { app in
            let isUp = screen.withLock { $0?.now.up != nil }
            seen.withLock { $0.append("\(app) activity=\(isUp) sound=\(sound.now.playsSilence)") }
        })
        let h = BackgroundHarness("before-activity", delay: .milliseconds(50), phone: sound, demoRunner: { _, _ in phone },
                                  demoModel: { _ in OpeningModel(opens: App.weather) })
        defer { h.cleanUp() }
        screen.withLock { $0 = h.screen }
        h.startsActivitiesInFrontOnly = true
        h.leave()
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        let run = try begin(h, .schedule)
        try await eventually("the notification") { h.notices.now.shown == [.startsSoon] }
        try await h.beat(10)
        #expect(try await value(of: run, "the run"))
        #expect(seen.withLock { $0.last } == "\(App.weather.id) activity=true sound=true", "\(seen.withLock { $0 })")
    }

    @Test("a workflow is announced once, whatever it holds")
    func workflow() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let h = harness("two", phone)
        defer { h.cleanUp() }
        let scenes = h.follow(phone)
        defer { scenes.cancel() }
        let task = StepDraft(kind: .runTask, text: "Check the weather")
        let workflow = try h.app.library.save(WorkflowDraft(name: "Two", steps: [StepDraft(kind: .notify, text: "Up"), task, task]))
        let run = try h.app.runner.start(id: workflow.id, unasked: .schedule).get()
        try await eventually("the notification") { h.notices.now.shown.contains(.startsSoon) }
        try await h.beat(10)
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(posts(h, .startsSoon) == 1)

        // One that takes no phone announces nothing.
        h.leave()
        let note = try h.app.library.save(WorkflowDraft(name: "Note", steps: [StepDraft(kind: .notify, text: "Water the plants")]))
        #expect(try await value(of: h.app.runner.start(id: note.id, unasked: .schedule).get(), "the note").status == .succeeded)
        #expect(posts(h, .startsSoon) == 1)
    }
}
