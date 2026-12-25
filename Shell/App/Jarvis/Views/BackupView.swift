import SwiftUI
import UniformTypeIdentifiers
import JarvisKit

/// Backup: makes one file with what is the owner's in Jarvis, for the share sheet, says what is
/// not in it, and restores one. Pushed from Control.
struct BackupView: View {
    @EnvironmentObject private var model: AppModel
    @State private var form = BackupForm()
    @State private var contents: BackupContents?
    @State private var made: MadeBackup?
    @State private var making: Task<Void, Never>?
    @State private var problem: String?
    @State private var asksAboutOpenFile = false
    private enum Field { case passphrase, again }
    @FocusState private var typing: Field?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Backup", subtitle: BackupText.purpose.text, identifier: "backup.title")
                makeOne
                notInFile
                restoreOne
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { look() }
        // A backup was restored from here: there is more to back up now.
        .onChange(of: [model.skillList.count, model.workflowList.count, model.history.count]) { _, _ in look() }
        // The passphrase and the file go with the page.
        .onDisappear { startOver() }
        // An alert, not a dialog: iOS leaves the second button of a dialog out.
        .alert("Without a passphrase?", isPresented: $asksAboutOpenFile) {
            Button("Without one", role: .destructive) { form.acceptOpenFile() }
            Button("Choose a passphrase", role: .cancel) {}
        } message: {
            Text(BackupText.openWarning.text)
        }
    }

    // MARK: Making one

    private var makeOne: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Make a backup")
            VStack(alignment: .leading, spacing: Theme.gap) {
                if let made { ready(made) } else { questions }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    @ViewBuilder private var questions: some View {
        if let contents {
            Text(BackupText.holds(contents))
                .font(Theme.body)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("backup.contents")
            if !contents.leftOut.isEmpty { leftOut(contents.leftOut) }
            if contents.pastTasks > 0 {
                Toggle(isOn: $form.pastTasks) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("With \(BackupText.count(contents.pastTasks, .history))").font(Theme.body).foregroundStyle(Theme.textPrimary)
                        Text(BackupText.pastTasks.text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .tint(Theme.connected)
                .accessibilityIdentifier("backup.pastTasks")
            }
        }
        if form.isOpen {
            Label {
                Text("No passphrase: anyone who gets the file can read and change it.").font(Theme.meta)
                    .fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image.decorative(.warning, size: Theme.iconStandard)
            }
            .foregroundStyle(Theme.warning)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("backup.isOpen")
        } else {
            // On a small iPhone the second field lies under the keyboard: Return leads to it.
            PassphraseField(label: "Passphrase", text: $form.passphrase, identifier: "backup.passphrase", returnKey: .next) { typing = .again }
                .focused($typing, equals: .passphrase)
            PassphraseField(label: "The same passphrase again", text: $form.again, identifier: "backup.again", returnKey: .go) { makeFile() }
                .focused($typing, equals: .again)
            Text(BackupText.passphrase.text)
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            if !form.passphrase.isEmpty, let hint = form.problem {
                Text(hint)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("backup.hint")
            }
        }
        if let problem { InlineError(text: problem, identifier: "backup.error") }
        if making != nil {
            BusyLine(text: "Making the file")
        } else {
            Button("Make the backup") { makeFile() }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(contents == nil || form.protection == nil)
                .accessibilityIdentifier("backup.make")
            Button(form.isOpen ? "Choose a passphrase" : "Without a passphrase") {
                if form.isOpen { form.usePassphrase() } else { asksAboutOpenFile = true }
            }
            .buttonStyle(SecondaryButtonStyle())
            .disabled(contents == nil)
            .accessibilityIdentifier("backup.open")
        }
    }

    /// Things of the owner's that hold a secret or cannot be read, by name.
    private func leftOut(_ lines: [String]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Not in the file:").font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.warning)
            // Rarely more than one or two; a damaged store can have hundreds.
            ForEach(Array(lines.prefix(12).enumerated()), id: \.offset) { _, line in
                Text(line).font(Theme.meta).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
            }
            if lines.count > 12 {
                Text("And \(lines.count - 12) more.").font(Theme.meta).foregroundStyle(Theme.textSoft)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("backup.leftOut")
    }

    @ViewBuilder private func ready(_ made: MadeBackup) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("The backup is ready").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            Text(facts(made))
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("backup.ready")
        ShareLink(item: made.file) { Text("Save or send it") }
            .buttonStyle(PrimaryButtonStyle())
            .accessibilityIdentifier("backup.share")
        Text("Keep it outside this phone too, for example in iCloud Drive or on a computer. Jarvis keeps no copy: the file is gone when you leave this page.")
            .font(Theme.meta)
            .foregroundStyle(Theme.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
        Button("Make another") { startOver() }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("backup.another")
    }

    private func facts(_ made: MadeBackup) -> String {
        let size: String = Int64(made.bytes).formatted(.byteCount(style: .file))
        return [made.file.lastPathComponent, size, made.isOpen ? "no passphrase" : "encrypted"].joined(separator: " \u{00B7} ")
    }

    private func look() {
        do {
            contents = try model.backups.contents()
            problem = nil
        } catch {
            contents = nil
            problem = error.message
        }
    }

    private func makeFile() {
        guard making == nil, let protection = form.protection else { return }
        problem = nil
        making = Task {
            do throws(BackupProblem) {
                let file = try await model.makeBackup(protection, pastTasks: form.pastTasks)
                if Task.isCancelled {
                    BackupFile.removeShared()
                } else {
                    form.forgetPassphrase()
                    made = file
                    announce("The backup is ready")
                    await model.setup.backupMade()
                }
            } catch {
                problem = error.message
                announce(error.message)
            }
            making = nil
        }
    }

    private func startOver() {
        making?.cancel()
        form = BackupForm()
        made = nil
        BackupFile.removeShared()
    }

    // MARK: The rest

    private var notInFile: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Never in a backup")
            VStack(alignment: .leading, spacing: Theme.gap) {
                ForEach(BackupText.notInFile, id: \.self) { line in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(line.what.text).font(Theme.body).foregroundStyle(Theme.textPrimary)
                        Text(line.why.text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityElement(children: .combine)
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("backup.never")
        }
    }

    private var restoreOne: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Restore a backup")
            RestoreBackupRow().card()
            Text(BackupText.restoreRules.text)
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4)
        }
    }
}

