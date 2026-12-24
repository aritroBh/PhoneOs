import SwiftUI
import JarvisKit

/// Setup: everything Jarvis needs, one line each, with its state and the one thing that fixes
/// it. Always there (Control), whatever became of the first run.
struct SetupView: View {
    @EnvironmentObject private var model: AppModel
    @State private var looking = false

    private var report: ReadinessReport { model.setup.report }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Setup", subtitle: model.setup.summary.text, identifier: "setup.title")

                ForEach(ReadinessGroup.allCases) { group in
                    let rows = report.rows(in: group)
                    if !rows.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            SectionLabel(text: group.title.text)
                            VStack(spacing: 0) {
                                ForEach(rows) { row in
                                    if row.id != rows.first?.id { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                                    SetupCheckRow(row: row)
                                }
                            }
                            .card()
                        }
                    }
                }

                VStack(spacing: Theme.gap) {
                    Button(looking ? "Looking…" : "Look again") {
                        looking = true
                        Task {
                            await model.setup.list.look()
                            looking = false
                        }
                    }
                    .buttonStyle(SecondaryButtonStyle())
                    .disabled(looking)
                    .accessibilityIdentifier("setup.lookAgain")
                    Button("Show the first steps again") {
                        model.setupPage = nil
                        model.setup.startOver()
                    }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("setup.startOver")
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.setup.watch() }
    }
}

/// One check: its state as an icon and in words, what it is for, how far a download is, and the
/// button that fixes it. For VoiceOver the texts are one element; the button follows it.
struct SetupCheckRow: View {
    var row: ReadinessRow
    /// The page the row stands on: a button that only leads there is left out.
    var on: SetupPage = .setup

    private var action: SetupAction? {
        row.state.action.flatMap { $0.kind == .page(on) ? nil : $0 }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            AdaptiveStack(alignment: .top) {
                SetupStateIcon(state: row.state)
                VStack(alignment: .leading, spacing: 3) {
                    Text(row.title.text)
                        .font(Theme.rowTitle)
                        .foregroundStyle(Theme.textPrimary)
                    Text(row.state.sentence.text)
                        .font(Theme.body)
                        .foregroundStyle(Theme.textSoft)
                    Text(row.purpose.text)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                }
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(row.spoken.text)
            .accessibilityIdentifier("setup.row.\(row.id)")
            if case .working(_, let progress?) = row.state {
                SetupProgressBar(progress: progress)
            }
            if let action {
                SetupActionButton(action: action, check: row.id, identifier: "setup.fix.\(row.id)")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The button of an action, with what happens next for VoiceOver.
struct SetupActionButton: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.openSetupPage) private var openPage
    var action: SetupAction
    var check: ReadinessCheckID?
    var identifier: String
    var primary = false

    var body: some View {
        if primary {
            button.buttonStyle(PrimaryButtonStyle())
        } else {
            button.buttonStyle(SecondaryButtonStyle())
        }
    }

    private var button: some View {
        Button(action.label.text) {
            if let openPage, case .page(let page) = action.kind, page != .firstRun {
                openPage(page)
            } else {
                model.tapped(action, of: check)
            }
        }
            .accessibilityHint(action.hint.text)
            .accessibilityIdentifier(identifier)
    }
}

/// The state of a check in shape and colour (its words stand next to it).
struct SetupStateIcon: View {
    var state: ReadinessState

    var body: some View {
        Group {
            switch state {
            case .ready: Image.decorative(.success, size: Theme.iconProminent).foregroundStyle(Theme.connected)
            case .needsOwner: Image.decorative(.warning, size: Theme.iconProminent).foregroundStyle(Theme.warning)
            case .working: ProgressView().controlSize(.small).tint(Theme.tally)
            case .unavailable: Image.decorative(.remove, size: Theme.iconProminent).foregroundStyle(Theme.textTertiary)
            }
        }
        .frame(width: Theme.rowTile, height: Theme.rowTile)
        .accessibilityHidden(true)
    }
}

/// How far a download is. The share also stands in the sentence next to it.
struct SetupProgressBar: View {
    var progress: Double

    var body: some View {
        ProgressView(value: min(max(progress, 0), 1))
            .tint(Theme.tally)
            .accessibilityHidden(true)
    }
}

/// The card on Ask: what a task lacks now, or that the installation ends soon, in one sentence
/// with one button.
struct SetupCard: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if let notice = model.setup.notice {
            VStack(alignment: .leading, spacing: Theme.gap) {
                VStack(alignment: .leading, spacing: 4) {
                    Label {
                        Text(notice.title.text)
                            .font(Theme.rowTitle)
                            .foregroundStyle(Theme.textPrimary)
                    } icon: {
                        Image.decorative(notice.kind == .unfinished ? .check : .warning, size: Theme.iconStandard)
                            .foregroundStyle(notice.kind == .unfinished ? Theme.textSoft : Theme.warning)
                    }
                    Text(notice.sentence.text)
                        .font(Theme.body)
                        .foregroundStyle(Theme.textSoft)
                }
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(notice.title.text). \(notice.sentence.text)")
                .accessibilityIdentifier("ask.setup.text")
                if let progress = notice.progress { SetupProgressBar(progress: progress) }
                SetupActionButton(action: notice.action, check: notice.check, identifier: "ask.setup.fix", primary: true)
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("ask.setup")
        }
    }
}
