import SwiftUI
import JarvisKit

/// A page of the setup as a sheet over whatever is on the screen. A page opened from a page in
/// it (from the list of all checks) goes on top of that one, with the way back.
struct SetupPageSheet: View {
    @EnvironmentObject private var model: AppModel
    var page: SetupPage
    @State private var path: [SetupPage] = []

    var body: some View {
        NavigationStack(path: $path) {
            closable(SetupPageView(page: page))
                .navigationDestination(for: SetupPage.self) { closable(SetupPageView(page: $0)) }
        }
        .environment(\.openSetupPage, { path.append($0) })
        .presentationBackground(Theme.sheet)
        .presentationDragIndicator(.visible)
    }

    private func closable(_ page: some View) -> some View {
        page.toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Done") { model.setupPage = nil }
                    .accessibilityIdentifier("setup.page.done")
            }
        }
    }
}

private struct OpenSetupPageKey: EnvironmentKey {
    static let defaultValue: (@MainActor (SetupPage) -> Void)? = nil
}

extension EnvironmentValues {
    /// Opens a page of the setup where this view is (`nil`: as a sheet over the screen).
    var openSetupPage: (@MainActor (SetupPage) -> Void)? {
        get { self[OpenSetupPageKey.self] }
        set { self[OpenSetupPageKey.self] = newValue }
    }
}

/// The one place that knows which screen belongs to which page.
struct SetupPageView: View {
    var page: SetupPage

    var body: some View {
        if let guide = SetupGuide.on(page) {
            SetupGuideView(guide: guide, page: page)
        } else {
            switch page {
            case .model: SetupModelView()
            case .away: SetupAwayView()
            case .remoteControl: RemoteControlView()
            default: SetupView()
            }
        }
    }
}

/// A guide: numbered actions, one per line, each with what the owner should know about it; the
/// state it changes stands on top and follows by itself.
struct SetupGuideView: View {
    @EnvironmentObject private var model: AppModel
    var guide: SetupGuide
    var page: SetupPage

    /// The check this page is about.
    private var row: ReadinessRow? { model.setup.report[ReadinessCheckID(rawValue: page.rawValue)] }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: guide.title.text, subtitle: guide.intro.text, identifier: "setup.guide.title")
                if let row { SetupStateLine(row: row) }
                SetupGuideParts(parts: guide.parts)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.setup.watch() }
    }
}

/// The parts of a guide as cards.
struct SetupGuideParts: View {
    var parts: [SetupGuide.Part]

    var body: some View {
        ForEach(Array(parts.enumerated()), id: \.offset) { partIndex, part in
            VStack(alignment: .leading, spacing: 10) {
                if let title = part.title { SectionLabel(text: title.text) }
                VStack(spacing: 0) {
                    ForEach(Array(part.steps.enumerated()), id: \.offset) { index, step in
                        if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                        SetupGuideStep(number: part.isOrdered ? index + 1 : nil, step: step,
                                       identifier: "setup.guide.\(partIndex).\(index)")
                    }
                }
                .card()
            }
        }
    }
}

/// One action: its number, the words, the note, and a command to copy.
private struct SetupGuideStep: View {
    var number: Int?
    var step: SetupGuide.Step
    var identifier: String

    private var spoken: String {
        [number.map { "Step \($0)." }, step.text.text, step.command?.text, step.note?.text].compactMap { $0 }.joined(separator: " ")
    }

    var body: some View {
        AdaptiveStack(alignment: .firstTextBaseline) {
            Group {
                if let number {
                    Text("\(number)").font(Theme.rowTitle).foregroundStyle(Theme.textSecondary)
                } else {
                    Image.decorative(.info, size: Theme.iconStandard).foregroundStyle(Theme.textSecondary)
                }
            }
            .frame(minWidth: Theme.iconDisplay, alignment: .leading)
            VStack(alignment: .leading, spacing: 6) {
                Text(step.text.text).font(Theme.body).foregroundStyle(Theme.textPrimary)
                if let command = step.command {
                    Text(command.text)
                        .font(Theme.mono)
                        .foregroundStyle(Theme.textPrimary)
                        .textSelection(.enabled)
                        .padding(Theme.gap)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .card(fill: Theme.well, radius: Theme.radiusElement)
                }
                if let note = step.note {
                    Text(note.text).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
        .accessibilityIdentifier(identifier)
    }
}

/// The state of one check as a single line, on the page that is about it.
struct SetupStateLine: View {
    var row: ReadinessRow

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            AdaptiveStack(spacing: Theme.gapSmall) {
                SetupStateIcon(state: row.state)
                Text(row.state.sentence.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textPrimary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if case .working(_, let progress?) = row.state { SetupProgressBar(progress: progress) }
        }
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(radius: Theme.radiusElement)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(row.title.text). \(row.state.word.text). \(row.state.sentence.text)")
        .accessibilityIdentifier("setup.state.\(row.id)")
    }
}

/// The model: its state and its room, and the address of one that runs somewhere else.
struct SetupModelView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "The model", subtitle: FirstRunCopy.page(.model).intro.text, identifier: "setup.model.title")
                SetupModelState()
                SetupConnectedModel()
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.setup.watch() }
    }
}

/// The lines about the model and its room, each with its button (the first run shows them too).
struct SetupModelState: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach([ReadinessCheckID.model, .room], id: \.self) { id in
                if let row = model.setup.report[id] {
                    if id == .room { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                    SetupCheckRow(row: row, on: .model)
                }
            }
        }
        .card()
    }
}

/// A model server the owner runs themselves, for example on their Mac.
private struct SetupConnectedModel: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "A model on your own computer")
            VStack(alignment: .leading, spacing: Theme.gap) {
                Text("Instead of a model on this iPhone, Jarvis can use one that runs on your computer. Then what is on your screen goes to that computer for every step.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("setup.model.connected")
                LabeledField(label: "Address", text: $model.settings.modelBaseURL, identifier: "setup.model.address")
                LabeledField(label: "Name of the model", text: $model.settings.modelName, identifier: "setup.model.name")
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }
}

/// What Away mode means, to be read before it is used. Reading it does not switch it on.
struct SetupAwayView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: AwayModeCopy.title, subtitle: AwayModeCopy.summary, identifier: "setup.away.title")
                VStack(alignment: .leading, spacing: 10) {
                    SectionLabel(text: "What it means for your phone")
                    VStack(spacing: 0) {
                        ForEach(Array(AwayModeCopy.costs.enumerated()), id: \.offset) { index, cost in
                            if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                            VStack(alignment: .leading, spacing: 4) {
                                Text(cost.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                                Text(cost.detail).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                            }
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(Theme.gutter)
                            .accessibilityElement(children: .combine)
                        }
                    }
                    .card(fill: Theme.warningFill)
                }
                if !model.settings.awayAcknowledged {
                    Button("I have read it") { model.awayRead() }
                        .buttonStyle(PrimaryButtonStyle())
                        .accessibilityHint("Away mode stays off until you switch it on.")
                        .accessibilityIdentifier("setup.away.read")
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
    }
}
