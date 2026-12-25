import Foundation
import JarvisCore

/// What can go wrong on the controller, in the owner's words.
public enum RemoteControllerError: Error, Sendable, Equatable, CustomStringConvertible {
    /// Not connected to the phone now.
    case notConnected
    /// The phone has not allowed this device to do that (nothing was sent).
    case notAllowed(String)
    /// The code typed is not a pairing code (nothing was sent).
    case invalidCode(String)
    case invalidAddress(String)
    /// Already paired (forget the phone first) or a pairing is under way.
    case busy(String)
    /// The pairing could not be kept (the device's key store refused it).
    case store(String)
    case randomSource(String)
    case core(String)

    public var description: String {
        switch self {
        case .notConnected: "Not connected to the phone."
        case .notAllowed(let why): why
        case .invalidCode(let why): "That is not a pairing code (\(why)). It is 32 letters and digits, shown on the phone."
        case .invalidAddress(let why): why
        case .busy(let why): why
        case .store(let why): "The pairing could not be saved on this device (\(why))."
        case .randomSource(let why): "This device's random source failed (\(why)). Nothing was sent."
        case .core(let why): why
        }
    }
}

/// The controller's side of remote control: this device pairs with another phone that runs
/// Jarvis, starts and stops tasks there, follows their status and, where the phone allows
/// it, answers its questions and watches its Live view. Everything shown comes from what the
/// phone sent; the phone is the authority for every permission and refuses whatever it did
/// not allow. This model offers only what the phone said this device may do, and survives a
/// refusal (it is shown, never fatal).
///
/// - **States** (`State.phase`): not paired → pairing (the code shown on the phone: the
///   160-bit secret, single use, 5 minutes) → connecting → connected → disconnected (with a
///   reason; reconnects by itself with a bounded backoff, `ControllerReconnectPolicy`).
///   Right after pairing the device is **waiting for confirmation**
///   (`State.awaitingConfirmation`): the phone gives it nothing until its owner confirms
///   it there, after checking that the phone shows the same check string as this device
///   ("Confirm on the phone that it shows 123 456"). The check string stays with the
///   pairing (`State.pairingCheck`, across reconnects and relaunches) until the owner says
///   here that the numbers matched (`confirmCheckMatched()`): a `welcome` is not proof that
///   the phone's owner confirmed THIS device (a fake phone that saw the code can welcome it
///   at once while the real phone lists the fake's device as pending), so until then the
///   controller asks the owner to check what the phone showed. While connected the task is unknown
///   (the phone shares nothing about it), idle, running (possibly waiting for an answer or
///   an unlock), or ended with its outcome.
/// - **Where the phone is.** It is dialled where it was reached last. When that failed, it is
///   looked for by its announcement on the network, and only a phone whose mark this device
///   recognises is dialled (`RemoteDialer.find`): no other phone is contacted, so none learns
///   this device's id. The owner can also type a new address (`reconnect(at:)`). The handshake
///   proves the phone, so a changed address never needs a new pairing, and an address is kept
///   only once the phone was reached there.
/// - **A phone that says nothing** is not taken for connected (the core's limits,
///   `remoteHeartbeat()`): a ping goes out regularly and the connection counts as lost after a
///   few that brought no sign of life, or when the answer to a request does not come. It is
///   asked at once when Jarvis comes back to the front here (`cameToFront()`).
/// - **What this device asks for is confirmed or said not to be.** The phone answers in order,
///   so the answer to the ping sent with each request shows that it was read. A Stop is shown
///   as asked, then as confirmed or as not confirmed; a task the phone refused or did not
///   confirm comes back to the owner (`State.returnedTask`). Neither is sent again by itself:
///   the phone may have done it already, and the task could run twice.
/// - **What the phone offers to run** (its skills and workflows, `State.catalog`) comes with the
///   permission to start tasks. A skill that asks for values has a form (`State.form`), which
///   stays until the phone has begun it: when it does not, the values are still there, with
///   the reason.
/// - **How its own task ended** reaches this device also when it was away: the phone tells it
///   on the next connection, before the welcome, and again until it knows that it was heard.
///   Shown once.
/// - **What a permission showed goes with it**: the last progress, a question's words and its
///   buttons, the lines about them, the Live view's picture.
/// - **Reconnects** are bounded: the attempt count starts again only after a connection
///   stayed up for `healthyAfterMs`; a handshake that times out is "could not be reached",
///   never a refusal; refused handshakes ("this phone did not accept this device": removed
///   there, or paused after failed attempts, which a host on the network can cause) are
///   tried again every `notAcceptedRetryDelayMs`, a bounded number of times until the
///   owner's Reconnect. Nothing tells the owner to forget the phone on evidence a host on
///   the network could fake.
/// - **A question lives as long as its connection**: it is dropped whenever the
///   connection ends (the phone sends a pending question again after the next subscribe),
///   so a card from before a reconnect cannot be answered.
/// - **The phone's text is sanitised by the core client** (controls, bidi characters and
///   newlines removed, names 64 bytes, summaries 500 and screen text 4 000 characters), and
///   Approve is offered only when the phone says so AND the core says the category can be
///   approved remotely at all (`remotelyApprovable`).
/// - **Pairing is persisted** in the `SecretStore` (the app: the Keychain) under
///   `secretKey`: the core's credentials (the device key), the phone's name and address,
///   this device's name and, until it is confirmed, the check string. Never printed
///   (`description` is redacted), never anywhere else.
/// - **Live view**: `live` follows the phone's stream ("Watch the screen layout", off by
///   default on the phone) into its own `LiveViewModel`; the protocol does not tell a device
///   whether it may watch, so the owner asks (`startWatching`) and the phone answers with a
///   snapshot or a refusal. After a reconnect a stream that was on is asked for again, and
///   the phone answers with a snapshot (resync).
@MainActor
public final class RemoteControllerModel {
    public static let secretKey = "remote-controller"
    /// Why a pairing failed when the phone that was asked shows no code. Which of the two it is only
    /// the owner sees: most phones are called "iPhone", so another one is easily tapped, and then the
    /// code is still good.
    public static let codeOver = "That phone shows no pairing code now. If you still see one on the other phone, you tapped a different phone here. Otherwise its time has run out or it was used: tap Pair a device there for a new one."
    /// Status lines kept.
    public static let maxEntries = 100
    /// Messages kept in `received` (tests read them), and the most bytes of text they may
    /// hold together: a small, bounded tail, never a log.
    static let maxReceived = 256
    static let maxReceivedBytes = 256 * 1_024

    public enum Phase: Sendable, Equatable {
        case notPaired
        case pairing
        /// Opening a connection with the stored pairing; `attempt` 0 is the first.
        case connecting(attempt: Int)
        case connected
        case disconnected(Disconnect)
    }

    public struct Disconnect: Sendable, Equatable {
        public var reason: DisconnectReason
        /// The controller tries again by itself (after the policy's delay).
        public var retrying: Bool
        /// Attempts made since the connection was last up.
        public var attempts: Int
        /// The controller tries again by itself later, slowly (after the phone did not
        /// accept this device: `notAcceptedRetryDelayMs`).
        public var slowRetry: Bool = false
    }

    public enum DisconnectReason: Sendable, Equatable {
        /// The connection went (the phone closed it, Jarvis was closed there, the network).
        case connectionLost
        /// It stayed open, but the phone said nothing any more (it left the Wi-Fi, or iOS
        /// suspended Jarvis there).
        case silent
        /// Nothing answered at the address, or the handshake did not finish in time.
        case unreachable(String)
        /// iOS keeps Jarvis out of the local network on this device. Only the owner can change
        /// that, in Settings, so nothing is tried again before they are back from there.
        case networkRefused
        /// The phone closed the connection before the handshake finished, more than once.
        /// It was removed there, or the phone paused it after failed attempts (which any
        /// host on the network can cause), so this never says "removed": the controller
        /// tries again later by itself.
        case notAccepted
        /// The phone said, in an authenticated frame (`removed`), that its owner removed
        /// this device (or it was not confirmed in time). Only a party holding this
        /// device's key can say that, so it is the one case that sends the owner to pair
        /// again; nothing is retried by itself.
        case refused
        /// The saved pairing cannot be read by the core on this device.
        case pairingUnusable
        /// The retries were used up; the owner can try again.
        case gaveUp
        /// The owner disconnected.
        case byOwner

        public var text: String {
            switch self {
            case .connectionLost: "The connection to the phone was lost."
            case .silent: "The phone stopped answering."
            case .unreachable(let why): "The phone could not be reached: \(why)"
            case .networkRefused: LocalNetwork.refusedText
            case .notAccepted:
                "This phone did not accept this device (removed there, or paused after failed attempts). Trying again in a while; if the phone no longer lists this device, pair again."
            case .refused: "The phone's owner removed this device there. Forget the phone here and pair again."
            case .pairingUnusable: "The saved pairing cannot be used on this device. Forget the phone and pair again."
            case .gaveUp: "Could not reconnect. Make sure Jarvis is open on the phone, on the same Wi-Fi, with Remote control on."
            case .byOwner: "Disconnected."
            }
        }
    }

