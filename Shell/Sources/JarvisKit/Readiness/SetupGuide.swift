import Foundation

/// A page that explains how to fix something outside Jarvis: what to do, one action per line,
/// and what it means. The steps are those of docs/INSTALL.md.
public struct SetupGuide: Sendable, Equatable {
    public struct Step: Sendable, Equatable {
        public var text: SetupText
        /// Who asks, what to expect, or what the step means for the phone's protection.
        public var note: SetupText?
        /// A command for the Mac, to be copied as it is.
        public var command: SetupText?
        /// The button that does it, where it is something in Jarvis.
        public var action: SetupAction?

        public init(_ text: SetupText, note: SetupText? = nil, command: SetupText? = nil, action: SetupAction? = nil) {
            self.text = text
            self.note = note
            self.command = command
            self.action = action
        }
    }

    public struct Part: Sendable, Equatable {
        public var title: SetupText?
        public var steps: [Step]
        /// Things to do in this order (numbered), or facts to know.
        public var isOrdered: Bool

        init(_ title: SetupText? = nil, ordered: Bool = true, steps: [Step]) {
            self.title = title
            self.steps = steps
            isOrdered = ordered
        }
    }

    public var title: SetupText
    public var intro: SetupText
    public var parts: [Part]

    /// The guide on `page`; `nil` for a page that is a screen of its own.
    public static func on(_ page: SetupPage) -> SetupGuide? {
        switch page {
        case .runnerFirst: runnerFirst
        case .runner: runner
        case .runnerAgain: runnerAgain
        case .runnerBusy: runnerBusy
        case .runnerUpdated: runnerUpdated
        case .room: room
        case .installation: installation
        case .calls: calls
        default: nil
        }
    }

    static let all: [SetupGuide] = [runnerFirst, runner, runnerAgain, runnerBusy, runnerUpdated, room, installation, calls]

    private static let whatTheRunnerIs: SetupText =
        "The runner is the second app you installed with Jarvis. iOS lets no app tap in other apps, so the runner does it for Jarvis. It has to be started once after every restart of this iPhone: until then no task runs, also none that has its time."

    /// The first start after the installation: what keeps a runner from starting is out of the
    /// way before it is tried.
    public static let runnerFirst = SetupGuide(
        title: "Start the runner",
        intro: whatTheRunnerIs,
        parts: [
            Part("Once, before the first start", steps: [allowAutomation, closeMirroring]),
            Part("Then start it", steps: [open] + whileItStarts + [leaveItOpen]),
            Part("If it opens and closes again", steps: startItOnceMore + developerFiles),
            Part("If Jarvis does not open", steps: closeAndOpen),
            whileItWorks,
        ]
    )

    public static let runner = SetupGuide(
        title: "Start the runner",
        intro: whatTheRunnerIs,
        parts: [
            Part(steps: [open] + whileItStarts + [leaveItOpen]),
            Part("If it opens and closes again", steps: startItOnceMore + [allowAutomation, closeMirroring] + developerFiles),
            Part("If Jarvis does not open", steps: closeAndOpen),
            Part("If iOS says that it is no longer available", steps: [
                Step("Renew Jarvis and the runner.", note: "The seven days of the installation are over. The line Installation in Setup shows how."),
            ]),
            whileItWorks,
        ]
    )

    /// For a runner that is still open and cannot be used: opening an app that runs only shows
    /// it, so it has to be closed first.
    public static let runnerAgain = SetupGuide(
        title: "Start the runner again",
        intro: "The runner is open, but Jarvis cannot use it. That happens when you hold both volume buttons, and sometimes by itself. Closing the runner and opening it again puts it right.",
        parts: [
            Part(steps: closeAndOpen + whileItStarts + [leaveItOpen]),
            Part("If this comes back", steps: [
                allowAutomation,
                Step("If that does not help, install both apps again.", note: "The line Installation in Setup shows how."),
            ]),
            whileItWorks,
        ]
    )

    public static let runnerBusy = SetupGuide(
        title: "Free the runner",
        intro: "Another app on this iPhone connects to the runner again and again. It gets nothing from the runner, but Jarvis has to wait. Jarvis goes on trying by itself.",
        parts: [
            Part(steps: [
                openSwitcher,
                Step("Close every app you do not know.", note: "Leave JarvisRunner-Runner open."),
                Step("Come back to Jarvis.", note: "The line in Setup changes by itself."),
            ]),
        ]
    )

