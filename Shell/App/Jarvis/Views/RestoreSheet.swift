import SwiftUI
import JarvisCore
import JarvisKit

/// Restoring a backup (`BackupRestore`): its passphrase, what it would change with a switch for
/// each part, and what was done. Closing the sheet before the last touch changes nothing.
struct RestoreSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Bindable var restore: BackupRestore
    @State private var passphrase = ""
    /// The page that has been in sight for a moment.
    @State private var seen: BackupRestore.Step?

    /// The button of a new page takes the place of the last one: the second half of a double
    /// tap on Open must not restore a file nobody has looked at.
    private var isNew: Bool { seen != restore.step }

    var body: some View {
        SheetPage(detents: [.large]) {
            Text("Restore a backup")
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("restore.title")
            switch restore.step {
            case .opening:
                BusyLine(text: "Reading the file")
            case .passphrase:
                Text("It is encrypted. Enter the passphrase that was chosen when it was made.")
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                PassphraseField(label: "Passphrase", text: $passphrase, identifier: "restore.passphrase", submit: unlock)
                if restore.isUnlocking { BusyLine(text: "Opening it") }
            case .preview(let preview):
                RestorePreview(preview: preview, choice: $restore.choice)
            case .done(let result):
                RestoreResult(result: result)
            case .ended(let why):
                Label {
                    Text(why).font(Theme.body).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(.error, size: Theme.iconStandard)
                }
                .foregroundStyle(Theme.errorText)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("restore.ended")
            }
        } buttons: {
            // Beside the buttons, not in the list above: it is in sight wherever that stands.
            if let problem = restore.problem { InlineError(text: problem, identifier: "restore.error") }
            buttons
        }
        .onChange(of: restore.problem) { _, problem in
            if let problem { announce(problem) }
        }
        .task(id: restore.step) {
            try? await Task.sleep(for: .milliseconds(700))
            if !Task.isCancelled { seen = restore.step }
        }
        // Text that was typed or switches that were set do not go with a swipe.
        .interactiveDismissDisabled(isUnderWay)
    }

    private var isUnderWay: Bool {
        switch restore.step {
        case .preview: true
        case .passphrase: !passphrase.isEmpty
        case .opening, .done, .ended: false
        }
    }

    @ViewBuilder private var buttons: some View {
        switch restore.step {
        case .opening:
            cancel
        case .passphrase:
            AdaptiveStack {
                cancel
                Button("Open") { unlock() }
                    .buttonStyle(PrimaryButtonStyle())
                    .disabled(passphrase.isEmpty || restore.isUnlocking)
                    .accessibilityIdentifier("restore.unlock")
            }
        case .preview(let preview):
            AdaptiveStack {
                cancel
                Button("Restore") { restore.restore() }
                    .buttonStyle(PrimaryButtonStyle())
                    .disabled(isNew || !preview.changesSomething(restore.choice))
                    .accessibilityIdentifier("restore.restore")
            }
        case .done, .ended:
            Button("Done") { dismiss() }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(isNew)
                .accessibilityIdentifier("restore.close")
        }
    }

    private var cancel: some View {
        Button("Cancel") { dismiss() }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("restore.cancel")
    }

    private func unlock() {
        guard !passphrase.isEmpty, !restore.isUnlocking else { return }
        let typed = passphrase
        Task {
            await restore.unlock(typed)
            // A wrong one stays, to be corrected; one that was used is not kept.
            if restore.step != .passphrase { passphrase = "" }
        }
    }
}

// MARK: - What it would change

/// What the file holds and what would happen to it, with a switch for each part and for each
/// setting that would let Jarvis do more.
private struct RestorePreview: View {
    @EnvironmentObject private var model: AppModel
    var preview: BackupPreview
    @Binding var choice: BackupChoice

    private var made: String {
        let by = preview.appVersion.isEmpty ? "" : " by Jarvis \(preview.appVersion)"
        let at = preview.madeAt.map { " on \($0.formatted(date: .long, time: .shortened))" } ?? ""
        return at.isEmpty && by.isEmpty ? "The file does not say when it was made." : "The file says that it was made\(at)\(by)."
    }