    public enum Activity: Sendable, Equatable {
        /// The phone shares nothing about its tasks with this device (or has not said yet).
        case unknown
        case idle
        case running
        case ended(Ended)
    }

    public struct Ended: Sendable, Equatable {
        public var status: OutcomeStatus
        /// The phone's summary: its own words with "See what Jarvis sees", a generic line
        /// otherwise.
        public var summary: String
    }

    /// The phone's pending question as it was sent to this device.
    public struct Question: Sendable, Equatable, Identifiable {
        public var requestId: UInt64
        public var category: RiskCategory
        /// Redacted; generic unless this device may see screen text or approve it.
        public var summary: String
        /// The phone said an answer from this device would be honoured. False for a
        /// question only the phone can answer (payment, purchase, credentials, account
        /// change, delete, unreadable controls, any phone-only question) or when this device
        /// may not approve: then it is answered on the phone.
        public var canApprove: Bool
        /// An answer from here is on its way, or the phone has it: there is nothing left to
        /// tap until the phone closes the question (or refuses the answer).
        public var isAnswered = false
        /// `summary` holds the question's own words (this device may see screen text, or
        /// answer it).
        var detailed = false
        public var id: UInt64 { requestId }
    }

    /// The last progress the phone sent (detail only with "See what Jarvis sees").
    public struct Progress: Sendable, Equatable {
        public var step: UInt32
        public var phase: JarvisCore.Phase
        public var app: String?
        public var lastAction: String?
        public var screenText: String?
        public var waitingForUnlock: Bool
        /// The phone sent only that a task runs or waits (no step, app or action).
        public var coarse: Bool { step == 0 && app == nil && lastAction == nil && screenText == nil }

        /// What is left of it without "See what Jarvis sees".
        var withoutDetail: Progress { Progress(step: 0, phase: phase, waitingForUnlock: waitingForUnlock) }
    }

    /// One line of the status timeline.
    public struct Entry: Sendable, Equatable, Identifiable {
        public enum Kind: Sendable, Equatable { case connection, task, progress, question, outcome, refusal }
        public var id: Int
        public var kind: Kind
        public var text: String
        /// What the line says once this device may no longer read the phone's own words; `nil`
        /// when it holds none.
        var general: String?
        /// A question this device could answer: "Approve for you" alone shows its words too.
        var approvable = false
    }

    /// What became of a Stop from this device.
    public enum Stop: Sendable, Equatable {
        /// Sent; the phone has not confirmed it.
        case asked
        /// The phone has it and ends the task.
        case confirmed
        /// The connection went before the phone confirmed it: the task may still be running.
        case notConfirmed
    }

    /// A task typed here that is the owner's to send again, and why.
    public struct ReturnedTask: Sendable, Equatable {
        public var text: String
        public var why: String
    }

    /// The skills and workflows the phone offers this device to run.
    public struct Catalog: Sendable, Equatable {
        public var skills: [CatalogEntry]
        public var workflows: [CatalogEntry]
        public var isEmpty: Bool { skills.isEmpty && workflows.isEmpty }
    }

    /// The values a skill of the phone asks for, while the owner fills them in. It is open until
    /// the phone has begun the skill, so what was typed is still there when that fails.
    public struct SkillForm: Sendable, Equatable, Identifiable {
        public var skill: CatalogEntry
        /// Why the skill has not started.
        public var problem: String?
        public var id: String { skill.id }
    }

    /// Everything the controller screen shows, as one value.
    public struct State: Sendable, Equatable {
        public var phase: Phase = .notPaired
        /// The phone's name as it sent it (absent while it shares nothing with this device).
        public var phoneName: String?
        public var address: RemotePhoneAddress?
        /// What the phone says this device may do (`nil` until it said).
        public var permissions: RemotePermissions?
        public var activity: Activity = .unknown
        public var progress: Progress?
        public var question: Question?
        public var entries: [Entry] = []
        /// A problem on this side (a code that is not one, an unreachable address).
        public var lastError: String?
        /// The phone's last refusal, in words.
        public var lastRefusal: String?
        public var live: RemoteLiveView.State = .idle
        /// The owner wants the Live view (asked again after a reconnect).
        public var watchWanted = false
        /// A task typed here is on its way: the phone has not said yet that it started.
        public var isSendingTask = false
        /// The last Stop from this device, until the task has ended.
        public var stop: Stop?
        /// A task typed here that the phone refused or did not confirm, until the owner has it
        /// back (`takeReturnedTask()`).
        public var returnedTask: ReturnedTask?
        /// What the phone offers to run, as it last said (`nil` until then, and for a device that
        /// may not start tasks).
        public var catalog: Catalog?
        /// Open while the owner fills in what a skill of the phone asks for.
        public var form: SkillForm?

        /// The state before anything happened (not paired). Public: the app keeps a copy
        /// (`AppModel.controllerState`) and starts from this one.
        public init() {}
        /// Set while the phone says this device waits for its owner's confirmation there:
        /// the check string this device derived at pairing ("123 456"), to compare with the
        /// one the phone shows beside this device. The phone gives it nothing until then.
        public var awaitingConfirmation: String?
        /// The name this device gave the phone at pairing.
        public var deviceName: String?

        /// The check string this device derived when it paired, kept with the pairing (also
        /// after the phone's `welcome`, across reconnects and relaunches) until the owner
        /// says on this device that the phone showed the same numbers
        /// (`RemoteControllerModel.confirmCheckMatched()`). `nil` for pairings made before
        /// the confirm step and once the owner said so.
        public var pairingCheck: String?

        /// The owner has not yet said on this device that the phone showed this device's
        /// check string: being let in by "the phone" proves nothing about which device its
        /// owner confirmed.
        public var checkUnverified: Bool { pairingCheck != nil }

        /// The line asking the owner to confirm on the phone.
        public var confirmationPrompt: String? {
            awaitingConfirmation.map { "Confirm on the phone that it shows \($0)" }
        }

        /// After the phone let this device in, while the owner has not said the numbers
        /// matched: what to check, and what to do if they did not (`nil` otherwise, and
        /// while the phone still waits for its owner's Confirm: `confirmationPrompt`).
        public var checkReminder: String? {
            guard awaitingConfirmation == nil, let check = pairingCheck, isPaired else { return nil }
            let lead = isConnected ? "Connected. " : ""
            return lead + "Check that the phone showed \(check) when you confirmed this device. "
                + "If it showed other numbers or none, remove this pairing on both devices."
        }

        public var isPaired: Bool {
            switch phase {
            case .notPaired, .pairing: false
            default: true
            }
        }

        public var isConnected: Bool { phase == .connected }

        /// The phone was tried twice and not reached: the owner is asked whether it is at
        /// another address now. (One failed try is common: a phone that wakes up.)
        public var offersNewAddress: Bool {
            switch phase {
            case .connecting(let attempt): return attempt > 1
            case .disconnected(let d):
                switch d.reason {
                case .byOwner, .refused, .pairingUnusable, .networkRefused: return false
                default: return d.attempts > 1 || !d.retrying
                }
            default: return false
            }
        }

        public var isBusy: Bool {
            if case .running = activity { return true }
            return false
        }

        /// The phone allows this device to start tasks, none runs and none is on its way.
        public var canStartTask: Bool { isConnected && permissions?.startTasks == true && !isBusy && !isSendingTask }
        /// There is something to stop: a task that runs, or one from this device that the phone
        /// has not begun yet (it first looks whether something is missing).
        public var hasTask: Bool { isBusy || isSendingTask }
        /// Stopping is allowed for every paired device; offered while there is a task, but not
        /// while the phone's answer to a Stop is awaited.
        public var canStop: Bool { isConnected && hasTask && stop != .asked }
        /// A Stop is on its way or being carried out.
        public var isStopping: Bool { hasTask && (stop == .asked || stop == .confirmed) }
        /// What to say about a Stop the phone did not confirm.
        public var stopNote: String? {
            stop == .notConfirmed ? "The phone did not confirm the Stop. The task may still be running there." : nil
        }
        /// The pending question can be answered here (the phone said so).
        public var canAnswer: Bool { isConnected && question?.canApprove == true && question?.isAnswered == false }
        public var canWatch: Bool {
            guard isConnected else { return false }
            switch live {
            case .watching, .starting: return false
            case .incompatible: return false
            default: return true
            }
        }

