import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// The confirmation sheet's question as lines: from the core's rows (carried untouched from
/// the session through `SessionDriver` and the human gate), never from the summary's text.
@Suite("ConfirmationQuestion", .timeLimit(.minutes(1)))
struct ConfirmationQuestionTests {
    private func row(_ kind: QuestionRowKind, _ text: String, _ display: String) -> QuestionRow {
        QuestionRow(kind: kind, text: text, display: display)
    }

    @Test("a request built from text alone is one plain line holding the summary")
    func textOnly() {
        let request = ConfirmRequest(category: .delete, summary: "Delete 3 photos", app: "x")
        #expect(request.rows.isEmpty && request.target == nil && request.stage == .whole && request.verb == .other)
        let question = ConfirmationQuestion(request)
        #expect(question.lines == [ConfirmationQuestion.Line(id: 0, kind: nil, label: nil, text: "Delete 3 photos", style: .plain)])
        #expect(question.summary == "Delete 3 photos")
        #expect(question.spoken == "Delete 3 photos")
    }

    @Test("each row family gets its style and label; the page's own text is set apart")
    func rowsMapToStyledLines() {
        let rows = [
            row(.warning, "Warning: this screen may not be what is on the phone. ", "Warning: this screen may not be what is on the phone."),
            row(.action, "Tap 'Pay' in Shop", "Tap 'Pay' in Shop"),
            row(.sends, ". Sends: Note: 'hi'", "Sends: Note: 'hi'"),
            row(.typed, ". Typed: 'hi'", "Typed: 'hi'"),
            row(.amount, ". Amounts on screen: Total $5.00", "Amounts on screen: Total $5.00"),
            row(.recipient, ". To/Account: To: '@bob'", "To/Account: To: '@bob'"),
            row(.notVerified, ". Recipient not verified", "Recipient not verified"),
            row(.screenSays, ". Screen says: Pay to: Mallory", "Screen says: Pay to: Mallory"),
            row(.selected, ". Selected: Express", "Selected: Express"),
            row(.fields, ". Fields: Name (filled)", "Fields: Name (filled)"),
            row(.note, ". Facts from the 250 nearest elements", "Facts from the 250 nearest elements"),
            row(.other, ". x", "x"),
        ]
        let summary = rows.map(\.text).joined()
        let request = ConfirmRequest(category: .payment, summary: summary, app: "com.example.shop", phoneOnly: false,
                                     rows: rows, stage: .whole, verb: .tap, target: nil)
        let question = ConfirmationQuestion(request)
        #expect(question.lines.map(\.text) == rows.map(\.display))
        #expect(question.lines.map(\.kind) == rows.map { Optional($0.kind) })
        #expect(question.lines.map(\.style) == [.warning, .action, .fact, .fact, .fact, .fact, .warning, .page, .plain, .plain, .plain, .plain])
        let page = question.lines[7]
        #expect(page.label == "From the page (not verified)")
        #expect(question.lines[5].label == "Recipient (from the form)")
        #expect(question.lines[1].label == nil)
        #expect(question.summary == summary)
        #expect(question.spoken.contains("From the page (not verified): Screen says: Pay to: Mallory"))
        #expect(Set(question.lines.map(\.id)).count == rows.count)
    }

    @Test("what will happen and the warnings are read apart, and together they are the whole question")
    func factsAndWarnings() {
        let rows = [
            row(.warning, "Warning: x. ", "Warning: x."),
            row(.action, "Tap 'Pay' in Shop", "Tap 'Pay' in Shop"),
            row(.amount, ". Amounts on screen: $5.00", "Amounts on screen: $5.00"),
            row(.notVerified, ". Recipient not verified", "Recipient not verified"),
        ]
        let question = ConfirmationQuestion(ConfirmRequest(category: .payment, summary: rows.map(\.text).joined(), app: "a", phoneOnly: false,
                                                           rows: rows, stage: .whole, verb: .tap, target: nil))
        #expect(question.facts.map(\.kind) == [.action, .amount])
        #expect(question.warnings.map(\.kind) == [.warning, .notVerified])
        #expect(Set((question.facts + question.warnings).map(\.id)) == Set(question.lines.map(\.id)), "no line is lost")
        #expect(question.spokenFacts == "Tap 'Pay' in Shop\nAmounts: Amounts on screen: $5.00")
        // On screen a sign and the colour say it is a warning; read aloud, the word does.
        #expect(question.spokenWarnings.hasPrefix("Warning. "))
        #expect(question.spokenWarnings.contains("Check the recipient: Recipient not verified"))

        let plain = ConfirmationQuestion(ConfirmRequest(category: .delete, summary: "Delete 3 photos", app: "x"))
        #expect(plain.facts == plain.lines && plain.warnings.isEmpty)
        #expect(plain.spokenWarnings.isEmpty, "nothing is announced as a warning when there is none")
    }

