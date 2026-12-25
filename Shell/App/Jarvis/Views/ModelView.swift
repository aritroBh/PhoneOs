import SwiftUI
import UniformTypeIdentifiers
import JarvisKit

/// On-device model: which model decides what Jarvis does, the models on this phone (get,
/// choose, try, delete), a file of the owner's own, Apple's built-in model and, under
/// Advanced, a server. Pushed from Control and from the Model tile in Apps.
struct ModelView: View {
    @EnvironmentObject private var model: AppModel
    @State private var importing = false
    @State private var deleting: ModelItem?
    @State private var showServer = false

    private var screen: ModelScreenState { model.modelScreen }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "On-device model",
                            subtitle: "The model decides every step of a task. One that runs on this iPhone sends nothing anywhere.",
                            identifier: "model.title")
                inUse
                if let notice = screen.notice { noticeCard(notice) }
                models
                ownFile
                apple
                server
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            if model.settings.modelBackend == .openAICompatible { showServer = true }
        }
        // Any file: whether it is a model is read from the file itself, not from its name.
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data]) { model.importModel($0) }
        // An alert, not a dialog: iOS leaves the last button of a dialog out.
        .alert(
            (screen.mobileData?.data.limit ?? .mobileData).question,
            isPresented: Binding(get: { screen.mobileData != nil }, set: { if !$0 { model.modelScreen.mobileData = nil } }),
            presenting: screen.mobileData
        ) { question in
            Button("Download now") { model.downloadModel(question.id, useMobileData: true) }
            Button(question.data.limit.wait) { model.downloadModelOnWiFi(question.id) }
            Button("Cancel", role: .cancel) {}
        } message: { question in
            Text(question.data.words(for: question.name))
        }
        .alert(
            "Delete \(deleting?.entry.name ?? "this model")?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            presenting: deleting
        ) { item in
            Button("Delete", role: .destructive) { model.deleteModel(item.id) }
            Button("Cancel", role: .cancel) {}
        } message: { item in
            Text(deleteMessage(item))
        }
    }

    private func deleteMessage(_ item: ModelItem) -> String {
        let freed = "This frees \(ModelSize.words(item.entry.bytes))."
        let after = item.isOwnFile ? "The file you brought it from stays where it is." : "You can download it again."
        let chosen = model.isChosenModel(item.id) ? " Jarvis runs no tasks until you choose another." : ""
        return "\(freed) \(after)\(chosen)"
    }

    // MARK: In use

    /// The chosen model, whether it can run a task, and Try it.
    private var inUse: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "In use")
            VStack(alignment: .leading, spacing: Theme.gap) {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: Theme.gapSmall) {
                        StatusDot(color: screen.refusal == nil ? Theme.connected : Theme.warning)
                        Text(screen.refusal == nil ? screen.chosenName : "Not ready")
                            .font(Theme.rowTitle)
                            .foregroundStyle(Theme.textPrimary)
                    }
                    Text(note)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("model.inUse")
                if screen.refusal == nil { tryIt }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    /// (What a refused task says, `screen.refusal`, sends the owner to this screen.)
    private var note: String {
        let onThisPhone = "Runs on this iPhone. Nothing leaves it."
        if screen.isTooHot, let refusal = screen.refusal { return refusal }
        switch model.settings.modelBackend {
        case .openAICompatible:
            return ModelServerText.inUse(model.settings.modelBaseURL)
        case .onDevice:
            return screen.refusal == nil ? onThisPhone : "Jarvis runs no tasks until a model below is installed and in use."
        case .apple:
            return screen.refusal == nil ? onThisPhone : "Apple's model cannot run now; the reason is below. You can use another one."
        }
    }

    /// One fixed prompt, and what came back.
    @ViewBuilder private var tryIt: some View {
        if screen.isTrying {
            Button("Stop") { model.stopTryingModel() }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("model.try.stop")
            busyLine("Waiting for the reply")
        } else {
            Button("Try it") { model.tryModel() }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("model.try")
            if let trial = screen.trial {
                VStack(alignment: .leading, spacing: 6) {
                    Text(trial.summary).font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.textPrimary)
                    Text(trial.reply).font(Theme.mono).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
                }
                .padding(Theme.gap)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card(fill: Theme.well, radius: Theme.radiusElement)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("model.try.result")
            } else if let problem = screen.trialProblem {
                InlineError(text: problem, identifier: "model.try.error")
            } else {
                Text("Sends the model one example task and shows how long the reply takes. Nothing on your iPhone is read or touched.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func busyLine(_ text: String) -> some View {
        HStack(spacing: Theme.gapSmall) {
            ProgressView().controlSize(.small).tint(Theme.textSoft)
            Text(text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
        }
        .accessibilityElement(children: .combine)
    }

    private func noticeCard(_ text: String) -> some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            Text(text).font(Theme.meta).foregroundStyle(Theme.textPrimary).fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("model.notice")
            Button("OK") { model.dismissModelNotice() }
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
                .frame(minHeight: Theme.minTarget)
                .accessibilityIdentifier("model.notice.ok")
        }
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.warningFill, radius: Theme.radiusElement)
    }

    // MARK: Models

    private var models: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Models")
            if let problem = screen.problem { InlineError(text: problem, identifier: "model.problem") }
            ForEach(screen.items) { item in
                ModelCard(item: item, isChosen: model.isChosenModel(item.id), isRecommended: item.id == screen.recommended,
                          mayDownload: screen.problem == nil, message: screen.messages[item.id]) { deleting = item }
            }
            if let note = screen.memoryNote {
                Text(note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 4)
                    .accessibilityIdentifier("model.memory")
            }
            Text("Models come from huggingface.co. Its servers see your internet address and which file you download, and nothing about you or your tasks. Every file is checked before it is used.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4)
        }
    }

    private var ownFile: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Your own file")
            VStack(alignment: .leading, spacing: Theme.gap) {
                Text("A model file in the GGUF format, from Files. Jarvis has not tested it and cannot tell what it was made to do, so take only one you trust.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                if screen.isImporting {
                    busyLine("Copying and checking the file").accessibilityIdentifier("model.importing")
                } else {
                    Button("Import a file") { importing = true }
                        .buttonStyle(SecondaryButtonStyle())
                        .disabled(screen.problem != nil)
                        .accessibilityIdentifier("model.import")
                }
                if let message = screen.messages[ModelScreenState.importKey] {
                    InlineError(text: message, identifier: "model.import.error")
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    // MARK: Apple's model

    private var apple: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Apple's model")
            VStack(alignment: .leading, spacing: Theme.gap) {
                TextAndTrailing {
                    Text("Built into iOS").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                } trailing: {
                    if model.settings.modelBackend == .apple { InUseChip() }
                }
                Text(screen.apple.words)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSoft)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("model.apple.state")
                Text("It also runs on this iPhone. Jarvis has not been tested with it, and iOS lets an app that is not in front ask it only a few times: a longer task can stop halfway.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                if screen.apple == .available, model.settings.modelBackend != .apple {
                    Button("Use Apple's model") { model.chooseAppleModel() }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("model.apple.use")
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    // MARK: A server

    private var server: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Button {
                withMotion(Theme.medium) { showServer.toggle() }
            } label: {
                HStack {
                    Text("Advanced: a server on your network")
                        .font(Theme.rowTitle)
                        .foregroundStyle(Theme.textPrimary)
                        .multilineTextAlignment(.leading)
                    Spacer()
                    Image.decorative(showServer ? .chevronDown : .chevronRight, size: Theme.iconStandard)
                        .foregroundStyle(Theme.textTertiary)
                }
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(showServer ? "open" : "closed")
            .accessibilityIdentifier("model.server.toggle")
            if showServer {
                Text(ModelServerText.note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("model.server.note")
                LabeledField(label: "Address of the model", text: $model.settings.modelBaseURL, identifier: "model.server.url")
                if let warning = ModelServerText.warning(for: model.settings.modelBaseURL) {
                    Text(warning)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.warning)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("model.server.warning")
                }
                LabeledField(label: "Name of the model", text: $model.settings.modelName, identifier: "model.server.name")
                if model.settings.modelBackend == .openAICompatible {
                    InUseChip().padding(.bottom, Theme.gapSmall)
                } else {
                    Button("Use this server") { model.chooseModelServer() }
                        .buttonStyle(SecondaryButtonStyle())
                        .padding(.bottom, Theme.gapSmall)
                        .accessibilityIdentifier("model.server.use")
                }
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 6)
        .card()
    }
}

private struct InUseChip: View {
    var body: some View {
        Chip(text: "In use", icon: .check, foreground: Theme.primaryText, fill: Theme.primaryFill)
    }
}

/// One model: what it is, where it stands, and what can be done with it now.
private struct ModelCard: View {
    @EnvironmentObject private var model: AppModel
    var item: ModelItem
    var isChosen: Bool
    var isRecommended: Bool
    var mayDownload: Bool
    /// Why the last touch here did nothing.
    var message: String?
    var askToDelete: () -> Void
    @State private var askingToPause = false

    private var id: String { item.id }

    private var facts: String {
        var parts = [ModelSize.words(item.entry.bytes)]
        if let licence = item.entry.licence { parts.append("\(licence) licence") }
        parts.append("about \(ModelSize.words(item.entry.memoryBytes)) of memory")
        return parts.joined(separator: " \u{00B7} ")
    }

    /// Where it stands, in words.
    private var stateText: String {
        switch item.state {
        case .notInstalled: "Not installed"
        case .downloading(let bytes, let total): "Downloading \u{00B7} \(amount(bytes, total))\(waiting)"
        case .paused(let bytes, let total): "Paused \u{00B7} \(amount(bytes, total))"
        case .checking: "Checking the file"
        case .installed: "Installed"
        case .failed: "Not installed"
        }
    }

    private var waiting: String {
        switch item.waitsFor {
        case .wifi(let limit): ". \(limit.waiting)"
        case .network: ". Waiting for a network"
        case nil: ""
        }
    }

    private func amount(_ bytes: Int64, _ total: Int64) -> String { "\(ModelSize.words(bytes)) of \(ModelSize.words(total))" }

    private var progress: Double? {
        switch item.state {
        case .downloading(let bytes, let total), .paused(let bytes, let total): Double(bytes) / Double(max(total, 1))
        default: nil
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            VStack(alignment: .leading, spacing: 6) {
                TextAndTrailing {
                    Text(item.entry.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        .accessibilityIdentifier("model.name.\(id)")
                } trailing: {
                    if isChosen, item.state == .installed {
                        InUseChip().accessibilityIdentifier("model.chosen.\(id)")
                    } else if isRecommended {
                        Chip(text: "Recommended").accessibilityIdentifier("model.recommended.\(id)")
                    }
                }
                Text(item.entry.note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                Text(facts)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text(stateText)
                    .font(Theme.meta.weight(.semibold))
                    .foregroundStyle(Theme.textSoft)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("model.state.\(id)")
                if let progress {
                    ProgressView(value: progress)
                        .tint(Theme.textPrimary)
                        .accessibilityLabel("Download of \(item.entry.name)")
                }
            }
            if let obstacle = item.obstacle {
                Label {
                    Text("Cannot run on this iPhone. \(obstacle)").font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(.warningOutline, size: Theme.iconCompact)
                }
                .foregroundStyle(Theme.warning)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("model.obstacle.\(id)")
            }
            if case .failed(let why) = item.state { InlineError(text: why, identifier: "model.failure.\(id)") }
            if let message { InlineError(text: message, identifier: "model.message.\(id)") }
            buttons
            if let url = item.entry.licenceURL {
                Link(destination: url) {
                    Text("Read the licence")
                        .font(Theme.meta.weight(.semibold))
                        .foregroundStyle(Theme.textSecondary)
                        .frame(minHeight: Theme.minTarget)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("Read the licence of \(item.entry.name)")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("model.row.\(id)")
        .alert("Pause the download?", isPresented: $askingToPause) {
            Button("Pause") { model.pauseModel(id) }
            Button("Keep downloading", role: .cancel) {}
        } message: {
            Text(item.pauseWarning ?? "What has arrived is kept.")
        }
    }

    /// (A model that cannot run here can only be got rid of.)
    @ViewBuilder private var buttons: some View {
        switch item.state {
        case .notInstalled where item.obstacle != nil:
            EmptyView()
        case .failed where item.obstacle != nil, .paused where item.obstacle != nil:
            if item.arrivedBytes > 0 { cancel }
        case .notInstalled:
            download("Download")
        case .failed:
            AdaptiveStack {
                // What arrived is kept: it can go on, or go.
                if item.arrivedBytes > 0 { cancel }
                download(item.arrivedBytes > 0 ? "Continue" : "Try again")
            }
        case .downloading:
            AdaptiveStack {
                cancel
                if case .wifi(let limit) = item.waitsFor {
                    download(limit.useIt)
                } else {
                    Button("Pause") { if item.pauseWarning == nil { model.pauseModel(id) } else { askingToPause = true } }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("model.pause.\(id)")
                }
            }
        case .paused:
            AdaptiveStack {
                cancel
                download("Continue")
            }
        case .checking:
            EmptyView()
        case .installed:
            AdaptiveStack {
                Button("Delete", action: askToDelete)
                    .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                    .accessibilityLabel("Delete \(item.entry.name)")
                    .accessibilityIdentifier("model.delete.\(id)")
                if !isChosen, item.obstacle == nil {
                    Button("Use") { model.chooseModel(id) }
                        .buttonStyle(PrimaryButtonStyle())
                        .accessibilityLabel("Use \(item.entry.name)")
                        .accessibilityIdentifier("model.use.\(id)")
                }
            }
        }
    }

    private func download(_ title: String) -> some View {
        Button(title) { model.downloadModel(id) }
            .buttonStyle(PrimaryButtonStyle())
            .disabled(!mayDownload)
            .accessibilityIdentifier("model.download.\(id)")
    }

    private var cancel: some View {
        Button("Cancel") { model.cancelModel(id) }
            .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
            .accessibilityLabel("Cancel the download of \(item.entry.name)")
            .accessibilityIdentifier("model.cancel.\(id)")
    }
}