        /// What this phone does not share with this device, in words (`nil`: everything
        /// this screen shows).
        public var sharingNote: String? {
            guard let p = permissions else { return nil }
            if p == RemotePermissions(startTasks: false, seeProgress: false, seeScreenText: false, approve: false) {
                return "This phone shares nothing with this device. Its owner can allow more in Remote control on the phone."
            }
            if !p.seeProgress {
                return "This phone does not share its tasks with this device: only those you start here, and how they ended."
            }
            if !p.seeScreenText {
                return "This phone shares only that a task is running, when it waits, and how it ended."
            }
            return nil
        }

        /// Words for the connection and the task (the status line).
        public var statusTitle: String {
            switch phase {
            case .notPaired: return "Not paired"
            case .pairing: return "Pairing\u{2026}"
            case .connecting(let attempt): return attempt == 0 ? "Connecting\u{2026}" : "Reconnecting\u{2026}"
            case .disconnected(let d): return d.retrying ? "Reconnecting\u{2026}" : "Disconnected"
            case .connected: break
            }
            if awaitingConfirmation != nil { return "Waiting for confirmation on the phone" }
            if isStopping { return "Stopping\u{2026}" }
            if isSendingTask { return "Starting\u{2026}" }
            if question != nil { return "Waiting for an answer" }
            switch activity {
            case .unknown: return "Connected"
            case .idle: return "Idle"
            case .running: return progress?.waitingForUnlock == true ? "Waiting for the phone to be unlocked" : "Task running"
            case .ended(let e): return "Ended \u{00B7} \(Self.title(e.status))"
            }
        }

        /// Under "Control another phone": the phone this device is paired with and how it stands
        /// with it, so that one that is not reached is not only found out inside.
        public var phoneLine: String? {
            isPaired ? [phoneName, statusTitle].compactMap { $0 }.joined(separator: " \u{00B7} ") : nil
        }

        /// Leaves out what a permission shows, where this device does not (any more) have it.
        /// (The picture is not in the state: `apply` drops it.)
        mutating func keepOnlyWhatIsAllowed(_ allowed: RemotePermissions) {
            if !allowed.startTasks {
                catalog = nil
                form = nil
            }
            question = question.flatMap { q in
                var q = q
                if !allowed.approve { q.canApprove = false }
                if q.detailed, !allowed.seeScreenText, !q.canApprove {
                    // The phone sends its general line for it next.
                    q.summary = "Waiting for confirmation"
                    q.detailed = false
                }
                return allowed.seeProgress || q.canApprove ? q : nil
            }
            if !allowed.seeScreenText {
                progress = progress?.withoutDetail
                if case .ended(var end) = activity {
                    end.summary = Self.title(end.status)
                    activity = .ended(end)
                }
                for i in entries.indices where !(entries[i].approvable && allowed.approve) {
                    guard let general = entries[i].general else { continue }
                    entries[i].text = general
                    entries[i].general = nil
                }
            }
            if !allowed.seeProgress {
                progress = nil
                activity = .unknown
                entries.removeAll { [.progress, .question, .outcome].contains($0.kind) && !($0.approvable && allowed.approve) }
            }
        }

        public static func title(_ status: OutcomeStatus) -> String {
            switch status {
            case .success: "Done"
            case .failed: "Failed"
            case .cancelled: "Stopped"
            case .blocked: "Blocked"
            // The phone stayed locked, the owner did not do their part, or iOS suspended
            // Jarvis: the summary says which.
            case .interrupted: "Interrupted"
            }
        }
    }

    public private(set) var state = State()
    /// The Live view of the phone (its own viewer; wireframes only).
    public private(set) var live = RemoteLiveView()
    /// Called after every change.
    public var onChange: (@MainActor () -> Void)?

    /// The last messages the phone sent, in order (at most `maxReceived`, and
    /// `maxReceivedBytes` of text): what the tests check reached this device.
    private(set) var received: [ServerMessage] = []
    private var receivedSizes: [Int] = []
    private var receivedBytes = 0

    private let secrets: any SecretStore
    private let random: any RandomSource
    private let dialer: any RemoteDialer
    private let deviceName: String
    private let policy: ControllerReconnectPolicy
    private let heartbeat: RemoteHeartbeat
    private let handshakeTimeout: Duration
    private let sleep: @Sendable (Duration) async throws -> Void

    private enum Intent { case pair, connect }

    /// What this device asks the phone to begin.
    private enum Start: Sendable {
        case task(String)
        case skill(String, [String: String])
        case workflow(String)

        var message: ClientMessage {
            switch self {
            case .task(let text): .startTask(text: text)
            case .skill(let id, let values): .runSkill(id: id, args: values)
            case .workflow(let id): .runWorkflow(id: id)
            }
        }

        /// Without the name: names go with the permission to start, and the lines stay.
        var line: String {
            switch self {
            case .task: "Asked the phone to start a task"
            case .skill: "Asked the phone to run a skill"
            case .workflow: "Asked the phone to run a workflow"
            }
        }
    }

    /// What this device asked the phone for, until the phone has read it.
    private enum Asked: Sendable {
        case start(Start)
        case stop
        case answer(requestId: UInt64, approved: Bool)
        /// Anything whose refusal would change nothing here.
        case other
    }

    /// Why this side closed a connection.
    private enum Closing {
        /// The handshake did not finish in time.
        case handshakeTimedOut
        /// The phone said nothing any more.
        case silent
        /// The pairing could not be kept here.
        case notKept(RemoteControllerError)
    }

    /// One connection attempt and its connection.
    private struct Link {
        let generation: Int
        let intent: Intent
        let client: JarvisRemoteClient
        /// Where the phone was dialled.
        let address: RemotePhoneAddress
        let connection: any RemoteConnection
        var authenticated = false
        /// The phone said on this connection what this device may do.
        var welcomed = false
        var subscribed = false
        var closing: Closing?
        /// Pings the phone has not answered, oldest first, each with what was asked right
        /// before it (`nil`: nothing, or it was refused already). The phone answers in order:
        /// the answer to a ping shows that it read what came before.
        var pings: [Asked?] = []
        /// Chunks received so far: any of them is a sign of life.
        var heard = 0
        /// Pings of the heartbeat since the last sign of life.
        var unanswered = 0
        /// What the phone has read and not said to have started.
        var taken: Start?

        var isWaitingForAnswer: Bool { pings.contains { $0 != nil } }

        /// The start this device still waits for, whether the phone has said that it read it or
        /// not. It is waited for no longer.
        mutating func takeStart() -> Start? {
            if let taken {
                self.taken = nil
                return taken
            }
            for i in pings.indices {
                guard case .start(let start)? = pings[i] else { continue }
                pings[i] = nil
                return start
            }
            return nil
        }
    }

    private var link: Link?
    private var generation = 0
    private var record: PairedPhone?
    /// The phone may still tell how a task of this device ended: it took one, or this device
    /// does not know (Jarvis was started again). An end told again after that is no news.
    private var expectsAnEnd = true
    /// The address the owner typed, until the phone was reached (then its address is stored).
    private var typedAddress: RemotePhoneAddress?
    /// Attempts since the phone was last reached. Only the first goes straight to where the
    /// phone was; before each later one it is looked for.
    private var missed = 0
    /// How long an attempt looks for the phone's announcement before it dials what it knows.
    private static let lookFor: Duration = .seconds(5)
    private var attempts = 0
    private var refusals = 0
    /// Slow retries made after the phone did not accept this device (reset by Reconnect,
    /// `activate` on a new screen and a healthy connection).
    private var slowRetries = 0
    private var healthTimer: Task<Void, Never>?
    /// The phone said (authenticated) that it removed this device: refusals after that are
    /// read as that, not as a pause, and nothing is retried by itself.
    private var removedByPhone = false
    private var retry: Task<Void, Never>?
    private var opening: Task<Void, Never>?
    private var pinger: Task<Void, Never>?
    private var answerWatch: Task<Void, Never>?
    /// The question this device answered last (its end is no news).
    private var answered: UInt64?
    private var waiters: [CheckedContinuation<Void, Never>] = []
    private var nextEntry = 0

    public init(
        secrets: any SecretStore,
        random: any RandomSource,
        dialer: any RemoteDialer,
        deviceName: String,
        policy: ControllerReconnectPolicy = ControllerReconnectPolicy(),
        heartbeat: RemoteHeartbeat = remoteHeartbeat(),
        handshakeTimeout: Duration = .seconds(15),
        sleep: (@Sendable (Duration) async throws -> Void)? = nil
    ) {
        self.secrets = secrets
        self.random = random
        self.dialer = dialer
        self.deviceName = deviceName
        self.policy = policy
        self.heartbeat = heartbeat
        self.handshakeTimeout = handshakeTimeout
        self.sleep = sleep ?? { try await Task.sleep(for: $0) }
    }