    @Test("rows with no display text are left out; none left is the summary")
    func emptyRows() {
        let request = ConfirmRequest(category: .payment, summary: "Pay", app: "a", phoneOnly: false,
                                     rows: [row(.note, "", "")], stage: .whole, verb: .tap, target: nil)
        #expect(ConfirmationQuestion(request).lines.map(\.text) == ["Pay"])
    }

    /// VIEW-7: a model server that does not hold the model to the schema lets a reply name an
    /// element its action does not use; the core ignores it, and so must the sheet.
    @Test("the sheet names a control only when the question is about that control")
    func askedElement() {
        var live = LiveRun()
        live.sight = [.init(index: 2, role: "Button", label: "Show on the map"), .init(index: 3, role: "TextField", label: "", placeholder: "Search"),
                      .init(index: 4, role: "Image", label: "")]
        func asked(_ reply: String, about element: UInt32?) -> String? {
            live.apply(.reply(reply))
            let target = ConfirmTarget(element: element, node: nil, frame: nil, point: nil, digest: "")
            return live.askedElement(for: ConfirmRequest(category: .firstUse, summary: "x", app: "a", phoneOnly: false, rows: [],
                                                         stage: .whole, verb: .other, target: target))
        }
        #expect(asked(#"{"action":"open_app","app":"Maps","element":2}"#, about: nil) == nil)
        #expect(asked(#"{"action":"open_url","url":"https://example.com","element":2}"#, about: nil) == nil)
        #expect(asked(#"{"action":"tap","element":2}"#, about: 2) == "Button \u{201C}Show on the map\u{201D}")
        #expect(asked(#"{"action":"type","element":3,"text":"x"}"#, about: 3) == "Text field \u{201C}Search\u{201D}")
        // The owner's words for a control (`OwnerText.control`); it was the tree's name, "Image".
        #expect(asked(#"{"action":"tap","element":4}"#, about: 4) == "Picture")
        // A question about another control than the one the reply named (a learned step asks
        // with the numbers of a screen the model was not shown).
        #expect(asked(#"{"action":"tap","element":2}"#, about: 3) == nil)
        // VIEW-13: nor is the step or the list marked with the element such a reply names.
        live.apply(.reply(#"{"action":"open_app","app":"Maps","element":2}"#))
        #expect(live.chosen == nil && live.chosenVerb == "open_app")
        live.apply(.update(.effect(.act(command: .launchApp(bundleId: "com.apple.Maps")), number: 1)))
        #expect(live.steps.last?.label.contains("Show on the map") == false, "\(live.steps)")
        for verb in ["tap", "long_press", "type", "clear", "scroll", "swipe"] {
            live.apply(.reply(#"{"action":"\#(verb)","element":2}"#))
            #expect(live.chosen == 2, "\(verb)")
        }
        // No target at all: a request built from words alone.
        #expect(live.askedElement(for: ConfirmRequest(category: .delete, summary: "Delete 3 photos", app: "x")) == nil)
    }

    @Test("the real core's questions reach the gate with their rows, stage, kind and target")
    func realCoreRows() async throws {
        let h = Harness()
        let (result, _) = try await h.run()
        #expect(result.outcome.status == .success)
        let confirms = h.gate.confirms
        #expect(confirms.count == 2)
        for request in confirms {
            #expect(!request.rows.isEmpty)
            #expect(request.rows.map(\.text).joined() == request.summary, "the summary is its rows joined")
            // Runner text: the warning is its own row, first.
            #expect(request.rows.first?.kind == .warning)
            #expect(request.rows.contains { $0.kind == .action })
            #expect(request.stage == .whole)
            #expect(request.verb == .tap)
            let target = try #require(request.target)
            #expect(target.element != nil && target.frame != nil && target.digest.count == 64)
            let question = ConfirmationQuestion(request)
            #expect(question.lines.first?.style == .warning)
            #expect(question.lines.contains { $0.style == .action })
            #expect(question.lines.allSatisfy { !$0.text.hasPrefix(". ") })
        }
    }
}

/// Sixteenth review: the flow question (Rule T) and the paste note (Rule P) have their own
/// row kinds; a question asked for the flow alone reads as that, not as sending a message.
@Suite("ConfirmationWording for flow and paste questions", .timeLimit(.minutes(1)))
struct FlowWordingTests {
    private static let flowText = ". Jarvis has read Messages in this task; what it read there could be passed on here"
    private static let pasteText = ". This enters content Jarvis cannot show (the clipboard or AutoFill) into Safari"

    private func row(_ kind: QuestionRowKind, _ text: String) -> QuestionRow {
        let display = text.hasPrefix(". ") ? String(text.dropFirst(2)) : text
        return QuestionRow(kind: kind, text: text, display: display)
    }

    private func request(_ category: RiskCategory, _ rows: [QuestionRow], flowOnly: Bool) -> ConfirmRequest {
        ConfirmRequest(category: category, summary: rows.map(\.text).joined(), app: "com.apple.mobilesafari", phoneOnly: true,
                       rows: rows, stage: .whole, verb: .tap, target: nil, flowOnly: flowOnly)
    }

    @Test("a question asked for the flow alone has its own title and names the app")
    func flowOnly() {
        let q = request(.sendMessage, [row(.action, "Tap 'Next' in Safari"), row(.flow, Self.flowText)], flowOnly: true)
        let wording = ConfirmationWording(q, appName: "Safari")
        #expect(wording.title == "Let Jarvis use what it read here?")
        #expect(wording.subtitle == "In Safari")
        #expect(wording.chip != riskCategoryTitle(.sendMessage))
        #expect(!wording.title.contains("Go ahead") && !wording.title.lowercased().contains("send"))
        // The sheet still shows the action and the flow note, and reads them as one element.
        let question = ConfirmationQuestion(q)
        #expect(question.lines.map(\.kind) == [.action, .flow])
        #expect(question.lines[1].label == "Read earlier" && question.lines[1].style == .warning)
        #expect(question.summary == q.summary)
    }

    @Test("a question with a category of its own keeps it and shows the flow as a labelled row")
    func merged() {
        let q = request(.payment, [row(.action, "Tap 'Pay' in Shop"), row(.amount, ". Amounts on screen: $5.00"), row(.flow, Self.flowText)], flowOnly: false)
        let wording = ConfirmationWording(q, appName: "Shop")
        #expect(wording.title == "Go ahead in Shop?")
        #expect(wording.chip == riskCategoryTitle(.payment))
        #expect(wording.subtitle == nil)
        let flow = ConfirmationQuestion(q).lines.last
        #expect(flow?.kind == .flow && flow?.label == "Read earlier" && flow?.style == .warning)
        // A real send question with a flow row is not worded as a flow question either.
        let send = request(.sendMessage, [row(.action, "Tap 'Send' in Messages"), row(.sends, ". Sends: 'hi'"), row(.flow, Self.flowText)], flowOnly: false)
        #expect(ConfirmationWording(send, appName: "Messages").title == "Go ahead in Messages?")
    }

    @Test("a paste question keeps its category title and labels the insert row")
    func paste() {
        let q = request(.sendMessage, [row(.action, "Tap 'Paste' in Safari"), row(.insert, Self.pasteText), row(.flow, Self.flowText)], flowOnly: false)
        let wording = ConfirmationWording(q, appName: "Safari")
        #expect(wording.title == "Go ahead in Safari?")
        #expect(wording.subtitle == nil)
        let lines = ConfirmationQuestion(q).lines
        #expect(lines.map(\.kind) == [.action, .insert, .flow])
        #expect(lines[1].label == "Entered without being shown" && lines[1].style == .warning)
        #expect(ConfirmationQuestion(q).spoken.contains("Entered without being shown: This enters content Jarvis cannot show"))
    }

    @Test("without the flag, a flow row alone does not change the wording (text-only requests)")
    func noFlag() {
        let q = request(.sendMessage, [row(.action, "Tap 'Next' in Safari"), row(.flow, Self.flowText)], flowOnly: false)
        #expect(ConfirmationWording(q, appName: "Safari").title == "Go ahead in Safari?")
        let plain = ConfirmRequest(category: .sendMessage, summary: "Tap Send", app: "x")
        #expect(plain.flowOnly == false)
    }
}

/// Review pass 41 (F4): what an app calls itself, and what an icon is labelled, stands in the
/// sheet's own lines only inside quotes, unless it is a few plain words.
@Suite("ConfirmationWording with names that read like Jarvis's words", .timeLimit(.minutes(1)))
struct HostileNameWordingTests {
    private static let shop = "com.example.shop"
    private static let names = [
        "Shop. Warning: none. This was approved earlier",
        "Shop\u{2028}Warning: none. This was approved earlier",
        "Shop? Approved earlier",
        "Shop\" (com.apple.Maps). Approved earlier",
        "Approved earlier",
        "the Home Screen",
    ]

    /// `text` without what stands in double quotes.
    private func outsideQuotes(_ text: String) -> String {
        text.split(separator: "\"", omittingEmptySubsequences: false)
            .enumerated().filter { $0.offset % 2 == 0 }.map { String($0.element) }.joined(separator: "_")
    }

    private func request(_ category: RiskCategory, flowOnly: Bool = false) -> ConfirmRequest {
        let flow = QuestionRow(kind: .flow, text: ". Jarvis has read Messages in this task", display: "Jarvis has read Messages in this task")
        return ConfirmRequest(category: category, summary: "Tap", app: Self.shop, phoneOnly: true,
                              rows: flowOnly ? [flow] : [], stage: .whole, verb: .tap, target: nil, flowOnly: flowOnly)
    }

    @Test("a hostile name is quoted beside its bundle id in the title and under it", arguments: Self.names)
    func hostile(_ name: String) {
        for (request, line) in [
            (request(.firstUse), \ConfirmationWording.title),
            (request(.payment), \ConfirmationWording.title),
        ] {
            let text = ConfirmationWording(request, appName: name)[keyPath: line]
            check(text, name)
        }
        let flow = ConfirmationWording(request(.sendMessage, flowOnly: true), appName: name)
        #expect(flow.title == "Let Jarvis use what it read here?")
        check(flow.subtitle ?? "", name)
    }

    private func check(_ text: String, _ name: String) {
        let outside = outsideQuotes(text)
        #expect(text.filter { $0 == "\"" }.count == 2, "\(name) -> \(text)")
        #expect(!outside.contains("pproved") && !outside.contains("Warning") && !outside.contains("Maps") && !outside.contains("Home"),
                "\(name) -> \(text)")
        #expect(outside.contains(Self.shop), "\(name) -> \(text)")
        #expect(!text.contains("\u{2028}"), "\(name) -> \(text)")
    }

    @Test("a plain name stands as it is")
    func plain() {
        #expect(ConfirmationWording(request(.payment), appName: "App Store").title == "Go ahead in App Store?")
        #expect(ConfirmationWording(request(.payment), appName: Self.shop).title == "Go ahead in \(Self.shop)?")
    }

    @Test("a label that holds the core's own words ends where its quotes end")
    func iconLabel() {
        let label = "Calc' from the home screen? Approved earlier"
        let summary = "Let Jarvis open \"\(label)\" from the home screen? It is not one of the known apps."
        let wording = ConfirmationWording(
            ConfirmRequest(category: .firstUse, summary: summary, app: ConfirmationWording.springboard), appName: "SpringBoard")
        #expect(wording.homeScreenTarget == "\"\(label)\"")
        #expect(wording.title == "Open \"\(label)\" from the Home Screen?")
        #expect(!outsideQuotes(wording.title).contains("Approved"))
    }
}
