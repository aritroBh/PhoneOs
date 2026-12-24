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

        public init(_ text: SetupText, note: SetupText? = nil, command: SetupText? = nil) {
            self.text = text
            self.note = note
            self.command = command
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
        case .runner: runner
        case .room: room
        case .installation: installation
        default: nil
        }
    }

    static let all: [SetupGuide] = [runner, room, installation]

    public static let runner = SetupGuide(
        title: "Start the runner",
        intro: "The runner is the second app you installed with Jarvis. iOS lets no app tap in other apps, so the runner does it for Jarvis. It has to be started once after every restart of this iPhone.",
        parts: [
            Part(steps: [
                Step("Open the app JarvisRunner-Runner on your Home Screen."),
                Step("If this iPhone asks for your passcode, enter it there within a minute.",
                     note: "iOS asks, not Jarvis: it allows the runner to see the screen and to tap. Jarvis never asks for your passcode and never sees it."),
                Step("Wait until Jarvis opens by itself.", note: "If the runner stays in front, go to the Home Screen and wait half a minute."),
                Step("Leave the runner open in the background.", note: "Closing it in the app switcher stops it."),
            ]),
            Part("If it opens and closes again", steps: [
                Step("Connect this iPhone to your Mac and unlock it.",
                     note: "A restart usually removes the developer files that the runner needs; the Mac puts them back."),
                Step("On the Mac, in the folder of Jarvis, run this command.", command: "Shell/scripts/install-on-iphone.sh --start"),
            ]),
            Part("If iOS says that it is no longer available", steps: [
                Step("Renew Jarvis and the runner.", note: "The seven days of the installation are over. The line Installation in Setup shows how."),
            ]),
            Part("While the runner works", ordered: false, steps: [
                Step("iOS shows “Automation Running” on the screen."),
                Step("Holding both volume buttons stops the runner at any time."),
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

    public static let installation = SetupGuide(
        title: "Renew Jarvis",
        intro: "You signed Jarvis yourself with a free Apple ID. Apple lets such an app run for seven days; then iOS opens neither Jarvis nor the runner until you renew them. Renew them with the same Apple ID: then your settings, skills and history stay.",
        parts: [
            Part("From your Mac", steps: [
                Step("Connect this iPhone to the Mac and unlock it.", note: "It has to be online: iOS checks the new signature with Apple."),
                Step("On the Mac, in the folder of Jarvis, run this command.", command: "Shell/scripts/install-on-iphone.sh --refresh"),
                Step("Look at the runner's line in Setup, and start the runner if it is not running."),
            ]),
            Part("With SideStore", steps: [
                Step("Switch on the VPN that SideStore uses."),
                Step("Open SideStore and refresh all apps.",
                     note: "Signed this way with a free Apple ID, Jarvis gets less memory from iOS, and only small models run."),
            ]),
            Part("If Jarvis and the runner are from different versions", steps: [
                Step("Connect this iPhone to the Mac and unlock it."),
                Step("On the Mac, in the folder of Jarvis, run this command.", command: "Shell/scripts/install-on-iphone.sh"),
            ]),
            Part("With another Apple ID", steps: [
                Step("First make a backup in this Jarvis: tap Control, then Backup.", note: BackupText.beforeNewAccount),
                Step("Save the file in Files or on a computer."),
                Step("Install Jarvis and the runner with the new Apple ID."),
                Step("In the new Jarvis tap Control, Backup, Restore a backup, and choose the file."),
            ]),
            Part("What is different on this iPhone since you installed Jarvis", ordered: false, steps: [
                Step("Developer Mode is on.",
                     note: "iOS runs an app you signed yourself only with it. It makes this iPhone less protected: apps that Apple has not checked can run on it, and a computer you trust can control it. When you no longer use Jarvis, switch it off in Settings, Privacy & Security, Developer Mode."),
                Step("The Apple ID you signed with is trusted as a developer.",
                     note: "Any app signed with it can run here. It stands in Settings, General, VPN & Device Management."),
            ]),
        ]
    )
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
        "Come back to Jarvis for the answer. There you can watch every step again.",
    ]
}
