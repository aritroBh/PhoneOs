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
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if model.launch.setupFixture == SetupFixture.allColumns { NextStatesButton() }
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.setup.watch() }
    }
}

/// UI tests (`-jarvis-setup states-all`): which of the `states-n` are on the page, and the next one.
private struct NextStatesButton: View {
    @EnvironmentObject private var model: AppModel
    @State private var shown = ""

    var body: some View {
        Button(shown) {
            model.setupColumn.next()
            Task { await look() }
        }
        .font(Theme.monoSmall)
        .foregroundStyle(Theme.textSoft)
        .frame(minHeight: Theme.minTarget)
        .accessibilityIdentifier("qa.nextStates")
        .task { await look() }
    }

    private func look() async {
        await model.setup.list.look()
        shown = model.setupColumn.name
    }
}

/// One check: its state as an icon and in words, what it is for, how far a download is, and the
/// button that fixes it. For VoiceOver the texts are one element; the button follows it.
struct SetupCheckRow: View {
    var row: ReadinessRow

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
            if let action = row.state.action {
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
            case .working: ProgressView().controlSize(.small).tint(Theme.textSoft)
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
            .tint(Theme.textPrimary)
            .accessibilityHidden(true)
    }
}

/// The card on Ask: what a task lacks now, or that the installation ends soon, in one sentence
/// with one button.
struct SetupCard: View {
    /// Its name for scrolling to it.
    static let place = "ask.setup.card"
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
                if let putAway = notice.putAway {
                    Button(putAway.text) { model.setup.leaveNotificationsOff() }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityHint("Takes this card away. Control goes on saying that they are off.")
                        .accessibilityIdentifier("ask.setup.putAway")
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("ask.setup")
        }
    }
}
