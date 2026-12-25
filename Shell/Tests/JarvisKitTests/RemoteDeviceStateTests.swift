import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// What a paired device shows is true now, and is only what it may see now: the question,
// the wait for an unlock, whether a task runs, the screen text. The real service, hub and
// client with the controller's model; the phone is the demo phone, staged by the test.
// (docs/reviews/2026-12-24/remote.md, REM-2, 4, 5, 8 and 9; viewer.md, VIEW-4.)

/// An owner who leaves every question on the screen.
private let silentOwner = ScriptedOwner.Rules(approve: [], decline: [], yes: nil)
private let locked = "Waiting for the phone to be unlocked"

@Suite("A paired device shows the phone's state now", .timeLimit(.minutes(1)))
@MainActor
struct RemoteDeviceStateTests {
    // MARK: - REM-2

    @Test("a question given up because the phone locked goes from the device; after the unlock it is asked under a new id")
    func lockWithdrawsTheQuestion() async throws {
        let phone = StagedPhone()
        let r = RemoteHarness("state-lock", rules: silentOwner, demoRunner: { _, _ in phone },
                              configuration: RemoteHarness.quickLockChecks)
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }
        let asked = try #require(c.state.question?.requestId)

        phone.setLocked(true)
        try await eventually("the device to say that the phone is locked") { c.state.statusTitle == locked }
        #expect(c.state.question == nil && !c.state.canAnswer)
        #expect(c.received.contains(.confirmResolved(requestId: asked)))
        #expect(!c.state.entries.contains { $0.text == "Answered" }, "nobody answered: \(c.state.entries.map(\.text))")

