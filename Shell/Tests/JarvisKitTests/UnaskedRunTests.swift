import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A run that no touch on this phone began meets whatever the owner has open. GAP-2: it does not
/// mean that app, so it begins on Jarvis's own page. GAP-4: it takes the phone from the owner, so
/// they are told first. With the real core.
@Suite("A run nobody touched the phone for", .timeLimit(.minutes(1)))
@MainActor
struct UnaskedRunTests {
    private typealias App = PhoneWithApps

    /// A harness on `phone`, whose model opens `opens` and is done; and what the model was shown.
    private func harness(_ name: String, _ phone: PhoneWithApps, opens: App.App? = App.weather, settings: JarvisSettings = JarvisSettings(),
                         told: ToldFirst? = nil, rules: ScriptedOwner.Rules = ScriptedOwner.Rules(),
                         waits: ManualClock? = nil) -> (AppHarness, PromptLog) {
        let log = PromptLog()
        let h = AppHarness(name, rules: rules, clock: waits ?? SystemMonotonicClock(),
                           sleep: waits.map { clock in { @Sendable in clock.advance(by: $0) } }, settings: settings, told: told,
                           demoRunner: { _, _ in phone }, demoModel: { _ in OpeningModel(opens: opens, log: log) },
                           configuration: DriverConfiguration(unlockPollInterval: .milliseconds(5), lockWatchInterval: .milliseconds(5)))
        return (h, log)
    }

    /// The owner's rules with the bank on "Never".
    private var withoutTheBank: JarvisSettings {
        var settings = JarvisSettings()
        settings.appTrust.append(AppTrust(bundleIdPrefix: App.bank.id, name: App.bank.name, level: .denied))
        return settings
    }

    private func workflow(_ h: AppHarness, _ steps: [StepDraft] = [StepDraft(kind: .runTask, text: "Check the weather")]) throws -> Workflow {
        try h.library.save(WorkflowDraft(name: "Morning", steps: steps))
    }

    private func finish(_ h: AppHarness, _ id: String, _ unasked: UnaskedRun?) async throws -> WorkflowOutcome {
        try await value(of: try h.runner.start(id: id, unasked: unasked).get(), "the workflow")
    }

    @Test("a schedule or an automation with Messages in front: Messages is not read, not in the prompt, and nothing is asked", arguments: [UnaskedRun.schedule, .shortcut])
    func anotherAppInFront(unasked: UnaskedRun) async throws {
        let phone = PhoneWithApps(front: App.messages)
        let (h, prompts) = harness("unasked-messages", phone)
        defer { h.cleanUp() }
        let outcome = try await finish(h, try workflow(h).id, unasked)
        #expect(outcome.status == .succeeded)
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
        #expect(!phone.read.contains("Messages"), "read: \(phone.read)")
        #expect(h.owner.seen.withLock { $0.isEmpty }, "asked: \(h.owner.seen.withLock { $0 })")
        #expect(!prompts.all.isEmpty)
        for prompt in prompts.all {
            #expect(!prompt.contains(App.messages.words), "the model was shown Messages")
            #expect(!prompt.contains(App.jarvis.words), "the model was shown Jarvis's own page")
        }
    }

