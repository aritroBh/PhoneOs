import SwiftUI
import JarvisCore
import JarvisKit

/// The switch of a skill or a workflow. One that a backup file brought does not go on before the
/// owner has seen its words (`FileWords`): they count as the owner's from then on.
struct EntrySwitch<Label: View>: View {
    @EnvironmentObject private var model: AppModel
    var isOn: Bool
    /// `nil` when it is the owner's already.
    var words: FileWords?
    /// Why it could not be switched.
    @Binding var problem: String?
    /// Switches it on or off and says why when it could not.
    var set: @MainActor (Bool) -> String?
    @ViewBuilder var label: Label
    @State private var looking: FileWords?

    var body: some View {
        Toggle(isOn: Binding(
            get: { isOn },
            set: { on in
                if on, let words { looking = words } else { problem = set(on) }
            }
        )) {
            label
        }
        .tint(Theme.connected)
        .sheet(item: $looking) { words in
            FileWordsSheet(words: words) { problem = model.adopt(words) }
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }
}

/// What a skill or workflow from a file says, whole, with the button that makes it the owner's.
private struct FileWordsSheet: View {
    @Environment(\.dismiss) private var dismiss
    var words: FileWords
    var adopt: @MainActor () -> Void

    var body: some View {
        SheetPage(detents: [.large]) {
            Text(words.question)
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("fileWords.title")
            Label {
                Text(BackupText.becomeYours.text).font(Theme.body).fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image.decorative(.warning, size: Theme.iconStandard)
            }
            .foregroundStyle(Theme.textPrimary)
            .padding(Theme.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.warningFill, radius: Theme.radiusElement)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("fileWords.warning")
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                ForEach(Array(words.lines.enumerated()), id: \.offset) { _, line in
                    Text(line).font(Theme.body).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.raised)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("fileWords.words")
        } buttons: {
            AdaptiveStack {
                Button("Not now") { dismiss() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("fileWords.cancel")
                Button("Switch on") {
                    adopt()
                    dismiss()
                }
                .buttonStyle(PrimaryButtonStyle())
                .accessibilityIdentifier("fileWords.adopt")
                // It comes up under the finger that touched the switch.
                .strayTapGuard()
            }
        }
    }
}

extension AppModel {
    /// The words the owner has to look at before it can be switched on; `nil`: it is theirs.
    func fileWords(_ skill: Skill) -> FileWords? { FileWords(skill, appName: name(ofApp:)) }

    func fileWords(_ workflow: Workflow) -> FileWords? {
        FileWords(workflow, trigger: \.summary) { step in
            "\(step.kind.title): " + step.detail { id in skillList.first { $0.id == id }?.name }
        }
    }
}
