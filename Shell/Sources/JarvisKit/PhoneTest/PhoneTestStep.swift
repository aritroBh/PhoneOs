import Foundation

/// The steps of the phone test, in the order they run (docs/PHONE-TEST.md has the questions they
/// answer). First what Jarvis can measure alone and in front, then the runner while the owner is
/// still there, then the long part nobody has to watch, and last the steps that may end Jarvis,
/// which run only when the owner ticked them.
///
/// The raw values are in the record, in the report and in its reader
/// (Shell/scripts/phone-test-report.py): they are not renamed.
public enum PhoneTestStepID: String, Codable, Sendable, CaseIterable, Identifiable {
    case phone
    case memory
    case chip
    case speedFront = "speed_front"
    /// The installed model is opened and given back several times.
    case reload
    case appleFront = "apple_front"
    case sound
    /// The owner starts the runner by its icon.
    case runnerStart = "runner_start"
    case runnerLink = "runner_link"
    case taps
    /// Two screens of Jarvis's own that test runners are said to stumble over.
    case oddScreens = "odd_screens"
    case typing
    case settings
    case home
    case page
    case banner
    case thereAndBack = "there_and_back"
    case dark
    /// The owner locks and unlocks once.
    case lock
    case speedBehind = "speed_behind"
    case appleBehind = "apple_behind"
    case soundAgain = "sound_again"
    /// Ten minutes at the pace the engine keeps behind another app.
    case work
    case limitTwo = "limit_two"
    case limitNew = "limit_new"
    case limitOne = "limit_one"
    case runnerBusy = "runner_busy"
    case night

    public var id: String { rawValue }

    /// Runs only when the owner ticked it.
    public var isTicked: Bool {
        switch self {
        case .limitTwo, .limitNew, .limitOne, .runnerBusy, .night: true
        default: false
        }
    }

    /// What ticking it means, in plain words. The three parts of the processor limit are one
    /// choice: the second and third only run when iOS did not end Jarvis in the first.
    public static let choices: [Choice] = [
        Choice(
            id: "limit", steps: [.limitTwo, .limitNew, .limitOne], title: "How much may Jarvis compute?",
            warning: "iOS will close Jarvis once, perhaps twice. Nothing is lost: when a notification says that Jarvis was interrupted, tap it, and the test goes on. About 8 minutes more.",
            seconds: 480
        ),
        Choice(
            id: "runner", steps: [.runnerBusy], title: "How much may the runner read?",
            warning: "iOS may close the runner. Then you start it again by its icon. About 2 minutes more.",
            seconds: 120
        ),
        Choice(
            id: "night", steps: [.night], title: "Does it last a night?",
            warning: "After the test Jarvis and the runner stay awake for eight hours. Put the iPhone on its charger and do not use it. If iOS closes Jarvis, a notification says so, also at night. The report comes in the morning.",
            seconds: 8 * 60 * 60
        ),
    ]

    /// One thing the owner can tick before the start.
    public struct Choice: Sendable, Equatable, Identifiable {
        public let id: String
        public let steps: [PhoneTestStepID]
        public let title: String
        /// What will happen, for the owner.
        public let warning: String
        /// About how much longer the test takes.
        public let seconds: Int
    }

    /// The questions of docs/PHONE-TEST.md this step helps to answer.
    public var questions: [Int] {
        switch self {
        case .phone: [22]
        case .memory: [6]
        case .chip: [14, 28]
        case .speedFront: [7]
        case .reload: [32]
        case .speedBehind: [5, 6, 7]
        case .appleFront, .appleBehind: [16]
        case .runnerStart: [1]
        case .sound: [3]
        case .runnerLink: [2, 21, 30]
        case .taps: [9, 29]
        case .oddScreens: [33, 34]
        case .typing: [8]
        case .settings: [8, 10, 25]
        case .home: [10, 15, 29]
        case .page: [10, 12]
        case .banner: [20]
        case .thereAndBack: [19, 29]
        case .dark: [23]
        case .lock: [11]
        case .soundAgain: [18]
        case .work: [2, 3, 13, 17, 31, 35]
        case .limitTwo: [4, 24]
        case .limitNew: [27]
        case .limitOne: [5, 24]
        case .runnerBusy: [25]
        case .night: [26]
        }
    }