    var body: some View {
        Text(made)
            .font(Theme.meta)
            .foregroundStyle(Theme.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("restore.made")
        Label {
            Text(BackupText.fromAnybody.text).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image.decorative(.warning, size: Theme.iconStandard)
        }
        .foregroundStyle(Theme.textPrimary)
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.warningFill, radius: Theme.radiusElement)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("restore.fromAnybody")
        Text(preview.changesSomething ? BackupText.restoreRules.text : "There is nothing in this file that this phone does not have already.")
            .font(Theme.body)
            .foregroundStyle(Theme.textSoft)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("restore.rules")

        if !preview.skills.isEmpty {
            RestorePart(kind: .skills, items: preview.skillItems(appName: model.name(ofApp:)), isOn: $choice.skills, identifier: "skills")
        }
        if !preview.workflows.isEmpty {
            RestorePart(kind: .workflows, items: preview.workflowItems(trigger: \.summary, step: words), isOn: $choice.workflows, identifier: "workflows")
        }
        if !preview.routines.isEmpty {
            RestorePart(kind: .routines, items: preview.routineItems(appName: model.name(ofApp:)), note: BackupText.routines.text,
                        isOn: $choice.routines, identifier: "routines")
        }
        if let settings = preview.settings { rules(settings) }
        if preview.pastTasksInFile > 0 { pastTasks }
        if !preview.notes.isEmpty { notes }
    }

    /// A step as the workflow screens word it; a skill by the name it has after this.
    private func words(_ step: Step) -> String {
        "\(step.kind.title): " + step.detail { id in
            preview.skillName(id) { onPhone in model.skillList.first { $0.id == onPhone }?.name }
        }
    }

    @ViewBuilder private func rules(_ changes: [SettingsChange]) -> some View {
        let quiet = changes.filter { !$0.loosens }, loosening = changes.filter(\.loosens)
        if !quiet.isEmpty {
            VStack(alignment: .leading, spacing: Theme.gap) {
                Toggle(isOn: $choice.settings) {
                    Text(BackupText.count(quiet.count, .settings)).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                }
                .tint(Theme.connected)
                .accessibilityIdentifier("restore.settings")
                ForEach(quiet) { change in
                    ChangeText(change: change)
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("restore.setting.\(change.id)")
                }
            }
            .restoreCard()
        }
        if !loosening.isEmpty {
            VStack(alignment: .leading, spacing: Theme.gap) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("More freedom for Jarvis").font(Theme.rowTitle).foregroundStyle(Theme.warning)
                    Text(BackupText.loosens.text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                ForEach(loosening) { change in
                    Toggle(isOn: Binding(
                        get: { choice.loosened.contains(change.id) },
                        set: { on in if on { choice.loosened.insert(change.id) } else { choice.loosened.remove(change.id) } }
                    )) {
                        ChangeText(change: change)
                    }
                    .tint(Theme.connected)
                    .accessibilityIdentifier("restore.loosen.\(change.id)")
                }
            }
            .restoreCard()
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("restore.loosens")
        }
    }

    private var pastTasks: some View {
        Group {
            if preview.pastTasks > 0 {
                Toggle(isOn: $choice.pastTasks) { pastTasksText }
                    .tint(Theme.connected)
                    .accessibilityIdentifier("restore.pastTasks")
            } else {
                pastTasksText.accessibilityElement(children: .combine)
            }
        }
        .restoreCard()
    }

    private var pastTasksNote: String {
        guard preview.pastTasks > 0 else { return "Already here, or without room here." }
        return "\(preview.pastTasks) new. They appear in Activity, marked as from a backup."
    }

    private var pastTasksText: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(BackupText.count(preview.pastTasksInFile, .history)).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            Text(pastTasksNote)
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var notes: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(preview.notes.enumerated()), id: \.offset) { _, note in
                Text(note).font(Theme.meta).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
            }
        }
        .restoreCard()
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("restore.notes")
    }
}

/// A setting with its value now and in the file.
private struct ChangeText: View {
    var change: SettingsChange

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(change.title).font(Theme.body).foregroundStyle(Theme.textPrimary)
            Text("Now: \(change.now)").font(Theme.meta).foregroundStyle(Theme.textSecondary)
            Text("Then: \(change.then)").font(Theme.meta).foregroundStyle(Theme.textSoft)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// The skills, workflows or routines of the file: how many are new, the names, and on demand
/// each with what starts it and what it does.
private struct RestorePart: View {
    var kind: BackupPartKind
    var items: [BackupItem]
    var note: String?
    @Binding var isOn: Bool
    var identifier: String
    @State private var isOpen = false

    private var hasNew: Bool { items.contains { $0.fate == .added } }

