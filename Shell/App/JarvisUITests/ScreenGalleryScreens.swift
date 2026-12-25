/// Every screen, sheet and state of the app that playground mode can reach, one line each: a
/// name for its picture and how to get there. `ScreenGalleryUITests` walks through them.
///
/// To add a screen, add its line to the list it belongs to:
/// - `.start("name", …)` begins on a freshly launched app, on Ask, with everything empty.
/// - `.then("name", …)` goes on from the line before it (quicker: no new launch).
/// - `with:` adds launch arguments (`LaunchOptions`, `GalleryStates`) to the launch.
/// - `pages: true` pictures a long screen page by page, down to its end.
/// - The rest are the steps of a finger, by accessibility identifier: see `GalleryStep`.
///   Whatever is off the screen is scrolled to first.
enum GalleryScreens {
    private static let slow = "-jarvis-demo-slow"
    private static let examples = "-jarvis-seed-examples"
    private static let longTexts = "-jarvis-seed-long-texts"
    /// What the setup finds (`SetupFixture`), and the first run on top.
    private static func setup(_ fixture: String) -> [String] { ["-jarvis-setup", fixture] }
    private static let firstRunFlag = "-jarvis-first-run"

    static let ask: [GalleryScreen] = [
        .start("ask", .wait("ask.prompt")),
        .then("ask-typing", .type("Turn off Wi-Fi", into: "ask.composer")),
        .start("ask-rules-damaged", with: ["-jarvis-seed-damaged-rules"], .wait("ask.rulesReviewed")),
        .start("ask-which-one", with: ["-jarvis-seed-ambiguous-skills"], .type("network off", into: "ask.composer"), .tap("ask.send"), .wait("skill.choice.title")),
        .start("ask-battery-low", with: ["-jarvis-battery-low"], .wait("ask.battery")),
        .start("ask-low-power-mode", with: ["-jarvis-low-power-mode"], .wait("ask.battery")),
        .start("ask-heard", with: ["-jarvis-voice-scripted-long"], .tap("ask.mic"), .wait("voice.transcript.text")),
        .start("run-not-started", with: ["-jarvis-seed-unreadable-memory"], .tap("ask.suggestion.0"), .wait("run.status")),
        .then("ask-not-started", .tap("run.newTask"), .wait("ask.setupError")),
    ]

    static let run: [GalleryScreen] = [
        .start("approval-first-use", with: [slow], .tap("ask.suggestion.0"), .ready("confirm.approve")),
        .then("run-working", .tap("confirm.approve"), .wait("run.step.1")),
        .then("run-done", pages: true, .wait("run.status")),
        .then("run-done-elements", .tap("run.view.elements"), .wait("run.sight")),
        .then("run-replaying", .tap("run.runAgain"), .wait("run.stop"), .wait("run.step.1")),
        .start("run-stopped", with: [slow], .tap("ask.suggestion.0"), .tap("confirm.approve"), .wait("run.step.1"), .tap("run.stop"), .wait("run.status")),
        .start("run-starts-soon", with: ["-jarvis-starts-soon", slow], .tap("ask.suggestion.0"), .wait("run.startsSoon")),
        .start("run-locked", with: ["-jarvis-demo-locked"], .tap("ask.suggestion.0"), .wait("run.lock.title")),
        .start("run-needs-you", with: ["-jarvis-demo-owner-step"], .tap("ask.suggestion.0"), .tap("confirm.approve"), .wait("run.owner.title")),
        .start("run-stayed-locked", with: ["-jarvis-demo-stays-locked"], .tap("ask.suggestion.0"), .wait("run.status")),
        .start("run-with-picture", with: ["-jarvis-demo-pictures"], .tap("ask.suggestion.0"), .tap("confirm.approve"), .wait("run.status")),
        .start("run-heard-by-voice", with: ["-jarvis-voice-scripted"], .tap("confirm.decline"), .wait("run.status")),
        // The task stands still at its question, which is put aside.
        .start("run-next-typing", .tap("ask.suggestion.0"), .ready("confirm.approve"), .pullDown("confirm.title"), .tap("next.add"),
               .type("Delete my account", into: "next.field")),
        .then("run-next", .tap("next.send"), .wait("next.remove.0")),
        .then("run-next-left", .tap("run.stop"), .ready("next.goOn")),
        .then("ask-next-left", .tap("run.newTask"), .show("next.goOn")),
        .start("run-before", .tap("ask.suggestion.0"), .ready("confirm.approve"), .pullDown("confirm.title"), .tap("next.add"),
               .type("Delete my account", into: "next.field"), .tap("next.send"), .tap("question.waits"), .tap("confirm.approve"),
               .waitText("confirm.category", contains: "Delete"), .tap("confirm.decline"), .wait("run.status"), .show("run.before.0")),
    ]

