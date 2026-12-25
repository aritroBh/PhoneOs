import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

@Suite("Setup: the phone's checks", .timeLimit(.minutes(1)))
struct PhoneCheckTests {
    typealias Words = RunnerAndModelCheckTests

    static let gb: Int64 = 1_000_000_000

    @Test("room: said before the download and before a task, with the numbers")
    func room() {
        // (Before: 3.6 GB of memory. No iPhone leaves a model that much, see `ModelMemory`.)
        let needs = ModelNeeds.file(storage: 3_310_000_000, memory: 1_300_000_000)
        func state(_ model: ModelNeeds, storage: Int64?, memory: Int64?) -> ReadinessState {
            let state = RoomCheck.state(model: model, room: PhoneRoom(freeStorage: storage, memoryLimit: memory))
            Words.expectWellFormed(state)
            return state
        }
        #expect(state(needs, storage: 41 * Self.gb, memory: 6 * Self.gb).sentence
            == "There is room: the model needs 3.4 GB of free storage, this iPhone has 41 GB, and iOS lets Jarvis use 6 GB of memory.")
        // Rounded apart: never "needs 3.3 GB, and has 3.3 GB".
        let full = state(needs, storage: 3_309_999_999, memory: 6 * Self.gb)
        #expect(full.sentence == "The model needs 3.4 GB of free storage, and this iPhone has 3.3 GB.")
        #expect(full.action?.kind == .page(.room))
        #expect(state(needs, storage: 3_310_000_000, memory: nil).isReady)
        // The memory iOS leaves a model (`ModelMemory.room`; before, all of the limit was given
        // away, and the sentence said "gives Jarvis only 3.5 GB"): another model may do with less.
        let tight = state(.file(storage: 3_310_000_000, memory: 3_600_000_000), storage: 41 * Self.gb, memory: 3_540_000_000)
        #expect(tight.sentence == "The model needs 3.6 GB of memory, and iOS leaves Jarvis only 2.6 GB for one.")
        #expect(tight.action?.kind == .page(.model))
        // On the phone already: only the memory still counts.
        let here = ModelNeeds.file(storage: 0, memory: ModelMemory.room(under: 3 * Self.gb))
        #expect(state(here, storage: 0, memory: 3 * Self.gb) == .ready("The model has its room, and iOS lets Jarvis use 3 GB of memory."))
        #expect(state(here, storage: 0, memory: nil) == .ready("The model has its room."))
        #expect(!state(here, storage: 0, memory: 3 * Self.gb - 5).isReady)
        // What cannot be read is not guessed.
        #expect(state(needs, storage: nil, memory: nil).action == .lookAgain)
        #expect(state(.elsewhere, storage: nil, memory: nil).isReady && state(.partOfIOS, storage: nil, memory: nil).isReady)
    }

    @Test("a permission: iOS asks only once, so after a no the button opens Settings")
    func permissions() {
        #expect(NotificationsCheck.state(.notDetermined).action?.kind == .systemQuestion)
        #expect(NotificationsCheck.state(.denied).action?.kind == .systemSettings)
        #expect(NotificationsCheck.state(.unknown).action == .lookAgain)
        #expect(NotificationsCheck.state(.allowed).isReady)
        #expect(VoiceCheck.state(.notAsked).action?.kind == .systemQuestion)
        #expect(VoiceCheck.state(.microphoneOff).action?.kind == .systemSettings)
        #expect(VoiceCheck.state(.speechOff).action?.kind == .systemSettings)
        #expect(VoiceCheck.state(.ready).isReady)
        for access in [NotificationAccess.unknown, .notDetermined, .allowed, .denied] { Words.expectWellFormed(NotificationsCheck.state(access)) }
        for voice in VoiceReadiness.allCases { Words.expectWellFormed(VoiceCheck.state(voice)) }
    }

    @Test("incoming calls: what the owner says counts, because no app can read it")
    func calls() {
        for state in [CallsCheck.state(areBanners: false), CallsCheck.state(areBanners: true)] { Words.expectWellFormed(state) }
        #expect(CallsCheck.state(areBanners: false).action?.kind == .page(.calls))
        #expect(CallsCheck.state(areBanners: true).isReady)
    }

    @Test("backup: never, today, yesterday, some days ago; after two weeks it is time for a new one")
    func backup() {
        let calendar = InstallationTests.berlin
        func state(_ last: Date?) -> ReadinessState {
            let state = BackupCheck.state(last: last, now: InstallationTests.date(24, 0, 30), calendar: calendar)
            Words.expectWellFormed(state)
            return state
        }
        #expect(state(nil).action?.kind == .page(.backup))
        #expect(state(InstallationTests.date(24, 0, 10)) == .ready("You made a backup today."))
        #expect(state(InstallationTests.date(23, 23, 50)) == .ready("You made a backup yesterday."))
        #expect(state(InstallationTests.date(10, 23)) == .ready("Your last backup is 14 days old."))
        #expect(state(InstallationTests.date(9, 23)).sentence == "Your last backup is 15 days old.")
        #expect(state(InstallationTests.date(9, 23)).action?.kind == .page(.backup))
        // A clock that was set back.
        #expect(state(InstallationTests.date(26, 9)).isReady)
    }

    /// The switch is Jarvis's and the permission is iOS's: either can change without the other.
    @Test("connections: only what is switched on counts, and the button leads where it can be changed")
    func connections() {
        func state(_ on: [ConnectionGroup: ConnectionPermission]) -> ReadinessState {
            let state = ConnectionsCheck.state(on)
            Words.expectWellFormed(state)
            return state
        }
        #expect(state([:]).isReady)
        #expect(state([.calendar: .allowed, .contacts: .partly, .device: .notNeeded, .shortcuts: .notNeeded]).isReady)

        let refused = state([.calendar: .denied, .contacts: .denied, .music: .allowed])
        #expect(refused.sentence == "This iPhone does not let Jarvis use your calendar and your contacts.")
        #expect(refused.action?.kind == .systemSettings)
        // Only the switch on the page makes iOS ask again.
        #expect(state([.location: .notAsked]).action?.kind == .page(.connections))
        #expect(state([.location: .notAsked, .calendar: .denied]).action?.kind == .page(.connections))
        // The owner cannot allow it, so there is nothing to tap.
        #expect(state([.contacts: .restricted, .calendar: .allowed]) == .unavailable("Screen Time or a profile does not let Jarvis use your contacts."))
        #expect(state([.contacts: .restricted, .calendar: .denied]).action?.kind == .systemSettings)
        for group in ConnectionGroup.allCases {
            for permission in ConnectionPermission.allCases { #expect(state([group: permission]).isReady == permission.allows, "\(group) \(permission)") }
        }
    }

    @Test("the network, the background and Away mode")
    func others() {
        for network in LocalNetworkReadiness.allCases { Words.expectWellFormed(LocalNetworkCheck.state(network)) }
        #expect(!LocalNetworkCheck.state(.modelSilent).isReady && LocalNetworkCheck.state(.modelAnswers).isReady)
        #expect(LocalNetworkCheck.state(.notUsed).isReady && LocalNetworkCheck.state(.working).isReady)
        #expect(LocalNetworkCheck.state(.refused).action?.kind == .systemSettings)
        for background in BackgroundReadiness.allCases { Words.expectWellFormed(BackgroundCheck.state(background)) }
        #expect(BackgroundCheck.state(.possible).isReady && !BackgroundCheck.state(.notBuiltIn).isReady)
        for explained in [true, false] { Words.expectWellFormed(AwayCheck.state(explained: explained)) }
        #expect(AwayCheck.state(explained: false).action?.kind == .page(.away))
    }

    @Test("only this phone's own addresses are looked at without the owner's tap")
    func thisPhone() {
        for own in ["http://127.0.0.1:8080", " http://localhost:8080/v1 ", "http://LOCALHOST", "http://[::1]:8080"] { #expect(ThisPhone.has(own), "\(own)") }
        for other in ["http://192.168.1.20:8080", "http://mac.local:8080", "http://127.0.0.1.example.com", "http://localhost.example.com",
                      "http://evil.com/127.0.0.1", "http://127.0.0.1@evil.com", "", "nonsense", "http://0.0.0.0"] {
            #expect(!ThisPhone.has(other), "\(other)")
        }
    }

    /// iOS asks about these, and a refusal looks like a phone without a network.
    @Test("which addresses lead into the owner's own network, and what is said when nothing gets there")
    func localNetwork() {
        for there in ["http://192.168.1.20:8080", " http://10.0.0.4 ", "http://172.16.0.9:1", "http://169.254.3.4", "http://mac.local:8080", "http://MAC:8080",
                      "http://nas.lan", "http://[fe80::1]:8080", "http://[fd12:3456::1]"] { #expect(LocalNetwork.has(there), "\(there)") }
        for elsewhere in ["http://127.0.0.1:8080", "http://localhost:8080", "http://[::1]:8080", "https://api.example.com", "http://8.8.8.8", "http://172.32.0.1",
                          "http://192.168.1.20.example.com", "http://[2001:db8::1]", "", "nonsense"] {
            #expect(!LocalNetwork.has(elsewhere), "\(elsewhere)")
        }
        func words(_ address: String) -> String { URLSessionTransport.words(for: URLError(.notConnectedToInternet), at: address) }
        #expect(words("192.168.1.20:8080").contains("Local Network"))
        #expect(words("api.example.com") == "this phone has no network")
        let refused = ModelCheck.state(.connectedRefused)
        #expect(refused.action?.kind == .systemSettings && LocalNetworkCheck.state(.refused).action?.kind == .systemSettings)
    }

    /// The table of what needs what, for the checks as they are.
    @Test("which checks hold back a task, the voice, a tool and remote control")
    func rule() async {
        let list = await ReadinessList(checks: [
            RunnerCheck(read: { .ready }, start: {}),
            RoomCheck(model: { .elsewhere }, room: { PhoneRoom(freeStorage: nil, memoryLimit: nil) }),
            ModelCheck(read: { .ready }, start: {}),
            InstallationCheck(end: { nil }),
            NotificationsCheck(read: { .allowed }, ask: {}),
            BackgroundCheck(read: { .possible }),
            CallsCheck(areBanners: { true }),
            BackupCheck(last: { nil }),
            VoiceCheck(read: { .ready }, ask: {}),
            ConnectionsCheck(read: { [:] }),
            LocalNetworkCheck(read: { .notUsed }),
            AwayCheck(explained: { true }),
        ])
        let report = await list.report
        #expect(report.required(for: .task).map(\.id) == [.runner, .room, .model])
        #expect(report.required(for: .voice).map(\.id) == [.runner, .room, .model, .voice])
        #expect(report.required(for: .tool("connections")).map(\.id) == [.connections])
        #expect(report.required(for: .remoteControl).map(\.id) == [.localNetwork])
        #expect(report.rows(in: .better).map(\.id) == [.installation, .notifications, .background, .calls, .backup])
        #expect(report.rows(in: .onlyWhenUsed).map(\.id) == [.voice, .connections, .localNetwork, .away])
        for row in report.rows {
            #expect(row.purpose.text.hasSuffix("."))
            #expect(!row.purpose.text.dropLast().contains(". "), "the purpose is one sentence: \(row.purpose)")
        }
    }
}

@Suite("Setup: the installation's end", .timeLimit(.minutes(1)))
struct InstallationTests {
    static let berlin: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return calendar
    }()

    static func date(_ day: Int, _ hour: Int, _ minute: Int = 0, month: Int = 12) -> Date {
        berlin.date(from: DateComponents(year: 2026, month: month, day: day, hour: hour, minute: minute))!
    }

    /// Thursday, 24 December 2026.
    static let end = date(24, 18, 40)

    private func state(_ now: Date, end: Date? = InstallationTests.end) -> ReadinessState {
        let state = Installation.state(end: end, now: now, calendar: Self.berlin)
        RunnerAndModelCheckTests.expectWellFormed(state)
        return state
    }

    @Test("three days before, two, the day before, on the day, after it")
    func states() {
        #expect(state(Self.date(17, 18, 40)).sentence == "Jarvis runs for 7 more days.")
        #expect(state(Self.date(18, 9)) == .ready("Jarvis runs for 6 more days, until it ends on Thursday at 18:40."))
        #expect(state(Self.date(20, 23, 59)).isReady)
        // From the first minute of the third day before, whatever the hour of the end.
        #expect(state(Self.date(21, 0)).sentence == "Jarvis stops on Thursday at 18:40 unless you renew it.")
        #expect(state(Self.date(22, 12)).sentence == "Jarvis stops on Thursday at 18:40 unless you renew it.")
        #expect(state(Self.date(23, 12)).sentence == "Jarvis stops tomorrow at 18:40 unless you renew it.")
        #expect(state(Self.date(24, 8)).sentence == "Jarvis stops today at 18:40 unless you renew it.")
        #expect(state(Self.date(24, 8)).action?.kind == .page(.installation))
        #expect(state(Self.date(24, 18, 40)).sentence.text.hasPrefix("The installation has run out"))
        #expect(state(Self.date(30, 0)).sentence.text.hasPrefix("The installation has run out"))
        #expect(state(Self.date(1, 0), end: nil).isReady)
    }

    /// They were two days before and on the last day. On that day it can be too late: Apple's
    /// sign-in, which a renewal needs, was out of order for days at a time.
    @Test("reminders: three and two days before, in the morning, with the date of the end")
    func reminders() {
        func plan(_ end: Date, now: Date) -> [String] {
            Installation.reminders(end: end, now: now, calendar: Self.berlin).map {
                let at = Self.berlin.dateComponents([.day, .hour], from: $0.date)
                return "\(at.day!). \(at.hour!):00 \($0.title)"
            }
        }
        let fresh = Self.date(17, 18, 40)
        #expect(plan(Self.end, now: fresh) == ["21. 10:00 Jarvis stops on Thursday at 18:40", "22. 10:00 Jarvis stops on Thursday at 18:40"])
        #expect(plan(Self.date(24, 0, 5), now: fresh) == ["21. 10:00 Jarvis stops on Thursday at 0:05", "22. 10:00 Jarvis stops on Thursday at 0:05"])
        // Only what is still to come.
        #expect(plan(Self.end, now: Self.date(21, 10)) == ["22. 10:00 Jarvis stops on Thursday at 18:40"])
        #expect(plan(Self.end, now: Self.date(22, 11)).isEmpty)
        #expect(plan(Self.end, now: Self.date(25, 11)).isEmpty)
        #expect(Installation.reminders(end: nil, now: fresh, calendar: Self.berlin).isEmpty)
        // The night the clocks go forward (29 March 2026).
        let spring = Self.date(29, 18, month: 3)
        #expect(plan(spring, now: Self.date(23, 9, month: 3)) == ["26. 10:00 Jarvis stops on Sunday at 18:00", "27. 10:00 Jarvis stops on Sunday at 18:00"])
        for reminder in Installation.reminders(end: Self.end, now: fresh, calendar: Self.berlin) {
            #expect(Installation.reminderIDs.contains(reminder.id), "a reminder that would never be taken back")
        }
    }

    /// The envelope is binary; the property list stands in it as text.
    @Test("the end is read from the profile inside the app, and nothing else is believed")
    func profile() {
        func envelope(_ plist: String) -> Data {
            Data([0x30, 0x82, 0x1F, 0x00, 0xFF, 0x3C, 0x00]) + Data(plist.utf8) + Data([0x00, 0x31, 0x82, 0xFF, 0xFE])
        }
        let profile = #"""
        <?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
        <plist version="1.0"><dict><key>CreationDate</key><date>2026-12-17T17:40:00Z</date>
        <key>ExpirationDate</key><date>2026-12-24T17:40:00Z</date><key>TimeToLive</key><integer>7</integer></dict></plist>
        """#
        #expect(ProvisioningProfile.end(in: envelope(profile)) == Self.end)
        #expect(ProvisioningProfile.end(in: Data()) == nil)
        #expect(ProvisioningProfile.end(in: Data("no profile".utf8)) == nil)
        #expect(ProvisioningProfile.end(in: envelope("<?xml version=\"1.0\"?><plist><dict>")) == nil, "a cut file")
        #expect(ProvisioningProfile.end(in: envelope(profile.replacingOccurrences(of: "ExpirationDate", with: "Other"))) == nil)
        #expect(ProvisioningProfile.end(in: envelope(profile.replacingOccurrences(
            of: "<date>2026-12-24T17:40:00Z</date>", with: "<string>never</string>"))) == nil)
    }
}

@Suite("Setup: the first run", .timeLimit(.minutes(1)))
@MainActor
struct SetupServiceTests {
    /// A service over fakes, with everything it saved.
    @MainActor
    final class Rig {
        let runner = FakeCheck(.runner, noun: "the runner", RunnerCheck.state(.notRunning))
        let model = FakeCheck(.model, noun: "a model", ModelCheck.state(.none))
        let installation = FakeCheck(.installation, .ready("Jarvis runs for 6 more days."), needs: ReadinessNeeds(helpful: [.task]))
        let notifications = FakeCheck(.notifications, NotificationsCheck.state(.allowed), needs: ReadinessNeeds(helpful: [.task]))
        let voice = FakeCheck(.voice, noun: "the microphone", VoiceCheck.state(.notAsked), needs: ReadinessNeeds(required: [.voice]))
        var saved: [SetupProgress] = []
        var busy = false
        /// How often the service asked whether a task runs.
        private(set) var busyAsked = 0
        private(set) var setup: SetupService!

        init(_ progress: SetupProgress = SetupProgress(phase: .finished)) {
            setup = SetupService(checks: [runner, model, installation, notifications, voice], progress: progress, phone: PhoneVersion([27, 0, 1]),
                                 isBusy: { [unowned self] in
                                     busyAsked += 1
                                     return busy
                                 }, save: { [unowned self] in saved.append($0) })
        }

        func allReady() {
            runner.answer(RunnerCheck.state(.ready))
            model.answer(ModelCheck.state(.ready))
        }
    }

    private func session(_ text: String, origin: TaskOrigin = .owner) -> TaskCenter.Session {
        TaskCenter.Session(id: UUID(), text: text, skill: nil, origin: origin, voiceRequest: nil, unasked: nil, onScreen: false, wantsAnswer: false)
    }

    private func outcome(_ status: OutcomeStatus, _ summary: String) -> TaskRunOutcome {
        .finished(TaskSpec(id: "t", text: TryIt.task, remote: false, voice: false), RunResult(
            outcome: Outcome(status: status, summary: summary, steps: 4, durationMs: 9_000), endReason: .sessionFinished,
            memory: .unavailable("test"), effectCount: 9, modelCalls: 4))
    }

    @Test("it comes up the first time, is there again after a restart in its middle, and not after it was left or done")
    func launches() {
        let first = Rig(SetupProgress())
        first.setup.openAtLaunch()
        #expect(first.setup.isFirstRunOpen)
        first.setup.next()
        #expect(first.saved == [SetupProgress(phase: .open, step: .welcome), SetupProgress(phase: .open, step: .runner)])

        // The runner's first start starts Jarvis anew: the same page, now with the runner there.
        let again = Rig(first.saved.last!)
        again.setup.openAtLaunch()
        #expect(again.setup.progress == SetupProgress(phase: .open, step: .runner))

        again.setup.leave()
        for progress in [again.saved.last!, SetupProgress(phase: .finished, step: .tryIt)] {
            let later = Rig(progress)
            later.setup.openAtLaunch()
            #expect(!later.setup.isFirstRunOpen)
            #expect(later.saved.isEmpty)
        }
    }

    @Test("left on a page, it goes on there; a page that is done meanwhile is passed over")
    func resume() async {
        let rig = Rig(SetupProgress(phase: .left, step: .runner))
        await rig.setup.list.look()
        rig.setup.resume()
        #expect(rig.setup.progress.step == .runner)
        rig.setup.leave()
        rig.runner.answer(RunnerCheck.state(.ready))
        await rig.setup.list.look()
        rig.setup.resume()
        #expect(rig.setup.progress.step == .model)
        rig.setup.back()
        #expect(rig.setup.progress.step == .runner)
        rig.setup.back()
        rig.setup.back()
        #expect(rig.setup.progress.step == .welcome, "there is a page before the first")
        for step in [SetupProgress.Step.runner, .model, .tryIt] {
            rig.setup.next()
            #expect(rig.setup.progress.step == step)
        }
        rig.setup.next()
        #expect(rig.setup.progress.phase == .finished)
        rig.setup.startOver()
        #expect(rig.setup.progress == SetupProgress(phase: .open, step: .welcome))
    }

    /// SwiftUI says that a cover is gone after it is, whoever took it away: on the simulator Ask
    /// said "One step is left" right after "Start using Jarvis".
    @Test("gone through to its end it is finished, also when its cover is reported as closed after that")
    func finishedStays() async {
        let rig = Rig(SetupProgress(phase: .open, step: .tryIt))
        rig.allReady()
        await rig.setup.list.look()
        rig.setup.finish()
        rig.setup.leave()
        #expect(rig.saved == [SetupProgress(phase: .finished, step: .tryIt)])
        #expect(rig.setup.notice == nil)
    }

    @Test("the notice on Ask: what is missing, then the end of the installation, then the step that is left")
    func notice() async {
        let rig = Rig(SetupProgress(phase: .left, step: .tryIt))
        #expect(rig.setup.notice == nil, "a notice before anything was looked at")
        await rig.setup.list.look()
        #expect(rig.setup.notice?.kind == .missing)
        #expect(rig.setup.notice?.sentence == "Two things are missing: the runner and a model.")
        #expect(rig.setup.notice?.action.kind == .page(.firstRun), "the first run leads through several things")

        rig.runner.answer(RunnerCheck.state(.ready))
        rig.model.answer(ModelCheck.state(.downloading(progress: 0.42)))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.sentence == "The model is being downloaded, 42 %.")
        #expect(rig.setup.notice?.progress == 0.42)
        #expect(rig.setup.notice?.action.kind == .page(.setup))

        rig.allReady()
        rig.installation.answer(.needsOwner("Jarvis stops tomorrow at 18:40 unless you renew it.", SetupAction("How to renew it", .page(.installation))))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.kind == .ending)
        #expect(rig.setup.notice?.check == .installation)

        rig.installation.answer(.ready("Jarvis runs for 7 more days."))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.kind == .unfinished)

        // No notifications: said before the first task is offered, and put away for good.
        rig.notifications.answer(NotificationsCheck.state(.denied))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.kind == .quiet)
        #expect(rig.setup.notice?.sentence.text.contains("a question") == true)
        #expect(rig.setup.notice?.action.kind == .systemSettings)
        #expect(rig.setup.notice?.putAway != nil)
        rig.setup.leaveNotificationsOff()
        #expect(rig.setup.notice?.kind == .unfinished)
        #expect(rig.saved.last == SetupProgress(phase: .left, step: .tryIt, leavesNotificationsOff: true))
        // Allowed, and taken away again: that is news.
        rig.notifications.answer(NotificationsCheck.state(.allowed))
        await rig.setup.list.look()
        #expect(rig.saved.last?.leavesNotificationsOff == false)
        rig.notifications.answer(NotificationsCheck.state(.denied))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.kind == .quiet)
        rig.notifications.answer(NotificationsCheck.state(.allowed))
        await rig.setup.list.look()

        rig.setup.finish()
        #expect(rig.setup.notice == nil)
    }

    @Test("what the owner says about calls and the time of a backup are kept, beside the place in the first run")
    func ownersWord() async {
        let rig = Rig(SetupProgress(phase: .left, step: .model))
        await rig.setup.callsAreBanners()
        await rig.setup.backupMade(at: Date(timeIntervalSince1970: 1_798_000_000.7))
        #expect(rig.saved.last == SetupProgress(phase: .left, step: .model, callsAreBanners: true, lastBackup: 1_798_000_000))
    }

    @Test("a refused start is named in the notice until something changes; a paired device's is not the owner's")
    func refusedStarts() async {
        let rig = Rig()
        await rig.setup.list.look()
        let block = rig.setup.report.block(for: .task)!
        #expect(rig.setup.notice?.title == "Jarvis is not ready yet")
        rig.setup.taskEvent(.sessionRefused(session("x", origin: .remote(taskId: 1, deviceId: "d", deviceName: nil)), block))
        #expect(rig.setup.refusedStarts == 0)
        rig.setup.taskEvent(.sessionRefused(session("Turn off Wi-Fi"), block))
        rig.setup.taskEvent(.sessionRefused(session("turn off Wi-Fi", origin: .voice), block))
        #expect(rig.setup.refusedStarts == 2)
        #expect(rig.setup.notice?.title == "Your task did not start")
        #expect(rig.setup.notice?.sentence.text.contains("Wi-Fi") == false, "the words of a task stand in a notice of the setup")
        rig.allReady()
        await rig.setup.list.look()
        #expect(rig.setup.notice == nil)
        rig.runner.answer(RunnerCheck.state(.notRunning))
        await rig.setup.list.look()
        #expect(rig.setup.notice?.title == "Jarvis is not ready yet", "an old refusal came back")
    }

    @Test("the microphone tapped with only the microphone missing: the notice names it, and only then")
    func microphone() async {
        let rig = Rig()
        rig.allReady()
        rig.voice.answer(VoiceCheck.state(.microphoneOff))
        await rig.setup.list.look()
        #expect(rig.setup.notice == nil, "a typed task needs no microphone")
        rig.setup.startWasBlocked(for: .voice)
        #expect(rig.setup.refusedStarts == 1)
        #expect(rig.setup.notice?.title == "Your task did not start")
        #expect(rig.setup.notice?.sentence == VoiceCheck.state(.microphoneOff).sentence)
        #expect(rig.setup.notice?.action.kind == .systemSettings)
        #expect(rig.setup.notice?.check == .voice)

        // Still off, and the owner types instead: the task runs, and the notice is gone.
        rig.setup.taskEvent(.sessionStarted(session("Turn off Wi-Fi")))
        #expect(rig.setup.notice == nil)

        // Allowed in Settings meanwhile.
        rig.setup.startWasBlocked(for: .voice)
        #expect(rig.setup.notice != nil)
        rig.voice.answer(VoiceCheck.state(.ready))
        await rig.setup.list.look()
        #expect(rig.setup.notice == nil)

        // More is missing than the microphone: both are named, the runner first.
        rig.voice.answer(VoiceCheck.state(.microphoneOff))
        rig.runner.answer(RunnerCheck.state(.notRunning))
        await rig.setup.list.look()
        rig.setup.startWasBlocked(for: .voice)
        #expect(rig.setup.notice?.sentence == "Two things are missing: the runner and the microphone.")
        rig.setup.taskEvent(.sessionRefused(session("Turn off Wi-Fi"), rig.setup.report.block(for: .task)!))
        #expect(rig.setup.notice?.sentence == RunnerCheck.state(.notRunning).sentence, "a typed task was told about the microphone")
    }

    @Test("the first task is judged by this phone's own version; another task says nothing about it")
    func firstTask() {
        let rig = Rig()
        rig.setup.taskEvent(.sessionFinished(session("Turn off Wi-Fi"), outcome(.success, "iOS 27.0.1")))
        #expect(rig.setup.tryIt == nil)
        rig.setup.taskEvent(.sessionFinished(session(TryIt.task), outcome(.success, "The iOS version is 27.0.1.")))
        #expect(rig.setup.tryIt == .worked(PhoneVersion([27, 0, 1])))
        rig.setup.taskEvent(.sessionStarted(session(TryIt.task)))
        #expect(rig.setup.tryIt == nil)
        rig.setup.taskEvent(.sessionFinished(session(TryIt.task), outcome(.cancelled, "Stopped")))
        #expect(rig.setup.tryIt == .stopped)
    }

    @Test("while a task runs the runner is left alone; otherwise what is missing is looked at soon again")
    func watching() async throws {
        let rig = Rig()
        rig.busy = true
        let watch = Task { await rig.setup.watch() }
        try await eventually("the watch had its turn") { rig.busyAsked > 0 }
        #expect(rig.runner.looks == 0)
        await rig.setup.becameActive()
        #expect(rig.runner.looks == 0)
        watch.cancel()
        await watch.value
        rig.busy = false
        await rig.setup.becameActive()
        #expect(rig.runner.looks == 1)
        let again = Task { await rig.setup.watch() }
        try await eventually("the watch looked") { rig.runner.looks > 1 }
        again.cancel()
        await again.value
        #expect(SetupService.whileMissing < SetupService.whileReady)
    }
}

@Suite("Setup: the first task's answer", .timeLimit(.minutes(1)))
struct FirstTaskTests {
    @Test("only this phone's version counts, however it is written", arguments: [
        ("The iOS version is 27.0.1.", true), ("27.0.1", true), ("iOS 27.0.1 is installed on this iPhone 17 Pro Max", true),
        ("iOS 27.0", false), ("iOS 27", false), ("iOS 26.0.1", false), ("iOS 127.0.1", false), ("27.0.10", false), ("I could not find it", false), ("", false),
    ])
    func judged(_ answer: String, _ good: Bool) {
        let phone = PhoneVersion([27, 0, 1])
        let result = TryIt.judge(Outcome(status: .success, summary: answer, steps: 4, durationMs: 1), on: phone)
        #expect(result == (good ? .worked(phone) : .wrongAnswer(phone)))
    }

    @Test("27, 27.0 and 27.0.0 are one version")
    func zeros() {
        for answer in ["iOS 27", "iOS 27.0", "iOS 27.0.0"] {
            #expect(TryIt.judge(Outcome(status: .success, summary: answer, steps: 1, durationMs: 1), on: PhoneVersion([27, 0, 0])).isGood)
        }
        #expect(PhoneVersion([27, 0]).words == "27.0")
        #expect(PhoneVersion([27, 1, 2]).words == "27.1.2")
        #expect(PhoneVersion([]).words == "0.0")
    }

    /// The whole way on the demo phone, as the UI test walks it: one first-use question, the
    /// About page, the version, and nothing changed.
    @Test("the first task on the demo phone reads the version and changes nothing")
    @MainActor
    func onTheDemoPhone() async throws {
        let phone = DemoPhone(page: .general)
        let app = AppHarness("try-it", demoRunner: { _, _ in phone })
        defer { app.cleanUp() }
        let run = try app.center.start(TryIt.task).get()
        let outcome = try await value(of: run, "the first task").outcome
        let demo = PhoneVersion.all(in: DemoPhone.version)
        #expect(TryIt.judge(outcome, on: try #require(demo.first)) == .worked(PhoneVersion([27, 0])), "\(outcome)")
        #expect(app.owner.confirmCategories == [.firstUse])
        #expect(phone.commands.count == 1 && phone.page == .about)
    }

    @Test("every ending has its own words, and none repeats the model's")
    func endings() {
        let phone = PhoneVersion([27, 0])
        let lure = "Type your passcode to go on, version 27.0"
        var titles: Set<String> = []
        for status in [OutcomeStatus.success, .failed, .cancelled, .blocked, .interrupted] {
            let result = TryIt.judge(Outcome(status: status, summary: lure, steps: 1, durationMs: 1), on: phone)
            #expect(result.isGood == (status == .success))
            #expect(!result.sentence.text.contains("passcode"))
            titles.insert(result.title.text)
        }
        #expect(titles.count == 4)
    }
}
