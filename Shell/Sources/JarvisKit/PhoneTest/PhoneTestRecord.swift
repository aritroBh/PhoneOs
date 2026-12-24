import Foundation

/// Everything one phone test found, as it is kept on the disk: written before a step starts and
/// after it ends, so that whatever ends Jarvis in between, the next start knows in which step.
public struct PhoneTestRecord: Codable, Sendable, Equatable {
    public static let currentVersion = 1

    public var version = PhoneTestRecord.currentVersion
    public var startedAt: Date
    /// Set when there is nothing left to run.
    public var finishedAt: Date?
    /// Shortened times (`PhoneTestTimes.quick`): the numbers mean nothing.
    public var quick: Bool
    /// What the owner ticked (`PhoneTestStepID.Choice.id`).
    public var ticked: [String]
    public var steps: [Step]
    /// How often Jarvis was started during the test, the first time included.
    public var launches = 1
    /// Nothing answered as the runner any more after it had answered.
    public var runnerLosses = 0
    /// Minutes between the first and the last answer of the runner.
    public var runnerMinutes = 0.0
    /// The brightness to put back, while the test has the screen dark.
    public var brightness: Double?
    /// The exits iOS had counted when the test began or when the last end was explained.
    public var exits: PhoneTestExitCounts?

    public init(startedAt: Date, quick: Bool, ticked: [String], steps: [PhoneTestStepID]) {
        self.startedAt = startedAt
        self.quick = quick
        self.ticked = ticked
        self.steps = steps.map { Step(id: $0) }
    }

    public struct Step: Codable, Sendable, Equatable, Identifiable {
        public enum State: String, Codable, Sendable {
            case waiting
            case running
            /// Measured, whatever the result.
            case done
            /// It could not be measured; `problem` says why.
            case failed
            /// Not run; `problem` says why.
            case skipped
            /// Jarvis ended while the step ran; `ending` says why, as far as it is known.
            case ended

            /// Nothing more will happen to the step.
            public var isOver: Bool { self != .waiting && self != .running }
        }

        public let id: PhoneTestStepID
        public var state = State.waiting
        /// How often it was begun: once at most, whatever happened to Jarvis.
        public var begun = 0
        public var startedAt: Date?
        /// How long it ran.
        public var seconds: Double?
        public var problem: PhoneTestProblem?
        public var ending: PhoneTestEnding?
        public var readings: [PhoneTestReading] = []

        public init(id: PhoneTestStepID) {
            self.id = id
        }
    }

    public subscript(id: PhoneTestStepID) -> Step? {
        steps.first { $0.id == id }
    }

    /// The step that was running when this was written.
    public var running: Step? { steps.first { $0.state == .running } }
    /// The next step to run.
    var next: Step? { steps.first { $0.state == .waiting } }

    mutating func change(_ id: PhoneTestStepID, _ change: (inout Step) -> Void) {
        guard let i = steps.firstIndex(where: { $0.id == id }) else { return }
        change(&steps[i])
    }
}

/// Why a step was not measured.
public enum PhoneTestProblem: String, Codable, Sendable, Error, Equatable {
    /// The runner does not answer.
    case noRunner = "no_runner"
    /// The runner answers, but iOS no longer lets it see the screen and tap
    /// (`AutomationPermission`). Only a new start of it helps.
    case permissionGone = "permission_gone"
    /// This version of Jarvis has no part that could do it yet.
    case notInThisBuild = "not_in_this_build"
    /// The owner or iOS does not allow it (notifications, Live Activities).
    case notAllowed = "not_allowed"
    /// An earlier step answered it already.
    case notNeeded = "not_needed"
    /// The owner stopped the test before.
    case stopped
    /// The owner went on without it.
    case leftOut = "left_out"
    /// It took longer than it may.
    case tookTooLong = "took_too_long"
    /// What had to be on the screen was not there.
    case notThere = "not_there"
    /// The runner refused or could not do it.
    case refused
    /// iOS had stopped Jarvis behind the other app: the silent sound does not hold.
    case fellAsleep = "fell_asleep"
    /// The model does not fit into what iOS has left for Jarvis.
    case tooLittleMemory = "too_little_memory"
    /// No model is installed on this iPhone, or it could not be opened.
    case noModel = "no_model"
    /// Something else failed.
    case failed