    static let questions: [GalleryScreen] = [
        .start("approval-delete", .tap("ask.suggestion.1"), .tap("confirm.approve"), .waitText("confirm.category", contains: "Delete"), .ready("confirm.approve")),
        .then("approval-full-screen", .tap("confirm.preview"), .wait("confirm.preview.close")),
        .then("run-declined", .tap("confirm.preview.close"), .tap("confirm.decline"), .wait("run.status")),
        .start("approval-long", with: ["-jarvis-ask-long-question"], pages: true, .ready("confirm.approve")),
        .start("question", .type("Ask me which network to turn off", into: "ask.composer"), .tap("ask.send"), .wait("question.text")),
        .then("question-put-aside", .pullDown("question.text"), .wait("question.waits")),
        .then("question-typing", .tap("question.waits"), .type("The guest network", into: "question.field")),
    ]

    static let skills: [GalleryScreen] = [
        .start("skills-none", .tab("Skills"), .wait("skills.empty")),
        .start("skills-problems", with: ["-jarvis-seed-damaged-skills"], .tab("Skills"), .wait("skills.issues")),
        .then("skills-problems-details", .tap("skills.issues.details"), .wait("skills.issue.0")),
        .start("skills", with: [examples], pages: true, .tab("Skills"), .wait("skills.row.leaving-work")),
        .then("skill-details", pages: true, .tap("skills.row.send-the-shopping-list"), .wait("skill.detail.name")),
        .then("skill-delete", .tap("skill.detail.delete"), .waitName("Delete this skill?")),
        .start("skill-values", with: [examples], .tab("Skills"), .tap("skills.row.send-the-shopping-list"), .tap("skill.detail.run"), .wait("skill.args.title")),
        .start("skill-editor", pages: true, .tab("Skills"), .tap("skills.new"), .wait("skill.edit.name")),
        .start("skill-editor-question", with: ["-jarvis-seed-remote-device", "-jarvis-remote-starts", slow], .tab("Skills"), .tap("skills.new"),
               .tap("qa.remoteStarts"), .ready("confirm.approve")),
        .then("skill-editor-while-running", .tap("confirm.approve"), .wait("run.bar.stop")),
        .start("skill-editor-error", .tab("Skills"), .tap("skills.new"), .bar("Save"), .wait("skill.edit.error.name")),
    ]

    static let workflows: [GalleryScreen] = [
        .start("workflows-none", .tab("Workflows"), .wait("workflows.empty")),
        // (One card says that its last time passed without a run.)
        .start("workflows", with: [examples], pages: true, .tab("Workflows"), .wait("workflows.missed.morning-note")),
        .then("workflow-details", pages: true, .tap("workflows.row.goodnight"), .wait("workflow.detail.name")),
        .then("workflow-question", .tap("workflow.detail.run"), .ready("yesno.yes")),
        .then("workflow-approval", .tap("yesno.yes"), .ready("confirm.approve")),
        .then("workflow-done", pages: true, .tap("confirm.approve"), .wait("workflow.run.status")),
        .start("workflow-starts-soon", with: [examples, "-jarvis-starts-soon", slow], .tab("Workflows"), .tap("workflows.row.goodnight"), .tap("workflow.detail.run"),
               .tap("yesno.yes"), .wait("run.startsSoon")),
        .start("workflow-locked", with: [examples, "-jarvis-demo-locked"], .tab("Workflows"), .tap("workflows.row.goodnight"), .tap("workflow.detail.run"),
               .tap("yesno.yes"), .wait("run.lock.title")),
        .start("workflow-long-question", with: [longTexts], .tab("Workflows"), .tapFirst("workflows.row."), .tap("workflow.detail.run"), .ready("yesno.yes")),
        .then("workflow-long-notification", pages: true, .tap("yesno.yes"), .wait("workflow.run.status")),
        .start("workflow-warning", with: [examples], pages: true, .tab("Workflows"), .tap("workflows.row.weekly-review"), .wait("workflow.detail.warnings")),
    ]