    /// What it does, for the list on the screen and the report.
    public var title: String {
        switch self {
        case .phone: "This iPhone and this installation"
        case .memory: "Memory for Jarvis"
        case .chip: "What the chip can do"
        case .speedFront: "Speed, Jarvis in front"
        case .reload: "Memory after a model was given back"
        case .appleFront: "Apple's own model, Jarvis in front"
        case .runnerStart: "Starting the runner by its icon"
        case .sound: "Silent sound that keeps Jarvis awake"
        case .runnerLink: "Connection to the runner"
        case .taps: "Where a tap lands"
        case .oddScreens: "An alert that comes up, a deep screen"
        case .typing: "Typing a sentence"
        case .settings: "Reading Settings, typing into its search field"
        case .home: "Reading the Home Screen, Live Activity"
        case .page: "Reading a page in Safari"
        case .banner: "A notification banner"
        case .thereAndBack: "Bringing Jarvis to the front and back"
        case .dark: "Dark screen while another app is in front"
        case .lock: "Locking and unlocking"
        case .speedBehind: "Speed, Jarvis behind another app"
        case .appleBehind: "Apple's own model, Jarvis behind another app"
        case .soundAgain: "Starting the silent sound again"
        case .work: "Ten minutes of work"
        case .limitTwo: "Processor limit, two threads"
        case .limitNew: "Processor limit, a new thread every 20 seconds"
        case .limitOne: "Processor limit, one thread"
        case .runnerBusy: "The runner reading without a pause"
        case .night: "A night"
        }
    }

    /// Cannot be measured without the runner.
    public var needsRunner: Bool {
        switch self {
        case .runnerLink, .taps, .oddScreens, .typing, .settings, .home, .page, .banner, .thereAndBack, .dark, .lock, .runnerBusy: true
        case .phone, .memory, .chip, .speedFront, .reload, .appleFront, .runnerStart, .sound, .speedBehind, .appleBehind, .soundAgain,
             .work, .limitTwo, .limitNew, .limitOne, .night: false
        }
    }

    /// Jarvis is behind another app, or behind the lock, for most of it.
    var runsBehind: Bool {
        switch self {
        case .settings, .home, .page, .banner, .thereAndBack, .dark, .lock, .speedBehind, .appleBehind, .soundAgain, .work, .limitTwo,
             .limitNew, .limitOne, .runnerBusy, .night: true
        case .phone, .memory, .chip, .speedFront, .reload, .appleFront, .runnerStart, .sound, .runnerLink, .taps, .oddScreens, .typing: false
        }
    }

    /// The steps for what the owner ticked (`Choice.id`).
    static func plan(ticked: Set<String>) -> [PhoneTestStepID] {
        let chosen = Set(choices.filter { ticked.contains($0.id) }.flatMap(\.steps))
        return allCases.filter { !$0.isTicked || chosen.contains($0) }
    }
}

/// How long the parts of the test take, and how often each is done. `quick` goes through the same
/// steps in a minute or two: it shows that they work (the simulator's UI test), and measures
/// nothing worth reading.
public struct PhoneTestTimes: Sendable, Equatable {
    /// How often something is done to get a number that holds.
    public struct Counts: Sendable, Equatable {
        /// Readings of each screen.
        public var reads: Int
        /// Sentences typed into Jarvis's own field.
        public var sentences: Int
        /// Numbers shown in the Live Activity.
        public var updates: Int
        /// Times Home is pressed.
        public var homes: Int
        /// Ways to Jarvis and back.
        public var visits: Int
        /// Times the model is opened and given back.
        public var reloads: Int

        public static let standard = Counts(reads: 5, sentences: 5, updates: 6, homes: 4, visits: 3, reloads: 5)
        public static let quick = Counts(reads: 2, sentences: 2, updates: 2, homes: 1, visits: 1, reloads: 2)
    }

