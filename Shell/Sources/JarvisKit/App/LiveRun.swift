import Foundation
import JarvisCore

/// What the run view listens to: the driver's updates plus each prompt and reply (the
/// coordinator taps the model for those, so the view can show what Jarvis sees).
public enum RunEvent: Sendable, Equatable {
    case update(DriverUpdate)
    /// The user parts of a model request's conversation (`ModelRequest.userParts`).
    case prompt([String])
    /// The model's reply text.
    case reply(String)
    /// What the reply before it took, from a model that counts (`CountingModel`).
    case cost(ModelCost)
}

/// The state of the run view, reduced from `RunEvent`s. Plain value, tested on Linux; the
/// SwiftUI view only renders it.
public struct LiveRun: Sendable, Equatable {
    public enum Status: String, Sendable, Equatable {
        case standingBy, driving, replaying, needsYou, locked, done, stopped

        public var title: String {
            switch self {
            case .standingBy: "Standing by"
            // Whether it finds its way or repeats a learned one is on each step.
            case .driving, .replaying: "Working"
            case .needsYou: "Needs you"
            case .locked: "Unlock to continue"
            case .done: "Done"
            case .stopped: "Stopped"
            }
        }
    }

    /// Where a step came from.
    public enum Source: String, Sendable, Equatable {
        case model, replay, tool

        /// Beside the step; `nil` for the ordinary case.
        public var title: String? {
            switch self {
            case .model: nil
            case .replay: "learned"
            case .tool: "app action"
            }
        }
    }

    public enum StepState: Sendable, Equatable {
        case running, done, failed(String)
    }

    /// One executed step in the timeline.
    public struct Step: Sendable, Equatable, Identifiable {
        public var id: Int
        public var label: String
        public var source: Source
        public var state: StepState
    }

    public var task: String = ""
    /// The skill the run uses ("Using skill: …"), `nil` for a plain task.
    public var skillName: String?
    /// The task was started by voice without a touch (heard by the microphone, so not the
    /// owner's words): the run view says so wherever it offers "Run again" (which starts the
    /// same words as the owner's own, on that touch).
    public var heardByVoice: Bool = false
    /// The paired device that asked for the task (not the owner's words either).
    public var requestedBy: String?
    public var status: Status = .standingBy
    /// The core's step counter.
    public var stepNumber: Int = 0
    /// The step budget. Not shown: "step 2 of 40" would read as if 40 were coming.
    public var maxSteps: Int = 0
    /// The app the session is in.
    public var app: String?
    /// The element list of the latest prompt ("What Jarvis sees").
    public var sight: [PromptScreen.Element] = []
    /// The `App:` line of that prompt.
    public var sightApp: String?
    /// The element the model chose on it, and the verb (`tap`, `type`, …).
    public var chosen: UInt32?
    public var chosenVerb: String?
    public var steps: [Step] = []
    public var result: RunResult?
    /// Notes and IO failures, newest last.
    public var notes: [String] = []
    /// The model file on this phone the task runs with (`LocalModelEntry.id`); `nil` for any other
    /// model.
    public var model: String?
    /// What each reply took, in order; none from a model that does not count.
    public var costs: [ModelCost] = []
    /// While `status == .locked`: why the session waits, and for how long so far.
    public var lockReason: String?
    public var lockedWaitMs: UInt64 = 0
    /// Lock waits in this run so far.
    public var lockWaits: Int = 0
    /// While the session waits for something only the owner can do: the core's sentence ("Face
    /// ID or your passcode is needed in Acme."), and for how long so far.
    public var ownerReason: String?
    public var ownerWaitMs: UInt64 = 0

    /// The actions that act on an element of the list.
    private static let verbsWithElement: Set<String> = ["tap", "long_press", "type", "clear", "scroll", "swipe"]

    private var modelChoseSinceLastAct = false
    private var lastReplyAction: String?

    public init(task: String = "", maxSteps: Int = 0, skillName: String? = nil, heardByVoice: Bool = false,
                requestedBy: String? = nil, model: String? = nil) {
        self.task = task
        self.maxSteps = maxSteps
        self.skillName = skillName
        self.heardByVoice = heardByVoice
        self.requestedBy = requestedBy
        self.model = model
    }

    /// Beside "Run again" when the words were not the owner's own: that touch makes them so,
    /// and Jarvis then asks less before it types them.
    public var runAgainMark: String? {
        if heardByVoice { return "Started by voice. If you tap Run again, Jarvis takes the words as yours." }
        if let requestedBy { return "Asked for by \(requestedBy). If you tap Run again, Jarvis takes the words as yours." }
        return nil
    }