    static let workflowEditor: [GalleryScreen] = [
        .start("workflow-editor", pages: true, .tab("Workflows"), .tap("workflows.new"), .wait("workflow.edit.name")),
        .start("workflow-editor-error", .tab("Workflows"), .tap("workflows.new"), .bar("Save"), .wait("workflow.edit.error.name")),
        .start("workflow-editor-schedule", .tab("Workflows"), .tap("workflows.new"), .tap("workflow.edit.trigger.schedule"), .wait("workflow.edit.time")),
        .start("workflow-editor-steps", with: [examples], pages: true, .tab("Workflows"), .tap("workflows.row.goodnight"), .bar("Edit"), .wait("workflow.edit.name")),
    ]

    static let apps: [GalleryScreen] = [
        .start("apps", pages: true, .tab("Apps"), .wait("apps.title")),
        .start("apps-details", .tab("Apps"), .tap("apps.row.com.apple.MobileSMS"), .wait("apps.trust.com.apple.MobileSMS")),
        .then("apps-denied", .tap("apps.row.com.apple.Passbook"), .wait("apps.waysDetail.com.apple.Passbook")),
        .start("apps-search", .tab("Apps"), .type("mail", into: "apps.search"), .show("apps.searchResult.com.google.Gmail")),
        .then("apps-search-nothing", .type("xyz", into: "apps.search"), .show("apps.searchNothing")),
        .start("apps-endpoints", .tab("Apps"), .tap("apps.endpointsToggle"), .wait("apps.runnerURL")),
    ]

    static let control: [GalleryScreen] = [
        .start("control", pages: true, .tab("Control"), .wait("control.title")),
        .start("control-voice-on", with: ["-jarvis-voice-scripted-long"], .tab("Control"), .turnOn("voice.wakeWord"), .show("voice.listenInBackground")),
        .start("control-refused", with: ["-jarvis-owner-refuses"], .tab("Control"), .tapSwitch("rules.firstUse"), .wait("settings.refused")),
        .start("approval-not-confirmed", with: ["-jarvis-owner-refuses"], .tab("Control"), .turnOn("rules.ownerCheck"), .tab("Ask"), .tap("ask.suggestion.1"),
               .tap("confirm.approve"), .waitText("confirm.category", contains: "Delete"), .tap("confirm.approve"), .wait("confirm.refused")),
        .start("control-owner-check", .tab("Control"), .turnOn("rules.ownerCheck"), .show("rules.ownerCheck.footnote")),
        .start("control-not-saved", with: ["-jarvis-seed-unreadable-rules"], .tab("Control"), .tapSwitch("rules.firstUse"), .show("rules.unsaved")),
        .start("about", .tab("Control"), .tap("control.about"), .wait("about.title")),
        .then("about-licence", .tap("about.part.aead"), .wait("about.licence.text")),
    ]

    /// Playground: the short test over simulated parts, and there is no runner.
    static let phoneTest: [GalleryScreen] = [
        .start("phone-test", pages: true, .tab("Control"), .tap("control.phoneTest"), .wait("phoneTest.title")),
        .then("phone-test-runner", pages: true, .tap("phoneTest.start"), .waitText("phoneTest.instruction.title", contains: "runner")),
        .then("phone-test-home-screen", .tap("phoneTest.leaveOut"), .waitText("phoneTest.instruction.title", contains: "Home Screen")),
        .then("phone-test-done", pages: true, .tap("phoneTest.leaveOut"), .wait("phoneTest.done.title")),
    ]