    // MARK: - Pairing

    /// Reads the stored pairing (once) and connects with it if not connected. The screen
    /// calls it when it appears. A stored pairing that cannot be read is reported and kept.
    public func activate() {
        if record == nil {
            do {
                if let json = try secrets.read(Self.secretKey) {
                    record = try PairedPhone.decode(json)
                    state.phoneName = record?.phoneName
                    state.address = record?.address
                    state.deviceName = record?.deviceName
                    state.pairingCheck = record?.check
                }
            } catch {
                state.lastError = "The saved pairing could not be read (\(error))."
                changed()
                return
            }
        }
        guard record != nil else {
            if state.phase != .pairing { state.phase = .notPaired }
            changed()
            return
        }
        // A stored pairing connects by itself once; after the retries running out or the
        // owner's disconnect, only Reconnect tries again. A screen that appears again
        // allows the slow retries again.
        slowRetries = 0
        if state.phase == .notPaired { connectNow() } else { askForCatalog() }
    }

    /// The name this device gives the phone when it pairs (the owner may type another on
    /// the pairing screen).
    public var defaultDeviceName: String { deviceName }

    /// Pairs with the phone at `address` using the code shown on its screen (typed or
    /// scanned), under `name` (the owner's choice; default: this device's name). Returns
    /// once paired, connected and answered by the phone (it has kept the device then), or
    /// once it failed (`state.lastError`). The phone then lists this device as waiting for confirmation, with the check string shown here
    /// (`state.awaitingConfirmation`); it gives it nothing until its owner confirms it there.
    /// A wrong code is refused by the phone the same way as any other failure (the protocol
    /// says nothing more); after 5 wrong codes the phone pauses that pairing code for a
    /// while. Only that the phone shows no code at all is known, and said (`codeOver`).
    /// Nothing is retried by itself.
    public func pair(code: Redacted<String>, address: RemotePhoneAddress, name: String? = nil) async throws {
        guard record == nil else { throw RemoteControllerError.busy("This device is already paired with a phone. Forget it first.") }
        guard state.phase == .notPaired else { throw RemoteControllerError.busy("A pairing is under way.") }
        let typed = name?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let chosen = typed.isEmpty ? deviceName : typed
        let entropy = try entropyBytes()
        let client: JarvisRemoteClient
        do {
            client = try JarvisRemoteClient.pair(code: code.reveal(), deviceName: chosen, entropy: entropy)
        } catch let error as JarvisError {
            if case .RemoteInvalidCode(let message) = error { throw fail(.invalidCode(message)) }
            if case .RemoteInvalidName = error { throw fail(.core("That name cannot be used for pairing. Type a name for this device.")) }
            throw fail(.core(CoreErrorMessage(error).message))
        }
        state.lastError = nil
        state.lastRefusal = nil
        state.address = address
        state.deviceName = chosen
        state.phase = .pairing
        changed()
        await open(client, intent: .pair, at: address)
        if state.phase == .notPaired, let why = state.lastError { throw RemoteControllerError.core(why) }
    }

    /// The owner says the phone showed this device's check string when they confirmed it
    /// there ("the numbers matched"): the string is deleted from the stored pairing and no
    /// longer shown. If the stored pairing cannot be written, nothing changes
    /// (`state.lastError`).
    public func confirmCheckMatched() {
        guard var r = record, r.check != nil else {
            state.pairingCheck = nil
            changed()
            return
        }
        r.check = nil
        do {
            try secrets.write(Self.secretKey, r.encoded())
            record = r
            state.pairingCheck = nil
            note(.connection, "You checked that the phone showed the same numbers")
        } catch {
            state.lastError = RemoteControllerError.store(String(describing: error)).description
        }
        changed()
    }

    /// Connects to the phone at an address the owner typed (it is not where it was). The phone
    /// proves in the handshake that it is the paired one, so no new pairing is needed.
    /// The address is kept once the phone was reached there.
    public func reconnect(at address: RemotePhoneAddress) {
        guard record != nil else { return }
        typedAddress = address
        missed = 0
        reconnect()
    }

    /// Opens a connection again now (the owner tapped Reconnect), with fresh attempts.
    public func reconnect() {
        guard record != nil else { return }
        attempts = 0
        refusals = 0
        slowRetries = 0
        connectNow()
    }

    /// Jarvis is in front again on this device. iOS may have kept it still for hours, so the
    /// phone is asked at once whether it is there, and one that could not be reached meanwhile
    /// is tried again. Not after the owner's own Disconnect, nor when the phone did not accept
    /// this device (`notAcceptedRetryDelayMs`) or removed it.
    public func cameToFront() {
        switch state.phase {
        case .connected: if !askForCatalog() { try? ping(after: .other) }
        case .disconnected(let d):
            switch d.reason {
            case .connectionLost, .silent, .unreachable, .networkRefused, .gaveUp: reconnect()
            case .notAccepted, .refused, .pairingUnusable, .byOwner: break
            }
        case .notPaired, .pairing, .connecting: break
        }
    }

    /// Closes the connection; stays paired.
    public func disconnect() {
        retry?.cancel()
        retry = nil
        drop()
        if record != nil {
            state.phase = .disconnected(Disconnect(reason: .byOwner, retrying: false, attempts: 0))
            note(.connection, "Disconnected")
        }
        changed()
    }

    /// Forgets the phone: closes the connection and deletes the stored pairing. The phone
    /// still lists this device until its owner removes it there.
    public func forget() {
        retry?.cancel()
        retry = nil
        drop()
        try? secrets.delete(Self.secretKey)
        record = nil
        typedAddress = nil
        missed = 0
        removedByPhone = false
        attempts = 0
        refusals = 0
        slowRetries = 0
        live = RemoteLiveView()
        forgetReceived()
        expectsAnEnd = true
        state = State()
        changed()
    }

    // MARK: - Commands (only what the phone allowed; the phone checks again)

    /// Starts a task on the phone. Needs the phone's "Start and stop tasks" and no task
    /// running there. Throws, with nothing sent, when the text is not one the phone takes. If
    /// the phone refuses the task, cannot start it, or does not confirm that it has it, the
    /// text comes back (`State.returnedTask`).
    public func startTask(_ text: String) throws {
        let task = text.trimmingCharacters(in: .whitespacesAndNewlines)
        try mayStart()
        // The phone's own rule, applied before anything leaves the composer.
        switch try? remoteTaskProblem(text: task) {
        case .empty?: throw RemoteControllerError.notAllowed("Say what to do.")
        case .tooLong(let characters, let limit)?:
            throw RemoteControllerError.notAllowed("That is too long to send: \(characters) characters, and the phone takes at most \(limit).")
        case nil: break
        }
        try start(.task(task))
    }

    /// Runs a skill the phone offers (`State.catalog`). When it asks for values, its form opens
    /// first (`State.form`) and nothing is sent before `runForm`.
    public func runSkill(_ id: String) throws {
        try mayStart()
        if let skill = state.catalog?.skills.first(where: { $0.id == id }), !skill.params.isEmpty {
            state.form = SkillForm(skill: skill)
            changed()
        } else {
            try start(.skill(id, [:]))
        }
    }

    /// Runs the skill of the open form with these values. What keeps it from starting, here or
    /// on the phone, stands in the form (`SkillForm.problem`).
    public func runForm(_ values: [String: String]) {
        guard let skill = state.form?.skill else { return }
        // The skill may have changed on the phone while the form was open.
        let values = values.filter { value in skill.params.contains { $0.name == value.key } }
        do {
            try mayStart()
            if let problem = FormProblem.values(values, for: skill.params) { throw RemoteControllerError.notAllowed(problem) }
            try start(.skill(skill.id, values))
        } catch {
            state.form?.problem = String(describing: error)
            changed()
        }
    }

    /// The owner closes the form. What was already sent from it goes on (`stop()` ends it).
    public func closeForm() {
        guard state.form != nil else { return }
        state.form = nil
        changed()
    }

    /// Runs a workflow the phone offers (`State.catalog`).
    public func runWorkflow(_ id: String) throws {
        try mayStart()
        try start(.workflow(id))
    }

    private func mayStart() throws {
        guard state.isConnected else { throw RemoteControllerError.notConnected }
        guard state.permissions?.startTasks == true else {
            throw RemoteControllerError.notAllowed("The phone does not allow this device to start tasks.")
        }
        guard !state.isBusy, !state.isSendingTask else {
            throw RemoteControllerError.notAllowed("A task is already running on the phone.")
        }
    }

    private func start(_ start: Start) throws {
        try ask(start.message, .start(start))
        state.isSendingTask = true
        state.lastRefusal = nil
        state.returnedTask = nil
        state.form?.problem = nil
        note(.task, start.line)
        changed()
    }

