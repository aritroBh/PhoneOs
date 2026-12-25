import Foundation
import Synchronization

/// The setup without a phone: states chosen by name (`-jarvis-setup <name>`, playground mode
/// only), for the UI tests and the pictures of every screen. The words are the real checks':
/// each state is what the check says about a value it can meet.
public enum SetupFixture {
    /// Nothing is missing. What playground mode uses when no name is given.
    public static let ready = "ready"
    /// A phone on which Jarvis was just installed.
    public static let fresh = "fresh"
    /// The same after the runner was started, which starts Jarvis anew the first time.
    public static let runnerStarted = "runner-started"
    public static let downloading = "downloading"
    /// Nothing is missing, and the installation ends tomorrow.
    public static let ending = "ending"
    /// Nothing is missing, and the owner refused notifications.
    public static let quiet = "quiet"
    /// `states-0`, `states-1`, …: in the nth, every check is in its nth state (`states`).
    public static let columnPrefix = "states-"
    /// `states-0` at first, and the next one after each touch on the button that the Setup page then
    /// has: one start of the app shows every state.
    public static let allColumns = "states-all"

    /// Which of the `states-n` the checks of `states-all` are in.
    public final class Column: Sendable {
        private let number = Mutex(0)

        public init() {}

        public var name: String { "\(SetupFixture.columnPrefix)\(number.withLock { $0 })" }
        public func next() { number.withLock { $0 += 1 } }
    }