    /// What costs nothing comes first: an update restarts the iPhone, and after a restart the
    /// runner has to be opened anyway.
    public static let runnerUpdated = SetupGuide(
        title: "Get the runner back",
        intro: "iOS was updated, and the runner has not answered since. An update removes the developer files that the runner needs. Your computer puts them back; if that does not help, both apps have to be installed again.",
        parts: [
            Part("First open it again", steps: closeAndOpen + whileItStarts + [leaveItOpen]),
            Part("If it closes again, and you installed Jarvis from a Mac", steps: [
                Step("Update Xcode on the Mac.", note: "In the App Store there. An older Xcode does not know the new iOS."),
                connect,
                Step("Run this line there in Terminal.", note: "It starts the runner as well.",
                     command: "~/PhoneOs/Shell/scripts/install-on-iphone.sh --start"),
            ]),
            Part("If it closes again, and you installed it with iloader", steps: [
                connect,
                Step("Run this line on the computer.",
                     note: "In Terminal, on Windows in PowerShell. In the first week after an update there may be no files for the new iOS yet: then try again later.",
                     command: "pymobiledevice3 mounter auto-mount"),
                Step("Open the runner again."),
            ]),
            Part("If that does not help", steps: [
                Step("Install Jarvis and the runner again.", note: "With the same Apple ID your settings, skills and history stay.",
                     action: SetupAction("Show how", .page(.installation))),
            ]),
        ]
    )

    public static let room = SetupGuide(
        title: "Make room for the model",
        intro: "The model is one file of 2 to 3 GB. It stays on this iPhone, so Jarvis works without the internet.",
        parts: [
            Part(steps: [
                Step("Open the Settings app."),
                Step("Tap General, then iPhone Storage."),
                Step("Delete what you no longer need.", note: "iOS lists first what takes the most room."),
                Step("Come back to Jarvis.", note: "The line in Setup changes by itself."),
            ]),
        ]
    )

    public static let calls = SetupGuide(
        title: "Show calls as a banner",
        intro: "A call that fills the screen takes it from Jarvis in the middle of a task, and iOS may then stop Jarvis behind other apps. A banner leaves both alone until you answer it.",
        parts: [
            Part(steps: [
                Step("Open the Settings app."),
                Step("Tap Apps, then Phone."),
                Step("Tap Incoming Calls, then Banner."),
                Step("Come back to Jarvis and tap the button below.", note: "Jarvis cannot see this setting, so it goes by what you say."),
            ]),
        ]
    )

    public static let installation = SetupGuide(
        title: "Renew Jarvis",
        intro: "You signed Jarvis yourself with an Apple ID. With a free one it runs for seven days; then iOS opens neither Jarvis nor the runner until you renew them. Use the same Apple ID again: then your settings, skills and history stay. Renewing also helps when Jarvis and the runner are from different versions.",
        parts: [
            Part("Before you renew", steps: [
                Step("Make a backup.",
                     note: "Apple blocks some free Apple IDs without giving a reason. Once this Jarvis no longer opens, nothing can be taken out of it any more.",
                     action: backup),
            ]),
            Part("If you installed it from a Mac", steps: [
                connectOnline,
                Step("On the Mac, run this line in Terminal.", note: "When it stops, it says why and what to do.",
                     command: "~/PhoneOs/Shell/scripts/install-on-iphone.sh --refresh"),
            ] + whileItStarts),
            Part("If you installed it with iloader", steps: [
                connectOnline,
                Step("Install Jarvis-unsigned.ipa again with iloader."),
                Step("Install JarvisRunner-unsigned.ipa again with iloader.", note: "Both files have to come from the same download."),
                open,
            ] + whileItStarts),
            Part("With another Apple ID", steps: [
                Step("First make a backup in this Jarvis.", note: BackupText.beforeNewAccount, action: backup),
                Step("Save the file in Files or on a computer."),
                Step("Delete Jarvis and the runner from this iPhone.",
                     note: "iOS allows three apps signed with a free Apple ID, so the old two have to go first. What is not in the backup is gone then."),
                Step("Install both with the new Apple ID.",
                     note: "You need one when your computer says “Profile is banned”: Apple has then blocked the Apple ID you signed with."),
                Step("In the new Jarvis tap Restore a backup on the first page, and choose the file."),
            ]),
            Part("What is different on this iPhone since you installed Jarvis", ordered: false, steps: [
                Step("Developer Mode is on.",
                     note: "iOS runs an app you signed yourself only with it. It makes this iPhone less protected: apps that Apple has not checked can run on it, and a computer you trust can control it. When you no longer use Jarvis, switch it off in Settings, Privacy & Security, Developer Mode."),
                Step("The Apple ID you signed with is trusted as a developer.",
                     note: "Any app signed with it can run here. It stands in Settings, General, VPN & Device Management."),
            ]),
        ]
    )

    // MARK: - What several guides share

    private static let backup = SetupAction("Open Backup", .page(.backup))