    /// Asks what the phone offers to run. It does not say by itself when that changes, so it is
    /// asked whenever the owner may be about to look at the list. Whether something was sent.
    @discardableResult
    private func askForCatalog() -> Bool {
        guard state.isConnected, state.permissions?.startTasks == true else { return false }
        return (try? ask(.listSkills, .other)) != nil
    }

    /// Stops the task running on the phone (every paired device may). `State.stop` says
    /// whether the phone has confirmed it.
    public func stop() throws {
        guard state.isConnected else { throw RemoteControllerError.notConnected }
        guard state.hasTask else { throw RemoteControllerError.notAllowed("No task is running.") }
        try ask(.cancel, .stop)
        state.stop = .asked
        note(.task, "Asked the phone to stop the task")
        changed()
    }

    /// Answers question `requestId`, only where the phone said this device may (never a
    /// payment, purchase, credentials, account change, delete, unreadable control or any
    /// phone-only question: those are answered on the phone). Only the question that was on
    /// the screen when the owner tapped: if another one is asked by now, nothing is sent.
    public func answer(approved: Bool, to requestId: UInt64?) throws {
        guard state.isConnected else { throw RemoteControllerError.notConnected }
        guard let question = state.question else { throw RemoteControllerError.notAllowed("Nothing is being asked.") }
        guard question.requestId == requestId else {
            throw RemoteControllerError.notAllowed("The phone asks something else now. Read it before you answer.")
        }
        guard !question.isAnswered else { throw RemoteControllerError.notAllowed("You have answered this already.") }
        guard question.canApprove else { throw RemoteControllerError.notAllowed("Answer this on the phone.") }
        try ask(.decision(requestId: question.requestId, approved: approved),
                .answer(requestId: question.requestId, approved: approved))
        state.question?.isAnswered = true
        changed()
    }

    /// Asks the phone for its Live view (wireframes, cursor, captions; never pixels). The
    /// phone answers with a snapshot, or refuses when "Watch the screen layout" is off for
    /// this device there.
    public func startWatching() throws {
        guard state.isConnected, let link else { throw RemoteControllerError.notConnected }
        let bytes: Data
        do {
            bytes = try live.start(link.client)
        } catch {
            throw RemoteControllerError.core(CoreErrorMessage(error).message)
        }
        link.connection.write(bytes)
        try? ping(after: .other)
        state.watchWanted = true
        state.live = live.state
        changed()
    }

    /// Stops the Live view; its picture goes. A device that does not watch is not told when the
    /// phone's owner takes the permission away, so a picture kept here could outlast it.
    public func stopWatching() throws {
        state.watchWanted = false
        state.live = .idle
        if let link, state.isConnected {
            if let bytes = try? live.stop(link.client) { link.connection.write(bytes) }
            state.live = live.state
        }
        live = live.withoutPicture()
        changed()
    }

    /// The text of a task that did not reach the phone, handed back once
    /// (`State.returnedTask`), for the owner to send again or change.
    public func takeReturnedTask() -> String? {
        guard let text = state.returnedTask?.text else { return nil }
        state.returnedTask = nil
        changed()
        return text
    }

    /// Test hook: sends `message` without the model's own checks (the phone must refuse
    /// what it did not allow; the model must show the refusal and carry on).
    func sendUnchecked(_ message: ClientMessage) throws {
        guard state.isConnected else { throw RemoteControllerError.notConnected }
        try ask(message, .other)
    }

    /// Test hook: the connection drops as the network would drop it (reported and
    /// reconnected like any loss).
    func dropConnectionForTesting() {
        link?.connection.close()
    }

    // MARK: - Connections

    private func connectNow() {
        guard let record else { return }
        retry?.cancel()
        retry = nil
        drop()
        let entropy: Data
        let client: JarvisRemoteClient
        do {
            entropy = try entropyBytes()
            client = try JarvisRemoteClient.connect(credentialsJson: record.credentials, entropy: entropy)
        } catch {
            state.lastError = "The saved pairing cannot be used (\(CoreErrorMessage(error).message)). Forget the phone and pair again."
            state.phase = .disconnected(Disconnect(reason: .pairingUnusable, retrying: false, attempts: attempts))
            changed()
            return
        }
        state.phase = .connecting(attempt: attempts)
        changed()
        opening = Task { @MainActor [weak self] in
            // It begins a turn later: Disconnect, Forget or a newer attempt may have come first,
            // and `open` would take the place of the connection made since.
            guard !Task.isCancelled else { return }
            await self?.open(client, intent: .connect, paired: record)
        }
    }

    /// Where the phone paired here is dialled now: at first where it was reached last (or where
    /// the owner says it is); after that failed, where its announcement says, and only without
    /// one at a known address again.
    private func whereToDial(_ record: PairedPhone) async -> RemotePhoneAddress {
        let known = [typedAddress, record.address].compactMap { $0 }
        guard missed > 0 else { return known[0] }
        let next = known[missed % known.count]
        let credentials = record.credentials
        return await dialer.find(for: Self.lookFor) { remotePhoneRecognised(credentialsJson: credentials, mark: $0) } ?? next
    }

    /// Dials (`address`, for a pairing; else wherever the phone of `paired` is to be found),
    /// then follows the connection until it ends. Returns when the attempt resolved
    /// (connected, or failed).
    private func open(_ client: JarvisRemoteClient, intent: Intent, at address: RemotePhoneAddress? = nil,
                      paired: PairedPhone? = nil) async {
        generation += 1
        let generation = self.generation
        var target = address ?? .inProcess
        if let paired { target = await whereToDial(paired) }
        guard self.generation == generation else { return }
        state.address = target
        changed()
        let connection: any RemoteConnection
        do {
            connection = try await dialer.dial(target)
        } catch {
            guard self.generation == generation else { return }
            let reason: DisconnectReason = switch error as? RemoteDialError {
            case .networkRefused?: .networkRefused
            case .unreachable(let why)?: .unreachable(why)
            case .refused?: .unreachable((error as? RemoteDialError)?.description ?? "")
            case nil: .unreachable(String(describing: error))
            }
            ended(intent: intent, unreachable: reason)
            return
        }
        guard self.generation == generation else {
            connection.close()
            return
        }
        link = Link(generation: generation, intent: intent, client: client, address: target, connection: connection)
        // A pairing is given at least 15 s: cutting it between the phone's accept and the
        // device's first frame would leave this device holding a key the phone never kept.
        let timeout = intent == .pair ? max(handshakeTimeout, .seconds(15)) : handshakeTimeout
        let sleep = self.sleep
        Task { @MainActor [weak self] in
            try? await sleep(timeout)
            // A pairing never waits longer than this for the phone's answer to its hello.
            if let self, self.generation == generation, self.link?.authenticated == true { self.resume() }
            guard let self, self.generation == generation, self.link?.authenticated == false else { return }
            // Our own timeout, not the phone's refusal.
            self.close(because: .handshakeTimedOut)
        }
        Task { @MainActor [weak self] in
            for await bytes in connection.incoming {
                guard let self, self.generation == generation else { return }
                self.receive(bytes)
                guard self.generation == generation, self.link != nil else { return }
            }
            guard let self, self.generation == generation, let link = self.link else { return }
            self.stopWatchingOver()
            self.link = nil
            var unreachable: DisconnectReason?
            if case .handshakeTimedOut = link.closing { unreachable = .unreachable("it did not finish connecting in time") }
            self.giveUpOnWhatWasAsked(link)
            self.ended(intent: intent, link: link, unreachable: unreachable)
        }
        if intent == .pair {
            await withCheckedContinuation { waiters.append($0) }
        }
    }

    /// Closes the connection from this side; `ended` then says why.
    private func close(because why: Closing) {
        guard link?.closing == nil else { return }
        link?.closing = why
        link?.connection.close()
    }