    /// There is a task, and nothing has come from its run yet. The run view is up by then, and
    /// "Standing by" over a task that was just started reads as if nothing happened.
    public var isStarting: Bool { status == .standingBy && result == nil && !task.isEmpty }

    /// Whether the view offers the words again, to be changed: the task is over and did not do
    /// what was asked. ("Run again" alone starts the very words that did not work.)
    public var canChangeWords: Bool {
        guard let result, !task.isEmpty else { return false }
        return result.outcome.status != .success
    }

    public var isRunning: Bool {
        switch status {
        case .driving, .replaying, .needsYou, .locked: true
        case .standingBy, .done, .stopped: false
        }
    }

    /// The control `request` asks about, as the owner would call it ("Button “Delete
    /// account”"), when the request came from a model step; for the confirmation sheet. The
    /// core says which element that is, if any: a reply can name one that its action does not
    /// use. Its number is that of the latest list only when the reply chose it there.
    public func askedElement(for request: ConfirmRequest) -> String? {
        guard let index = request.target?.element, index == chosen,
              let element = sight.first(where: { $0.index == index }) else { return nil }
        let name = element.label.isEmpty ? element.placeholder ?? "" : element.label
        let kind = OwnerText.control(element.role)
        return name.isEmpty ? kind : "\(kind) \u{201C}\(name)\u{201D}"
    }

    /// `SETTINGS · STEP 2`; the app alone once the run is over.
    public var caption: String { caption(appName: { $0 }) }

    /// - Parameter appName: an app's name for its id. A learned task reads no list of the screen,
    ///   which would have the name.
    public func caption(appName: (String) -> String) -> String {
        let place = (sightAppName ?? app.map(appName) ?? "Jarvis").uppercased()
        return stepNumber > 0 && result == nil ? "\(place) · STEP \(stepNumber)" : place
    }

    /// The app of the latest list, without its id.
    public var sightAppName: String? { sightApp.map(Self.appName) }

    /// The steps as the screen lists them. A learned step names its control by its place only; the
    /// Live view (`captions`, one for each step) has seen what stands there: "Tap “Wi-Fi”"
    /// instead of "Tap the learned control".
    public func shownSteps(captions: [String]) -> [Step] {
        guard captions.count == steps.count else { return steps }
        return zip(steps, captions).map { step, caption in
            guard step.source == .replay, !caption.isEmpty else { return step }
            var step = step
            step.label = OwnerText.caption(caption)
            return step
        }
    }

    /// `Settings (com.apple.Preferences)` → `Settings`.
    static func appName(_ header: String) -> String {
        if let paren = header.range(of: " (", options: .backwards), header.hasSuffix(")") {
            return String(header[..<paren.lowerBound])
        }
        return header
    }

    public mutating func apply(_ event: RunEvent) {
        switch event {
        case .prompt(let parts):
            let screen = PromptScreen(conversation: parts)
            sight = screen.elements
            sightApp = screen.app
            chosen = nil
            chosenVerb = nil
        case .reply(let text):
            modelChoseSinceLastAct = true
            if let json = Self.firstJSONObject(text) {
                chosenVerb = json["action"]?.stringValue
                // A server that does not hold the model to the schema lets it name an element
                // with an action that uses none; the core ignores that, and so does the screen.
                chosen = Self.verbsWithElement.contains(chosenVerb ?? "") ? json["element"]?.numberValue.map(\.clampedUInt32) : nil
                lastReplyAction = chosenVerb
            }
        case .cost(let cost):
            costs.append(cost)
        case .update(let update):
            apply(update)
        }
    }