    static let connections: [GalleryScreen] = [
        .start("connections", pages: true, .tab("Control"), .tap("control.connections"), .wait("connections.title")),
        .start("connections-refused", .tab("Control"), .tap("control.connections"), .show("connections.contacts"), .tapSwitch("connections.contacts"),
               .show("connections.contacts.settings")),
        .start("connections-used", with: ["-jarvis-seed-connections"], pages: true, .tab("Control"), .tap("control.connections"), .wait("connections.reminders.notice")),
        .then("shortcut-editor", pages: true, .tap("connections.shortcut.1"), .wait("shortcut.edit.name")),
        .then("shortcut-remove", .tap("shortcut.edit.remove"), .waitName("Take it off the list?")),
        .start("shortcut-new", .tab("Control"), .tap("control.connections"), .tap("connections.addShortcut"), .bar("Save"), .wait("shortcut.edit.error")),
        .then("shortcut-tried", .type("Log water", into: "shortcut.edit.name"), .tap("shortcut.test"), .show("shortcut.test.result")),
        .start("shortcut-refused", with: ["-jarvis-owner-refuses"], .tab("Control"), .tap("control.connections"), .tap("connections.addShortcut"),
               .type("Log water", into: "shortcut.edit.name"), .bar("Save"), .wait("settings.refused")),
    ]

    private static let model = "test-model-one"

    static let models: [GalleryScreen] = [
        .start("model", pages: true, .tab("Control"), .tap("control.model"), .wait("model.title")),
        .start("model-server", .tab("Control"), .tap("control.model"), .tap("model.server.toggle"), .show("model.server.use")),
        .start("model-downloading", with: [slow], .tab("Control"), .tap("control.model"), .tap("model.download.\(model)"), .show("model.pause.\(model)")),
        .then("model-paused", .tap("model.pause.\(model)"), .waitText("model.state.\(model)", contains: "Paused")),
        .start("model-installed", pages: true, .tab("Control"), .tap("control.model"), .tap("model.download.\(model)"), .wait("model.chosen.\(model)")),
        .then("model-tried", .tap("model.try"), .show("model.try.result")),
        .then("model-delete", .tap("model.delete.\(model)"), .waitName("Delete Test model one?")),
        .start("model-mobile-data", with: ["-jarvis-model-mobile-data"], .tab("Control"), .tap("control.model"), .tap("model.download.\(model)"), .waitName("Use mobile data?")),
        .start("model-too-large", with: ["-jarvis-model-little-memory"], .tab("Control"), .tap("control.model"), .show("model.obstacle.\(model)")),
        .start("ask-no-model", with: ["-jarvis-model-needed"], .tap("ask.suggestion.0"), .wait("ask.setupError")),
    ]

    private static let handedOver = "-jarvis-open-backup"
    /// `ExampleBackup.passphrase`.
    private static let passphrase = "four plain words"

    static let backup: [GalleryScreen] = [
        .start("backup", with: [examples], pages: true, .tab("Control"), .tap("control.backup"), .wait("backup.contents")),
        .then("backup-weak-passphrase", .type("12345678901", into: "backup.passphrase"), .wait("backup.hint")),
        .start("backup-no-passphrase", with: [examples], .tab("Control"), .tap("control.backup"), .tap("backup.open"), .waitName("Without a passphrase?")),
        // Return leads from field to field and makes the file: a small screen has no room for the
        // button above the keyboard.
        .start("backup-ready", with: [examples], .tab("Control"), .tap("control.backup"), .type(passphrase + "\n", into: "backup.passphrase"),
               .type(passphrase + "\n", into: "backup.again"), .wait("backup.ready")),
        .start("restore-passphrase", with: [handedOver], .wait("restore.passphrase")),
        .then("restore-wrong-passphrase", .type("three plain words", into: "restore.passphrase"), .tap("restore.unlock"), .wait("restore.error")),
        .start("restore-preview", with: [handedOver], pages: true, .type(passphrase + "\n", into: "restore.passphrase"), .wait("restore.made")),
        .then("restore-list", .tap("restore.list.workflows"), .show("restore.workflows.0")),
        .then("restore-done", pages: true, .tap("restore.restore"), .wait("restore.done")),
        .then("restore-switch-on", .tapSwitch("restore.on.leaving-work"), .wait("fileWords.title")),
        .start("restore-damaged", with: ["-jarvis-open-damaged-backup"], .wait("restore.ended")),
    ]