    /// The attempt ended (`link`: with its connection; `unreachable`: why the phone was not
    /// reached).
    private func ended(intent: Intent, link: Link? = nil, unreachable: DisconnectReason? = nil) {
        let authenticated = link?.authenticated ?? false
        var silent = false
        if case .silent = link?.closing { silent = true }
        if state.live == .watching || state.live == .starting {
            // The stream went with the connection; asked again after a reconnect.
            state.live = .idle
        }
        healthTimer?.cancel()
        healthTimer = nil
        forgetWhatOnlyAConnectionKnows()
        if intent == .pair && record == nil {
            state.phase = .notPaired
            state.address = nil
            if case .notKept(let error) = link?.closing {
                state.lastError = error.description
            } else {
                // The phone's refusal says nothing more. Whether it still showed a code, its
                // first message had said.
                let isOver = (try? link?.client.phoneShowsCode()) == false
                state.lastError = unreachable?.text ?? (isOver ? Self.codeOver
                    : "The phone did not accept the code. Use the one that phone shows now; after 5 wrong codes it pauses pairing for a while.")
            }
            note(.connection, "Pairing failed")
            resume()
            changed()
            return
        }
        if !authenticated { missed += 1 }
        // The counts start again only once a connection stayed up (`healthTimer`), so a
        // phone that accepts and drops at once uses up the attempts like any failure.
        if removedByPhone {
            state.phase = .disconnected(Disconnect(reason: .refused, retrying: false, attempts: attempts))
            note(.connection, "The phone removed this device")
            resume()
            changed()
            return
        }
        if silent {
            note(.connection, "The phone stopped answering")
        } else if authenticated {
            note(.connection, "The connection to the phone was lost")
        } else if unreachable == nil {
            refusals += 1
        }
        if refusals >= policy.maxRefusals {
            // Removed on the phone, or paused there after failed attempts (any host on the
            // network can cause that): tried again slowly, a bounded number of times.
            let slow = slowRetries < policy.maxNotAcceptedRetries
            forgetWhatPermissionsShowed()
            state.phase = .disconnected(Disconnect(reason: .notAccepted, retrying: false, attempts: attempts, slowRetry: slow))
            note(.connection, "The phone did not accept this device")
            resume()
            changed()
            guard slow else { return }
            slowRetries += 1
            let sleep = self.sleep
            let delay = policy.notAcceptedRetryDelayMs
            retry = Task { @MainActor [weak self] in
                do { try await sleep(.milliseconds(Int(clamping: delay))) } catch { return }
                guard let self, !Task.isCancelled, case .disconnected(let d) = self.state.phase, d.slowRetry else { return }
                // One more refusal brings it straight back here.
                self.refusals = max(0, self.policy.maxRefusals - 1)
                self.connectNow()
            }
            return
        }
        if unreachable == .networkRefused {
            state.phase = .disconnected(Disconnect(reason: .networkRefused, retrying: false, attempts: attempts))
            note(.connection, "iOS keeps Jarvis out of the network")
            resume()
            changed()
            return
        }
        let reason: DisconnectReason = unreachable ?? (silent ? .silent : .connectionLost)
        attempts += 1
        guard let delay = policy.delayMs(forAttempt: attempts) else {
            state.phase = .disconnected(Disconnect(reason: .gaveUp, retrying: false, attempts: attempts - 1))
            note(.connection, "Stopped reconnecting")
            resume()
            changed()
            return
        }
        state.phase = .disconnected(Disconnect(reason: reason, retrying: true, attempts: attempts))
        resume()
        changed()
        let sleep = self.sleep
        retry = Task { @MainActor [weak self] in
            do { try await sleep(.milliseconds(Int(clamping: delay))) } catch { return }
            guard let self, !Task.isCancelled, case .disconnected(let d) = self.state.phase, d.retrying else { return }
            self.connectNow()
        }
    }

    /// Closes the current connection without reporting it (a new attempt replaces it).
    private func drop() {
        generation += 1
        opening?.cancel()
        opening = nil
        stopWatchingOver()
        healthTimer?.cancel()
        healthTimer = nil
        if let link {
            self.link = nil
            link.connection.close()
            giveUpOnWhatWasAsked(link)
        }
        if state.live == .watching || state.live == .starting { state.live = .idle }
        forgetWhatOnlyAConnectionKnows()
        resume()
    }

    /// A question and the state of the task are the phone's word on one connection. After the
    /// next one the phone says them again, as they are then; a card or a wait from before a
    /// reconnect would stand for something that may be over.
    private func forgetWhatOnlyAConnectionKnows() {
        state.question = nil
        state.progress = nil
        if state.stop == .confirmed { state.stop = nil }
    }

    /// Once the connection of this generation stayed up for `healthyAfterMs`, the attempt
    /// and refusal counts start again.
    private func startHealthTimer() {
        healthTimer?.cancel()
        let generation = self.generation
        let sleep = self.sleep
        let healthy = policy.healthyAfterMs
        healthTimer = Task { @MainActor [weak self] in
            do { try await sleep(.milliseconds(Int(clamping: healthy))) } catch { return }
            guard let self, !Task.isCancelled, self.generation == generation, self.state.isConnected else { return }
            self.attempts = 0
            self.refusals = 0
            self.slowRetries = 0
        }
    }

    private func resume() {
        let pending = waiters
        waiters = []
        pending.forEach { $0.resume() }
    }

    // MARK: - Whether the phone is still there

    /// Pings the phone regularly, and takes the connection for lost when the next ping is due
    /// and the last ones brought no sign of life.
    private func startHeartbeat() {
        stopWatchingOver()
        let interval = Duration.milliseconds(Int(clamping: heartbeat.pingIntervalMs))
        let limit = Int(heartbeat.maxUnansweredPings)
        let sleep = self.sleep
        let generation = self.generation
        pinger = Task { @MainActor [weak self] in
            var heard = -1
            while !Task.isCancelled {
                do { try await sleep(interval) } catch { return }
                guard let self, self.generation == generation, let link = self.link else { return }
                if link.heard != heard { self.link?.unanswered = 0 }
                heard = link.heard
                guard (self.link?.unanswered ?? 0) < limit else { return self.close(because: .silent) }
                self.link?.unanswered += 1
                try? self.ping()
            }
        }
    }

    /// A request is answered within moments. While one is not and nothing at all comes, the
    /// connection is taken for lost after `answerTimeoutMs`: nobody should wait for the next
    /// pings to learn that a Stop did not arrive.
    private func watchForAnswer() {
        guard answerWatch == nil else { return }
        let limit = Duration.milliseconds(Int(clamping: heartbeat.answerTimeoutMs))
        let sleep = self.sleep
        let generation = self.generation
        answerWatch = Task { @MainActor [weak self] in
            defer { if let self, self.generation == generation { self.answerWatch = nil } }
            while let link = self?.link, link.generation == generation, link.isWaitingForAnswer {
                do { try await sleep(limit) } catch { return }
                guard let self, self.generation == generation, let now = self.link, now.isWaitingForAnswer else { return }
                if now.heard == link.heard { return self.close(because: .silent) }
            }
        }
    }

    private func stopWatchingOver() {
        pinger?.cancel()
        pinger = nil
        answerWatch?.cancel()
        answerWatch = nil
    }

    // MARK: - What this device asked for

    /// Sends a request with a ping behind it, both in one piece: the phone answers in order, so
    /// a refusal of the request comes before the answer to the ping, and an answer to the ping
    /// alone shows that the phone took it.
    private func ask(_ message: ClientMessage, _ asked: Asked) throws {
        guard let link else { throw RemoteControllerError.notConnected }
        do {
            let request = try link.client.send(message: message)
            link.connection.write(request + (try link.client.send(message: .ping)))
        } catch {
            throw RemoteControllerError.core(CoreErrorMessage(error).message)
        }
        self.link?.pings.append(asked)
        watchForAnswer()
    }

    /// A ping alone, or behind something already sent (`after`).
    private func ping(after asked: Asked? = nil) throws {
        try send(.ping)
        link?.pings.append(asked)
        if asked != nil { watchForAnswer() }
    }

    /// The phone answered the oldest ping: it has read what came before it.
    private func answeredPing() {
        guard link?.pings.isEmpty == false, let asked = link?.pings.removeFirst() else { return }
        switch asked {
        case .start(let start):
            expectsAnEnd = true
            // The word that it started is here already when the network parted the request from
            // the ping behind it.
            if state.isSendingTask { link?.taken = start } else { state.form = nil }
        case .stop:
            guard state.stop == .asked else { break }
            // Without a task it knows of, this device is told of no end that would clear it: the
            // phone refused its own and stopped one it says nothing about.
            state.stop = state.isBusy || state.isSendingTask ? .confirmed : nil
            note(.task, "The phone is stopping the task")
        case .answer(let requestId, let approved):
            answered = requestId
            note(.question, approved ? "Approved from this device" : "Declined from this device")
        case .other:
            break
        }
    }

    /// The phone refused a request: the oldest one it has not answered yet.
    private func refused(_ text: String, _ reason: DenyReason? = nil) {
        state.lastRefusal = text
        note(.refusal, text)
        guard let i = link?.pings.firstIndex(where: { $0 != nil }), let asked = link?.pings[i] else { return }
        // The ping behind it is still to be answered.
        link?.pings[i] = nil
        switch asked {
        case .start(let start):
            giveBack(start, text)
        case .stop:
            state.stop = nil
            // Its end did not reach this device, or is on its way.
            if reason == .notRunning, state.isBusy { state.activity = .idle }
        case .answer(let requestId, _):
            guard state.question?.requestId == requestId else { break }
            if reason == .staleRequest { state.question = nil } else { state.question?.isAnswered = false }
        case .other:
            break
        }
    }