    private mutating func apply(_ update: DriverUpdate) {
        switch update {
        case .started(let spec):
            let budget = maxSteps
            let skill = skillName
            let device = spec.remote ? requestedBy ?? "a paired device" : nil
            self = LiveRun(task: spec.text, maxSteps: budget, skillName: skill, heardByVoice: spec.voice, requestedBy: device)
            status = .driving
        case .effect(let effect, _):
            switch effect {
            case .act, .callTool:
                let source: Source
                if case .callTool = effect { source = .tool } else { source = modelChoseSinceLastAct ? .model : .replay }
                modelChoseSinceLastAct = false
                steps.append(Step(id: steps.count + 1, label: label(for: effect), source: source, state: .running))
                status = source == .replay ? .replaying : .driving
            case .confirm, .askUser:
                status = .needsYou
            case .observe, .infer, .finished, .awaitUnlock, .awaitOwner:
                break
            }
        case .progress(let p):
            stepNumber = Int(p.step)
            if let a = p.app { app = a }
            if let action = p.lastAction, let last = steps.indices.last, steps[last].state == .running {
                steps[last].label = describe(action, source: steps[last].source)
            }
        case .confirmationPending, .questionPending:
            status = .needsYou
        case .awaitingUnlock(let reason, let waited):
            if status != .locked { lockWaits += 1 }
            status = .locked
            lockReason = reason
            lockedWaitMs = waited
        case .lockDetected(let kind):
            notes.append("the phone locked while waiting for \(kind.rawValue)")
        case .unlockWaitEnded:
            if status == .locked { status = .driving }
            lockReason = nil
            lockedWaitMs = 0
        case .awaitingOwner(_, let reason, let waited):
            status = .needsYou
            ownerReason = reason
            ownerWaitMs = waited
        case .ownerWaitEnded:
            if status == .needsYou { status = .driving }
            ownerReason = nil
            ownerWaitMs = 0
        case .ioFailed(let kind, let message, _):
            notes.append("\(kind.rawValue): \(message)")
        case .note(let note):
            notes.append(note)
        case .effectCompleted(let effect, let event):
            if case .actResult(let r) = event, let last = steps.indices.last {
                steps[last].state = r.ok ? .done : .failed(r.error ?? "failed")
            }
            if case .toolResult(let r) = event, let last = steps.indices.last {
                steps[last].state = r.ok ? .done : .failed(r.error ?? "failed")
            }
            if case .confirm = effect { status = .driving }
            if case .askUser = effect { status = .driving }
        case .finished(let r):
            result = r
            status = r.outcome.status == .success ? .done : .stopped
            for i in steps.indices where steps[i].state == .running {
                steps[i].state = .failed("not finished")
            }
        }
    }

    private func label(for effect: Effect) -> String {
        if case .callTool(let call) = effect { return Self.toolTitle(call.name) }
        if let verb = lastReplyAction, let index = chosen, let e = sight.first(where: { $0.index == index }) {
            return "\(verb.capitalized) \(Self.quoted(e))"
        }
        return "Step \(steps.count + 1)"
    }

    /// A control by its name, else by its kind.
    private static func quoted(_ e: PromptScreen.Element) -> String {
        e.label.isEmpty ? "the \(OwnerText.control(e.role).lowercased())" : "\u{201C}\(e.label)\u{201D}"
    }

    /// A short, value-free description of an action: typed text is a length, and of a link only
    /// the site is said (the rest can hold a name or a code). These words are also kept
    /// (`RunLog`).
    func describe(_ action: Action, source: Source) -> String {
        // A learned step names its control by position only, which says nothing to the owner.
        func target(_ index: UInt32?) -> String {
            guard let index else { return "" }
            guard source == .model, let e = sight.first(where: { $0.index == index }) else { return "the learned control" }
            return Self.quoted(e)
        }
        switch action {
        case .tap(let e): return "Tap \(target(e))"
        case .longPress(let e, _): return "Press and hold \(target(e))"
        case .type(let e, let text, let submit):
            return "Type \(RunLog.length(of: text)) into \(target(e))" + (submit ? " and submit" : "")
        case .clear(let e): return "Clear \(target(e))"
        case .scroll(let d, _): return "Scroll \(Self.name(d))"
        case .swipe(let d, _): return "Swipe \(Self.name(d))"
        case .tapPoint: return "Tap a spot on the screen"
        case .pressHome: return "Go home"
        case .openApp(let app): return "Open \(KnownApps.name(of: app) ?? app)"
        case .openUrl(let url): return "Open \(URL(string: url)?.host() ?? "a link")"
        case .wait: return "Wait a moment"
        case .callTool(let name, _): return Self.toolTitle(name)
        case .askUser: return "Ask you"
        case .look: return "Look at the screen"
        case .done: return "Finish"
        case .fail: return "Give up"
        }
    }

    /// The native tools in the owner's words; any other tool by its name, `clock_now` →
    /// `Clock now`. The step also carries "app action" (`Source.title`).
    static func toolTitle(_ name: String) -> String {
        if let step = ToolWording.step(name) { return step }
        let words = name.replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces)
        return words.isEmpty ? "App action" : words.prefix(1).uppercased() + words.dropFirst()
    }

    static func name(_ d: Direction) -> String {
        switch d {
        case .up: "up"
        case .down: "down"
        case .left: "left"
        case .right: "right"
        }
    }

    /// The first `{…}` object in a reply (models may wrap it in prose or fences).
    static func firstJSONObject(_ text: String) -> JSONValue? {
        guard let start = text.firstIndex(of: "{"), let end = text.lastIndex(of: "}"), start < end else { return nil }
        return try? JSONValue(parsing: String(text[start...end]))
    }
}
