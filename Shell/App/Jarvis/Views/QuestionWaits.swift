import SwiftUI
import JarvisKit

/// "Jarvis waits for your answer": over every page while the owner has put a question aside
/// (`OpenQuestion`). A touch opens the question again; nothing here answers it.
struct QuestionWaitsRow: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        Button { model.bringQuestionBack() } label: {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(.guardrail, size: Theme.iconStandard).foregroundStyle(Theme.warning)
                Text("Jarvis waits for your answer")
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textSecondary)
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.vertical, Theme.gapSmall)
            .frame(maxWidth: .infinity, minHeight: Theme.minTarget)
            .background(Theme.warningFill)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityHint("Opens the question again.")
        .accessibilityIdentifier("question.waits")
        // Who cannot see the row come up hears it.
        .onAppear { announce("Jarvis waits for your answer") }
    }
}

/// The row above the page, not over it: at no text size does it cover anything.
private struct QuestionWaits: ViewModifier {
    @EnvironmentObject private var model: AppModel

    func body(content: Content) -> some View {
        VStack(spacing: 0) {
            if model.question.isAside { QuestionWaitsRow() }
            content
        }
        .background(Theme.ground.ignoresSafeArea())
    }
}

extension View {
    func questionWaits() -> some View { modifier(QuestionWaits()) }
}