    /// The connection is gone: what the phone did not confirm on it is said to be so.
    private func giveUpOnWhatWasAsked(_ link: Link) {
        let unread = link.pings.compactMap { $0 }
        for asked in unread {
            switch asked {
            case .start(let start):
                giveBackUnconfirmed(start)
            case .stop:
                guard state.stop == .asked else { break }
                state.stop = .notConfirmed
                note(.refusal, state.stopNote ?? "")
            case .answer:
                note(.refusal, "The phone did not confirm your answer.")
            case .other:
                break
            }
        }
        if let start = link.taken { giveBackUnconfirmed(start) }
    }

    private func giveBackUnconfirmed(_ start: Start) {
        expectsAnEnd = true
        let why = "The connection went before the phone said that the task started. It may be running there: look before you send it again."
        giveBack(start, why)
        note(.refusal, why)
    }

    /// What the phone did not begin is the owner's again: a typed task goes back to the composer,
    /// the values of a skill are still in its form.
    private func giveBack(_ start: Start, _ why: String) {
        state.isSendingTask = false
        if case .task(let text) = start {
            state.returnedTask = ReturnedTask(text: text, why: why)
            return
        }
        if state.form != nil { state.form?.problem = why } else { state.lastRefusal = why }
        // It may be gone there, or ask for something else now.
        askForCatalog()
    }

    // MARK: - Bytes in

    private func receive(_ bytes: Data) {
        // Nothing that arrives after this side gave the connection up is acted on.
        guard let current = link, current.closing == nil else { return }
        let connection = current.connection
        link?.heard += 1
        let received: ClientReceived
        do {
            received = try current.client.receiveAll(bytes: bytes)
        } catch {
            // Final for this connection (a bad frame, a refused handshake).
            connection.close()
            return
        }
        // The key of a pairing is kept before anything is sent: the client's next frame makes
        // the phone keep this device, which would then be listed there without a key here.
        for case .paired(let deviceId, let json) in received.events {
            if let error = keepPairing(deviceId, json, current) { return close(because: .notKept(error)) }
        }
        for case .send(let out) in received.events { connection.write(out) }
        for event in received.events {
            switch event {
            case .send, .paired:
                break
            case .connected:
                guard link?.generation == current.generation else { return }
                link?.authenticated = true
                removedByPhone = false
                missed = 0
                keepAddress(current)
                // The counts start again only once this connection stayed up.
                startHealthTimer()
                state.phase = .connected
                state.lastError = nil
                note(.connection, "Connected")
                // A pairing client says hello by itself (it confirms the pairing).
                if current.intent == .connect { try? ask(.hello, .other) }
                startHeartbeat()
                // A pairing returns once the phone answered that hello (it has kept the
                // device then); a connect returns now.
                if current.intent == .connect { resume() }
            case .message(let message):
                handle(message)
            case .undecodable:
                note(.refusal, "The phone sent something this version does not understand")
            }
        }
        // After the messages: when a permission goes, `apply` drops the picture it showed, and
        // the phone sends the one that is still allowed right behind that message.
        if !received.viewer.isEmpty, link?.generation == current.generation {
            live.receive(received.viewer, client: current.client).forEach(connection.write)
            state.live = live.state
            switch live.state {
            case .denied, .ended, .incompatible:
                // The permission is gone, or this device will not hear when it goes.
                state.watchWanted = false
                live = live.withoutPicture()
            case .idle, .starting, .watching: break
            }
        }
        changed()
    }

    /// Stores a new pairing: the key, the phone's address, the check string. Returns why it
    /// could not.
    private func keepPairing(_ deviceId: String, _ credentials: String, _ link: Link) -> RemoteControllerError? {
        var paired = PairedPhone(deviceId: deviceId, credentials: credentials, phoneName: nil,
                                 address: link.connection.reachedAt ?? link.address)
        // The string the phone shows beside this device until its owner confirms it.
        paired.check = (try? link.client.pairingCheck()) ?? nil
        paired.deviceName = state.deviceName
        do {
            try secrets.write(Self.secretKey, paired.encoded())
        } catch {
            return .store(String(describing: error))
        }
        record = paired
        state.pairingCheck = paired.check
        return nil
    }

    /// The phone was reached and has proved in the handshake who it is: from now on it is
    /// looked for there first. An address that cannot be stored is known until Jarvis ends.
    private func keepAddress(_ link: Link) {
        let reached = link.connection.reachedAt ?? link.address
        typedAddress = nil
        state.address = reached
        guard var r = record, r.address != reached else { return }
        r.address = reached
        record = r
        try? secrets.write(Self.secretKey, r.encoded())
    }

    /// The phone has said welcome on this connection, and with it what this device may do
    /// (internal for the tests).
    var isWelcomed: Bool { link?.welcomed == true }

    /// Keeps `message` in the bounded `received` tail (internal for its test).
    func keep(_ message: ServerMessage) {
        let size = String(describing: message).utf8.count
        received.append(message)
        receivedSizes.append(size)
        receivedBytes += size
        while received.count > Self.maxReceived || (receivedBytes > Self.maxReceivedBytes && received.count > 1) {
            received.removeFirst()
            receivedBytes -= receivedSizes.removeFirst()
        }
    }

    private func forgetReceived() {
        received = []
        receivedSizes = []
        receivedBytes = 0
    }

    private func handle(_ message: ServerMessage) {
        switch message {
        case .finished(let status, _) where link?.welcomed != true:
            // Only the welcome that follows says whether this device may keep its words.
            keep(.finished(status: status, summary: ""))
        case .skills:
            // The names are in the state and go with the permission.
            keep(.skills(skills: [], workflows: []))
        default:
            keep(message)
        }
        switch message {
        case .removed:
            // Authenticated: the phone no longer knows this device. The connection closes
            // next; it is not tried again by itself.
            removedByPhone = true
            state.awaitingConfirmation = nil
            forgetWhatPermissionsShowed()
            note(.connection, "The phone's owner removed this device")
        case .awaitingConfirmation:
            // Paired, not yet confirmed on the phone: the phone gives this device nothing.
            let check = record?.check ?? "the string shown when this device paired"
            if state.awaitingConfirmation == nil {
                note(.connection, "Waiting for confirmation on the phone")
            }
            state.awaitingConfirmation = check
            state.permissions = nil
            resume()
        case .welcome(_, let permissions, let phoneName, let busy):
            link?.welcomed = true
            resume()
            // The real phone says welcome only to a device its owner confirmed there, but a
            // fake phone that saw the code can say it at once: this is not proof that the
            // owner confirmed THIS device. The check string stays until the owner says here
            // that the phone showed it (`confirmCheckMatched`).
            if state.awaitingConfirmation != nil {
                state.awaitingConfirmation = nil
                if let check = state.pairingCheck {
                    note(.connection, "The phone let this device in. Check that it showed \(check) when you confirmed it.")
                } else {
                    note(.connection, "The phone let this device in")
                }
            }
            apply(permissions)
            if let phoneName, phoneName != state.phoneName {
                state.phoneName = phoneName
                if var r = record {
                    r.phoneName = phoneName
                    if (try? secrets.write(Self.secretKey, r.encoded())) != nil { record = r }
                }
            }
            switch busy {
            case true?:
                if !state.isBusy { state.activity = .running }
            case false?:
                // How the last task ended may stay on the screen.
                if state.isBusy || state.activity == .unknown { state.activity = .idle }
            case nil:
                // The phone does not say whether a task runs: what it said before is no longer
                // kept up to date.
                state.activity = .unknown
            }
            if !state.isBusy {
                state.question = nil
                state.progress = nil
                // One that was asked for after what this answers has an answer of its own coming.
                if state.stop != .asked { state.stop = nil }
            }
            if state.watchWanted, state.live != .watching, state.live != .starting, let link,
               let bytes = try? live.start(link.client) {
                // Asked again after a reconnect: the phone answers with a snapshot.
                link.connection.write(bytes)
                state.live = live.state
            }
            askForCatalog()
        case .taskStarted:
            // Another task can start on the phone while the form is open: that one stays.
            if link?.taken != nil { state.form = nil }
            link?.taken = nil
            state.isSendingTask = false
            state.activity = .running
            state.progress = nil
            state.question = nil
            // The task of a Stop that was never confirmed is over. One asked for on this
            // connection is for this task: the phone had not begun it.
            if state.stop == .notConfirmed { state.stop = nil }
            note(.task, "Task started")
        case .progress(let step, let phase, let app, let lastAction, let screenText, let waiting):
            let progress = Progress(step: step, phase: phase, app: app, lastAction: lastAction, screenText: screenText,
                                    waitingForUnlock: waiting)
            if !state.isBusy { state.activity = .running }
            let line = Self.line(progress)
            if line != Self.line(state.progress) { note(.progress, line, general: progress.coarse ? nil : Self.line(progress.withoutDetail)) }
            state.progress = progress
        case .confirmPending(let requestId, let category, let summary, let phoneSaysApprovable):
            // Defence in depth: Approve only where the core's own rule (the one the hub
            // enforces) allows remote approval at all, whatever the phone says.
            let canApprove = phoneSaysApprovable && (try? remotelyApprovable(category: category)) == true
            let detailed = canApprove || state.permissions?.seeScreenText == true
            // The phone says it again after a change of permissions: a line only when it is
            // another question, or this device may now answer it or no longer.
            if state.question?.requestId != requestId || state.question?.canApprove != canApprove {
                note(.question, canApprove ? "Asks: \(summary)" : "Asks on the phone: \(summary)",
                     general: detailed ? "Asks on the phone: \(riskCategoryTitle(category))" : nil, approvable: canApprove)
            }
            let isAnswered = state.question?.requestId == requestId && state.question?.isAnswered == true
            state.question = Question(requestId: requestId, category: category, summary: summary, canApprove: canApprove,
                                      isAnswered: isAnswered, detailed: detailed)
        case .confirmResolved(let requestId):
            guard state.question?.requestId == requestId else { break }
            state.question = nil
            // Answered on the phone or on another device, or given up because the phone
            // locked: the phone does not say which.
            if answered != requestId { note(.question, "The question is closed") }
        case .finished(let status, let summary):
            // Before the welcome the phone tells how this device's own last task ended, and does
            // so on every new connection until it knows that it was heard. The words can differ
            // each time (the permissions of the moment), and another task can run by now, so
            // neither says whether this end has been shown.
            let beforeWelcome = link?.welcomed != true
            if beforeWelcome, !expectsAnEnd { break }
            // Whether these are the phone's own words is said by the welcome; until then they
            // count as such.
            let detail = beforeWelcome || state.permissions?.seeScreenText == true
            expectsAnEnd = false
            state.activity = .ended(Ended(status: status, summary: summary))
            state.question = nil
            state.progress = nil
            state.stop = nil
            note(.outcome, "\(State.title(status)): \(summary)", general: detail ? State.title(status) : nil)
            if state.isSendingTask, let start = link?.takeStart() {
                // Never said to have started, and over: the phone could not start it.
                giveBack(start, "The phone could not start it." + (detail ? " \(summary)" : ""))
            }
        case .skills(let skills, let workflows):
            guard state.permissions?.startTasks == true else { break }
            state.catalog = Catalog(skills: skills, workflows: workflows)
            guard let form = state.form else { break }
            if let skill = skills.first(where: { $0.id == form.id }) {
                state.form?.skill = skill
            } else {
                state.form = nil
                state.lastRefusal = Self.refusal(.unknownSkill)
            }
        case .permissionsChanged(let permissions):
            apply(permissions)
            note(.connection, "The phone changed what this device may do")
            // Whether a task runs, as this device may know it from now on.
            try? ask(.hello, .other)
        case .denied(let reason):
            refused(Self.refusal(reason), reason)
        case .error(.rateLimited):
            refused(Self.refusal(.rateLimited))
            // Which request it dropped is not said, so what is still out can no longer be
            // matched to its answers: the connection starts again.
            link?.connection.close()
        case .error(let code):
            refused(Self.refusal(code))
        case .pong:
            answeredPing()
        }
    }