    private var names: String {
        items.prefix(4).map(\.name).joined(separator: ", ") + (items.count > 4 ? " and \(items.count - 4) more" : "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            if hasNew {
                Toggle(isOn: $isOn) { title }
                    .tint(Theme.connected)
                    .accessibilityIdentifier("restore.\(identifier)")
            } else {
                title.accessibilityElement(children: .combine).accessibilityIdentifier("restore.\(identifier)")
            }
            if let note {
                Text(note).font(Theme.meta).foregroundStyle(Theme.textSecondary).fixedSize(horizontal: false, vertical: true)
            }
            Button {
                withMotion(Theme.medium) { isOpen.toggle() }
            } label: {
                HStack(spacing: Theme.gapSmall) {
                    Text(isOpen ? "What is in them" : names)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSoft)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                    Image.decorative(isOpen ? .chevronDown : .chevronRight, size: Theme.iconStandard)
                        .foregroundStyle(Theme.textTertiary)
                }
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(isOpen ? "Closes the list" : "Shows what each does")
            .accessibilityValue(isOpen ? "open" : "closed")
            .accessibilityIdentifier("restore.list.\(identifier)")
            if isOpen {
                LazyVStack(alignment: .leading, spacing: Theme.gap) {
                    ForEach(items) { item in ItemText(item: item).accessibilityIdentifier("restore.\(identifier).\(item.id)") }
                }
            }
        }
        .restoreCard()
        .accessibilityElement(children: .contain)
    }

    private var title: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(BackupText.count(items.count, kind)).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            Text(BackupText.summary(items.map(\.fate))).font(Theme.meta).foregroundStyle(Theme.textSecondary)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct ItemText: View {
    var item: BackupItem

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(item.name).font(Theme.body).foregroundStyle(Theme.textPrimary)
            Text(BackupText.words(item.fate)).font(Theme.meta).foregroundStyle(item.fate == .added ? Theme.textSoft : Theme.textTertiary)
            ForEach(Array(item.lines.enumerated()), id: \.offset) { _, line in
                Text(line).font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.well, radius: Theme.radiusElement)
        .accessibilityElement(children: .combine)
    }
}

// MARK: - What was done

/// What was restored. New skills and workflows are off; each can be switched on here.
private struct RestoreResult: View {
    @EnvironmentObject private var model: AppModel
    var result: BackupResult
    @State private var problem: String?

    /// A skill or workflow that arrived, as it is now.
    private struct Row: Identifiable {
        var id: String
        var name: String
        var detail: String?
        var wasOn: Bool
        var isOn: Bool
    }

    private var skills: [Row] {
        result.skills.compactMap { arrived in
            guard let skill = model.skillList.first(where: { $0.id == arrived.id }) else { return nil }
            return Row(id: skill.id, name: skill.name, detail: skill.triggers.first.map { "When you say \u{201C}\($0)\u{201D}" },
                       wasOn: arrived.wasOn, isOn: skill.enabled)
        }
    }

    private var workflows: [Row] {
        result.workflows.compactMap { arrived in
            guard let workflow = model.workflowList.first(where: { $0.id == arrived.id }) else { return nil }
            return Row(id: workflow.id, name: workflow.name, detail: workflow.trigger.summary, wasOn: arrived.wasOn, isOn: workflow.enabled)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(BackupText.lines(result), id: \.self) { line in
                Text(line).font(Theme.body).foregroundStyle(Theme.textPrimary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("restore.done")
        if let problem { InlineError(text: problem, identifier: "restore.switch.error") }
        if !skills.isEmpty { switches("Skills", skills) { model.setSkillEnabled($0, id: $1) } }
        if !workflows.isEmpty { switches("Workflows", workflows) { model.setWorkflowEnabled($0, id: $1) } }
        Text(BackupText.afterwards.text)
            .font(Theme.meta)
            .foregroundStyle(Theme.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// `set` switches the one with the id on or off and says why when it could not.
    private func switches(_ title: String, _ rows: [Row], set: @escaping @MainActor (Bool, String) -> String?) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: title)
            LazyVStack(alignment: .leading, spacing: Theme.gap) {
                ForEach(rows) { row in
                    Toggle(isOn: Binding(get: { row.isOn }, set: { on in problem = set(on, row.id) })) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(row.name).font(Theme.body).foregroundStyle(Theme.textPrimary)
                            if let detail = row.detail { Text(detail).font(Theme.meta).foregroundStyle(Theme.textSecondary) }
                            if row.wasOn { Text("It was on in the backup.").font(Theme.meta).foregroundStyle(Theme.textSoft) }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    .tint(Theme.connected)
                    .accessibilityIdentifier("restore.on.\(row.id)")
                }
            }
            .restoreCard()
        }
    }
}

private extension View {
    /// A part of the sheet, on the sheet's ground.
    func restoreCard() -> some View {
        padding(Theme.gutter).frame(maxWidth: .infinity, alignment: .leading).card(fill: Theme.raised)
    }
}
