import Foundation
import JarvisCore

/// What the app holds after years of heavy use, for the speed tests (`HeavyUseTests`,
/// `SpeedUITests` through `-jarvis-seed-heavy`, playground mode only): many past tasks with
/// long texts, every learned routine the core keeps, skills with long instructions, workflows
/// and a full audit log. The same bytes every time, apart from the dates, which count back
/// from `now`, and the hours of the schedules, which keep away from it.
///
/// The files are written in one piece each, not entry by entry through the stores: a store
/// saves its whole file for every entry, which for these sizes takes minutes.
public enum HeavyUse {
    /// How much of each. The defaults are the size Jarvis is made fast for.
    public struct Size: Sendable, Equatable {
        /// Past tasks. More than the history keeps (`TaskHistoryStore`'s capacity): a file from
        /// a build that kept more is read as it is.
        public var history: Int
        /// Learned routines (the core keeps 200) and the core's own log (100 tasks).
        public var routines: Int
        public var skills: Int
        public var workflows: Int
        /// Lines of remote control's audit log (it keeps 300).
        public var audit: Int

        public init(history: Int = 5_000, routines: Int = 200, skills: Int = 200, workflows: Int = 100, audit: Int = 300) {
            self.history = history
            self.routines = routines
            self.skills = skills
            self.workflows = workflows
            self.audit = audit
        }
    }

    /// Apps the entries are spread over.
    private static let apps = [
        "com.apple.Preferences", "com.apple.MobileSMS", "com.apple.mobilenotes", "com.apple.mobilecal",
        "com.apple.reminders", "com.apple.mobilesafari", "com.apple.Maps", "com.example.shop",
    ]

    /// A task in a person's words; each number is another task.
    static func task(_ n: Int) -> String {
        "Order number \(n): find the message from the shop, copy the delivery date into my calendar and tell Ana when it comes"
    }

    /// The words the core files the routine of `task(n)` under (without filler words, as
    /// `intent_key` writes them).
    static func routineKey(_ n: Int) -> String {
        "order number \(n) find message from shop copy delivery date into calendar and tell ana when it comes"
    }

    /// The core's id of a routine (`flow_id`: FNV-1a over the key, a zero byte and the app). The
    /// core works it out again when it loads the file; the app's lists take it from the file.
    static func routineID(key: String, app: String) -> String {
        hash16(Array(key.utf8) + [0] + Array(app.utf8))
    }