    /// This device was removed on the phone, or may have been: it may see nothing of the phone any
    /// more, so nothing of it stays here either.
    private func forgetWhatPermissionsShowed() {
        apply(RemotePermissions(startTasks: false, seeProgress: false, seeScreenText: false, approve: false))
        state.permissions = nil
        live = live.withoutPicture()
    }

    /// Takes the phone's word for what this device may do: what it may no longer see goes from
    /// the screen, and it subscribes only when it may see progress.
    private func apply(_ permissions: RemotePermissions) {
        if state.permissions?.seeScreenText == true, !permissions.seeScreenText {
            // The messages kept for the tests hold the words too, and so does the picture.
            forgetReceived()
            live = live.withoutPicture()
        }
        state.permissions = permissions
        state.keepOnlyWhatIsAllowed(permissions)
        guard link != nil else { return }
        if permissions.seeProgress {
            if link?.subscribed == false {
                link?.subscribed = true
                try? ask(.subscribe, .other)
            }
        } else {
            link?.subscribed = false
        }
    }

    // MARK: - Internals

    private func send(_ message: ClientMessage) throws {
        guard let link else { throw RemoteControllerError.notConnected }
        do {
            link.connection.write(try link.client.send(message: message))
        } catch {
            throw RemoteControllerError.core(CoreErrorMessage(error).message)
        }
    }

    private func entropyBytes() throws -> Data {
        do {
            return try random.bytes(count: Int(remoteMinEntropyLen()))
        } catch {
            throw fail(.randomSource(String(describing: error)))
        }
    }

    private func fail(_ error: RemoteControllerError) -> RemoteControllerError {
        state.lastError = error.description
        changed()
        return error
    }

    /// `general` and `approvable` as in `Entry`.
    private func note(_ kind: Entry.Kind, _ text: String, general: String? = nil, approvable: Bool = false) {
        nextEntry += 1
        state.entries.append(Entry(id: nextEntry, kind: kind, text: text, general: general, approvable: approvable))
        if state.entries.count > Self.maxEntries { state.entries.removeFirst(state.entries.count - Self.maxEntries) }
    }

    private func changed() { onChange?() }

    static func line(_ p: Progress?) -> String {
        guard let p else { return "" }
        if p.waitingForUnlock { return "Waiting for the phone to be unlocked" }
        if p.coarse { return "Working" }
        var parts = ["Step \(p.step)", phaseTitle(p.phase)]
        if let app = p.app { parts.append(app) }
        if let action = p.lastAction { parts.append("last: \(action)") }
        return parts.joined(separator: " \u{00B7} ")
    }

    public static func phaseTitle(_ phase: JarvisCore.Phase) -> String {
        switch phase {
        case .idle: "Idle"
        case .observing: "Looking"
        case .thinking: "Thinking"
        case .acting: "Acting"
        case .verifying: "Checking"
        case .callingTool: "Using an app action"
        case .waitingForUser: "Waiting for an answer"
        case .finished: "Finished"
        case .waitingForUnlock: "Waiting for an unlock"
        case .waitingForOwner: "Waiting for its owner"
        }
    }

    static func refusal(_ reason: DenyReason) -> String {
        switch reason {
        case .notPermitted: "The phone refused: this device is not allowed to do that."
        case .busy: "The phone refused: a task is already running there."
        case .notRunning: "The phone refused: no task is running."
        case .staleRequest: "The phone refused: that question is no longer open."
        case .notRemotelyApprovable: "The phone refused: that can only be approved on the phone."
        case .unknownSkill: "The phone refused: it does not offer that any more."
        }
    }

    static func refusal(_ code: RemoteErrorCode) -> String {
        switch code {
        case .malformed: "The phone could not read a request."
        case .unknownMessage: "The phone does not know that request (it may run an older Jarvis)."
        case .rateLimited: "Too many requests at once; the phone dropped one."
        case .invalidRequest: "The phone refused a request that was empty or too long."
        case .tooLarge: "The phone's answer was too large."
        }
    }
}

/// The stored pairing. SECRET: `credentials` holds the device key; printing shows nothing.
struct PairedPhone: Codable, Sendable, Equatable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    static let version = 1
    var version = PairedPhone.version
    var deviceId: String
    var credentials: String
    var phoneName: String?
    var address: RemotePhoneAddress
    /// The check string from pairing, until the owner said on this device that the phone
    /// showed the same numbers (absent in records written before the confirm step, and in
    /// those `adfce96` wrote after a `welcome`).
    var check: String?
    /// The name this device gave the phone at pairing.
    var deviceName: String?

    init(deviceId: String, credentials: String, phoneName: String?, address: RemotePhoneAddress) {
        self.deviceId = deviceId
        self.credentials = credentials
        self.phoneName = phoneName
        self.address = address
    }

    var description: String { "PairedPhone(<redacted>)" }
    var debugDescription: String { description }
    var customMirror: Mirror { Mirror(self, children: [], displayStyle: .struct) }

    struct Unsupported: Error, CustomStringConvertible {
        var version: Int
        var description: String { "unsupported version \(version)" }
    }

    func encoded() throws -> String {
        String(decoding: try JSONEncoder().encode(self), as: UTF8.self)
    }

    static func decode(_ json: String) throws -> PairedPhone {
        let value = try JSONDecoder().decode(PairedPhone.self, from: Data(json.utf8))
        guard value.version == version else { throw Unsupported(version: value.version) }
        return value
    }
}
