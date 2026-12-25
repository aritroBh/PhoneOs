import Foundation
import JarvisCore

/// What the app holds after a few weeks of use, for the pictures of every screen
/// (`-jarvis-seed-examples`, playground mode only): skills of every kind, workflows with every
/// kind of trigger and step (the scheduled one missed its last time), and past tasks with every
/// result. Long names are in on purpose:
/// they are what gets cut off. Written through the libraries, so the core checks each entry
/// (`ExampleDataTests`).
public enum ExampleData {
    /// Skills: written (with values to fill in, limited to its apps), learned, built in, and
    /// one that is off.
    public static let skills = #"""
    {"schema_version":1,"skills":[
    {"id":"leaving-work","name":"Leaving work","summary":"Tell home I am on the way","kind":"written","triggers":["I'm leaving work","leaving work now"],"instructions":"Send the last person I wrote to on Messages: “On my way”. Then open Maps with the way home.","apps":["com.apple.MobileSMS","com.apple.Maps"],"confine_to_apps":true,"params":[],"flow_keys":[],"enabled":true,"created_ms":0,"updated_ms":0,"runs":12,"last_run_ms":0,"tools":[]},
    {"id":"open-the-garage","name":"Open the garage","summary":"","kind":"built_in","triggers":["open the garage"],"instructions":"","apps":[],"confine_to_apps":false,"params":[],"flow_keys":[],"enabled":false,"created_ms":0,"updated_ms":0,"runs":0,"last_run_ms":null,"tools":[]},
    {"id":"send-the-shopping-list","name":"Send the shopping list and the time I will be home","summary":"The list from Notes, to one person","kind":"written","triggers":["send {person} the shopping list","tell {person} when I am home and what we need from the shop"],"instructions":"Copy the note called Shopping. Paste it into a message to the person.","apps":["com.apple.mobilenotes","com.apple.MobileSMS","com.apple.mobilecal","com.apple.reminders"],"confine_to_apps":true,"params":[{"name":"person","description":"Who gets it","required":true}],"flow_keys":[],"enabled":true,"created_ms":0,"updated_ms":0,"runs":1,"last_run_ms":0,"tools":[]},
    {"id":"turn-off-wi-fi","name":"Turn off Wi-Fi","summary":"","kind":"learned","triggers":["turn off wi-fi"],"instructions":"","apps":["dev.jarvis.demo.settings"],"confine_to_apps":false,"params":[],"flow_keys":["turn off wi fi"],"enabled":true,"created_ms":0,"updated_ms":0,"runs":31,"last_run_ms":0,"tools":[]}
    ]}
    """#

    /// Workflows: a phrase with five kinds of step, a schedule, a Shortcuts key, one by hand
    /// that names a skill that does not exist (the page warns).
    public static let workflows: [WorkflowDraft] = [
        WorkflowDraft(name: "Goodnight", trigger: TriggerDraft(kind: .phrase, phrase: "goodnight jarvis"), steps: [
            StepDraft(kind: .askOwner, text: "Is the front door locked?"),
            StepDraft(kind: .stopUnless, condition: .ownerSaidYes),
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"),
            StepDraft(kind: .notify, text: "Wi-Fi is off. Sleep well."),
        ]),
        WorkflowDraft(name: "Morning note", trigger: TriggerDraft(kind: .schedule, days: Set(WeekdayOption.weekdays), hour: 7, minute: 30),
                      steps: [StepDraft(kind: .notify, text: "Good morning. The first meeting is in Calendar.")]),
        WorkflowDraft(name: "Arriving home with the shopping", trigger: TriggerDraft(kind: .external, key: "arrive-home"), steps: [
            StepDraft(kind: .runTask, text: "Turn on Wi-Fi"),
            StepDraft(kind: .wait, waitSeconds: 90),
            StepDraft(kind: .notify, text: "Welcome home"),
        ], onFailure: .continue),
        WorkflowDraft(name: "Weekly review", enabled: false, trigger: TriggerDraft(kind: .manual), steps: [
            StepDraft(kind: .runSkill, skillId: "read-my-week"),
        ]),
    ]

    /// The longest name (60 characters), question and notification (500 each) the core takes: they
    /// must fit, or scroll, wherever they are shown.
    public static let longTexts: WorkflowDraft = {
        let question = "Before Jarvis goes on: are all windows closed, also the small one in the bathroom and the one "
            + "above the stairs, is the stove off, is the washing machine finished and its tap turned off, did the "
            + "cat come in, is the light in the cellar out, and is the back door locked with the upper bolt as well as "
            + "the lower one? The alarm starts two minutes after this and takes any open window for a break-in, so it "
            + "would call the neighbours. If you are not sure of one of these, say No, look, and start this again."
        return WorkflowDraft(name: "Leaving the house for the long weekend, everything locked up", steps: [
            StepDraft(kind: .askOwner, text: question),
            StepDraft(kind: .notify, text: String(question.dropFirst("Before Jarvis goes on: ".count))),
        ])
    }()

    /// The longest question among those the core's tests keep (`thirteenth_questions.txt`): a
    /// payment to somebody who is named in a field of the form only.
    public static let longQuestion: ConfirmRequest = {
        let action = "Tap \"Send money\" in Example"
        let sends = "Account (shown above); Amount: \"$900.00\"; 'Who are you paying?': \"mallory@evil.example\""
        let amount = "Amount: $900.00", recipient = "Account: \"Everyday Checking 4521\"", unverified = "Recipient not verified"
        func row(_ kind: QuestionRowKind, _ text: String) -> QuestionRow { QuestionRow(kind: kind, text: text, display: text) }
        return ConfirmRequest(
            category: .payment, summary: "\(action). Sends: \(sends). Amounts on screen: \(amount). To/Account: \(recipient). \(unverified)",
            app: "com.example.bank", phoneOnly: true,
            rows: [row(.action, action), row(.sends, sends), row(.amount, amount), row(.recipient, recipient), row(.notVerified, unverified)],
            stage: .whole, verb: .tap, target: nil
        )
    }()

    /// Past tasks, newest first: every result, a workflow with its session, a task from a
    /// paired device, one started by voice, one replayed.
    public static func history(now: Date) -> [TaskRecord] {
        func at(_ hoursAgo: Double) -> Date { now.addingTimeInterval(-hoursAgo * 3_600) }
        let settings = DemoPhone.bundleId
        return [
            TaskRecord(id: "example-1", task: "Turn off Wi-Fi", status: .success, summary: "Wi-Fi is off", steps: 2, modelCalls: 0,
                       durationMs: 4_000, apps: [settings], finishedAt: at(0.1), skillId: "turn-off-wi-fi", skillName: "Turn off Wi-Fi"),
            TaskRecord(id: "example-7", task: "What is on my calendar today?", status: .success,
                       summary: "Three things: the team call at 9:30, lunch with Sam at 12:15 in the canteen, and the dentist at 17:00. Nothing overlaps. Tomorrow starts later, with the first call at 11:00.",
                       steps: 2, modelCalls: 2, durationMs: 9_000, finishedAt: at(0.15)),
            TaskRecord(id: "example-2-run", task: "Goodnight", status: .success, summary: "Every step ran.", steps: 4, modelCalls: 0,
                       durationMs: 41_000, finishedAt: at(0.2), isWorkflow: true, workflowRunId: "example-2-run", workflowName: "Goodnight",
                       sessionIds: ["example-2-a"]),
            TaskRecord(id: "example-2-a", task: "Turn off Wi-Fi", status: .success, summary: "Wi-Fi is off", steps: 2, modelCalls: 3,
                       durationMs: 19_000, apps: [settings], finishedAt: at(0.2), workflowRunId: "example-2-run", workflowName: "Goodnight"),
            TaskRecord(id: "example-3", task: "Find the cheapest train to Lyon on Friday evening and put it in my calendar",
                       status: .failed, summary: "The page did not load.", steps: 9, modelCalls: 11,
                       durationMs: 143_000, apps: ["com.apple.mobilesafari"], finishedAt: at(1)),
            TaskRecord(id: "example-4", task: "Pay the parking ticket", status: .blocked, summary: "Paying is on your Never list.", steps: 5,
                       modelCalls: 6, durationMs: 52_000, apps: ["com.apple.mobilesafari"], finishedAt: at(2), requestedBy: "Work iPad"),
            TaskRecord(id: "example-5", task: "Set a timer for ten minutes", status: .cancelled, summary: "You stopped it.", steps: 1,
                       modelCalls: 1, durationMs: 6_000, apps: ["com.apple.mobiletimer"], finishedAt: at(26), heardByVoice: true),
            TaskRecord(id: "example-6", task: "Read me the last message from Ana", status: .interrupted,
                       summary: "The phone stayed locked for 30 minutes.", steps: 0, modelCalls: 0, durationMs: 1_800_000,
                       finishedAt: at(50)),
        ]
    }

    /// What Jarvis did in two of them: one of its tools for an answer, and a longer way through a
    /// web page with a question, typed words and a step that did not work. The model on this phone
    /// chose some of the steps, one of them behind Safari with rests and little memory. Of the
    /// others nothing is kept, as after more than `RunLogStore.capacity` tasks.
    public static let logs: [String: [RunLog.Line]] = [
        "example-7": [
            RunLog.Line(kind: .question, text: "Let Jarvis act in Calendar?", note: "Approved by you"),
            RunLog.Line(kind: .step, text: "Look at your calendar"),
        ],
        "example-3": [
            RunLog.Line(kind: .question, text: "Let Jarvis act in Safari?", note: "Approved by you"),
            RunLog.Line(kind: .step, text: "Open Safari"),
            RunLog.Line(kind: .step, text: "Tap “Address”",
                        cost: ModelCost(newTokens: 312, keptTokens: 1_804, replyTokens: 11, promptMs: 3_100, replyMs: 1_200)),
            RunLog.Line(kind: .step, text: "Type 13 characters into “Address” and submit"),
            RunLog.Line(kind: .question, text: "From which station do you leave?", note: "You answered, 12 characters"),
            RunLog.Line(kind: .step, text: "Type 12 characters into “From”"),
            RunLog.Line(kind: .step, text: "Type 4 characters into “To”"),
            RunLog.Line(kind: .step, text: "Tap “Friday, 1 January”"),
            RunLog.Line(kind: .step, text: "Tap “Search”"),
            RunLog.Line(kind: .step, text: "Scroll down"),
            RunLog.Line(kind: .step, text: "Tap “Evening”", note: "Did not work", failed: true,
                        cost: ModelCost(newTokens: 540, keptTokens: 1_804, replyTokens: 11, promptMs: 9_800, replyMs: 14_300,
                                        waitedMs: 21_000, pageReads: 38_120)),
        ],
    ]

    /// Writes the workflow with the longest texts.
    public static func writeLongTexts(to paths: JarvisPaths) throws {
        try FileManager.default.createDirectory(at: paths.directory, withIntermediateDirectories: true)
        try WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills)).save(longTexts)
    }

    /// Writes all of it into `paths` (the skills file, the workflows through their library, the
    /// history). For a fresh folder: files that are there are replaced or added to.
    public static func write(to paths: JarvisPaths, now: Date = Date()) throws {
        try FileManager.default.createDirectory(at: paths.directory, withIntermediateDirectories: true)
        try Data(skills.utf8).write(to: paths.skills, options: [.atomic])
        // Saved two weeks ago. The one with a schedule ran every time but the last: the first look
        // finds that, and its card and Activity say so.
        let saved = now.addingTimeInterval(-14 * 86_400)
        let library = WorkflowLibrary(fileURL: paths.workflows, skills: SkillLibrary(fileURL: paths.skills), now: { saved })
        var ran: [String: Int64] = [:]
        for draft in workflows {
            let workflow = try library.save(draft)
            guard case .schedule(let schedule) = workflow.trigger,
                  let last = LocalTime.lastSlot(of: schedule, upTo: LocalTime(date: now).localMinute) else { continue }
            ran[workflow.id] = LocalTime.lastSlot(of: schedule, upTo: last - 1)
        }
        try WorkflowScheduler.exampleRecord(ran: ran, from: LocalTime(date: saved).epochMinute).write(to: paths.workflowSchedule, options: [.atomic])
        let store = TaskHistoryStore(fileURL: paths.history)
        // The store keeps the newest first and puts each record it is given in front.
        let past = history(now: now)
        for record in past.reversed() { _ = try store.append(record) }
        let log = RunLogStore(paths: paths)
        for (id, lines) in logs { try log.save(lines, for: id, history: Set(past.map(\.id))) }
    }
}
