import SwiftUI
import JarvisKit

/// What the owner should know about Jarvis's own files, on Ask: what cannot be saved now, and
/// damaged files that were set aside, until they tap OK. Nothing is shown when all is well.
struct StorageCard: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if !model.storageProblems.isEmpty || !model.setAsideNotices.isEmpty {
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                ForEach(Array(model.storageProblems.enumerated()), id: \.offset) { index, problem in
                    line(problem, identifier: "ask.storage.problem.\(index)")
                }
                ForEach(model.setAsideNotices) { notice in
                    line(notice.text, identifier: "ask.storage.notice")
                }
                if !model.setAsideNotices.isEmpty {
                    Button("OK") { model.acknowledgeSetAside() }
                        .font(Theme.rowTitle)
                        .foregroundStyle(Theme.textPrimary)
                        .frame(minHeight: Theme.minTarget)
                        .accessibilityLabel("OK, I have read about the damaged files")
                        .accessibilityIdentifier("ask.storage.ok")
                }
            }
            .padding(Theme.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.warningFill, radius: Theme.radiusElement)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("ask.storage")
        }
    }

    private func line(_ text: String, identifier: String) -> some View {
        Label {
            Text(text).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image.decorative(.warning, size: Theme.iconStandard)
        }
        .foregroundStyle(Theme.textPrimary)
        .accessibilityIdentifier(identifier)
    }
}

/// Beside the rules: the last change of them is not on disk, although the switch shows it.
struct UnsavedRulesNote: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if let why = model.rulesUnsaved { InlineError(text: why, identifier: "rules.unsaved") }
    }
}
