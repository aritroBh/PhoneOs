import Foundation

/// Whether Jarvis's own page comes to the front once a run has ended behind another app.
///
/// The result is on that page, and only there may voice read it aloud. But whatever the phone
/// shows goes out of the owner's sight for it, and often that is what they asked for ("Play my
/// playlist"). So it happens when the result is what they wait for, or when nobody looks.
enum AfterRun {
    /// What the owner's words ask for.
    enum Wish: Equatable {
        /// To be told something: "When does my flight leave?", "Check the weather".
        case answer
        /// An app in front: "Open Maps", "Play my playlist".
        case app
        /// Something done: "Turn off Wi-Fi".
        case deed
    }

    /// `words`: the task as the owner put it; `nil` for a workflow, whose name asks for nothing.
    /// `byVoice`: said to Jarvis, so the owner's hands and eyes may be elsewhere. `forAnother`: a
    /// paired device asked for it, and gets the result itself. `succeeded`: without a result there
    /// is nothing to read; a notification says that it did not work out. `inAwayMode`: the phone
    /// lies there dark and unlocked, and Jarvis's page keeps it so.
    static func showsJarvis(words: String?, byVoice: Bool, forAnother: Bool, succeeded: Bool, inAwayMode: Bool) -> Bool {
        if inAwayMode { return true }
        guard let words, succeeded, !forAnother else { return false }
        switch wish(words) {
        case .answer: return true
        case .deed: return byVoice
        case .app: return false
        }
    }

    /// Before the word that says what is wanted: "Jarvis, could you please …".
    private static let politeness: Set<String> = ["jarvis", "hey", "please", "can", "could", "would", "will", "you", "kindly", "now"]
    private static let appWords: Set<String> = [
        "open", "play", "show", "start", "launch", "watch", "listen", "stream", "navigate", "go", "take", "bring", "call", "ring", "dial",
    ]
    private static let answerWords: Set<String> = [
        "what", "when", "where", "who", "whose", "whom", "which", "why", "how", "is", "are", "am", "was", "were", "do", "does", "did",
        "has", "have", "had", "should", "tell", "read", "check", "find", "look", "count", "compare", "summarise", "summarize", "search",
    ]

    /// Wherever they stand ("Open Settings and tell me which iOS it has"): the app is only the way.
    private static let answerPhrases = [["tell", "me"], ["let", "me", "know"]]

    /// By the first word that says it, and by a question mark, which every language of the
    /// keyboard's has. Words nobody listed count as a deed: then the other app stays.
    static func wish(_ words: String) -> Wish {
        let asks = words.contains { "?？؟".contains($0) }
        let said = words.lowercased().split { !$0.isLetter }.map(String.init)
        if said.indices.contains(where: { at in answerPhrases.contains { said[at...].starts(with: $0) } }) { return .answer }
        let first = said.first { !politeness.contains($0) }
        guard let first else { return asks ? .answer : .deed }
        if appWords.contains(first) { return .app }
        return asks || answerWords.contains(first) ? .answer : .deed
    }
}