    static let remote: [GalleryScreen] = [
        .start("remote-off", .tab("Control"), .tap("control.remote"), .wait("remote.title")),
        .then("remote-on", pages: true, .turnOn("remote.enabled"), .wait("remote.pair")),
        .then("remote-pairing", .tap("remote.pair"), .wait("remote.pair.code")),
        .start("remote-device", with: ["-jarvis-seed-remote-device"], pages: true, .tab("Control"), .tap("control.remote"), .wait("remote.device.0")),
        .then("remote-audit", .tap("remote.audit"), .wait("remote.audit.title")),
        .start("ask-device-news", with: ["-jarvis-seed-remote-device"], .wait("ask.deviceNews.open")),
    ]

    static let controller: [GalleryScreen] = [
        .start("controller-pair", with: [examples], pages: true, .tab("Control"), .tap("control.remote"), .tap("remote.controlAnother"), .wait("controller.title")),
        .then("controller-waiting", .tap("controller.qa.pairHere"), .wait("controller.confirmCheck")),
        .then("remote-confirm-device", .back, .show("remote.pending.0.confirm")),
        .then("controller-numbers", .tap("remote.pending.0.confirm"), .wait("remote.device.0"), .tap("remote.controlAnother"), .show("controller.checkMatched")),
        .then("controller-connected", pages: true, .tap("controller.checkMatched"), .gone("controller.check"), .wait("controller.skill.send-the-shopping-list")),
        .then("controller-skill-values", .tap("controller.skill.send-the-shopping-list"), .wait("controller.form.title")),
        // The other phone's Remote control goes off: after two tries its new address is asked for.
        .then("controller-not-found", pages: true, .tap("controller.form.cancel"), .gone("controller.form.title"), .back, .turnOff("remote.enabled"), .tap("remote.controlAnother"), .wait("controller.newAddress")),
    ]

    /// No simulator has a camera: what it would show stays black.
    static let pairingByCamera: [GalleryScreen] = [
        .start("controller-scan", with: ["-jarvis-camera", "looking"], .tab("Control"), .tap("control.remote"), .tap("remote.controlAnother"),
               .tap("controller.found.0"), .wait("controller.scan.note")),
        .then("controller-scan-stranger", .tap("controller.scan.qa.other"), .wait("controller.scan.stranger")),
        .start("controller-scan-refused", with: ["-jarvis-camera", "denied"], .tab("Control"), .tap("control.remote"), .tap("remote.controlAnother"),
               .tap("controller.found.0"), .wait("controller.scan.settings")),
    ]

    static let activityAndAway: [GalleryScreen] = [
        .start("activity-none", .tap("ask.history"), .wait("activity.empty")),
        .start("activity", with: [examples], pages: true, .tap("ask.history"), .wait("activity.title")),
        .then("activity-answer", .tap("activity.row.example-7"), .wait("activity.record.line.0")),
        .then("activity-steps", pages: true, .back, .tap("activity.row.example-3"), .wait("activity.record.line.0")),
        .start("activity-learned", .tap("ask.suggestion.0"), .tap("confirm.approve"), .wait("run.status"), .tap("run.newTask"), .tap("ask.history"), .wait("activity.flows")),
        .then("activity-save-as-skill", .tapFirst("activity.promote."), .waitName("Save as a skill")),
        .start("learned-tasks", .tap("ask.suggestion.0"), .tap("confirm.approve"), .wait("run.status"), .tap("run.newTask"), .tap("ask.history"),
               .tap("activity.flows.list"), .tap("learned.task.0"), .wait("learned.task.0.steps")),
        .then("learned-task-forget", .tap("learned.task.0.forget"), .waitName("Forget \u{201C}Turn off Wi-Fi\u{201D}?")),
        .start("away-explained", pages: true, .tap("ask.away"), .wait("away.explain.title")),
        .then("away", .tap("away.acknowledge"), .wait("away.screen")),
    ]