        phone.setLocked(false)
        try await eventually("the question again") { c.state.canAnswer }
        #expect(c.state.question?.requestId != asked)
    }

    // MARK: - REM-4

    @Test("permissions taken away during a task and given back after it: the device sees that the phone is free")
    func permissionsBackAfterTheTask() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("state-perms", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        let task = try r.ownerStarts()
        try await eventually("the running task on the device") { c.state.isBusy }

        try await r.allow(c, id, .device(start: false, progress: false))
        #expect(!c.state.isBusy, "it may not know any more whether a task runs")
        hold.release()
        _ = try await value(of: task, "the task")
        try await r.allow(c, id, .device())
        try await eventually("the device to see that the phone is free") { c.state.canStartTask }
        try c.startTask("Turn off Wi-Fi")
        try await eventually("its own task") { r.base.center.session?.origin.remoteTaskId != nil }
    }

    @Test("permissions given during a task: the device sees the task and can stop it")
    func permissionsGivenDuringATask() async throws {
        let hold = Latch()
        defer { hold.release() }
        let phone = StagedPhone()
        phone.holdLooks(hold)
        let r = RemoteHarness("state-given", demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(start: false, progress: false))
        let task = try r.ownerStarts()
        try await eventually("the hub to know the task") { (try? r.probe?.isBusy()) == true }
        try await r.allow(c, id, .device())
        try await eventually("the running task on the device") { c.state.canStop }
        try c.stop()
        let outcome = try await value(of: task, "the stopped task")
        #expect(outcome.outcome.status == .cancelled)
    }

    // MARK: - REM-5

    @Test("a wait for an unlock is shown after a reconnect, and gone after a reconnect once the phone is unlocked")
    func waitAcrossReconnects() async throws {
        let phone = StagedPhone()
        phone.setLocked(true)
        let r = RemoteHarness("state-wait", rules: silentOwner, demoRunner: { _, _ in phone },
                              configuration: RemoteHarness.quickLockChecks)
        defer { r.cleanUp() }
        let secrets = InMemorySecretStore()
        let c = r.controller(secrets: secrets)
        try await r.pair(c)
        try r.ownerStarts()
        try await eventually("the wait") { c.state.statusTitle == locked }

        // Away and back while the phone still waits.
        c.disconnect()
        c.reconnect()
        try await eventually("the wait after the reconnect") { c.state.statusTitle == locked }

        // Away, unlocked meanwhile, back: the task has gone on to its question, which this
        // device is told about but may not answer.
        c.disconnect()
        phone.setLocked(false)
        try await eventually("the question on the phone") { r.base.center.broker.pendingConfirmation != nil }
        c.reconnect()
        try await eventually("the welcome") { c.state.isConnected && c.state.question != nil }
        #expect(c.state.progress?.waitingForUnlock != true)
        r.base.center.broker.cancelAll()
    }

    @Test("what a connection said about the task goes with it")
    func progressGoesWithItsConnection() async throws {
        let phone = StagedPhone()
        phone.setLocked(true)
        let r = RemoteHarness("state-progress", rules: silentOwner, demoRunner: { _, _ in phone },
                              configuration: RemoteHarness.quickLockChecks)
        defer { r.cleanUp() }
        let c = r.controller()
        try await r.pair(c)
        try r.ownerStarts()
        try await eventually("the wait") { c.state.statusTitle == locked }
        c.disconnect()
        #expect(c.state.progress == nil)
        c.reconnect()
        try await eventually("the wait again") { c.state.statusTitle == locked }
        r.transport.failListener()
        c.dropConnectionForTesting()
        try await eventually("the loss") { !c.state.isConnected }
        #expect(c.state.progress == nil)
    }

    // MARK: - REM-8

    @Test("remote control switched on during a task never sends the screen of the task before it")
    func noScreenOfAnEarlierTask() async throws {
        let before = StagedPhone(words: "MAIL-A")
        let now = StagedPhone(words: "NOTES-B")
        let phones = PhonesInTurn([before, now])
        let r = RemoteHarness("state-oldscreen", demoRunner: { _, _ in phones.next() })
        defer { r.cleanUp() }
        let secrets = InMemorySecretStore()
        let c = r.controller(secrets: secrets)
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        _ = try await value(of: try r.ownerStarts(), "the first task")
        try await eventually("its end on the device") { if case .ended = c.state.activity { true } else { false } }
        #expect(RemoteHarness.progress(c).contains { $0.screenText?.contains("MAIL-A") == true }, "the scenario")

        r.service.setEnabled(false)
        let hold = Latch()
        defer { hold.release() }
        now.holdCommands(hold)
        let task = try r.ownerStarts()
        try await waitUntil { hold.entered > 0 }
        // On again while the second task's first command is on its way.
        r.service.setEnabled(true)
        try await eventually("the listener") { r.transport.isListening }
        let mark = c.received.count
        c.reconnect()
        try await eventually("the device") { c.state.canStop }
        hold.release()
        _ = try await value(of: task, "the second task")
        try await eventually("its end on the device") { if case .ended = c.state.activity { true } else { false } }
        let sent = RemoteHarness.progress(c, after: mark).compactMap(\.screenText)
        #expect(!sent.contains { $0.contains("MAIL-A") }, "\(sent)")
        #expect(sent.contains { $0.contains("NOTES-B") }, "the screen it is on is still sent: \(sent)")
    }

    // MARK: - REM-9

    @Test("\u{201C}See what Jarvis sees\u{201D} switched off: what it showed is gone from the device")
    func screenTextGoesWithItsPermission() async throws {
        let phone = StagedPhone(words: "MAIL-A")
        let r = RemoteHarness("state-text", rules: silentOwner, demoRunner: { _, _ in phone })
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try r.ownerStarts()
        try await eventually("the question") { c.state.question != nil }
        #expect(c.state.progress?.screenText?.contains("MAIL-A") == true, "the scenario")
        #expect(c.state.entries.contains { $0.text.contains(DemoPhone.appName) || $0.text.contains(DemoPhone.bundleId) }, "the scenario")

        try await r.allow(c, id, .device())
        try await eventually("the general state") { c.state.progress?.coarse == true }
        #expect(c.state.question != nil, "that a question is open it may still know")
        // Nothing of it anywhere: not in the state, not in the lines of what happened.
        var kept = ""
        dump(c.state, to: &kept)
        #expect(!kept.contains("MAIL-A"))
        #expect(!kept.contains(DemoPhone.appName) && !kept.contains(DemoPhone.bundleId), "\(c.state.entries.map(\.text))")
        #expect(!c.received.contains { String(describing: $0).contains("MAIL-A") }, "the messages kept for the tests hold it too")
    }

    @Test("without screen text a device that may answer keeps the words of what it may answer, and of nothing else")
    func wordsThatApprovalShows() async throws {
        let r = RemoteHarness("state-words", rules: silentOwner)
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true, approve: true))
        let task = try r.ownerStarts("Delete my account")
        try await eventually("a question it may answer") { c.state.canAnswer }
        let first = try #require(c.state.question?.summary)
        try c.answer(approved: true, to: c.state.question?.requestId)
        try await eventually("a question for the phone only") { c.state.question?.category == .delete }
        let second = try #require(c.state.question?.summary)
        #expect(first != second && !c.state.canAnswer, "the scenario")

        try await r.allow(c, id, .device(approve: true))
        try await eventually("the general line") { c.state.question?.summary == "Waiting for confirmation (delete)" }
        let lines = c.state.entries.map(\.text)
        #expect(lines.contains("Asks: \(first)"), "\(lines)")
        #expect(!lines.contains { $0.contains(second) } && lines.contains("Asks on the phone: Delete"), "\(lines)")
        r.base.center.cancelSession()
        _ = try await value(of: task, "the end")
    }

    @Test("\u{201C}Approve for you\u{201D} switched off while a question is open: Approve and Decline go; on again: they come")
    func answerButtonsFollowThePermission() async throws {
        let r = RemoteHarness("state-approve", rules: silentOwner)
        defer { r.cleanUp() }
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(approve: true))
        try r.ownerStarts()
        try await eventually("the question") { c.state.canAnswer }
        try await r.allow(c, id, .device())
        try await eventually("the question without its answers") { c.state.question?.canApprove == false }
        #expect(!c.state.canAnswer)
        try await r.allow(c, id, .device(approve: true))
        try await eventually("the answers again") { c.state.canAnswer }
    }

    @Test("\u{201C}Watch the screen layout\u{201D} switched off: the picture goes from the device")
    func pictureGoesWithItsPermission() async throws {
        let r = RemoteHarness("state-watch")
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try await eventually("the picture") { c.state.live == .watching }
        _ = try await value(of: try r.ownerStarts(), "the task")
        try await eventually("its steps") {
            !phone.viewer.timeline.steps.isEmpty && c.live.model.timeline.steps.count == phone.viewer.timeline.steps.count
        }
        try r.service.setWatchScreen(deviceId: id, false)
        try await eventually("the end") { c.state.live == .ended(.permissionRevoked) }
        #expect(c.live.model.timeline == .empty)
        #expect(c.live.model.cachedScreenCount == 0)
    }

    // MARK: - PRIV-3

    /// The words on the screen, the app's name and what a step was done to.
    private func words(_ c: RemoteControllerModel) -> [String] {
        let picture = String(decoding: c.live.model.encode() ?? Data(), as: UTF8.self)
        return [DemoPhone.appName, DemoPhone.bundleId, "Wi-Fi", "PAGE-WORDS"].filter { picture.contains($0) }
    }

    @Test("a device that may only watch the layout sees where things are and where Jarvis taps, and no word of the screen")
    func layoutHasNoWords() async throws {
        let staged = StagedPhone(words: "PAGE-WORDS")
        let r = RemoteHarness("state-layout", demoRunner: { _, _ in staged })
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        _ = try await value(of: try r.ownerStarts(), "the task")
        try await eventually("the end and the last screen") {
            // A screen that came too soon after the last one waits for the next tick.
            r.service.tick()
            let shown = c.live.model.timeline
            return shown.activity == phone.viewer.timeline.activity && shown.currentScreen != nil
        }
        let (seen, shown) = (phone.viewer.timeline, c.live.model.timeline)
        #expect(!seen.steps.isEmpty && shown.steps.map(\.number) == seen.steps.map(\.number))
        #expect(shown.steps.map(\.target?.frame) == seen.steps.map(\.target?.frame))
        #expect(shown.currentScreen?.elementCount == seen.currentScreen?.elementCount)
        #expect(words(c) == [], "\(shown.steps.map(\.caption))")
        #expect(Set(shown.steps.map(\.caption)).isSubset(of: ["Tap", "Open an app"]), "\(shown.steps.map(\.caption))")
    }

    @Test("the words of the picture come with \u{201C}See what Jarvis sees\u{201D} and are gone the moment it goes, while the device keeps watching")
    func wordsOfThePictureGoWithTheirPermission() async throws {
        let staged = StagedPhone(words: "PAGE-WORDS")
        let r = RemoteHarness("state-picture-words", rules: silentOwner, demoRunner: { _, _ in staged })
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        let id = try await r.pair(c)
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try r.ownerStarts()
        try await eventually("the drawing") { c.live.model.timeline.currentScreenId != nil }
        #expect(words(c) == [])

        try await r.allow(c, id, .device(text: true))
        try await eventually("the words") { words(c).contains("PAGE-WORDS") }

        // Told of the change, and nothing after it: the words are gone all the same.
        var wordsAfter: [String]?
        c.onChange = { if wordsAfter == nil, c.state.permissions?.seeScreenText == false { wordsAfter = self.words(c) } }
        try await r.allow(c, id, .device())
        #expect(wordsAfter == [])
        try await eventually("the drawing again") { c.live.model.timeline.currentScreenId == phone.viewer.timeline.currentScreenId }
        #expect(c.state.live == .watching && words(c) == [])
    }

    /// Its owner could switch the permission off meanwhile, and a device that does not watch is
    /// not told: the old picture would be on its screen again from the tap to the refusal.
    @Test("a device that stops watching keeps no picture")
    func pictureGoesWithTheWatching() async throws {
        let r = RemoteHarness("state-watch-stopped")
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        _ = try await value(of: try r.ownerStarts(), "the task")
        try await eventually("its steps") {
            !phone.viewer.timeline.steps.isEmpty && c.live.model.timeline.steps.count == phone.viewer.timeline.steps.count
        }
        try c.stopWatching()
        try r.service.setWatchScreen(deviceId: id, false)
        try c.startWatching()
        #expect(c.state.live == .starting && c.live.model.timeline == .empty && c.live.model.cachedScreenCount == 0)
        try await eventually("the refusal") { c.state.live == .denied }
    }

    @Test("a device removed while it was away: once the phone refuses it, nothing is left of what its permissions showed")
    func removedWhileAway() async throws {
        let staged = StagedPhone(words: "MAIL-A")
        let r = RemoteHarness("state-removed-away", rules: silentOwner, demoRunner: { _, _ in staged })
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let line = CuttableDialer(r.transport)
        let c = r.controller(dialer: line)
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try r.ownerStarts()
        try await eventually("what it may see") {
            c.state.progress?.screenText?.contains("MAIL-A") == true && c.live.model.timeline.currentScreenId != nil
        }
        line.cut()
        try r.service.revoke(deviceId: id)
        line.cut(false)
        c.reconnect()
        try await eventually("the refusal") { if case .disconnected(let d) = c.state.phase { d.reason == .notAccepted } else { false } }
        var kept = ""
        dump(c.state, to: &kept)
        #expect(!kept.contains("MAIL-A") && !kept.contains(DemoPhone.appName) && !kept.contains(DemoPhone.bundleId), "\(c.state.entries.map(\.text))")
        #expect(!c.received.contains { String(describing: $0).contains("MAIL-A") })
        #expect(c.live.model.timeline == .empty && c.live.model.cachedScreenCount == 0)
        #expect(phone.viewer.timeline.currentScreenId != nil, "the scenario: the phone still shows it")
    }

    // MARK: - VIEW-4

    @Test("a run the owner has dismissed is not sent to a device that starts watching later")
    func dismissedRunIsGone() async throws {
        let r = RemoteHarness("state-dismissed")
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        _ = try await value(of: try r.ownerStarts(), "the task")
        #expect(!phone.viewer.timeline.steps.isEmpty, "the scenario")
        phone.dismiss()

        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try await eventually("the picture") { c.state.live == .watching }
        #expect(c.live.model.timeline.steps.isEmpty && c.live.model.timeline.screens.isEmpty, "\(c.live.model.timeline)")
    }

    @Test("a device that watches when the owner dismisses the run loses the picture too")
    func dismissedWhileWatched() async throws {
        let r = RemoteHarness("state-dismissed-watched")
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        _ = try await value(of: try r.ownerStarts(), "the task")
        try await eventually("its steps") { !c.live.model.timeline.steps.isEmpty }
        phone.dismiss()
        try await eventually("the empty picture") {
            c.live.model.timeline.steps.isEmpty && c.live.model.timeline.screens.isEmpty
        }
        #expect(c.state.live == .watching)
    }

    /// The new hub knew nothing of the phone's Live view before the next event, and here none
    /// comes: the run is over.
    @Test("a device that watches has the picture back when the hub was built again")
    func pictureAfterARebuiltHub() async throws {
        let r = RemoteHarness("state-picture-rebuilt")
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        _ = try await value(of: try r.ownerStarts(), "the task")
        let steps = phone.viewer.timeline.steps.map(\.caption)
        try await eventually("its steps") { !steps.isEmpty && c.live.model.timeline.steps.map(\.caption) == steps }
        r.probe?.poisonNext.withLock { $0 = true }
        r.service.tick()
        #expect(r.hubsMade == 2, "the scenario")
        try await eventually("the loss") { !c.state.isConnected }
        try await eventually("the stream again") { c.state.live == .watching }
        try await eventually("the steps again") { c.live.model.timeline.steps.map(\.caption) == steps }
        // The owner leaves the run view while remote control is off: nothing of it comes back.
        r.service.setEnabled(false)
        phone.dismiss()
        r.service.setEnabled(true)
        c.reconnect()
        try await eventually("the stream") { c.state.live == .watching }
        #expect(c.live.model.timeline.steps.isEmpty)
    }

    // MARK: - While Jarvis waits for the owner (together.md, SEC-9, 10, 11 and 14)

    /// Failed before: every look at the chat was drawn on the device, and its text went out too
    /// when the time was up: the core ended the run still going by the screen before the wait.
    @Test("what the owner has open while Jarvis waits for them reaches no device, not even when Jarvis gives up")
    func whatTheOwnerOpensDuringAWait() async throws {
        let phone = StagedPhone(ownersApp: .init(id: "com.example.chat", name: "Chatter", words: "See you at the clinic at nine"))
        let r = RemoteHarness("state-owner", demoRunner: { _, _ in phone },
                              configuration: RemoteHarness.quickOwnerLooks, maxOwnerWaitMs: 50)
        defer { r.cleanUp() }
        let ownView = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try await eventually("the picture") { c.state.live == .watching }
        #expect(try await value(of: try r.ownerStarts(), "the run").outcome.status == .interrupted)
        try await eventually("the end on the device") { if case .ended = c.state.activity { true } else { false } }
        #expect(phone.looksAtOwnersApp > 0)
        // It saw the screens Jarvis worked on, and nothing of the owner's.
        #expect(RemoteHarness.progress(c).contains { $0.screenText?.contains("Wi-Fi") == true })
        #expect(!c.received.contains { String(describing: $0).contains("clinic") }, "\(c.received)")
        // Nor does the phone's own Live view keep it: Jarvis did not read it.
        for viewer in [ownView.viewer, c.live.model] {
            let last = viewer.screen(id: viewer.timeline.currentScreenId)
            #expect(last.map { $0.elements.isEmpty && $0.info.bundleId.isEmpty && $0.info.displayName.isEmpty } ?? true, "\(String(describing: last))")
        }
    }

    // MARK: - VIEW-8

    /// The run ends at its first look at such an app, before the model is asked; the look has
    /// been taken all the same. Passwords is denied from the start.
    @Test("nothing of an app the owner denies reaches a device, not even one that sees and watches everything")
    func deniedApp() async throws {
        let passwords = StagedPhone(words: "LOGIN-A", app: "com.apple.Passwords")
        let r = RemoteHarness("state-denied", demoRunner: { _, _ in passwords })
        defer { r.cleanUp() }
        let phone = FedPhoneViewer(r)
        let c = r.controller()
        let id = try await r.pair(c)
        try await r.allow(c, id, .device(text: true))
        try r.service.setWatchScreen(deviceId: id, true)
        try c.startWatching()
        try await eventually("the picture") { c.state.live == .watching }
        #expect(try await value(of: try r.ownerStarts(), "the run").outcome.status == .blocked)
        try await eventually("the end on the device") { if case .ended = c.state.activity { true } else { false } }
        try await eventually("the look on the device") {
            // At most one screen goes out every quarter of a second; the last one waits for this.
            r.service.tick()
            return !c.live.model.timeline.screens.isEmpty
        }
        #expect(!c.received.contains { String(describing: $0).contains("LOGIN-A") })
        for viewer in [phone.viewer, c.live.model] {
            let screens = viewer.timeline.screens.compactMap { viewer.screen(id: $0.id) }
            #expect(!screens.isEmpty && screens.allSatisfy { $0.elements.isEmpty }, "\(screens)")
        }
    }
}