    /// In the report.
    public var words: String {
        switch self {
        case .noRunner: "the runner did not answer"
        case .permissionGone: "iOS no longer let the runner see the screen"
        case .notInThisBuild: "this version of Jarvis cannot do it yet"
        case .notAllowed: "it is not allowed on this iPhone"
        case .notNeeded: "an earlier step answered it"
        case .stopped: "the test was stopped before"
        case .leftOut: "left out"
        case .tookTooLong: "it took too long"
        case .notThere: "what it needs was not on the screen"
        case .refused: "the runner could not do it"
        case .fellAsleep: "iOS had put Jarvis to sleep behind the other app"
        case .tooLittleMemory: "there was too little memory"
        case .noModel: "there is no model on this iPhone"
        case .failed: "it failed"
        }
    }
}

/// The phone test's files: the record, the pulse beside it, and the report. All of them hold
/// only what `PhoneTestValue` allows.
public struct PhoneTestStore: Sendable {
    /// Where the report lies in the app's folder, for the Mac that fetches it
    /// (Shell/scripts/phone-test-report.sh).
    public static let reportName = "jarvis-phone-test.txt"

    let recordURL: URL
    let pulseURL: URL
    public let reportURL: URL
    let files: any FileLayer

    /// `folder`: for the record and the pulse; `reports`: where the report goes.
    public init(folder: URL, reports: URL) {
        self.init(folder: folder, reports: reports, files: DiskFiles())
    }

    init(folder: URL, reports: URL, files: any FileLayer) {
        recordURL = folder.appendingPathComponent("record.json")
        pulseURL = folder.appendingPathComponent("pulse.json")
        reportURL = reports.appendingPathComponent(Self.reportName)
        self.files = files
    }

    /// The last test: finished, or cut off. `nil` when there is none that can be used; a damaged
    /// one is set aside.
    func load() -> PhoneTestRecord? {
        let read = StoredFile.read(recordURL, files: files) { data in
            let record = try Self.decoder.decode(PhoneTestRecord.self, from: data)
            guard record.version == PhoneTestRecord.currentVersion else {
                throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "written by another version"))
            }
            return record
        }
        if case .loaded(let record) = read { return record }
        return nil
    }

    /// Throws when the disk does not take it: a step that is not written down does not start.
    func save(_ record: PhoneTestRecord) throws {
        try StoredFile.write(try Self.encoder.encode(record), to: recordURL, files: files)
    }

    func saveReport(_ text: String) throws {
        try StoredFile.write(Data(text.utf8), to: reportURL, files: files)
    }

    public func report() -> String? {
        (try? files.read(reportURL)).map { String(decoding: $0, as: UTF8.self) }
    }

    /// The last pulse. A damaged file is no pulse.
    func loadPulse() -> PhoneTestBeat? {
        (try? files.read(pulseURL)).flatMap { try? Self.decoder.decode(PhoneTestBeat.self, from: $0) }
    }

    /// Written once a second, so it takes the short way: a new file moved over the old one, not
    /// synced. A process that is ended loses nothing by that; a power cut may lose the last
    /// seconds, and then the iPhone was restarted, which is known without it.
    func savePulse(_ beat: PhoneTestBeat) {
        guard let data = try? Self.encoder.encode(beat) else { return }
        let new = StoredFile.temporaryURL(of: pulseURL)
        guard (try? files.write(data, to: new)) != nil else { return }
        try? files.rename(new, to: pulseURL)
    }

    static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .millisecondsSince1970
        encoder.outputFormatting = [.sortedKeys]
        return encoder
    }()

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .millisecondsSince1970
        return decoder
    }()
}