    public var counts: Counts
    /// One measurement of the processor's speed, at each number of threads.
    public var speedPiece: Duration
    /// The owner looks for the runner's icon, closes a runner that is open, enters the passcode.
    public var waitForRunner: Duration
    /// The owner presses the side button.
    public var waitForLock: Duration
    /// So long after a touch was asked for an alert comes up, one touch each.
    public var alertsAfter: [Duration]
    /// Between two calls of Apple's model behind another app, and at most how many of them.
    public var appleEvery: Duration
    public var appleCalls: Int
    /// The screen stays dark behind another app.
    public var dark: Duration
    /// The paced work, and one turn of it.
    public var work: Duration
    public var workTurn: Duration
    public var limitTwo: Duration
    public var limitNew: Duration
    public var limitOne: Duration
    public var runnerBusy: Duration
    public var night: Duration
    /// Between two questions to the runner at night.
    public var nightEvery: Duration
    /// In the middle of the night nobody uses the runner for so long, beginning this long after
    /// its start.
    public var nightRestFrom: Duration
    public var nightRest: Duration

    /// Four seconds are long enough for a steady speed, and all three numbers of threads together
    /// (4 + 8 + 16 processor seconds) stay under the 30 in any 60 that are safe behind another
    /// app. The limit steps are 2.5 and 1.5 times the 60 seconds iOS looks at: at the end of them
    /// iOS has had a full minute to act on. Runners were reported blind after an hour and a half
    /// without use; the rest at night is an hour longer. A touch is on its way for a tenth of a
    /// second to half a second (the runner first looks at which app is in front).
    public static let standard = PhoneTestTimes(
        counts: .standard, speedPiece: .seconds(4), waitForRunner: .seconds(180), waitForLock: .seconds(120),
        alertsAfter: [.milliseconds(100), .milliseconds(250), .milliseconds(500)], appleEvery: .seconds(4), appleCalls: 15,
        dark: .seconds(10), work: .seconds(600), workTurn: .seconds(10), limitTwo: .seconds(150), limitNew: .seconds(150),
        limitOne: .seconds(90), runnerBusy: .seconds(120), night: .seconds(8 * 60 * 60), nightEvery: .seconds(60),
        nightRestFrom: .seconds(3 * 60 * 60), nightRest: .seconds(150 * 60)
    )

    public static let quick = PhoneTestTimes(
        counts: .quick, speedPiece: .milliseconds(200), waitForRunner: .seconds(180), waitForLock: .seconds(120),
        alertsAfter: [.milliseconds(100)], appleEvery: .milliseconds(500), appleCalls: 2, dark: .seconds(2), work: .seconds(12), workTurn: .seconds(2), limitTwo: .seconds(4), limitNew: .seconds(4),
        limitOne: .seconds(4), runnerBusy: .seconds(4), night: .seconds(6), nightEvery: .seconds(2),
        nightRestFrom: .seconds(3), nightRest: .seconds(2)
    )

    public init(counts: Counts, speedPiece: Duration, waitForRunner: Duration, waitForLock: Duration, alertsAfter: [Duration],
                appleEvery: Duration, appleCalls: Int,
                dark: Duration, work: Duration, workTurn: Duration, limitTwo: Duration, limitNew: Duration, limitOne: Duration,
                runnerBusy: Duration, night: Duration, nightEvery: Duration, nightRestFrom: Duration, nightRest: Duration) {
        self.counts = counts
        self.speedPiece = speedPiece
        self.waitForRunner = waitForRunner
        self.waitForLock = waitForLock
        self.alertsAfter = alertsAfter
        self.appleEvery = appleEvery
        self.appleCalls = appleCalls
        self.dark = dark
        self.work = work
        self.workTurn = workTurn
        self.limitTwo = limitTwo
        self.limitNew = limitNew
        self.limitOne = limitOne
        self.runnerBusy = runnerBusy
        self.night = night
        self.nightEvery = nightEvery
        self.nightRestFrom = nightRestFrom
        self.nightRest = nightRest
    }
}