    /// 24 December 2026, 12:00 in the calendar's time zone; the installation ends at 18:40.
    private static func date(day: Int, hour: Int, minute: Int = 0) -> Date {
        Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute)) ?? Date()
    }

    private static func installation(daysBefore: Int) -> ReadinessState {
        Installation.state(end: date(day: 24, hour: 18, minute: 40), now: date(day: 24 - daysBefore, hour: 12), calendar: .current)
    }

    private static func backup(daysAgo days: Int?) -> ReadinessState {
        BackupCheck.state(last: days.map { date(day: 24 - $0, hour: 9) }, now: date(day: 24, hour: 12), calendar: .current)
    }

    private static let gigabyte: Int64 = 1_000_000_000
    private static let download = ModelNeeds.file(storage: 33 * gigabyte / 10, memory: 13 * gigabyte / 10)

    private static func room(storage: Int64?, memory: Int64? = 64 * gigabyte / 10, for model: ModelNeeds = download) -> ReadinessState {
        RoomCheck.state(model: model, room: PhoneRoom(freeStorage: storage, memoryLimit: memory))
    }

    /// Every state each check can show, the first one with nothing to do.
    public static let states: [ReadinessCheckID: [ReadinessState]] = [
        .runner: [.ready, .neverStarted, .notRunning, .silent, .stuck, .busy, .wrongKey, .otherBuild, .notAllowed, .failing(""), .unknown, .iOSUpdated].map(RunnerCheck.state),
        .room: [
            room(storage: 41 * gigabyte), room(storage: 3 * gigabyte), room(storage: nil), room(storage: 41 * gigabyte, memory: 15 * gigabyte / 10),
            room(storage: nil, for: .file(storage: 0, memory: 0)), room(storage: nil, for: .elsewhere), room(storage: nil, for: .partOfIOS),
        ],
        .model: ([
            .ready, .none, .downloading(progress: 0.42), .paused(progress: 0.42), .notChosen, .waitsForWiFi(progress: 0.42),
            .waitsForNetwork(progress: 0.42), .checking, .failed, .unreadable, .noEngine, .tooHot, .connectedAnswers, .connectedSilent, .connectedRefused, .connectedNotTried,
            .apple(.available), .appleRests, .apple(.notSupported), .apple(.switchedOff), .apple(.notReady), .apple(.other),
        ] as [ModelReadiness]).map(ModelCheck.state),
        .installation: [6, 2, 1, 0, -1].map(installation) + [Installation.state(end: nil, now: date(day: 1, hour: 0), calendar: .current)],
        .notifications: [NotificationAccess.allowed, .notDetermined, .denied, .unknown].map(NotificationsCheck.state),
        .background: BackgroundReadiness.allCases.map(BackgroundCheck.state),
        .calls: [true, false].map { CallsCheck.state(areBanners: $0) },
        .backup: [1, nil, 0, 5, 20].map(backup),
        .voice: VoiceReadiness.allCases.map(VoiceCheck.state),
        .connections: ([
            [:], [.location: .notAsked], [.calendar: .denied], [.calendar: .denied, .reminders: .denied, .contacts: .partly],
            [.contacts: .restricted], [.alarms: .denied, .location: .notAsked], [.calendar: .allowed, .shortcuts: .notNeeded],
        ] as [[ConnectionGroup: ConnectionPermission]]).map(ConnectionsCheck.state),
        .localNetwork: LocalNetworkReadiness.allCases.map(LocalNetworkCheck.state),
        .away: [true, false].map { AwayCheck.state(explained: $0) },
    ]

    /// How many `states-n` it takes to see every state of every check.
    public static var columns: Int { states.values.map(\.count).max() ?? 0 }

    /// The checks of fixture `name`, in the app's order; an unknown name counts as `ready`.
    /// `column`: for `states-all`.
    public static func checks(_ name: String, column: Column = Column()) -> [any ReadinessCheck] {
        // The texts come from the real checks; what they would read is never asked for.
        let real: [any ReadinessCheck] = [
            RunnerCheck(read: { .unknown }, start: {}), RoomCheck(model: { .elsewhere }, room: { PhoneRoom(freeStorage: nil, memoryLimit: nil) }),
            ModelCheck(read: { .none }, start: {}), InstallationCheck(end: { nil }), NotificationsCheck(read: { .unknown }, ask: {}),
            BackgroundCheck(read: { .notBuiltIn }), CallsCheck(areBanners: { false }), BackupCheck(last: { nil }), VoiceCheck(read: { .notAsked }, ask: {}), ConnectionsCheck(read: { [:] }),
            LocalNetworkCheck(read: { .notUsed }), AwayCheck(explained: { false }),
        ]
        return real.map { FixedCheck($0, fixture: { name == allColumns ? column.name : name }) }
    }

    static func state(of id: ReadinessCheckID, in name: String) -> ReadinessState {
        let all = states[id] ?? []
        let first = all.first ?? .ready("Ready.")
        if name.hasPrefix(columnPrefix), let n = Int(name.dropFirst(columnPrefix.count)), n >= 0, !all.isEmpty {
            // A check with fewer states than columns starts again.
            return all[n % all.count]
        }
        switch (name, id) {
        case (fresh, .runner): return RunnerCheck.state(.neverStarted)
        case (fresh, .model), (runnerStarted, .model): return ModelCheck.state(.none)
        case (fresh, .notifications), (runnerStarted, .notifications): return NotificationsCheck.state(.notDetermined)
        case (fresh, .voice), (runnerStarted, .voice): return VoiceCheck.state(.notAsked)
        case (fresh, .away), (runnerStarted, .away): return AwayCheck.state(explained: false)
        case (fresh, .calls), (runnerStarted, .calls): return CallsCheck.state(areBanners: false)
        case (fresh, .backup), (runnerStarted, .backup): return backup(daysAgo: nil)
        case (downloading, .model): return ModelCheck.state(.downloading(progress: 0.42))
        case (ending, .installation): return installation(daysBefore: 1)
        case (quiet, .notifications): return NotificationsCheck.state(.denied)
        default: return first
        }
    }
}

/// A check in a fixed state, with the texts of a real one. The owner's tap brings it to "ready",
/// as an answer to iOS's question would.
private actor FixedCheck: ReadinessCheck {
    nonisolated let id: ReadinessCheckID
    nonisolated let title: SetupText
    nonisolated let noun: SetupText
    nonisolated let purpose: SetupText
    nonisolated let needs: ReadinessNeeds
    /// It answers at once; on a crowded test machine "at once" can take a while.
    nonisolated let timeLimit: Duration = .seconds(60)
    /// Its fixture: always the same one, but for `states-all`.
    private let fixture: @Sendable () -> String
    private var isAnswered = false

    init(_ check: any ReadinessCheck, fixture: @escaping @Sendable () -> String) {
        id = check.id
        title = check.title
        noun = check.noun
        purpose = check.purpose
        needs = check.needs
        self.fixture = fixture
    }

    func look() async -> ReadinessState {
        SetupFixture.state(of: id, in: isAnswered ? SetupFixture.ready : fixture())
    }

    @MainActor func act(_ action: SetupAction) async { await answered() }

    private func answered() { isAnswered = true }
}
