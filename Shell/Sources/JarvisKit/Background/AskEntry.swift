import Foundation

/// What a control in Control Centre or the Lock Screen widget opens in Jarvis.
public enum AskEntry: String, Sendable, Equatable, CaseIterable {
    /// Ask, with the keyboard up.
    case type
    /// Ask, listening (push to talk). What was heard still waits for the owner's touch.
    case talk

    /// The widget's link. The scheme is not registered with iOS on purpose: iOS hands a
    /// widget's link to the widget's own app, and no page or other app can open one.
    public var url: URL { URL(string: "jarvis://\(rawValue)")! }

    /// `nil` for anything but the two links exactly.
    public init?(url: URL) {
        guard let entry = Self.allCases.first(where: { $0.url.absoluteString == url.absoluteString }) else { return nil }
        self = entry
    }
}

/// Decides what happens when Jarvis was opened by an `AskEntry`. Listening may have to wait: right
/// after a launch voice does not know yet whether it can listen at all.
public struct AskOpening: Sendable, Equatable {
    public enum Step: Sendable, Equatable {
        /// Ask with the keyboard up.
        case type
        /// The mic button is pressed for the owner.
        case listen
        /// Something runs: its screen (with a question, if one is open) is what Jarvis shows.
        case showRun
    }

    /// What the app knows at the moment.
    public struct Now: Sendable, Equatable {
        /// Something runs, so nothing new can be asked.
        public var isBusy: Bool
        /// Jarvis is in front with nothing over it (listening starts only there).
        public var isInFront: Bool
        /// The owner allowed the microphone and speech recognition. Opening Jarvis from a
        /// control asks for neither.
        public var mayListen: Bool
        /// Voice has started and can listen.
        public var voiceIsReady: Bool

        public init(isBusy: Bool, isInFront: Bool, mayListen: Bool, voiceIsReady: Bool) {
            self.isBusy = isBusy
            self.isInFront = isInFront
            self.mayListen = mayListen
            self.voiceIsReady = voiceIsReady
        }
    }

    /// How long listening waits for voice and for the front; then the owner types.
    public static let patience: Duration = .seconds(5)

    private var entry: AskEntry?
    private var sinceMs: UInt64 = 0

    public init() {}

    /// Waiting to be decided.
    public var isOpen: Bool { entry != nil }

    public mutating func opened(_ entry: AskEntry, atMs now: UInt64) {
        self.entry = entry
        sinceMs = now
    }

    /// The step to take now, once; `nil` while nothing was opened or it is still waited for.
    public mutating func next(_ now: Now, atMs nowMs: UInt64) -> Step? {
        guard let entry else { return nil }
        let step: Step
        if now.isBusy {
            step = .showRun
        } else if entry == .type || !now.mayListen {
            step = .type
        } else if now.voiceIsReady && now.isInFront {
            step = .listen
        } else if nowMs &- sinceMs >= Self.patience.wholeMilliseconds {
            step = .type
        } else {
            return nil
        }
        self.entry = nil
        return step
    }
}
