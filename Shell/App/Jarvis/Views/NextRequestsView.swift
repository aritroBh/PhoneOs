import SwiftUI
import JarvisKit

/// What the owner wants done after the task that runs, in its order: on the task's page, where one
/// more can be typed while it runs, and on Ask while something is left.
struct NextRequests: View {
    @EnvironmentObject private var model: AppModel
    /// The page of a task.
    var takesMore = false
    @State private var isTyping = false
    @State private var text = ""
    @State private var problem: String?
    @FocusState private var focused: Bool

    /// The field stays with what is typed in it, also when the task ends meanwhile.
    private var showsField: Bool { takesMore && isTyping && (model.isRunning || !text.isEmpty) }
    private var offersField: Bool { takesMore && !isTyping && model.isRunning }

    var body: some View {
        let waiting = model.waiting
        if !waiting.requests.isEmpty || showsField || offersField {
            VStack(alignment: .leading, spacing: 10) {
                if !waiting.requests.isEmpty { SectionLabel(text: "Next") }
                ForEach(Array(waiting.requests.enumerated()), id: \.element.id) { index, request in
                    row(request, index: index)
                }
                if showsField, !waiting.isFull { field }
                if let problem { InlineError(text: problem, identifier: "next.problem") }
                if waiting.isFull, model.isRunning {
                    Text("Three can wait at once.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .accessibilityIdentifier("next.full")
                } else if offersField {
                    AddRowButton(title: "Do this next", identifier: "next.add") {
                        isTyping = true
                        focused = true
                    }
                }
                if waiting.needsTouch, !model.isRunning {
                    Button("Go on with the next one") {
                        problem = nil
                        model.goOnWithTheNext()
                    }
                    .buttonStyle(SecondaryButtonStyle())
                    // It can come up where Stop was a moment ago.
                    .strayTapGuard()
                    .accessibilityIdentifier("next.goOn")
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func row(_ request: WaitingRequest, index: Int) -> some View {
        HStack(alignment: .center, spacing: Theme.gapSmall) {
            VStack(alignment: .leading, spacing: 3) {
                Text(request.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textPrimary)
                    .lineLimit(4)
                    .accessibilityIdentifier("next.row.\(index)")
                if request.isPrivate {
                    Text("Gone when Jarvis is closed: it keeps no passwords or codes.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            Button { problem = model.removeWaiting(request.id) } label: {
                Image.decorative(.close, size: Theme.iconStandard)
                    .foregroundStyle(Theme.textSoft)
                    .frame(width: Theme.minTarget, height: Theme.minTarget)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Remove \u{201C}\(request.text)\u{201D}")
            .accessibilityIdentifier("next.remove.\(index)")
        }
        .padding(.leading, Theme.gutter)
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(radius: Theme.radiusElement)
    }

    private var field: some View {
        AdaptiveStack(spacing: Theme.gapSmall) {
            TextField("", text: $text, prompt: Text("Do this next").foregroundColor(Theme.textTertiary))
                .font(Theme.field)
                .focused($focused)
                .submitLabel(.done)
                .onSubmit(send)
                .fieldBox(radius: Theme.radiusField)
                .accessibilityLabel("Do this next")
                .accessibilityIdentifier("next.field")
            Button(action: send) { RoundIconLabel(icon: .send) }
                .buttonStyle(.plain)
                .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty)
                .accessibilityLabel("Add to what is done next")
                .accessibilityIdentifier("next.send")
        }
        // The field is not there yet when the button is touched.
        .onAppear { focused = true }
    }

    private func send() {
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty else {
            isTyping = false
            return
        }
        problem = model.doNext(text)
        if let problem { return announce(problem) }
        text = ""
        isTyping = false
        focused = false
        if !model.waiting.requests.isEmpty { announce("It is done next") }
    }
}

/// What the tasks right before this one found: this one waited for them and took their page.
struct AnswersBefore: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if !model.answersBefore.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                SectionLabel(text: "Before this")
                ForEach(Array(model.answersBefore.enumerated()), id: \.offset) { index, answer in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(answer.task).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                        Text(model.outcomeText(answer.text)).font(Theme.body).foregroundStyle(Theme.textPrimary)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(Theme.gutter)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card(radius: Theme.radiusElement)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("run.before.\(index)")
                }
            }
        }
    }
}