    @Test("a task from a paired device: the same")
    func pairedDevice() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let (h, _) = harness("unasked-device", phone)
        defer { h.cleanUp() }
        let run = try h.center.start("Check the weather", origin: .remote(taskId: 1, deviceId: "d", deviceName: "Mac"), unasked: .device).get()
        #expect(try await value(of: run, "the task").outcome.status == .success)
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
        #expect(!phone.read.contains("Messages"))
        #expect(h.owner.seen.withLock { $0.isEmpty })
    }

    @Test("an app the owner keeps from Jarvis is in front: the run has nothing to do with it and goes on")
    func deniedAppInFront() async throws {
        let phone = PhoneWithApps(front: App.bank)
        let (h, _) = harness("unasked-bank", phone, settings: withoutTheBank)
        defer { h.cleanUp() }
        #expect(try await finish(h, try workflow(h).id, .schedule).status == .succeeded)
        #expect(!phone.read.contains("Bank"))
    }

    @Test("a typed or a spoken task takes the screen as it is: no command of its own, and the question as before", arguments: [TaskOrigin.owner, .voice])
    func meansTheScreen(origin: TaskOrigin) async throws {
        let phone = PhoneWithApps(front: App.messages)
        let (h, prompts) = harness("asked", phone, rules: ScriptedOwner.Rules(approve: [.firstUse, .none]))
        defer { h.cleanUp() }
        let run = try h.center.start("Check the weather", origin: origin, unasked: origin.unasked).get()
        #expect(try await value(of: run, "the task").outcome.status == .success)
        #expect(phone.launches == [App.weather.id])
        #expect(phone.read.first == "Messages")
        #expect(prompts.all.first?.contains(App.messages.words) == true)
        #expect(h.owner.confirmCategories == [.none], "leaving an app that was read asks nothing any more")
    }

    @Test("a typed or a spoken task behind an app on Never: the Home Screen first, and nothing of the app anywhere", arguments: [TaskOrigin.owner, .voice])
    func deniedAppBehindTheTask(origin: TaskOrigin) async throws {
        let phone = PhoneWithApps(front: App.bank)
        let (h, prompts) = harness("asked-bank", phone, settings: withoutTheBank)
        defer { h.cleanUp() }
        let run = try h.center.start("Check the weather", origin: origin, unasked: origin.unasked).get()
        #expect(try await value(of: run, "the task").outcome.status == .success)
        #expect(phone.commands.first == .pressKey(key: .home))
        #expect(phone.launches == [App.weather.id])
        #expect(phone.read.filter { $0 == "Bank" }.count == 1, "looked at: \(phone.read)")
        #expect(prompts.all.allSatisfy { !$0.contains(App.bank.words) && !$0.contains(App.bank.name) })
        #expect(h.owner.seen.withLock { $0.isEmpty })
    }

    @Test("words about the screen, or a step that starts with the app that is open: an app on Never ends the run")
    func meansTheDeniedApp() async throws {
        let phone = PhoneWithApps(front: App.bank)
        let (h, _) = harness("asked-this-bank", phone, settings: withoutTheBank)
        defer { h.cleanUp() }
        let task = try h.center.start("What does this say", origin: .voice, unasked: .voice).get()
        #expect(try await value(of: task, "the task").outcome.status == .blocked)
        let w = try workflow(h, [StepDraft(kind: .runTask, text: "Check the weather", onScreen: true)])
        #expect(try await finish(h, w.id, nil).status != .succeeded)
        #expect(phone.commands.isEmpty)
    }

    @Test("Jarvis is in front already (Run now, or a schedule while it is open): nothing is opened")
    func jarvisInFront() async throws {
        for unasked in [UnaskedRun?.none, .schedule] {
            let phone = PhoneWithApps(front: App.jarvis)
            let (h, _) = harness("unasked-in-front", phone)
            defer { h.cleanUp() }
            #expect(try await finish(h, try workflow(h).id, unasked).status == .succeeded)
            #expect(phone.launches == [App.weather.id], "\(unasked.map(String.init(describing:)) ?? "a touch"): \(phone.launches)")
        }
    }

    @Test("the next step does not begin in the app that the step before left open")
    func betweenSteps() async throws {
        let phone = PhoneWithApps(front: App.jarvis)
        let (h, prompts) = harness("unasked-steps", phone, opens: App.music)
        defer { h.cleanUp() }
        let w = try workflow(h, [StepDraft(kind: .runTask, text: "Start my playlist"), StepDraft(kind: .notify, text: "On"),
                                 StepDraft(kind: .runTask, text: "Check the weather")])
        #expect(try await finish(h, w.id, nil).status == .succeeded)
        #expect(phone.launches == [App.music.id, App.jarvis.id, App.music.id])
        #expect(h.owner.seen.withLock { $0.isEmpty }, "asked: \(h.owner.seen.withLock { $0 })")
        #expect(prompts.all.filter { $0.contains(App.music.words) }.count == 2, "a step was shown the app of the step before")
    }

    @Test("a step that means what is on the screen starts there, first or later")
    func onScreen() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let (h, prompts) = harness("unasked-on-screen", phone, opens: nil)
        defer { h.cleanUp() }
        let w = try workflow(h, [StepDraft(kind: .runTask, text: "Save this chat", onScreen: true),
                                 StepDraft(kind: .runTask, text: "And this", onScreen: true)])
        #expect(try await finish(h, w.id, .shortcut).status == .succeeded)
        #expect(phone.launches.isEmpty)
        #expect(prompts.all.count == 2 && prompts.all.allSatisfy { $0.contains(App.messages.words) })
    }

    @Test("a phone that is locked: Jarvis comes to the front after the unlock, before anything is read")
    func lockedAtTheStart() async throws {
        let phone = PhoneWithApps(front: App.messages, locked: true)
        let (h, _) = harness("unasked-locked", phone)
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: .schedule).get()
        try await waitUntil { phone.read == ["the lock screen"] }
        #expect(phone.commands.isEmpty)
        phone.setLocked(false)
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
        #expect(!phone.read.contains("Messages"), "read: \(phone.read)")
    }

    @Test("a runner that cannot tell whether the phone is locked: the same")
    func unknownLock() async throws {
        let phone = PhoneWithApps(front: App.messages, locked: true, knowsItsLock: false)
        let (h, _) = harness("unasked-unknown-lock", phone)
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: .schedule).get()
        try await waitUntil { phone.read.count > 1 }
        phone.setLocked(false)
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        // The runner's only way to see the unlock is a look. The core is not given that one.
        #expect(h.owner.seen.withLock { $0.isEmpty }, "asked: \(h.owner.seen.withLock { $0 })")
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
    }

    @Test("Jarvis cannot come to the front: the run goes on with the app that is there, and leaving it asks as always")
    func launchFails() async throws {
        for launch in [PhoneWithApps.OwnLaunch.fails, .isIgnored] {
            let phone = PhoneWithApps(front: App.messages, ownLaunch: launch)
            let (h, _) = harness("unasked-fails", phone, rules: ScriptedOwner.Rules(approve: [.firstUse, .none]))
            defer { h.cleanUp() }
            #expect(try await finish(h, try workflow(h).id, .schedule).status == .succeeded)
            #expect(phone.launches == [App.jarvis.id, App.weather.id], "tried again and again: \(phone.launches)")
            #expect(phone.read.first == "Messages")
            #expect(h.owner.confirmCategories == [.none], "an app that was read no longer asks")
        }
    }

    @Test("a runner that could start Jarvis anew never opens it, and neither does a rule of the owner against it")
    func notOpened() async throws {
        var never = JarvisSettings()
        never.appTrust.append(AppTrust(bundleIdPrefix: App.jarvis.id, name: "Jarvis", level: .denied))
        for (opens, settings) in [(false, JarvisSettings()), (true, never)] {
            let phone = PhoneWithApps(front: App.messages, opensAppsAsTheyAre: opens)
            let (h, _) = harness("unasked-restart", phone, settings: settings, rules: ScriptedOwner.Rules(approve: [.firstUse, .none]))
            defer { h.cleanUp() }
            #expect(try await finish(h, try workflow(h).id, .schedule).status == .succeeded)
            #expect(phone.launches == [App.weather.id])
        }
    }

    @Test("Stop while Jarvis comes to the front ends the run at once")
    func stopDuringTheLaunch() async throws {
        let opening = Latch()
        defer { opening.release() }
        let phone = PhoneWithApps(front: App.messages, ownLaunch: .hangs(opening))
        let (h, _) = harness("unasked-stop", phone)
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: .schedule).get()
        try await waitUntil { opening.entered == 1 }
        h.runner.cancel()
        #expect(try await value(of: run, "the workflow").status == .cancelled)
        #expect(phone.read.isEmpty)
    }

    // MARK: - Told first

    @Test("the owner is told before anything happens on the phone; only then Jarvis comes to the front", arguments: [UnaskedRun.schedule, .shortcut])
    func toldFirst(unasked: UnaskedRun) async throws {
        let phone = PhoneWithApps(front: App.messages)
        let told = ToldFirst(hang: Latch())
        told.onTell = { phone.note(.told($0)) }
        let (h, _) = harness("told", phone, told: told)
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: unasked).get()
        try await eventually("the owner is told") { told.hang?.entered == 1 }
        #expect(phone.calls == [.told(unasked)], "something happened before the owner could stop it")
        #expect(h.center.runningOrigin != nil, "nothing shows what is about to happen")
        told.hang?.release()
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(phone.calls.prefix(2) == [.told(unasked), .command(.launchApp(bundleId: App.jarvis.id))])
        #expect(told.asked == [unasked], "told more than once")
    }

    @Test("a paired device and the microphone: told as well; a touch never is")
    func whoIsToldOf() async throws {
        for (origin, unasked) in [(TaskOrigin.remote(taskId: 1, deviceId: "d", deviceName: nil), UnaskedRun?.some(.device)),
                                  (.voice, .voice), (.owner, .siri), (.owner, nil)] {
            let told = ToldFirst()
            let (h, _) = harness("told-of", PhoneWithApps(front: App.jarvis), told: told)
            defer { h.cleanUp() }
            _ = try await value(of: try h.center.start("Check the weather", origin: origin, unasked: unasked).get(), "the task")
            #expect(told.asked == (unasked.map { [$0] } ?? []))
        }
    }

    @Test("Stop while the owner is being told: nothing happened on the phone")
    func stopWhileTold() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let telling = Latch()
        defer { telling.release() }
        let (h, _) = harness("told-stop", phone, told: ToldFirst(hang: telling))
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: .schedule).get()
        try await waitUntil { telling.entered == 1 }
        h.runner.cancel()
        #expect(try await value(of: run, "the workflow").status == .cancelled)
        #expect(phone.calls.isEmpty)
        #expect(!h.center.isBusy)
    }

    @Test("a reminder takes no phone, so nobody is told")
    func reminder() async throws {
        let told = ToldFirst()
        let phone = PhoneWithApps(front: App.messages)
        let (h, _) = harness("told-reminder", phone, told: told)
        defer { h.cleanUp() }
        #expect(try await finish(h, try workflow(h, [StepDraft(kind: .notify, text: "Water the plants")]).id, .schedule).status == .succeeded)
        #expect(told.asked.isEmpty)
        #expect(phone.calls.isEmpty)
    }

    @Test("on a locked phone nobody can be told: after the unlock they are, and only then the run goes on")
    func toldAfterTheUnlock() async throws {
        for unasked in [UnaskedRun?.some(.schedule), nil] {
            let phone = PhoneWithApps(front: App.messages, locked: true)
            let told = ToldFirst(hang: Latch())
            let (h, _) = harness("told-unlock", phone, told: told)
            defer { h.cleanUp() }
            let run = try h.runner.start(id: try workflow(h).id, unasked: unasked).get()
            try await waitUntil { phone.read == ["the lock screen"] }
            #expect(told.asked.isEmpty)
            phone.setLocked(false)
            try await eventually("the owner is told") { told.hang?.entered == 1 }
            #expect(told.asked == [unasked ?? .goingOn])
            #expect(phone.commands.isEmpty, "the owner unlocked the phone to make a call, and Jarvis took it")
            told.hang?.release()
            #expect(try await value(of: run, "the workflow").status == .succeeded)
        }
    }

    @Test("the phone is locked while the owner is being told: told again after the unlock")
    func lockedWhileTold() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let told = ToldFirst(hang: Latch())
        let (h, _) = harness("told-lock", phone, told: told)
        defer { h.cleanUp() }
        let run = try h.runner.start(id: try workflow(h).id, unasked: .schedule).get()
        try await eventually("the owner is told") { told.hang?.entered == 1 }
        let first = told.hang
        defer { first?.release() }
        told.hang = nil
        // Telling is given up: the run waits for the unlock and nothing else happens.
        phone.setLocked(true)
        try await eventually("the lock is noticed") { h.center.session != nil && phone.lockPolls > 3 }
        #expect(phone.commands.isEmpty && told.asked == [.schedule])
        phone.setLocked(false)
        #expect(try await value(of: run, "the workflow").status == .succeeded)
        #expect(told.asked == [.schedule, .schedule])
        #expect(phone.launches == [App.jarvis.id, App.weather.id])
    }

    @Test("nobody could be told: nothing happens, and it is tried again")
    func notNow() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let told = ToldFirst([.notNow, .notNow, .told])
        told.onTell = { phone.note(.told($0)) }
        let (h, _) = harness("told-not-now", phone, told: told)
        defer { h.cleanUp() }
        #expect(try await finish(h, try workflow(h).id, .schedule).status == .succeeded)
        #expect(phone.calls.prefix(4) == [.told(.schedule), .told(.schedule), .told(.schedule), .command(.launchApp(bundleId: App.jarvis.id))])
    }

    @Test("no notification may be shown: Jarvis's own page tells, once it is in front; when nothing can, the run goes on")
    func ownPageTells() async throws {
        let phone = PhoneWithApps(front: App.messages)
        let told = ToldFirst([.needsOwnPage, .told])
        told.onTell = { phone.note(.told($0)) }
        let (h, _) = harness("told-own-page", phone, told: told)
        defer { h.cleanUp() }
        #expect(try await finish(h, try workflow(h).id, .schedule).status == .succeeded)
        #expect(phone.calls.prefix(3) == [.told(.schedule), .command(.launchApp(bundleId: App.jarvis.id)), .told(.schedule)])
        #expect(phone.launches == [App.jarvis.id, App.weather.id])

        let stuck = PhoneWithApps(front: App.messages, ownLaunch: .fails)
        let never = ToldFirst([.needsOwnPage])
        let (other, _) = harness("told-never", stuck, told: never, rules: ScriptedOwner.Rules(approve: [.firstUse, .none]))
        defer { other.cleanUp() }
        #expect(try await finish(other, try workflow(other).id, .schedule).status == .succeeded)
        #expect(never.asked.count == 2)
    }

    @Test("later steps: told again after a long wait, not after a short one, a task, or an answer")
    func laterSteps() async throws {
        let task = StepDraft(kind: .runTask, text: "Check the weather")
        for (steps, asked) in [
            ([task, task], [UnaskedRun.schedule]),
            ([task, StepDraft(kind: .wait, waitSeconds: 5), task], [.schedule]),
            ([task, StepDraft(kind: .wait, waitSeconds: 600), task], [.schedule, .goingOn]),
            ([StepDraft(kind: .notify, text: "Up"), StepDraft(kind: .wait, waitSeconds: 600), task], [.schedule]),
            ([task, StepDraft(kind: .wait, waitSeconds: 600), StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .stopUnless), task], [.schedule]),
        ] as [([StepDraft], [UnaskedRun])] {
            let told = ToldFirst()
            let (h, _) = harness("told-later", PhoneWithApps(front: App.messages), told: told, waits: ManualClock())
            defer { h.cleanUp() }
            #expect(try await finish(h, try workflow(h, steps).id, .schedule).status == .succeeded)
            #expect(told.asked == asked, "\(steps.map(\.kind.title))")
        }
    }

    @Test("a schedule says that it is one, and iOS's question about notifications waits for a touch")
    func whatBeganIt() async throws {
        let h = AppHarness("unasked-cause", libraryNow: { Date(timeIntervalSince1970: 0) })
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Morning", trigger: TriggerDraft(kind: .schedule, days: [.mon], hour: 7, minute: 30),
                                                 steps: [StepDraft(kind: .notify, text: "hi")]))
        var began: [UnaskedRun?] = []
        h.center.observe { event in if case .workflowStarted(let slot) = event { began.append(slot.unasked) } }
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC")!
        let monday = utc.date(from: DateComponents(year: 2026, month: 11, day: 23, hour: 7, minute: 30))!
        #expect(WorkflowScheduler(library: h.library).tick(at: LocalTime(date: monday, calendar: utc), runner: h.runner) == w.id)
        try await eventually("the run") { !h.runner.isRunning }
        #expect(began == [.schedule])
    }
}