    static let firstRun: [GalleryScreen] = [
        .start("first-run-welcome", with: setup("fresh") + [firstRunFlag], pages: true, .wait("firstRun.title")),
        .then("first-run-runner", pages: true, .tap("firstRun.next"), .wait("setup.state.runner")),
        .then("first-run-model", pages: true, .tap("firstRun.skip"), .wait("setup.row.model")),
        .then("first-run-try-missing", pages: true, .tap("firstRun.skip"), .wait("firstRun.missing")),
        .start("first-run-runner-ready", with: [firstRunFlag], .tap("firstRun.next"), .waitText("setup.state.runner", contains: "running")),
        .then("first-run-try", pages: true, .tap("firstRun.next"), .waitText("firstRun.step", contains: "3"), .tap("firstRun.next"), .wait("firstRun.tryIt")),
        .then("first-run-worked", pages: true, .tap("firstRun.tryIt"), .tap("confirm.approve"), .wait("run.status"), .tap("run.newTask"), .wait("firstRun.result")),
    ]

    static let setupNotices: [GalleryScreen] = [
        .start("ask-not-ready", with: setup("fresh"), .wait("ask.setup.text")),
        .then("ask-task-refused", .tap("ask.suggestion.0"), .waitText("ask.setup.text", contains: "did not start")),
        .start("ask-downloading", with: setup("downloading"), .wait("ask.setup.text")),
        .start("ask-no-notifications", with: setup("quiet"), .wait("ask.setup.text")),
        .start("ask-ending", with: setup("ending"), .wait("ask.setup.text")),
        .then("setup-installation", pages: true, .tap("ask.setup.fix"), .wait("setup.guide.title")),
    ]

    static let setupPages: [GalleryScreen] = [
        .start("setup-ready", pages: true, .tab("Control"), .tap("control.setup"), .wait("setup.title")),
        .start("setup-missing", with: setup("states-1"), pages: true, .tab("Control"), .tap("control.setup"), .wait("setup.title")),
        .start("setup-runner", with: setup("states-1"), pages: true, .tab("Control"), .tap("control.setup"), .tap("setup.fix.runner"), .wait("setup.guide.title")),
        .then("setup-room", pages: true, .tap("setup.page.done"), .gone("setup.guide.title"), .tap("setup.fix.room"), .wait("setup.guide.title")),
        .then("setup-model", .tap("setup.page.done"), .gone("setup.guide.title"), .tap("setup.fix.model"), .wait("model.title")),
        .then("setup-calls", .tap("setup.page.done"), .gone("model.title"), .tap("setup.fix.calls"), .wait("setup.guide.title")),
        .then("setup-away", pages: true, .tap("setup.page.done"), .gone("setup.guide.title"), .tap("setup.fix.away"), .wait("setup.away.title")),
        .start("setup-runner-again", with: setup("states-3"), pages: true, .tab("Control"), .tap("control.setup"), .tap("setup.fix.runner"), .wait("setup.guide.title")),
        .start("setup-runner-updated", with: setup("states-11"), pages: true, .tab("Control"), .tap("control.setup"), .tap("setup.fix.runner"), .wait("setup.guide.title")),
    ]

    /// What the smallest iPhone pictures too (`ScreenGallerySmallUITests`), by name.
    static let onSmallPhone: Set<String> = [
        "ask", "ask-heard", "run-done", "approval-delete", "approval-long", "question-typing", "skill-details", "workflow-details", "workflow-editor-steps",
        "apps-details", "control", "connections-used", "backup-ready", "restore-preview", "restore-done", "controller-pair", "activity", "away-explained",
        "control-refused", "ask-device-news",
    ]

    /// Every list, in the order of the contact sheet.
    static let all: [GalleryScreen] = firstRun + setupNotices + setupPages + ask + run + questions + skills + workflows + workflowEditor + apps + control
        + phoneTest + connections + models + backup + remote + controller + pairingByCamera + activityAndAway
}