    private static let connect = Step("Connect this iPhone to the computer and unlock it.")

    private static let connectOnline = Step(
        "Connect this iPhone to the computer and unlock it.", note: "It has to be online: iOS checks the new signature with Apple.")

    private static let open = Step("Open the app JarvisRunner-Runner on your Home Screen.")

    private static let openSwitcher = Step("Open the app switcher.", note: "Swipe up from the bottom edge and hold until you see the open apps.")

    private static let closeAndOpen = [
        openSwitcher,
        Step("Swipe JarvisRunner-Runner up to close it."),
        Step("Open it again on your Home Screen."),
    ]

    private static let enterPasscode = Step(
        "If this iPhone asks for your passcode, enter it there within a minute.",
        note: "iOS asks, not Jarvis: it allows the runner to see the screen and to tap. Jarvis never asks for your passcode and never sees it.")

    /// From the runner's start until Jarvis is in front again.
    private static let whileItStarts = [
        enterPasscode,
        Step("Wait until Jarvis opens by itself.", note: "If the runner stays in front, go to the Home Screen and wait half a minute."),
    ]

    private static let leaveItOpen = Step("Leave the runner open in the background.", note: "Closing it in the app switcher stops it.")

    /// iOS ends a start that waits for a passcode nobody enters.
    private static let startItOnceMore = [
        Step("Open the runner once more, and look at this iPhone for a minute."), enterPasscode,
    ]

    private static let developerFiles = [
        Step("If it still closes, connect this iPhone to your computer and unlock it.",
             note: "An update of iOS removes the developer files that the runner needs, and before iOS 26.4 every restart did; the computer puts them back."),
        Step("If you installed Jarvis from a Mac, run this line there in Terminal.", note: "It starts the runner as well.",
             command: "~/PhoneOs/Shell/scripts/install-on-iphone.sh --start"),
        Step("If you installed it with iloader, run this line on the computer.", note: "In Terminal, on Windows in PowerShell.",
             command: "pymobiledevice3 mounter auto-mount"),
        Step("Open the runner again."),
    ]

    /// It takes over iOS's question for the passcode.
    private static let closeMirroring = Step("Close iPhone Mirroring on your Mac, if it is open.")

    private static let allowAutomation = Step(
        "In the Settings app, under Developer, switch on Enable UI Automation.",
        note: "It lets apps you signed yourself, like the runner, and a computer you trust see and tap on this iPhone. When you no longer use Jarvis, switch it off there.")

    private static let whileItWorks = Part("While the runner works", ordered: false, steps: [
        Step("iOS shows “Automation Running” on the screen."),
        Step("Holding both volume buttons stops the runner at any time."),
    ])
}

/// The words of the first run.
public enum FirstRunCopy {
    /// What a page is about, before its lines.
    public struct Page: Sendable, Equatable {
        public var title: SetupText
        public var intro: SetupText
    }

    public static func page(_ step: SetupProgress.Step) -> Page {
        switch step {
        case .welcome:
            Page(title: "Jarvis works your iPhone for you",
                 intro: "Say in your own words what you want. Jarvis reads the screen, taps and types. You can watch it, and stop it at any time.")
        case .runner:
            Page(title: "Get the runner going",
                 intro: "iOS lets no app tap in other apps. The runner, the second app you installed with Jarvis, does it for Jarvis. Start it once now, and once after every restart of this iPhone.")
        case .model:
            Page(title: "Get a model",
                 intro: "The model does the thinking. It is a download of 2 to 3 GB, best over Wi-Fi. After that it works on this iPhone, without the internet.")
        case .tryIt:
            Page(title: "Try it",
                 intro: "A first task that is harmless on any iPhone: Jarvis opens Settings and reads which iOS you have. It changes nothing.")
        }
    }

    public static let neverTitle: SetupText = "What it never does"
    public static let never: [SetupText] = [
        "Type a password, a passcode or a card number.",
        "Send your screen, your words or your voice anywhere you have not connected yourself.",
        "Unlock this iPhone. Only you can.",
    ]
    public static let asksTitle: SetupText = "What it asks you first"
    public static let asks: [SetupText] = [
        "Paying, buying, sending, deleting and posting.",
        "Working in an app for the first time.",
    ]

    public static let tryItTitle: SetupText = "What you will see"
    public static let tryIt: [SetupText] = [
        "Jarvis asks whether it may work in Settings. Tap Approve.",
        "Settings opens, and its pages open by themselves: that is Jarvis tapping.",
        "Leave the screen alone meanwhile, or you and Jarvis get in each other's way.",
        "Jarvis comes back with the answer. If it does not, open it: it says why, and there you can watch every step again.",
    ]
}