    /// FNV-1a as the core writes it: 16 hex digits.
    private static func hash16(_ bytes: [UInt8]) -> String {
        let hash = bytes.reduce(UInt64(0xCBF2_9CE4_8422_2325)) { hash, byte in (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01B3 }
        let digits = String(hash, radix: 16)
        return String(repeating: "0", count: 16 - digits.count) + digits
    }

    private static let longSummary =
        "The shop's message was the third in the list. The parcel comes on Thursday between ten and twelve; the calendar has an entry with the address and the order number, and Ana got the message. "

    /// Writes all of it into `paths`, for the demo phone and the real one. For a fresh folder:
    /// files that are there are replaced.
    public static func write(to paths: JarvisPaths, size: Size = Size(), now: Date = Date()) throws {
        try FileManager.default.createDirectory(at: paths.directory, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(history(size.history, now: now)).write(to: paths.history, options: [.atomic])
        try encoder.encode(audit(size.audit, now: now)).write(to: paths.remoteAudit, options: [.atomic])
        let memory = Data(memoryJSON(routines: size.routines).utf8)
        try memory.write(to: paths.memory, options: [.atomic])
        try memory.write(to: paths.demoMemory, options: [.atomic])
        try Data(skillsJSON(size.skills).utf8).write(to: paths.skills, options: [.atomic])
        try Data(workflowsJSON(size.workflows, now: now).utf8).write(to: paths.workflows, options: [.atomic])
    }

    /// Past tasks, newest first, one every 40 minutes. Every tenth is a workflow run followed by
    /// its two sessions; one in seven failed; summaries of a few hundred characters.
    public static func history(_ count: Int, now: Date = Date()) -> [TaskRecord] {
        var records: [TaskRecord] = []
        records.reserveCapacity(count)
        var n = 0
        while records.count < count {
            let at = now.addingTimeInterval(-Double(n) * 2_400)
            let app = apps[n % apps.count]
            let summary = String(repeating: longSummary, count: 1 + n % 3)
            if n % 10 == 9, records.count + 3 <= count {
                let run = "heavy-run-\(n)"
                records.append(TaskRecord(id: run, task: "Evening round \(n)", status: .success, summary: summary, steps: 2, modelCalls: 0,
                                          durationMs: 95_000, finishedAt: at, isWorkflow: true, workflowRunId: run,
                                          workflowName: "Evening round \(n)", sessionIds: ["\(run)-a", "\(run)-b"]))
                for part in ["a", "b"] {
                    records.append(TaskRecord(id: "\(run)-\(part)", task: task(n), status: .success, summary: summary, steps: 6, modelCalls: 7,
                                              durationMs: 41_000, apps: [app], finishedAt: at, workflowRunId: run, workflowName: "Evening round \(n)"))
                }
            } else {
                let failed = n % 7 == 6
                records.append(TaskRecord(id: "heavy-\(n)", task: task(n), status: failed ? .failed : .success, summary: summary, steps: 4 + n % 9,
                                          modelCalls: n % 3 == 0 ? 0 : 5 + n % 9, durationMs: 20_000 + n % 50 * 1_000, apps: [app], finishedAt: at,
                                          skillId: n % 5 == 0 ? "heavy-skill-\(n % 200)" : nil, skillName: n % 5 == 0 ? "Heavy skill \(n % 200)" : nil))
            }
            n += 1
        }
        return records
    }

    /// The core's memory: `routines` learned routines of eight steps with what is kept of each
    /// screen, a full task log and the allowed apps.
    public static func memoryJSON(routines: Int) -> String {
        let flows = (0..<routines).map { n -> (id: String, json: String) in
            let app = apps[n % apps.count]
            let place = hash16(Array("app:\(app)".utf8))
            // Hashes as long as real ones, another one for each `k`.
            func hash(_ k: Int) -> UInt64 { UInt64(1_000 * n + k + 1) &* 0x9E37_79B9_7F4A_7C15 }
            let steps = (0..<8).map { step in
                let page = #"{"title":\#(hash(step)),"words":[0,1,2,6],"numbers":[2],"states":{"all":\#(hash(100 + step))}}"#
                let mark = #"{"name":\#(hash(200 + step)),"row":\#(hash(300 + step)),"state":\#(hash(400 + step)),"opens":true}"#
                return #"{"fingerprint":\#(hash(500 + step)),"role":"button","called":"Order \#(n) …","seen":{"page":\#(page),"mark":\#(mark)},"#
                    + #""app_bundle_id":"\#(app)","action":{"type":"tap"},"screen_hash_before":\#(hash(600 + step)),"place":"\#(place)"}"#
            }.joined(separator: ",")
            let controls = (0..<15).map { String(hash(700 + $0) >> 32) }.joined(separator: ",")
            let end = #"{"app":"\#(app)","page":{"title":\#(hash(8))},"controls":[\#(controls)],"least":12,"appeared":"page"}"#
            let id = routineID(key: routineKey(n), app: app)
            return (id, #"{"id":"\#(id)","app_bundle_id":"\#(app)","intent_key":"\#(routineKey(n))","request":"\#(task(n))","steps":[\#(steps)],"end":\#(end),"#
                + #""successes":\#(1 + n % 9),"failures":0,"last_used_ms":\#(1_000 * n),"retired":false}"#)
        }.sorted { $0.id < $1.id }.map(\.json).joined(separator: ",") // the core's order
        let entries = (0..<100).map { n -> String in
            let app = apps[n % apps.count]
            let steps = (0..<12).map { step in #"{"action":"tap","app":"\#(app)","ok":\#(step != 5)}"# }.joined(separator: ",")
            return #"{"task":"\#(task(n))","steps":[\#(steps)],"outcome":"success","summary":"\#(longSummary)","started_ms":\#(n * 100_000),"finished_ms":\#(n * 100_000 + 40_000),"lock_waits":0,"locked_ms":0}"#
        }.joined(separator: ",")
        let approved = apps.map { "\"\($0)\"" }.joined(separator: ",")
        return #"{"schema_version":1,"flows":{"flows":[\#(flows)]},"profile":{"fields":{}},"log":{"entries":[\#(entries)]},"approved_apps":[\#(approved)]}"#
    }

    /// Skills with instructions close to the core's cap (2,000 characters), three phrases and
    /// three apps each; every fourth is a learned one.
    public static func skillsJSON(_ count: Int) -> String {
        let sentence = "Open the shop's message and read the delivery date before anything else; when there are two dates, take the later one and say so. "
        let instructions = String(repeating: sentence, count: 14)
        let skills = (0..<count).map { n -> String in
            let own = [apps[n % 8], apps[(n + 3) % 8], apps[(n + 5) % 8]].map { "\"\($0)\"" }.joined(separator: ",")
            let learned = n % 4 == 3
            let keys = learned ? "\"\(routineKey(n))\"" : ""
            return #"{"id":"heavy-skill-\#(n)","name":"Heavy skill \#(n)","summary":"Parcel number \#(n): the date goes into the calendar","kind":"\#(learned ? "learned" : "written")","triggers":["parcel \#(n) is on its way","what about parcel \#(n)","note the date of parcel \#(n) for {person}"],"instructions":"\#(instructions)","apps":[\#(own)],"confine_to_apps":false,"params":[{"name":"person","description":"Who is told","required":true}],"flow_keys":[\#(keys)],"enabled":\#(n % 11 != 10),"created_ms":0,"updated_ms":0,"runs":\#(n),"last_run_ms":0,"tools":[]}"#
        }.joined(separator: ",")
        return #"{"schema_version":1,"skills":[\#(skills)]}"#
    }

    /// Workflows of six steps: a third by hand, a third on a schedule, a third with a phrase. No
    /// schedule is due near `now`: a run that starts by itself would be measured as well.
    public static func workflowsJSON(_ count: Int, now: Date = Date()) -> String {
        // From two hours ahead round to three hours ago.
        let firstHour = Calendar.current.component(.hour, from: now) + 2
        let workflows = (0..<count).map { n -> String in
            let trigger = switch n % 3 {
            case 0: #"{"type":"manual"}"#
            case 1: #"{"type":"schedule","days":["mon","wed","fri"],"hour":\#((firstHour + n % 20) % 24),"minute":\#(n % 60)}"#
            default: #"{"type":"phrase","text":"evening round \#(n)"}"#
            }
            let steps = [
                #"{"type":"run_skill","skill_id":"heavy-skill-\#(n % 200)","args":{"person":"Ana"}}"#,
                #"{"type":"run_task","text":"\#(task(n))"}"#,
                #"{"type":"stop_unless","condition":{"type":"last_succeeded"}}"#,
                #"{"type":"ask_owner","question":"Is the parcel of order \#(n) inside?"}"#,
                #"{"type":"wait","ms":5000}"#,
                #"{"type":"notify","text":"Order \#(n) is done"}"#,
            ].joined(separator: ",")
            return #"{"id":"heavy-workflow-\#(n)","name":"Evening round \#(n)","enabled":\#(n % 9 != 8),"trigger":\#(trigger),"steps":[\#(steps)],"on_failure":"stop","created_ms":0,"updated_ms":0,"runs":\#(n),"last_run_ms":null,"last_outcome":null}"#
        }.joined(separator: ",")
        return #"{"schema_version":1,"workflows":[\#(workflows)]}"#
    }

    /// Lines of the audit log, newest first, one a minute; every sixth is a refusal.
    public static func audit(_ count: Int, now: Date = Date()) -> [RemoteAuditRecord] {
        (0..<count).map { (n: Int) -> RemoteAuditRecord in
            let refused: Bool = n % 6 == 5
            let text: String = refused ? "Refused start_task: nothing is running" : "Accepted start_task: " + task(n)
            let at: Date = now.addingTimeInterval(-60 * Double(n))
            return RemoteAuditRecord(at: at, device: "Work iPad", text: text, isWarning: refused)
        }
    }
}