/// The row that restores a backup: the file picker, then the sheet. For the backup screen and
/// the first run.
struct RestoreBackupRow: View {
    @EnvironmentObject private var model: AppModel
    @State private var picking = false
    @State private var picked: BackupRestore?

    var body: some View {
        Button {
            picking = true
        } label: {
            NavRow(icon: .restore, title: "Restore a backup", detail: "Choose the file")
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("backup.restore")
        // Any file: whether it is a backup is read from the file itself, not from its name.
        .fileImporter(isPresented: $picking, allowedContentTypes: [.data]) { picked = model.restoring($0) }
        .modifier(RestorePresenter(waiting: $picked))
    }
}

/// A field for the passphrase of a backup.
struct PassphraseField: View {
    var label: String
    @Binding var text: String
    var identifier: String
    /// What Return on the keyboard is called and does.
    var returnKey: SubmitLabel
    var submit: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(Theme.meta).foregroundStyle(Theme.textSecondary).accessibilityHidden(true)
            SecureField("", text: $text)
                .font(Theme.body)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)
                .submitLabel(returnKey)
                .onSubmit(submit)
                .fieldBox()
                .accessibilityLabel(label)
                .accessibilityIdentifier(identifier)
        }
    }
}

/// Something takes a moment.
struct BusyLine: View {
    var text: String

    var body: some View {
        HStack(spacing: Theme.gapSmall) {
            ProgressView().controlSize(.small).tint(Theme.textSoft)
            Text(text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
        }
        .accessibilityElement(children: .combine)
    }
}
